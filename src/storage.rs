pub mod folder;
use crate::{config::Profile, upload::Source};
use anyhow::{Context, Result, bail, ensure};
use base64::{
    Engine as _,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD},
};
use chrono::{DateTime, Local};
use reqwest::Url;
use std::{
    io::Write,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Storage {
    SharedFolder,
    Ftp,
    ExplicitTls,
    ImplicitTls,
    Sftp,
    S3,
}
impl Storage {
    pub(crate) fn check_profile(self, p: &Profile) -> Result<()> {
        Transfer::plan(self, p, "sample.png", &Local::now())?;
        if self == Self::Sftp && !p.field("HostKeySHA256").is_empty() {
            host_key(p)?;
        }
        if self == Self::S3 {
            validate_s3_options(p.field("Region"), p.field("StorageClass"))?;
        }
        Ok(())
    }

    pub fn from(p: &Profile) -> Result<Option<Self>> {
        if p.0.get("RequestURL").is_some()
            || crate::shorteners::Shortener::of(p).is_some()
            || crate::cloud::Service::of(p).is_some()
            || crate::hosted::Hosted::of(p).is_some()
        {
            return Ok(None);
        }
        if p.0.get("LocalhostRoot").is_some() {
            ensure!(
                p.0.get("Protocol").is_none()
                    && p.0.get("Bucket").is_none()
                    && p.0.get("RustXService").is_none(),
                tr!("Mixed storage profiles", "Смешаны разные профили хранилищ")
            );
            return Ok(Some(Self::SharedFolder));
        }
        if p.0.get("Bucket").is_some() {
            return Ok(Some(Self::S3));
        }
        let kind = match p.field("Protocol") {
            "FTP" => Self::Ftp,
            "FTPS" => match p.field("FTPSEncryption") {
                "" | "Explicit" => Self::ExplicitTls,
                "Implicit" => Self::ImplicitTls,
                _ => bail!(tr!("Check the FTPS mode", "Проверьте режим FTPS")),
            },
            "SFTP" => Self::Sftp,
            _ => bail!(tr!(
                "Unknown storage protocol",
                "Неизвестный протокол хранилища"
            )),
        };
        Ok(Some(kind))
    }
    pub fn base(self, p: &Profile) -> Result<Url> {
        if self == Self::SharedFolder {
            let plan = folder::Plan::new(p, "sample.png", &Local::now())?;
            return Url::from_directory_path(plan.root).map_err(|_| {
                anyhow::anyhow!(tr!("Invalid shared folder", "Неверная общая папка"))
            });
        }
        let invalid = tr!(
            "Check the storage host and port",
            "Проверьте адрес хранилища и порт"
        );
        if self == Self::S3 {
            let bucket = p.field("Bucket");
            ensure!(
                !bucket.is_empty()
                    && !bucket.starts_with('.')
                    && !bucket.ends_with('.')
                    && !bucket.contains("..")
                    && bucket
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'.' | b'_')),
                tr!("Check the bucket name", "Проверьте имя бакета")
            );
            let mut url = web(p.field("Endpoint"), "https")?;
            ensure!(
                url.scheme() == "https" && url.query().is_none(),
                tr!("S3 requires an HTTPS endpoint", "Для S3 нужен адрес HTTPS")
            );
            if p.0["UsePathStyle"] == true || bucket.contains('.') {
                url.path_segments_mut()
                    .map_err(|_| anyhow::anyhow!(invalid))?
                    .pop_if_empty()
                    .push(bucket);
            } else {
                let name = format!("{bucket}.{}", url.host_str().context(invalid)?);
                url.set_host(Some(&name)).context(invalid)?;
            }
            return Ok(url);
        }
        let (scheme, default) = match self {
            Self::Ftp | Self::ExplicitTls => ("ftp", 21),
            Self::ImplicitTls => ("ftps", 990),
            Self::Sftp => ("sftp", 22),
            Self::S3 | Self::SharedFolder => unreachable!(),
        };
        let host = p.field("Host");
        ensure!(
            !host.is_empty()
                && !host.contains(['/', '\\', '@', '?', '#', '%', ':'])
                && !host.chars().any(char::is_whitespace),
            invalid
        );
        let port = if p.0["Port"].is_null() {
            default
        } else {
            p.0["Port"].as_u64().context(invalid)?
        };
        ensure!((1..=65535).contains(&port), invalid);
        Url::parse(&format!("{scheme}://{host}:{port}/")).context(invalid)
    }
    pub fn label(self, p: &Profile) -> &'static str {
        match self {
            Self::SharedFolder if p.0["RustXFolderApproved"] != true => {
                tr!("Review folder", "Проверьте папку")
            }
            Self::SharedFolder => tr!("Shared folder", "Общая папка"),
            Self::Ftp => tr!("FTP · unencrypted", "FTP · без шифрования"),
            Self::ExplicitTls | Self::ImplicitTls => "FTPS",
            Self::Sftp if p.field("HostKeySHA256").is_empty() => {
                tr!("SFTP · set fingerprint", "SFTP · нужен отпечаток")
            }
            Self::Sftp => "SFTP",
            Self::S3 if p.0["SetPublicACL"] == true => {
                tr!("S3 · public read", "S3 · публичный доступ")
            }
            Self::S3 => "S3",
        }
    }
}

