use anyhow::{Context, Result, ensure};
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use windows_sys::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS},
    System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
        RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW,
        RegSetValueExW,
    },
};

const RUN: windows_sys::core::PCWSTR =
    windows_sys::w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const NAME: windows_sys::core::PCWSTR = windows_sys::w!("RustX");
// Windows limits a Run command line to 260 characters.
const MAX_COMMAND: usize = 260;
static SIMULATED: AtomicBool = AtomicBool::new(false);

/// Report the registration for this executable. Windows can still block startup by policy.
pub(crate) fn enabled() -> Result<bool> {
    registration(None)
}

/// Only a direct toggle in Settings supplies a new value.
pub(crate) fn set_enabled(enable: bool) -> Result<bool> {
    registration(Some(enable))
}

fn registration(request: Option<bool>) -> Result<bool> {
    if cfg!(any(test, feature = "visual-tests")) {
        if let Some(value) = request {
            SIMULATED.store(value, Ordering::Relaxed);
        }
        return Ok(SIMULATED.load(Ordering::Relaxed));
    }
    if std::env::var_os("RUSTX_DATA_DIR").is_some() {
        ensure!(
            request != Some(true),
            tr!(
                "Startup is unavailable with a separate data folder",
                "Автозапуск недоступен с отдельной папкой данных"
            )
        );
        return Ok(false);
    }

    let path = std::env::current_exe().context(tr!(
        "Cannot locate RustX",
        "Не удалось определить путь к RustX"
    ))?;
    let expected = command(&path)?;
    let Some(key) = RunKey::open(request)? else {
        return Ok(false);
    };
    let state = key.read(&expected)?;
    let Some(enable) = request else {
        return Ok(state == Entry::Own);
    };
    match change(state, enable)? {
        Change::Keep => return Ok(state == Entry::Own),
        Change::Create => key.write(&expected)?,
        Change::Remove => key.remove()?,
    }
    let actual = key.read(&expected)? == Entry::Own;
    ensure!(
        actual == enable,
        tr!(
            "Windows did not keep the startup setting",
            "Windows не сохранила настройку автозапуска"
        )
    );
    Ok(actual)
}

