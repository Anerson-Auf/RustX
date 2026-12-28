use super::*;
use crate::hosted::storage::check;
use Storage::*;

pub(super) fn access(key: &str) -> bool {
    matches!(
        key,
        "Password" | "HostKeySHA256" | "AccessKeyID" | "SecretAccessKey"
    )
}

fn link(store: Storage) -> &'static str {
    if store == S3 {
        "CustomDomain"
    } else {
        "HttpHomePath"
    }
}

impl HostedForm {
    pub(in crate::view) fn storage(
        store: Storage,
        mut p: Profile,
        w: &mut Window,
        cx: &mut Cx,
    ) -> Self {
        let keys: &[&str] = match store {
            S3 => &[
                "Name",
                "Endpoint",
                "Bucket",
                "Region",
                "ObjectPrefix",
                "StorageClass",
                "AccessKeyID",
                "SecretAccessKey",
                "CustomDomain",
                "LinkQuery",
            ],
            Sftp => &[
                "Name",
                "Host",
                "Port",
                "Username",
                "Password",
                "HostKeySHA256",
                "SubFolderPath",
                "HttpHomePath",
                "LinkQuery",
            ],
            _ => &[
                "Name",
                "Host",
                "Port",
                "Username",
                "Password",
                "SubFolderPath",
                "HttpHomePath",
                "LinkQuery",
            ],
        };
        let l = link(store);
        let (base, query) = p.field(l).split_once('?').unwrap_or((p.field(l), ""));
        let (base, query) = (base.to_owned(), query.to_owned());
        p.0[l] = base.into();
        p.0["LinkQuery"] = query.into();
        if store != S3 {
            p.0["UseHttps"] = (p.field("BrowserProtocol") == "https").into();
            p.0["HttpHomePathAutoAddSubFolderPath"] =
                (p.0["HttpHomePathAutoAddSubFolderPath"] != false).into();
        }
        p.0["Implicit"] = (store == ImplicitTls).into();
        if (store == ExplicitTls && p.0["Port"] == 21)
            || (store == ImplicitTls && p.0["Port"] == 990)
        {
            p.0["Port"] = Value::Null;
        }
        p.0["ReplaceAccess"] = false.into();
        for key in keys.iter().copied().filter(|key| access(key)) {
            if p.field(key).starts_with("$DPAPIEncrypted$") {
                p.0[key] = "".into();
            }
        }
        Self::inputs(Provider::Storage(store), p, keys.iter().copied(), w, cx)
    }

    fn mode(&self, store: Storage) -> Storage {
        match store {
            ExplicitTls | ImplicitTls if self.on("Implicit") => ImplicitTls,
            ExplicitTls | ImplicitTls => ExplicitTls,
            _ => store,
        }
    }

    fn storage_base(&self, store: Storage, cx: &App) -> anyhow::Result<Profile> {
        let mut p = self.options.clone();
        let mut query = String::new();
        for (key, f) in &self.fields {
            if access(key) {
                continue;
            }
            let input = f.read(cx).value();
            let raw = input.trim();
            ensure!(
                !raw.chars().any(char::is_control),
                tr!("Check the input fields", "Проверьте значения полей")
            );
            match *key {
                "Port" => {
                    let port = if raw.is_empty() {
                        match store {
                            Sftp => 22,
                            ImplicitTls => 990,
                            _ => 21,
                        }
                    } else {
                        raw.parse::<u16>()
                            .ok()
                            .filter(|n| *n > 0)
                            .context(tr!("Port must be 1–65535", "Порт от 1 до 65535"))?
                    };
                    p.0[*key] = port.into();
                }
                "LinkQuery" => query = raw.trim_start_matches('?').to_owned(),
                "CustomDomain" | "HttpHomePath" => {
                    ensure!(
                        !raw.contains(['?', '@', '#']),
                        tr!(
                            "Use a public address without credentials or parameters",
                            "Укажите адрес без пароля и параметров"
                        )
                    );
                    p.0[*key] = raw.into();
                }
                _ => p.0[*key] = raw.into(),
            }
        }
        if !query.is_empty() {
            let l = link(store);
            ensure!(
                !p.field(l).is_empty(),
                tr!("Enter the public URL", "Укажите публичный адрес")
            );
            p.0[l] = format!("{}?{query}", p.field(l)).into();
        }
        if store != S3 {
            p.0["BrowserProtocol"] = if self.on("UseHttps") { "https" } else { "http" }.into();
        }
        if matches!(store, ExplicitTls | ImplicitTls) {
            p.0["FTPSEncryption"] = if store == ImplicitTls {
                "Implicit"
            } else {
                "Explicit"
            }
            .into();
        }
        let obj = p.0.as_object_mut().unwrap();
        for key in ["ReplaceAccess", "Implicit", "UseHttps"] {
            obj.remove(key);
        }
        Ok(p)
    }

