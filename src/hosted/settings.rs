use super::*;

impl Hosted {
    pub fn missing_access(self, p: &Profile) -> Option<&'static str> {
        let missing = |field: &str| credential(&p.0[field]).is_empty();
        match self {
            Self::Paste(host) => host.missing(p),
            Self::Public(host) if host.needs_key(p) => Some(host.label(p)),
            Self::Chevereto | Self::Pomf
                if p.0["RequireQuery"] == true
                    && !p
                        .field("Server")
                        .split_once('?')
                        .is_some_and(|(_, q)| !q.is_empty()) =>
            {
                Some(tr!("Enter URL parameters", "Укажите параметры URL"))
            }
            Self::OwnCloud if missing("Username") || missing("Password") => {
                Some(tr!("Enter credentials", "Нужны логин и пароль"))
            }
            Self::Chevereto | Self::Plik | Self::Immich if missing("APIKey") => {
                Some(tr!("Enter API key", "Нужен API-ключ"))
            }
            Self::Seafile | Self::Hastebin
                if missing("Token")
                    && (self == Self::Seafile
                        || p.0["RequireToken"] == true
                        || !p.field("Token").is_empty()) =>
            {
                Some(tr!("Enter access token", "Нужен токен доступа"))
            }
            Self::Seafile
                if p.0["Share"] == true
                    && missing("SharePassword")
                    && (p.0["RequirePassword"] == true || !p.field("SharePassword").is_empty()) =>
            {
                Some(tr!("Enter share password", "Нужен пароль ссылки"))
            }
            Self::Plik if p.0["IsSecured"] == true && (missing("Login") || missing("Password")) => {
                Some(tr!(
                    "Enter link credentials",
                    "Задайте логин и пароль ссылки"
                ))
            }
            _ => None,
        }
    }

    pub fn check_settings(self, p: &Profile) -> Result<()> {
        match self {
            Self::Paste(host) => host.check(p)?,
            Self::OwnCloud | Self::Seafile => {
                folder(p)?;
                expiry(p)?;
                if self == Self::OwnCloud {
                    ensure!(
                        !p.field("Username").contains([':', '/', '\\']),
                        tr!("Check the username", "Проверьте логин")
                    );
                } else {
                    let library = p.field("Library");
                    ensure!(
                        library.is_empty() || valid_id(library),
                        tr!("Check library ID", "Проверьте ID библиотеки")
                    );
                }
            }
            Self::Pomf if !p.field("ResultURL").is_empty() => {
                web(p.field("ResultURL"))?;
            }
            Self::Hastebin if !p.field("Syntax").is_empty() => {
                ensure!(
                    valid_id(p.field("Syntax")),
                    tr!(
                        "Check the syntax extension",
                        "Проверьте расширение для подсветки"
                    )
                );
            }
            _ => {}
        }
        Ok(())
    }

    // Only copy documented, non-secret fields. Imported profiles may contain
    // extra fields, authentication headers and signed query parameters.
    pub fn template(self, p: &Profile) -> Profile {
        let keys: &[&str] = match self {
            Self::Public(host) => return host.template(p),
            Self::Paste(host) => return host.template(p),
            Self::OwnCloud => &[
                "Folder",
                "Share",
                "Direct",
                "Preview",
                "AppendFilename",
                "LegacyWebDAV",
                "LegacyDownload",
                "ExpireDays",
            ],
            Self::Seafile => &[
                "Library",
                "Folder",
                "Share",
                "Direct",
                "ExpireDays",
                "Encrypted",
            ],
            Self::Chevereto => &["Direct"],
            Self::Pomf => &[],
            Self::Immich => &["Share", "ShowMetadata", "AllowDownload"],
            Self::Hastebin => &["Syntax", "UseExtension"],
            Self::Plik => &["OneShot", "Removable", "IsSecured", "TTL", "TTLUnit"],
        };
        let strip = |s: &str| s.split('?').next().unwrap_or_default().to_owned();
        let server = p.field("Server");
        let mut v =
            json!({"Name":p.field("Name"),"RustXService":self.name(),"Server":strip(server)});
        for &key in keys {
            if let Some(value) =
                p.0.get(key)
                    .filter(|v| v.is_boolean() || v.is_number() || v.is_string())
            {
                v[key] = value.clone();
            }
        }
        match self {
            Self::Pomf | Self::Chevereto => {
                if self == Self::Pomf {
                    v["ResultURL"] = strip(p.field("ResultURL")).into();
                }
                v["RequireQuery"] = (server.contains('?') || p.0["RequireQuery"] == true).into();
            }
            Self::Seafile => {
                v["RequirePassword"] =
                    (p.0["RequirePassword"] == true || !p.field("SharePassword").is_empty()).into()
            }
            Self::Hastebin => {
                v["RequireToken"] =
                    (p.0["RequireToken"] == true || !p.field("Token").is_empty()).into()
            }
            _ => {}
        }
        Profile(v)
    }
}
