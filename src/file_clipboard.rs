use anyhow::{Result, ensure};
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows_sys::Win32::{
    Foundation::GlobalFree,
    System::{
        DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData},
        Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
    },
    UI::Shell::DROPFILES,
};

const CF_HDROP: u32 = 15;

fn paths(path: &Path) -> Result<Vec<u16>> {
    let mut name = path.as_os_str().encode_wide().collect::<Vec<_>>();
    ensure!(
        path.is_absolute() && !name.contains(&0),
        tr!("Invalid file path", "Неверный путь к файлу")
    );
    name.extend([0, 0]);
    Ok(name)
}

pub fn copy(window: isize, path: &Path) -> Result<()> {
    let name = paths(path)?;
    let offset = std::mem::size_of::<DROPFILES>();
    let message = tr!(
        "Cannot copy the file. Try again",
        "Не удалось скопировать файл. Повторите попытку"
    );
    // On success the system owns the movable allocation. On any failure RustX still owns it.
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, offset + name.len() * 2);
        ensure!(!memory.is_null(), message);
        let data = GlobalLock(memory);
        if data.is_null() {
            GlobalFree(memory);
            anyhow::bail!(message)
        }
        data.cast::<DROPFILES>().write_unaligned(DROPFILES {
            pFiles: offset as u32,
            fWide: 1,
            ..Default::default()
        });
        data.cast::<u8>()
            .add(offset)
            .cast::<u16>()
            .copy_from_nonoverlapping(name.as_ptr(), name.len());
        GlobalUnlock(memory);
        let transferred = if window != 0 && OpenClipboard(window as _) != 0 {
            let success = EmptyClipboard() != 0 && !SetClipboardData(CF_HDROP, memory).is_null();
            CloseClipboard();
            success
        } else {
            false
        };
        if !transferred {
            GlobalFree(memory);
            anyhow::bail!(message)
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explorer_paths_are_utf16_and_double_terminated() {
        let path = Path::new("D:\\Снимки\\🌙.png");
        let bytes = paths(path).unwrap();
        assert_eq!(&bytes[bytes.len() - 2..], &[0, 0]);
        assert_eq!(
            String::from_utf16(&bytes[..bytes.len() - 2]).unwrap(),
            path.to_str().unwrap()
        );
        assert!(paths(Path::new("local.txt")).is_err());
        assert!(paths(Path::new("D:\\a\0b")).is_err());
    }
}