fn web(raw: &str, scheme: &str) -> Result<Url> {
    let message = tr!(
        "Check the public URL and endpoint",
        "Проверьте адрес сервера и публичную ссылку"
    );
    ensure!(
        !raw.is_empty() && !raw.chars().any(char::is_control),
        message
    );
    let s = if raw.contains("://") {
        raw.to_owned()
    } else {
        format!("{scheme}://{raw}")
    };
    let u = Url::parse(&s).context(message)?;
    ensure!(
        matches!(u.scheme(), "http" | "https")
            && u.has_host()
            && u.username().is_empty()
            && u.password().is_none()
            && u.fragment().is_none(),
        message
    );
    Ok(u)
}

pub(crate) fn expand(s: &str, host: &str, now: &DateTime<Local>) -> String {
    let mut value = s.replace("%host", host);
    for (token, fmt) in [
        ("%mo", "%m"),
        ("%mi", "%M"),
        ("%y", "%Y"),
        ("%d", "%d"),
        ("%h", "%H"),
        ("%s", "%S"),
    ] {
        if value.contains(token) {
            value = value.replace(token, &now.format(fmt).to_string())
        }
    }
    value
}

// Keep path separators separate from data, including literal % escapes in names.
fn key(folder: &str, name: &str) -> Result<String> {
    ensure!(
        !name.is_empty() && !name.contains(['/', '\\']),
        tr!("Invalid file name", "Неверное имя файла")
    );
    let mut out = String::new();
    for part in folder
        .split(['/', '\\'])
        .filter(|s| !s.is_empty())
        .chain([name])
    {
        ensure!(
            part != "." && part != ".." && !part.chars().any(char::is_control),
            tr!("Invalid remote path", "Недопустимый путь на сервере")
        );
        if !out.is_empty() {
            out.push('/')
        }
        for c in part.bytes() {
            if c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-' | b'~') {
                out.push(c as char)
            } else {
                out.push_str(&format!("%{c:02X}"))
            }
        }
    }
    Ok(out)
}

fn append(mut url: Url, key: &str) -> Url {
    if let Some(q) = url.query().filter(|q| q.ends_with('=')) {
        url.set_query(Some(&format!("{q}{key}")));
    } else {
        url.set_path(&format!("{}/{key}", url.path().trim_end_matches('/')));
    }
    url
}