    fn retain_access(&self, p: &Profile, key: &str) -> bool {
        !self.on("ReplaceAccess")
            && !self.options.field(key).is_empty()
            && self
                .bound
                .as_ref()
                .is_some_and(|url| p.endpoint().as_ref().is_ok_and(|new| new == url))
    }

    pub(super) fn read_storage(&self, store: Storage, cx: &App) -> anyhow::Result<Profile> {
        let store = self.mode(store);
        let mut p = self.storage_base(store, cx)?;
        for (key, f) in &self.fields {
            if !access(key) || self.retain_access(&p, key) {
                continue;
            }
            let input = f.read(cx).value();
            let raw = if *key == "Password" {
                input.as_ref()
            } else {
                input.trim()
            };
            ensure!(
                !raw.chars().any(char::is_control),
                tr!("Check the access credentials", "Проверьте данные доступа")
            );
            p.0[*key] = raw.into();
        }
        if self
            .bound
            .as_ref()
            .is_some_and(|url| p.endpoint().as_ref().is_ok_and(|new| new != url))
            && store == Ftp
        {
            p.0["AllowPlainFTP"] = false.into();
        }
        check(store, &p)?;
        Ok(p)
    }

    pub(super) fn storage_panel(&self, store: Storage, cx: &Cx) -> Div {
        let store = self.mode(store);
        let base = self.storage_base(store, cx).ok();
        let kept = |key: &str| base.as_ref().is_some_and(|p| self.retain_access(p, key));
        let field = |key, label| self.field(key, label).flex_1();
        let toggle = |key, label| self.switch(cx, key, label);
        let mut fields = col().flex_shrink_0().gap_2();
        let name = self
            .field("Name", tr!("Name", "Название"))
            .w(relative(0.33));
        if store == S3 {
            fields = fields
                .child(
                    row()
                        .child(name)
                        .child(field("Endpoint", tr!("HTTPS endpoint", "Адрес HTTPS"))),
                )
                .child(
                    row()
                        .child(field("Bucket", tr!("Bucket", "Бакет")))
                        .child(field("Region", tr!("Region", "Регион"))),
                )
                .child(
                    row()
                        .child(field(
                            "ObjectPrefix",
                            tr!("Object prefix", "Префикс объекта"),
                        ))
                        .child(field(
                            "StorageClass",
                            tr!("Storage class", "Класс хранения"),
                        )),
                );
        } else {
            let port = match store {
                ExplicitTls => tr!("Port · 21", "Порт · 21"),
                ImplicitTls => tr!("Port · 990", "Порт · 990"),
                _ => tr!("Port", "Порт"),
            };
            fields = fields.child(
                row()
                    .child(name)
                    .child(field("Host", tr!("Host", "Сервер")))
                    .child(self.field("Port", port).w(px(94.))),
            );
            let mut line = row().child(field("Username", tr!("Username", "Логин")));
            if !kept("Password") {
                line = line.child(field("Password", tr!("Password", "Пароль")));
            }
            fields = fields.child(line);
        }
        if self
            .fields
            .iter()
            .any(|(key, _)| access(key) && !self.options.field(key).is_empty())
        {
            if base
                .as_ref()
                .is_some_and(|p| self.bound.is_some() && self.bound != p.endpoint().ok())
            {
                fields = fields.child(
                    muted(tr!(
                        "Server changed. Enter access details again.",
                        "Сервер изменился. Укажите данные доступа заново."
                    ))
                    .text_color(rgb(ORANGE)),
                );
            } else {
                fields = fields.child(row().flex_wrap().child(toggle(
                    "ReplaceAccess",
                    tr!("Replace saved credentials", "Заменить данные доступа"),
                )));
            }
        }
        if store == S3 && (!kept("AccessKeyID") || !kept("SecretAccessKey")) {
            fields = fields.child(
                row()
                    .when(!kept("AccessKeyID"), |r| {
                        r.child(field(
                            "AccessKeyID",
                            tr!("Access key ID", "ID ключа доступа"),
                        ))
                    })
                    .when(!kept("SecretAccessKey"), |r| {
                        r.child(field(
                            "SecretAccessKey",
                            tr!("Secret key", "Секретный ключ"),
                        ))
                    }),
            );
        }
        if store == Sftp && !kept("HostKeySHA256") {
            fields = fields.child(self.field(
                "HostKeySHA256",
                tr!(
                    "Verified SSH fingerprint · SHA256",
                    "Проверенный SSH-отпечаток · SHA256"
                ),
            ));
        }
        if store != S3 {
            fields =
                fields.child(self.field("SubFolderPath", tr!("Remote folder", "Папка на сервере")));
            let mut modes = row().flex_wrap().gap_1();
            if matches!(store, ImplicitTls | ExplicitTls) {
                modes = modes.child(toggle("Implicit", tr!("Implicit TLS", "Неявный TLS")));
            }
            if store != Sftp {
                modes = modes.child(toggle("IsActive", tr!("Active mode", "Активный режим")));
            }
            if store == Ftp {
                modes = modes.child(toggle(
                    "AllowPlainFTP",
                    tr!("Allow unencrypted FTP", "Разрешить FTP без шифрования"),
                ));
                fields = fields.child(
                    muted(tr!(
                        "FTP sends passwords in plain text.",
                        "FTP передаёт пароли открытым текстом."
                    ))
                    .text_color(rgb(ORANGE)),
                );
            }
            if store != Sftp {
                fields = fields.child(modes);
            }
        } else {
            fields = fields.child(
                row()
                    .flex_wrap()
                    .gap_1()
                    .child(toggle(
                        "UsePathStyle",
                        tr!("Path-style URLs", "Бакет в пути"),
                    ))
                    .child(toggle(
                        "SignedPayload",
                        tr!("Sign payload", "Подпись данных"),
                    ))
                    .child(toggle(
                        "SetPublicACL",
                        tr!("Public read", "Открытый доступ"),
                    ))
                    .child(toggle("UseCustomCNAME", tr!("Custom domain", "Свой домен"))),
            );
        }
        if store != S3 || self.on("UseCustomCNAME") {
            fields = fields.child(
                row()
                    .child(field(link(store), tr!("Public URL", "Публичный адрес")))
                    .child(field(
                        "LinkQuery",
                        tr!("Public parameters", "Параметры ссылки"),
                    )),
            );
            if self
                .fields
                .iter()
                .any(|(key, f)| *key == "LinkQuery" && !f.read(cx).value().trim().is_empty())
            {
                fields = fields.child(
                    muted(tr!(
                        "Link recipients can read these parameters.",
                        "Получатели ссылки увидят эти параметры."
                    ))
                    .text_color(rgb(ORANGE)),
                );
            }
        }
        if store == S3 {
            fields = fields.child(
                row()
                    .flex_wrap()
                    .gap_1()
                    .child(muted(tr!("Remove extension", "Без расширения")))
                    .child(toggle("RemoveExtensionImage", tr!("Images", "Изображения")))
                    .child(toggle("RemoveExtensionVideo", tr!("Video", "Видео")))
                    .child(toggle("RemoveExtensionText", tr!("Text", "Текст"))),
            );
        } else {
            fields = fields.child(
                row()
                    .flex_wrap()
                    .gap_1()
                    .when(
                        !self.fields.iter().any(|(key, f)| {
                            *key == "HttpHomePath" && f.read(cx).value().contains("://")
                        }),
                        |r| r.child(toggle("UseHttps", "HTTPS")),
                    )
                    .child(toggle(
                        "HttpHomePathAutoAddSubFolderPath",
                        tr!("Include folder", "Включить папку"),
                    ))
                    .child(toggle(
                        "HttpHomePathNoExtension",
                        tr!("Hide extension", "Скрыть расширение"),
                    )),
            );
        }
        self.with_status(fields, cx)
    }