fn command(path: &Path) -> Result<String> {
    let invalid = tr!(
        "Start RustX from a local rustx.exe to use Windows startup",
        "Для автозапуска запустите rustx.exe с локального диска"
    );
    let path = path.to_str().context(invalid)?;
    let path = path.strip_prefix(r"\\?\").unwrap_or(path);
    let bytes = path.as_bytes();
    ensure!(
        bytes.first().is_some_and(u8::is_ascii_alphabetic)
            && bytes.get(1..3) == Some(b":\\".as_slice())
            && !path[3..].contains([':', '"', '/'])
            && !path.chars().any(char::is_control)
            && !path.split('\\').any(|part| matches!(part, "." | ".."))
            && path
                .rsplit('\\')
                .next()
                .is_some_and(|file| file.eq_ignore_ascii_case("rustx.exe")),
        invalid
    );
    let cmd = format!("\"{path}\" --tray");
    ensure!(
        cmd.encode_utf16().count() <= MAX_COMMAND,
        tr!(
            "The path to RustX is too long for Windows startup",
            "Путь к RustX слишком длинный для автозапуска Windows"
        )
    );
    Ok(cmd)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Entry {
    Missing,
    Own,
    Other,
}

#[derive(PartialEq, Eq, Debug)]
enum Change {
    Keep,
    Create,
    Remove,
}

fn change(entry: Entry, enable: bool) -> Result<Change> {
    match (entry, enable) {
        (Entry::Missing, true) => Ok(Change::Create),
        (Entry::Own, false) => Ok(Change::Remove),
        (Entry::Other, true) => anyhow::bail!(tr!(
            "Another startup entry already uses the name RustX",
            "Имя RustX уже занято другой записью автозапуска"
        )),
        _ => Ok(Change::Keep),
    }
}

// RegQueryValueExW can return unterminated strings. Compare the entire REG_SZ,
// including the one required terminator, before treating a value as ours.
fn classify(kind: u32, bytes: u32, data: &[u16], expected: &str) -> Entry {
    if kind == REG_SZ
        && bytes.is_multiple_of(2)
        && let Some(data) = data.get(..bytes as usize / 2)
        && let Some(data) = data.strip_suffix(&[0])
        && let Ok(text) = String::from_utf16(data)
        && text.ends_with(" --tray")
        && text.eq_ignore_ascii_case(expected)
    {
        Entry::Own
    } else {
        Entry::Other
    }
}

struct RunKey(HKEY);

impl Drop for RunKey {
    fn drop(&mut self) {
        unsafe { RegCloseKey(self.0) };
    }
}

fn check(status: u32) -> Result<()> {
    if status != ERROR_SUCCESS {
        return Err(std::io::Error::from_raw_os_error(status as i32)).context(tr!(
            "Cannot access Windows startup settings",
            "Нет доступа к настройкам автозапуска Windows"
        ));
    }
    Ok(())
}

impl RunKey {
    fn open(request: Option<bool>) -> Result<Option<Self>> {
        let mut handle = null_mut();
        let rights = KEY_QUERY_VALUE | if request.is_some() { KEY_SET_VALUE } else { 0 };
        let status = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, RUN, 0, rights, &mut handle) };
        if matches!(status, ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND) {
            if request != Some(true) {
                return Ok(None);
            }
            check(unsafe {
                RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    RUN,
                    0,
                    null_mut(),
                    REG_OPTION_NON_VOLATILE,
                    rights,
                    null(),
                    &mut handle,
                    null_mut(),
                )
            })?;
        } else {
            check(status)?;
        }
        Ok(Some(Self(handle)))
    }

    fn read(&self, expected: &str) -> Result<Entry> {
        let mut data = [0u16; MAX_COMMAND + 1];
        let mut bytes = std::mem::size_of_val(&data) as u32;
        let mut kind = 0;
        let status = unsafe {
            RegQueryValueExW(
                self.0,
                NAME,
                null(),
                &mut kind,
                data.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        match status {
            ERROR_FILE_NOT_FOUND => Ok(Entry::Missing),
            ERROR_MORE_DATA => Ok(Entry::Other),
            _ => {
                check(status)?;
                Ok(classify(kind, bytes, &data, expected))
            }
        }
    }

    fn write(&self, expected: &str) -> Result<()> {
        let data: Vec<u16> = expected.encode_utf16().chain([0]).collect();
        check(unsafe {
            RegSetValueExW(
                self.0,
                NAME,
                0,
                REG_SZ,
                data.as_ptr().cast(),
                std::mem::size_of_val(data.as_slice()) as u32,
            )
        })
    }

    fn remove(&self) -> Result<()> {
        let status = unsafe { RegDeleteValueW(self.0, NAME) };
        if status != ERROR_FILE_NOT_FOUND {
            check(status)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quote_only_the_current_local_binary() {
        let expected = r#""D:\Программы & Tools\RustX\rustx.exe" --tray"#;
        for path in [
            r"D:\Программы & Tools\RustX\rustx.exe",
            r"\\?\D:\Программы & Tools\RustX\rustx.exe",
        ] {
            assert_eq!(command(Path::new(path)).unwrap(), expected);
        }
        for path in [
            r"rustx.exe",
            r"\\server\share\rustx.exe",
            r"\\?\UNC\server\share\rustx.exe",
            r"D:\apps\updater.exe",
            r"D:\apps\..\rustx.exe",
            r#"D:\apps" --open "\rustx.exe"#,
            "D:\\bad\0path\\rustx.exe",
        ] {
            assert!(command(Path::new(path)).is_err(), "{path:?}");
        }
    }

    #[test]
    fn count_the_quoted_command_in_utf16_units() {
        let length = MAX_COMMAND - r#""C:\\rustx.exe" --tray"#.len();
        let path = |folder: String| format!(r"C:\{folder}\rustx.exe");
        let limit = path("я".repeat(length));
        assert_eq!(
            command(Path::new(&limit)).unwrap().encode_utf16().count(),
            MAX_COMMAND
        );
        let too_long = path("я".repeat(length - 1) + "📷");
        assert!(command(Path::new(&too_long)).is_err());
    }

    #[test]
    fn reject_other_paths_switches_and_malformed_registry_data() {
        let cmd = r#""C:\Apps\rustx.exe" --tray"#;
        let read = |s: &str, kind: u32| {
            let data: Vec<_> = s.encode_utf16().collect();
            classify(kind, (data.len() * 2) as u32, &data, cmd)
        };
        assert_eq!(read("\"c:\\apps\\RustX.exe\" --tray\0", REG_SZ), Entry::Own);
        assert_eq!(read(&format!("{cmd}\0"), 3), Entry::Other);
        for other in [
            cmd.to_owned(),
            format!("{cmd}\0\0"),
            format!("{cmd}\0more\0"),
            format!("{cmd} --open\0"),
            "\"D:\\Apps\\rustx.exe\" --tray\0".into(),
            "\"C:\\Apps\\rustx.exe\" --TRAY\0".into(),
        ] {
            assert_eq!(read(&other, REG_SZ), Entry::Other);
        }
        assert_eq!(classify(REG_SZ, 3, &[5, 0], cmd), Entry::Other);
        assert_eq!(classify(REG_SZ, 4, &[0xd800, 0], cmd), Entry::Other);
        assert_eq!(classify(REG_SZ, u32::MAX - 1, &[], cmd), Entry::Other);
    }

    #[test]
    fn never_replace_or_remove_another_entry() {
        assert_eq!(change(Entry::Missing, true).unwrap(), Change::Create);
        assert_eq!(change(Entry::Missing, false).unwrap(), Change::Keep);
        assert_eq!(change(Entry::Own, true).unwrap(), Change::Keep);
        assert_eq!(change(Entry::Own, false).unwrap(), Change::Remove);
        assert_eq!(change(Entry::Other, false).unwrap(), Change::Keep);
        assert!(change(Entry::Other, true).is_err());
    }

    #[test]
    fn simulated_toggle_round_trips_without_windows_changes() {
        assert!(!enabled().unwrap());
        assert!(set_enabled(true).unwrap());
        assert!(enabled().unwrap());
        assert!(!set_enabled(false).unwrap());
        assert!(!enabled().unwrap());
    }
}