struct Transfer {
    target: Url,
    link: Url,
    options: String,
}
impl Transfer {
    fn set(&mut self, option: &str, value: &str) -> Result<()> {
        ensure!(
            !value.chars().any(char::is_control),
            tr!(
                "Remove control characters from the profile",
                "Удалите управляющие символы из профиля"
            )
        );
        let quoted = value.replace('\\', "\\\\").replace('"', "\\\"");
        self.options.push_str(&format!("{option} = \"{quoted}\"\n"));
        Ok(())
    }
    fn plan(kind: Storage, p: &Profile, name: &str, now: &DateTime<Local>) -> Result<Self> {
        let base = kind.base(p)?;
        let host = base.host_str().unwrap_or_default();
        let exp = |s: &str| expand(s, host, now);
        let mut link_name = name;
        let mut object = name;
        let stem = Path::new(name)
            .file_stem()
            .and_then(|v| v.to_str())
            .unwrap_or(name);
        let mut folder = exp(p.field("SubFolderPath"));
        let public = if kind == Storage::S3 {
            folder = exp(p.field("ObjectPrefix"));
            let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
            let remove = match ext.as_str() {
                "png" | "jpeg" | "jpg" | "webp" | "bmp" | "gif" => {
                    p.0["RemoveExtensionImage"] == true
                }
                "mp4" | "webm" | "mov" | "mkv" => p.0["RemoveExtensionVideo"] == true,
                "txt" | "json" | "csv" | "md" => p.0["RemoveExtensionText"] == true,
                _ => false,
            };
            if remove {
                object = stem;
                link_name = stem
            }
            if p.0["UseCustomCNAME"] == true {
                web(&exp(p.field("CustomDomain")), "https")?
            } else {
                base.clone()
            }
        } else {
            if p.0["HttpHomePathNoExtension"] == true {
                link_name = stem
            }
            let home = exp(p.field("HttpHomePath"));
            let home = if home.is_empty() {
                host.strip_prefix("ftp.").unwrap_or(host)
            } else {
                &home
            };
            let scheme = match p.field("BrowserProtocol") {
                "" | "http" => "http",
                "https" => "https",
                _ => bail!(tr!(
                    "Set BrowserProtocol to http or https",
                    "Укажите http или https в BrowserProtocol"
                )),
            };
            web(home, scheme)?
        };
        let link_folder = if kind != Storage::S3 && p.0["HttpHomePathAutoAddSubFolderPath"] == false
        {
            ""
        } else {
            &folder
        };
        let link = append(public, &key(link_folder, link_name)?);
        let mut remote = key(&folder, object)?;
        if kind == Storage::Sftp && !folder.starts_with('/') {
            remote.insert_str(0, "~/")
        }
        if matches!(
            kind,
            Storage::Ftp | Storage::ExplicitTls | Storage::ImplicitTls
        ) && folder.starts_with('/')
        {
            remote.insert_str(0, "%2F")
        }
        let target = append(base, &remote);
        Ok(Self {
            target,
            link,
            options: String::new(),
        })
    }
    fn authorize(&mut self, kind: Storage, p: &Profile, path: &Path) -> Result<()> {
        let (user, secret) = if kind == Storage::S3 {
            (p.field("AccessKeyID"), p.field("SecretAccessKey"))
        } else {
            (p.field("Username"), p.field("Password"))
        };
        ensure!(
            !user.is_empty()
                && !user.contains(':')
                && !secret.is_empty()
                && !secret.starts_with("$DPAPIEncrypted$"),
            tr!(
                "Edit the server to enter your credentials",
                "Введите данные для входа в настройках сервера"
            )
        );
        self.set("user", &format!("{user}:{secret}"))?;
        if kind == Storage::S3 {
            let host = self.target.host_str().unwrap_or_default();
            let region = match p.field("Region") {
                "" => host
                    .split(".amazonaws.com")
                    .next()
                    .and_then(|v| v.rsplit('.').next())
                    .map(|s| s.strip_prefix("s3-").unwrap_or(s))
                    .filter(|s| host.contains(".amazonaws.com") && *s != "s3")
                    .unwrap_or("us-east-1"),
                r => r,
            };
            let class = p.field("StorageClass");
            validate_s3_options(region, class)?;
            self.set("aws-sigv4", &format!("aws:amz:{region}:s3"))?;
            if p.0["SetPublicACL"] == true {
                self.set("header", "x-amz-acl: public-read")?
            }
            if !class.is_empty() && class != "STANDARD" {
                self.set("header", &format!("x-amz-storage-class: {class}"))?
            }
            if p.0["SignedPayload"] == true {
                self.set(
                    "header",
                    &format!("x-amz-content-sha256: {}", crate::utilities::digest(path)?),
                )?
            }
            let mime = match path
                .extension()
                .and_then(|v| v.to_str())
                .unwrap_or("")
                .to_ascii_lowercase()
                .as_str()
            {
                "png" => "image/png",
                "jpg" | "jpeg" => "image/jpeg",
                "gif" => "image/gif",
                "bmp" => "image/bmp",
                "webp" => "image/webp",
                "mp4" => "video/mp4",
                "webm" => "video/webm",
                "txt" => "text/plain; charset=utf-8",
                _ => "application/octet-stream",
            };
            self.set("header", &format!("Content-Type: {mime}"))?;
        } else {
            self.options.push_str("ftp-create-dirs\n");
            if kind == Storage::Sftp {
                self.set("hostpubsha256", &host_key(p)?)?;
            } else {
                if kind == Storage::Ftp {
                    ensure!(
                        p.0["AllowPlainFTP"] == true,
                        tr!(
                            "FTP sends passwords in clear text. Use FTPS or set AllowPlainFTP",
                            "FTP передаёт пароль открыто. Выберите FTPS или разрешите AllowPlainFTP"
                        )
                    );
                } else {
                    self.options.push_str("ssl-reqd\n")
                }
                if p.0["IsActive"] == true {
                    self.set("ftp-port", "-")?
                }
            }
        }
        Ok(())
    }
    fn execute(mut self, kind: Storage, path: &Path) -> Result<String> {
        let exe = if kind == Storage::Sftp {
            PathBuf::from(std::env::var_os("ProgramFiles").context("ProgramFiles")?)
                .join("Git/mingw64/bin/curl.exe")
        } else {
            PathBuf::from(std::env::var_os("SystemRoot").context("SystemRoot")?)
                .join("System32/curl.exe")
        };
        let path = path
            .to_str()
            .context(tr!("Invalid local path", "Неверный локальный путь"))?;
        self.set("upload-file", path)?;
        let url = self.target.as_str().to_owned();
        self.set("url", &url)?;
        // Never put profile fields or the remote URL in the process command line.
        let mut child = Command::new(exe)
            .creation_flags(0x08000000)
            .args([
                "--disable",
                "--silent",
                "--fail",
                "--globoff",
                "--connect-timeout",
                "12",
                "--max-time",
                "180",
                "--proto",
                match kind {
                    Storage::Ftp | Storage::ExplicitTls => "=ftp",
                    Storage::ImplicitTls => "=ftps",
                    Storage::Sftp => "=sftp",
                    Storage::S3 => "=https",
                    Storage::SharedFolder => unreachable!(),
                },
                "--output",
                "NUL",
                "--write-out",
                "%{response_code}",
                "--config",
                "-",
            ])
            .stdin(Stdio::piped())
            .stderr(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .context(if kind == Storage::Sftp {
                tr!(
                    "Install Git for Windows with SFTP support",
                    "Установите Git for Windows с поддержкой SFTP"
                )
            } else {
                tr!("Windows curl is unavailable", "Системный curl недоступен")
            })?;
        let sent = child
            .stdin
            .take()
            .unwrap()
            .write_all(self.options.as_bytes());
        let result = child.wait_with_output()?;
        sent?;
        let status = std::str::from_utf8(&result.stdout)
            .ok()
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or_default();
        ensure!(
            result.status.success() && (kind != Storage::S3 || (200..300).contains(&status)),
            tr_format!(
                "Upload failed (curl {}, server {status}). Check host, credentials and access",
                "Ошибка загрузки (curl {}, сервер {status}). Проверьте адрес и права доступа",
                result.status.code().unwrap_or(-1)
            )
        );
        Ok(self.link.into())
    }
}
fn validate_s3_options(region: &str, class: &str) -> Result<()> {
    ensure!(
        region
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-'),
        tr!("Invalid S3 region", "Неверный регион S3")
    );
    ensure!(
        class.bytes().all(|b| b.is_ascii_uppercase() || b == b'_'),
        tr!("Invalid storage class", "Неверный класс хранения")
    );
    Ok(())
}

fn host_key(p: &Profile) -> Result<String> {
    let key = p.field("HostKeySHA256");
    let pin = key
        .strip_prefix("SHA256:")
        .unwrap_or(key)
        .trim_end_matches('=');
    let bytes = STANDARD_NO_PAD
        .decode(pin)
        .ok()
        .filter(|b| b.len() == 32)
        .context(tr!(
            "Set HostKeySHA256 to the server's verified SSH fingerprint",
            "Укажите проверенный SSH-отпечаток в HostKeySHA256"
        ))?;
    Ok(STANDARD.encode(bytes))
}

pub fn send(kind: Storage, p: &Profile, source: Source<'_>) -> Result<String> {
    if kind == Storage::SharedFolder {
        return folder::send(p, source);
    }
    let mut temp;
    let path = match source {
        Source::File(path, _) => path,
        Source::Text(text, _) => {
            temp = tempfile::Builder::new()
                .prefix("RustX-")
                .rand_bytes(16)
                .suffix(".txt")
                .tempfile()?;
            temp.write_all(text.as_bytes())?;
            temp.path()
        }
    };
    let name = match source {
        Source::File(..) | Source::Text(_, Some(_)) => source.name()?,
        Source::Text(_, None) => path
            .file_name()
            .and_then(|n| n.to_str())
            .context(tr!("Invalid name", "Неверное имя"))?,
    };
    let mut tx = Transfer::plan(kind, p, name, &Local::now())?;
    tx.authorize(kind, p, path)?;
    tx.execute(kind, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn s3_paths_and_private_headers() {
        let mut p = Profile(
            json!({"Bucket":"images","Endpoint":"s3.eu-west-1.amazonaws.com","ObjectPrefix":"shot/%y/%mo","UseCustomCNAME":true,"CustomDomain":"https://img.example.org","RemoveExtensionImage":true,"AccessKeyID":"key","SecretAccessKey":"test"}),
        );
        let now = Local::now();
        let mut t = Transfer::plan(Storage::S3, &p, "a b#.png", &now).unwrap();
        let key = format!("shot/{}/a%20b%23", now.format("%Y/%m"));
        assert_eq!(
            t.target.as_str(),
            format!("https://images.s3.eu-west-1.amazonaws.com/{key}")
        );
        assert_eq!(t.link.as_str(), format!("https://img.example.org/{key}"));
        t.authorize(Storage::S3, &p, Path::new("x.png")).unwrap();
        assert!(t.options.contains("aws:amz:eu-west-1:s3"));
        assert!(!t.options.contains("public-read"));
        p.0["Bucket"] = "my.bucket".into();
        assert_eq!(p.endpoint().unwrap().path(), "/my.bucket");
        p.0["Endpoint"] = "http://example.org".into();
        assert!(p.endpoint().is_err());
    }
    #[test]
    fn ftp_links_credentials_and_ssh_fingerprint() {
        let mut p = Profile(
            json!({"Host":"ftp.example.org","Protocol":"FTPS","Port":21,"BrowserProtocol":"https","HttpHomePath":"img.example.org/view?path=","SubFolderPath":"a b","HttpHomePathNoExtension":true,"Username":"user","Password":"dummy"}),
        );
        let path = Path::new("x.png");
        let mut t = Transfer::plan(Storage::ExplicitTls, &p, "x.png", &Local::now()).unwrap();
        assert_eq!(t.target.as_str(), "ftp://ftp.example.org/a%20b/x.png");
        assert_eq!(t.link.as_str(), "https://img.example.org/view?path=a%20b/x");
        t.authorize(Storage::ExplicitTls, &p, path).unwrap();
        assert!(t.options.contains("ssl-reqd"));
        assert!(t.authorize(Storage::Ftp, &p, path).is_err());
        assert!(t.authorize(Storage::Sftp, &p, path).is_err());
        p.0["HostKeySHA256"] = format!("SHA256:{}", STANDARD_NO_PAD.encode([42; 32])).into();
        t.authorize(Storage::Sftp, &p, path).unwrap();
        assert!(t.options.contains("hostpubsha256"));
        assert!(t.set("user", "bad\nurl = anything").is_err());
        assert!(key("../outside", "x.png").is_err());
    }

    #[test]
    fn ftp_transfer_to_loopback() -> Result<()> {
        use std::{
            io::{BufRead, BufReader, Read},
            net::TcpListener,
            time::Duration,
        };
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let port = listener.local_addr()?.port();
        let p = Profile(
            json!({"Protocol":"FTP","Host":"127.0.0.1","Port":port,"Username":"probe","Password":"test\"\\123","BrowserProtocol":"https","HttpHomePath":"files.example.org","AllowPlainFTP":true}),
        );
        let worker = std::thread::spawn(move || -> Result<Vec<u8>> {
            let (mut stream, _) = listener.accept()?;
            stream.set_read_timeout(Some(Duration::from_secs(8)))?;
            let mut reader = BufReader::new(stream.try_clone()?);
            stream.write_all(b"220 Ready\r\n")?;
            let data = TcpListener::bind("127.0.0.1:0")?;
            let mut bytes = Vec::new();
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line)? == 0 {
                    break;
                }
                let text = line.trim_end();
                let reply = match text {
                    "USER probe" => "331 Password",
                    "PASS test\"\\123" => "230 Logged in",
                    "PWD" => "257 \"/\"",
                    "EPSV" => {
                        write!(
                            stream,
                            "229 Entering Extended Passive Mode (|||{}|)\r\n",
                            data.local_addr()?.port()
                        )?;
                        continue;
                    }
                    "TYPE I" => "200 OK",
                    "STOR sample.png" => {
                        stream.write_all(b"150 Opening data\r\n")?;
                        let (mut socket, _) = data.accept()?;
                        socket.set_read_timeout(Some(Duration::from_secs(8)))?;
                        socket.read_to_end(&mut bytes)?;
                        "226 Stored"
                    }
                    "QUIT" => {
                        stream.write_all(b"221 Bye\r\n")?;
                        break;
                    }
                    _ => "500 Unknown command",
                };
                write!(stream, "{reply}\r\n")?;
            }
            Ok(bytes)
        });
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("private.png");
        std::fs::write(&path, b"local payload")?;
        let link = send(Storage::Ftp, &p, Source::File(&path, Some("sample.png")))?;
        assert_eq!(link, "https://files.example.org/sample.png");
        assert_eq!(worker.join().unwrap()?, b"local payload");
        Ok(())
    }
}
