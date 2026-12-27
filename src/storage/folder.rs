use super::{Profile, Source, Url, expand, key, web};
use anyhow::{Context, Result, ensure};
use chrono::{DateTime, Local};
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, Write},
    os::windows::fs::MetadataExt,
    path::{Component, Path, PathBuf, Prefix},
};

pub fn account(raw: &Value) -> Option<Profile> {
    let source = raw.as_object()?;
    // Only copy ShareX fields used for paths. Never import credentials or local approval.
    let mut profile = json!({});
    for k in [
        "Name",
        "LocalhostRoot",
        "SubFolderPath",
        "HttpHomePath",
        "RemoteProtocol",
        "Port",
        "HttpHomePathAutoAddSubFolderPath",
        "HttpHomePathNoExtension",
    ] {
        if let Some(value) = source.get(k).filter(|v| !v.is_null()) {
            profile[k] = value.clone();
        }
    }
    profile.get("LocalhostRoot")?;
    Some(Profile(profile))
}

fn invalid() -> &'static str {
    tr!(
        "Use an absolute drive or UNC folder and a relative subfolder",
        "Укажите полный путь на диске или в сети и относительную подпапку"
    )
}
fn valid_part(part: &str) -> bool {
    let base = part
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    !part.is_empty()
        && !part.ends_with([' ', '.'])
        && part.encode_utf16().count() <= 255
        && !part.contains(['<', '>', ':', '"', '/', '\\', '|', '?', '*'])
        && !part.chars().any(char::is_control)
        && !matches!(
            base.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        )
        && !["COM", "LPT"].into_iter().any(|prefix| {
            base.strip_prefix(prefix).is_some_and(|tail| {
                matches!(
                    tail,
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            })
        })
}

fn root(value: &str) -> Result<PathBuf> {
    ensure!(value.len() <= 4096 && !value.contains('\0'), invalid());
    let mut path = value.replace('/', "\\");
    for (variable, folder) in [
        ("%USERPROFILE%", dirs::home_dir as fn() -> Option<PathBuf>),
        ("%MyDocuments%", dirs::document_dir),
        ("%Desktop%", dirs::desktop_dir),
        ("%MyPictures%", dirs::picture_dir),
    ] {
        if let Some(prefix) = path.get(..variable.len())
            && prefix.eq_ignore_ascii_case(variable)
            && (path.len() == prefix.len() || path[prefix.len()..].starts_with('\\'))
        {
            path.replace_range(
                ..variable.len(),
                folder()
                    .as_deref()
                    .and_then(Path::to_str)
                    .context(invalid())?,
            );
            break;
        }
    }
    let dir = PathBuf::from(&path);
    ensure!(
        dir.is_absolute() && !path.split('\\').any(|p| p == "." || p == ".."),
        invalid()
    );
    for component in dir.components() {
        let valid = match component {
            Component::Prefix(prefix) => match prefix.kind() {
                Prefix::Disk(_) => true,
                Prefix::UNC(server, share) => {
                    server.to_str().is_some_and(valid_part)
                        && share.to_str().is_some_and(valid_part)
                }
                _ => false,
            },
            Component::RootDir => true,
            Component::Normal(name) => name.to_str().is_some_and(valid_part),
            _ => false,
        };
        ensure!(valid, invalid());
    }
    Ok(dir)
}

pub struct Plan {
    pub root: PathBuf,
    pub target: PathBuf,
    pub link: Url,
}
impl Plan {
    pub fn new(p: &Profile, name: &str, now: &DateTime<Local>) -> Result<Self> {
        ensure!(
            valid_part(name),
            tr!(
                "Invalid Windows file name",
                "Недопустимое имя файла Windows"
            )
        );
        for k in [
            "Name",
            "LocalhostRoot",
            "SubFolderPath",
            "HttpHomePath",
            "RemoteProtocol",
        ] {
            ensure!(
                p.0[k].is_null()
                    || p.0[k]
                        .as_str()
                        .is_some_and(|s| s.len() <= 4096 && !s.chars().any(char::is_control)),
                invalid()
            );
        }
        let root = root(p.field("LocalhostRoot"))?;
        let sub = p.field("SubFolderPath");
        let home = p.field("HttpHomePath");
        ensure!(
            !sub.starts_with(['/', '\\']) && !sub.contains("%host") && !home.contains("%host"),
            invalid()
        );
        let sub = expand(sub, "", now);
        let mut relative = PathBuf::new();
        for part in sub.split(['\\', '/']).filter(|p| !p.is_empty()) {
            ensure!(valid_part(part), invalid());
            relative.push(part);
        }
        let target = root.join(&relative).join(name);
        let display = if p.0["HttpHomePathNoExtension"] == true {
            Path::new(name)
                .file_stem()
                .and_then(|v| v.to_str())
                .filter(|v| valid_part(v))
                .context(invalid())?
        } else {
            name
        };
        let auto = !home.starts_with('@') && p.0["HttpHomePathAutoAddSubFolderPath"] != false;
        let home = expand(home.strip_prefix('@').unwrap_or(home), "", now);
        let scheme = p.field("RemoteProtocol").to_ascii_lowercase();
        let link = if home.is_empty() || matches!(scheme.as_str(), "" | "file") {
            let mut mapped = if home.is_empty() {
                root.clone()
            } else if home.starts_with("file://") {
                root_from_url(&home)?
            } else {
                self::root(&home)?
            };
            if auto {
                mapped.push(&relative);
            }
            mapped.push(display);
            Url::from_file_path(mapped).map_err(|_| anyhow::anyhow!(invalid()))?
        } else {
            let bad = tr!(
                "Check the public URL and port",
                "Проверьте публичный адрес и порт"
            );
            ensure!(
                matches!(scheme.as_str(), "http" | "https") && !home.contains('\\'),
                bad
            );
            let mut url = web(&home, &scheme)?;
            ensure!(url.scheme() == scheme && url.query().is_none(), bad);
            if !p.0["Port"].is_null() {
                let port = p.0["Port"]
                    .as_u64()
                    .and_then(|v| u16::try_from(v).ok())
                    .filter(|n| *n > 0)
                    .context(bad)?;
                if port != 80 {
                    ensure!(url.port().is_none_or(|v| v == port), bad);
                    url.set_port(Some(port)).map_err(|_| anyhow::anyhow!(bad))?;
                }
            }
            super::append(url, &key(if auto { &sub } else { "" }, display)?)
        };
        Ok(Self { root, target, link })
    }
}
fn root_from_url(value: &str) -> Result<PathBuf> {
    let url = Url::parse(value).context(invalid())?;
    ensure!(url.query().is_none() && url.fragment().is_none(), invalid());
    let path = url.to_file_path().map_err(|_| anyhow::anyhow!(invalid()))?;
    root(path.to_str().context(invalid())?)
}

fn check_dir(path: &Path) -> Result<()> {
    let meta = path.symlink_metadata().context(tr!(
        "Check access to the shared folder",
        "Проверьте доступ к общей папке"
    ))?;
    ensure!(
        meta.is_dir() && meta.file_attributes() & (0x400 | 0x1000) == 0,
        tr!(
            "Choose an online folder without links or junctions",
            "Выберите доступную папку без ссылок и точек соединения"
        )
    );
    Ok(())
}

pub fn send(p: &Profile, source: Source<'_>) -> Result<String> {
    ensure!(
        p.0["RustXFolderApproved"] == true,
        tr!(
            "Review the shared folder in Servers and save it first",
            "Сначала проверьте общую папку в разделе «Серверы» и сохраните её"
        )
    );
    let now = Local::now();
    let generated;
    let name = if matches!(source, Source::Text(_, None)) {
        generated = now.format("Text_%Y%m%d_%H%M%S_%3f.txt").to_string();
        generated.as_str()
    } else {
        source.name()?
    };
    let plan = Plan::new(p, name, &now)?;
    let parent = plan.target.parent().context(invalid())?;
    // Check ancestors before traversing them. Never create a missing share or root.
    let mut dir = PathBuf::new();
    for component in plan.root.components() {
        dir.push(component);
        if matches!(component, Component::RootDir | Component::Normal(_)) {
            check_dir(&dir)?;
        }
    }
    for component in parent.strip_prefix(&plan.root)?.components() {
        dir.push(component);
        if let Err(e) = fs::create_dir(&dir)
            && e.kind() != io::ErrorKind::AlreadyExists
        {
            return Err(e.into());
        }
        check_dir(&dir)?;
    }
    let mut temp = tempfile::Builder::new()
        .prefix(".rustx-")
        .tempfile_in(&dir)?;
    match source {
        Source::File(path, _) => {
            let mut input = fs::File::open(path)?;
            let meta = input.metadata()?;
            ensure!(meta.is_file(), invalid());
            ensure!(
                io::copy(&mut input, temp.as_file_mut())? == meta.len(),
                tr!(
                    "Source size changed during transfer",
                    "Размер файла изменился во время копирования"
                )
            );
        }
        Source::Text(body, _) => temp.write_all(body.as_bytes())?,
    }
    temp.as_file().sync_all()?;
    temp.persist_noclobber(&plan.target).context(tr!(
        "Check write access or choose an unused file name",
        "Проверьте права на запись или выберите свободное имя файла"
    ))?;
    Ok(plan.link.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::upload::Session;
    #[test]
    fn offline_preview_handles_unc_dates_aliases_and_ports() {
        let now = Local::now();
        let mut p = Profile(
            json!({"LocalhostRoot":r"\\example.invalid\team photos","SubFolderPath":r"May Shots\%y","HttpHomePath":"cdn.example.invalid/root","Port":8443,"RemoteProtocol":"https"}),
        );
        let plan = Plan::new(&p, "café #2.png", &now).unwrap();
        assert_eq!(
            plan.link.as_str(),
            format!(
                "https://cdn.example.invalid:8443/root/May%20Shots/{}/caf%C3%A9%20%232.png",
                now.format("%Y")
            )
        );
        assert!(
            plan.target
                .starts_with(r"\\example.invalid\team photos\May Shots")
        );
        p.0["HttpHomePath"] = "@cdn.example.invalid/photos".into();
        p.0["HttpHomePathNoExtension"] = true.into();
        let plan = Plan::new(&p, "abc.test.png", &now).unwrap();
        assert_eq!(
            plan.link.as_str(),
            "https://cdn.example.invalid:8443/photos/abc.test"
        );
        assert!(plan.target.ends_with("abc.test.png"));
        p.0["HttpHomePath"] = "".into();
        let local = Plan::new(&p, "a b.png", &now).unwrap();
        assert!(
            local
                .link
                .as_str()
                .starts_with("file://example.invalid/team%20photos/May%20Shots/")
        );
        assert!(local.link.as_str().ends_with("/a%20b"));
    }
    #[test]
    fn rejects_traversal_devices_and_streams_before_writing() {
        let now = Local::now();
        let mut p = Profile(json!({"LocalhostRoot":r"D:\test"}));
        for file in [
            "",
            "..",
            "COM1.jpg",
            "conout$.png",
            "a:b.jpg",
            "a.",
            "b ",
            "nul.txt",
            "aux.png",
            "../x",
            r"a\b",
            "n\0m",
        ] {
            assert!(Plan::new(&p, file, &now).is_err(), "{file}");
        }
        for sub in [
            "/tmp",
            "..",
            r"sub\..\x",
            "AUX",
            "trailing. ",
            r"C:\Users",
            "%host",
            "LPT²",
        ] {
            p.0["SubFolderPath"] = sub.into();
            assert!(Plan::new(&p, "test.png", &now).is_err(), "{sub}");
        }
        for dir in [
            r"D:relative",
            r"\\?\D:\device",
            r"\\.\pipe\demo",
            "relative",
            r"D:\..\outside",
            r"D:\stream:ads",
        ] {
            assert!(root(dir).is_err(), "{dir}");
        }
    }
    #[test]
    fn session_commits_text_and_file_without_overwrite_or_leftovers() {
        let tmp = tempfile::tempdir().unwrap();
        let mut p = Profile(json!({"LocalhostRoot":tmp.path(),"SubFolderPath":"a/b"}));
        let session = Session::default();
        let text = Source::Text("пример", Some("demo.txt"));
        assert!(session.send(&p, text).is_err());
        assert!(!tmp.path().join("a").exists());
        p.0["RustXFolderApproved"] = true.into();
        let first = session.send(&p, text).unwrap();
        let folder = tmp.path().join("a/b");
        let saved = folder.join("demo.txt");
        assert_eq!(
            Url::parse(&first.url).unwrap().to_file_path().unwrap(),
            saved
        );
        assert!(crate::upload::check_url(&first.url).is_err());
        assert!(
            session
                .send(&p, Source::Text("different", Some("demo.txt")))
                .is_err()
        );
        assert_eq!(fs::read_to_string(&saved).unwrap(), "пример");
        let input = tmp.path().join("source.bin");
        let bytes = [42u8; 65536];
        fs::write(&input, bytes).unwrap();
        session
            .send(&p, Source::File(&input, Some("copy.bin")))
            .unwrap();
        assert_eq!(fs::read(folder.join("copy.bin")).unwrap(), bytes);
        assert!(
            session
                .send(&p, Source::File(&tmp.path().join("missing.txt"), None))
                .is_err()
        );
        assert_eq!(fs::read_dir(folder).unwrap().count(), 2);
    }
}