    #[cfg(feature = "visual-tests")]
    pub(super) fn exercise_storage(&mut self, store: Storage, w: &mut Window, cx: &mut Cx) {
        for (key, f) in &self.fields {
            let value = match *key {
                "Host" => "files.example.org",
                "Username" => "studio",
                "Password" | "SecretAccessKey" | "AccessKeyID" => "demo-secret",
                "HostKeySHA256" => "SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
                "Bucket" => "studio-images",
                "SubFolderPath" | "ObjectPrefix" => "screens/%y/%mo",
                "HttpHomePath" => "cdn.example.org",
                _ => continue,
            };
            f.update(cx, |field, cx| field.set_value(value, w, cx));
        }
        let p = self.read(cx).unwrap();
        if store == ExplicitTls {
            self.options.0["Implicit"] = true.into();
            assert_eq!(self.read(cx).unwrap().0["Port"], 990);
            self.options.0["Implicit"] = false.into();
            assert_eq!(p.0["Port"], 21);
        }
        let fresh = Self::storage(store, p.clone(), w, cx);
        assert_eq!(fresh.read(cx).unwrap().0, p.0);
        let template = crate::hosted::storage::template(store, &p);
        assert!(!template.json().contains("demo-secret"));
        template.validate().unwrap();
        let dest = if store == S3 { "Endpoint" } else { "Host" };
        let (_, field) = fresh.fields.iter().find(|(k, _)| *k == dest).unwrap();
        field.update(cx, |f, cx| f.set_value("changed.example.org", w, cx));
        let changed = fresh.read(cx).unwrap();
        assert!(!changed.json().contains("demo-secret"));
        assert!(changed.field("HostKeySHA256").is_empty());
    }
}
