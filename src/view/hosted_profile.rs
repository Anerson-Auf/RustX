use super::*;
use crate::{config::Profile, hosted::Hosted};
use anyhow::{Context, ensure};
use component::input::{Input, InputState};
use serde_json::Value;

mod paste;
mod storage;
use crate::hosted::PasteHost;
use crate::storage::Storage;

#[derive(Clone, Copy)]
enum Provider {
    Web(Hosted),
    Storage(Storage),
}

impl Provider {
    fn name(self) -> &'static str {
        match self {
            Self::Web(Hosted::Paste(host)) => host.title(),
            Self::Web(host) => host.name(),
            Self::Storage(Storage::S3) => "Amazon S3",
            Self::Storage(Storage::Sftp) => "SFTP",
            Self::Storage(Storage::Ftp) => "FTP",
            Self::Storage(Storage::ImplicitTls | Storage::ExplicitTls) => "FTPS",
            Self::Storage(Storage::SharedFolder) => unreachable!(),
        }
    }
}

pub(crate) struct HostedForm {
    provider: Provider,
    bound: Option<reqwest::Url>,
    stale_login: bool,
    options: Profile,
    fields: Vec<(&'static str, Entity<InputState>)>,
    exporting: bool,
}

fn private(key: &str) -> bool {
    matches!(
        key,
        "APIKey"
            | "UserKey"
            | "Password"
            | "SharePassword"
            | "Token"
            | "Query"
            | "ResultQuery"
            | "AccessKeyID"
            | "SecretAccessKey"
            | "LinkQuery"
    )
}

impl HostedForm {
    pub(crate) fn set_export_options(&mut self, visible: bool) {
        self.exporting = visible;
    }

    pub(super) fn dismiss_export(&mut self) -> bool {
        std::mem::take(&mut self.exporting)
    }

    pub(super) fn new(host: Hosted, mut p: Profile, w: &mut Window, cx: &mut Cx) -> Self {
        use Hosted::*;
        let keys: &[&str] = match host {
            Paste(kind) => return Self::paste(kind, p, w, cx),
            OwnCloud => &["Username", "Password", "Folder", "ExpireDays"],
            Seafile => &["Library", "Token", "Folder", "SharePassword", "ExpireDays"],
            Immich => &["APIKey"],
            Plik => &["APIKey", "Login", "Password", "TTL", "Comment"],
            Chevereto => &["Query", "APIKey"],
            Pomf => &["Query", "ResultURL", "ResultQuery"],
            Hastebin => &["Token", "Syntax"],
            Public(_) => unreachable!(),
        };
        let obj = p.0.as_object_mut().unwrap();
        for (key, fallback) in match host {
            Immich => &[("AllowDownload", true)][..],
            Chevereto => &[("Direct", true)],
            _ => &[],
        } {
            obj.entry(*key).or_insert(Value::Bool(*fallback));
        }
        if host == Plik {
            obj.entry("TTL").or_insert(30.into());
            obj.entry("TTLUnit").or_insert(2.into());
        }
        for (provider, key, flag) in [
            (Hastebin, "Token", "RequireToken"),
            (Seafile, "SharePassword", "RequirePassword"),
        ] {
            if host == provider
                && obj
                    .get(key)
                    .and_then(Value::as_str)
                    .is_some_and(|s| !s.is_empty())
            {
                obj.insert(flag.into(), true.into());
            }
        }
        if matches!(host, Chevereto | Pomf) {
            for (url, query) in [("Server", "Query"), ("ResultURL", "ResultQuery")] {
                if !keys.contains(&query) {
                    continue;
                }
                obj.remove(query);
                if let Some((base, params)) = obj
                    .get(url)
                    .and_then(Value::as_str)
                    .and_then(|s| s.split_once('?'))
                    .map(|(a, b)| (a.to_owned(), b.to_owned()))
                {
                    obj.insert(url.into(), base.into());
                    obj.insert(query.into(), params.into());
                    if url == "Server" {
                        obj.insert("RequireQuery".into(), true.into());
                    }
                }
            }
        }
        Self::inputs(
            Provider::Web(host),
            p,
            ["Name", "Server"].into_iter().chain(keys.iter().copied()),
            w,
            cx,
        )
    }

    fn inputs(
        provider: Provider,
        mut p: Profile,
        keys: impl Iterator<Item = &'static str>,
        w: &mut Window,
        cx: &mut Cx,
    ) -> Self {
        let bound = if matches!(provider, Provider::Storage(_)) {
            p.endpoint().ok()
        } else {
            None
        };
        let obj = p.0.as_object_mut().unwrap();
        let fields = keys
            .map(|key| {
                let stored = matches!(provider, Provider::Storage(_)) && storage::access(key);
                let value = match (!stored).then(|| obj.remove(key)).flatten() {
                    Some(Value::String(s)) if !s.starts_with("$DPAPIEncrypted$") => s,
                    Some(Value::Number(n)) => n.to_string(),
                    _ => String::new(),
                };
                let hint = match key {
                    "Name" => provider.name(),
                    "Host" => "files.example.org",
                    "Endpoint" => "s3.amazonaws.com",
                    "Bucket" => "example-bucket",
                    "Region" => "us-east-1",
                    "StorageClass" => "STANDARD",
                    "ObjectPrefix" | "SubFolderPath" => "screens/%y/%mo",
                    "HostKeySHA256" => "SHA256:…",
                    "CustomDomain" | "HttpHomePath" => "cdn.example.org",
                    "LinkQuery" => "path=",
                    "Server" => "https://",
                    "Folder" => "/",
                    "ExpireDays" => tr!("0 for no expiry", "0 — бессрочно"),
                    "Syntax" if matches!(provider, Provider::Web(Hosted::Paste(_))) => "text",
                    "Syntax" => "rs",
                    "Title" => tr!("Optional", "Необязательно"),
                    "Query" | "ResultQuery" => "key=value",
                    "Comment" | "ResultURL" => tr!("Optional", "Необязательно"),
                    _ => "",
                };
                let input = cx.new(|cx| {
                    InputState::new(w, cx)
                        .masked(private(key))
                        .default_value(value)
                        .placeholder(hint)
                });
                let handle = w.window_handle();
                cx.subscribe(
                    &input,
                    move |s, field, event: &component::input::InputEvent, cx| {
                        if matches!(event, component::input::InputEvent::Change)
                            && let Some((_, ProfileFields::Hosted(form))) = &mut s.draft
                            && form.fields.iter().any(|(_, f)| f == &field)
                        {
                            form.exporting = false;
                            if let Provider::Web(Hosted::Paste(host)) = form.provider {
                                form.stale_login =
                                    paste::changed(host, key, &mut form.options, form.stale_login);
                                if form.stale_login
                                    && matches!(key, "Server" | "Username")
                                    && let Some((_, password)) =
                                        form.fields.iter().find(|(k, _)| *k == "Password")
                                    && !password.read(cx).value().is_empty()
                                {
                                    let password = password.clone();
                                    let app: &mut App = cx;
                                    app.defer(move |cx| {
                                        let _ = handle.update(cx, |_, w, cx| {
                                            password
                                                .update(cx, |state, cx| state.set_value("", w, cx));
                                        });
                                    });
                                }
                            }
                            cx.notify();
                        }
                    },
                )
                .detach();
                (key, input)
            })
            .collect();
        Self {
            provider,
            bound,
            stale_login: false,
            options: p,
            fields,
            exporting: false,
        }
    }

    fn on(&self, key: &str) -> bool {
        self.options.0[key] == true
    }

    pub(super) fn read(&self, cx: &App) -> anyhow::Result<Profile> {
        let host = match self.provider {
            Provider::Storage(store) => return self.read_storage(store, cx),
            Provider::Web(host) => host,
        };
        let mut p = self.options.clone();
        ensure!(
            !self.stale_login || !self.on("RequireUser"),
            tr!(
                "The server or username changed. Enter the server password again.",
                "Сервер или логин изменён. Введите пароль сервера заново."
            )
        );
        for (key, field) in &self.fields {
            let input = field.read(cx).value();
            let raw: &str = if matches!(*key, "Password" | "SharePassword") {
                input.as_ref()
            } else {
                input.trim()
            };
            ensure!(
                !raw.contains(['\n', '\r']),
                tr!(
                    "Use one line per field",
                    "Введите каждое значение в одну строку"
                )
            );
            match *key {
                "Server" | "ResultURL" => {
                    ensure!(
                        !raw.contains('?'),
                        tr!(
                            "Move the query to URL parameters",
                            "Перенесите строку запроса в параметры URL"
                        )
                    );
                    p.0[*key] = raw.into();
                }
                "Query" | "ResultQuery" => {
                    if *key == "Query" && !self.on("RequireQuery") {
                        continue;
                    }
                    if !raw.is_empty() {
                        let target = if *key == "Query" {
                            "Server"
                        } else {
                            "ResultURL"
                        };
                        ensure!(
                            !p.field(target).is_empty(),
                            tr!("Enter the URL first", "Сначала укажите адрес")
                        );
                        p.0[target] =
                            format!("{}?{}", p.field(target), raw.trim_start_matches('?')).into();
                    }
                }
                "ExpireDays" => {
                    p.0[*key] = if raw.is_empty() {
                        0
                    } else {
                        raw.parse::<u32>()
                            .context(tr!("Enter whole days or 0", "Укажите число дней или 0"))?
                    }
                    .into();
                }
                "TTL" => {
                    if p.0["TTLUnit"] == 3 {
                        continue;
                    }
                    let n = raw
                        .replace(',', ".")
                        .parse::<f64>()
                        .context(tr!("Enter a duration", "Укажите срок действия"))?;
                    ensure!(
                        n.is_finite() && n > 0.,
                        tr!(
                            "Enter a positive duration",
                            "Укажите положительный срок действия"
                        )
                    );
                    p.0[*key] = n.into();
                }
                "Token" if host == Hosted::Hastebin && !self.on("RequireToken") => (),
                "Username" | "Password"
                    if host == Hosted::Paste(PasteHost::PrivateBin) && !self.on("RequireUser") =>
                {
                    p.0[*key] = "".into()
                }
                "SharePassword"
                    if host == Hosted::Paste(PasteHost::PrivateBin)
                        && !self.on("RequirePassword") =>
                {
                    p.0[*key] = "".into()
                }
                "Username" | "APIKey"
                    if host == Hosted::Paste(PasteHost::OneTimeSecret)
                        && !self.on("RequireUser") =>
                {
                    p.0[*key] = "".into();
                }
                "UserKey"
                    if !self.on("RequireUser") && self.options.field("Exposure") != "Private" => {}
                "SharePassword" if !self.on("RequirePassword") => (),
                "Login" | "Password" if host == Hosted::Plik && !self.on("IsSecured") => (),
                _ => p.0[*key] = raw.into(),
            }
        }
        p.validate()?;
        host.check_settings(&p)?;
        Ok(p)
    }

    fn field(&self, key: &str, label: &'static str) -> Div {
        let input = &self.fields.iter().find(|(k, _)| *k == key).unwrap().1;
        col()
            .min_w_0()
            .gap_1()
            .child(muted(label))
            .child(Input::new(input).aria_label(label))
    }

    fn switch(&self, cx: &Cx, key: &'static str, label: &'static str) -> Stateful<Div> {
        let selected = self.on(key);
        button(cx, key, label, move |s, cx| {
            if let Some((_, ProfileFields::Hosted(form))) = &mut s.draft {
                form.exporting = false;
                form.options.0[key] = (!form.on(key)).into();
                cx.notify()
            }
        })
        .bg(rgb(PANEL))
        .when(selected, |b| b.bg(rgb(0x3c271d)).text_color(rgb(0xffac70)))
        .child(icon(if selected { I::Check } else { I::Square }))
        .child(label)
    }

    fn time(&self, cx: &Cx) -> Div {
        let unit = self.options.0["TTLUnit"].as_u64().unwrap_or(2);
        let mut modes = row().gap_1().flex_wrap();
        for (i, label) in [
            tr!("Days", "Дни"),
            tr!("Hours", "Часы"),
            tr!("Minutes", "Минуты"),
            tr!("Never", "Бессрочно"),
        ]
        .into_iter()
        .enumerate()
        {
            modes = modes.child(chip(
                cx,
                ("plik-ttl", i),
                label,
                unit == i as u64,
                move |s, cx| {
                    if let Some((_, ProfileFields::Hosted(form))) = &mut s.draft {
                        form.exporting = false;
                        form.options.0["TTLUnit"] = i.into();
                        cx.notify()
                    }
                },
            ));
        }
        row()
            .flex_wrap()
            .when(unit != 3, |r| {
                r.child(self.field("TTL", tr!("Lifetime", "Срок")).w(px(100.)))
            })
            .child(
                col()
                    .gap_1()
                    .child(muted(tr!("Expires after", "Срок действия")))
                    .child(modes),
            )
    }

    fn sharing(&self, host: Hosted, cx: &Cx) -> Div {
        let mut options = row().flex_wrap().gap_1();
        options = options.child(self.switch(cx, "Share", tr!("Public link", "Публичная ссылка")));
        if self.on("Share") {
            if host == Hosted::Immich {
                options = options
                    .child(self.switch(
                        cx,
                        "AllowDownload",
                        tr!("Allow downloads", "Разрешить скачивание"),
                    ))
                    .child(self.switch(cx, "ShowMetadata", tr!("Show metadata", "Метаданные")));
            } else {
                options =
                    options.child(self.switch(cx, "Direct", tr!("Direct link", "Прямая ссылка")));
                if host == Hosted::OwnCloud {
                    options = options
                        .child(self.switch(cx, "Preview", tr!("Image preview", "Превью картинки")))
                        .child(self.switch(
                            cx,
                            "AppendFilename",
                            tr!("Append filename", "Добавлять имя файла"),
                        ));
                    if self.on("Direct") {
                        options = options.child(self.switch(
                            cx,
                            "LegacyDownload",
                            tr!("Legacy download", "Старый формат ссылки"),
                        ));
                    }
                } else {
                    options = options.child(self.switch(
                        cx,
                        "RequirePassword",
                        tr!("Password link", "Ссылка с паролем"),
                    ));
                }
            }
        }
        options
    }

    fn header(&self, cx: &Cx) -> Div {
        let name = match self.provider {
            Provider::Web(Hosted::OwnCloud) if !self.on("LegacyWebDAV") => "Nextcloud",
            other => other.name(),
        };
        row()
            .flex_wrap()
            .child(title(name))
            .child(div().flex_1())
            .child(tool(
                cx,
                "export-host",
                tr!("Export options", "Параметры экспорта"),
                I::Download,
                |s, cx| {
                    if let Some((_, ProfileFields::Hosted(form))) = &mut s.draft {
                        form.exporting = !form.exporting;
                        cx.notify()
                    }
                },
            ))
            .child(btn(
                cx,
                "cancel-host",
                tr!("Cancel", "Отмена"),
                I::X,
                |s, cx| {
                    s.draft = None;
                    s.message("", cx)
                },
            ))
            .child(primary(btn(
                cx,
                "save-host",
                tr!("Save", "Сохранить"),
                I::Check,
                |s, cx| s.commit_profile(cx),
            )))
    }

    fn export_options(&self, cx: &Cx) -> Div {
        let export = |id, label, template| {
            btn(
                cx,
                id,
                label,
                if template { I::File } else { I::Download },
                move |s, cx| {
                    if let Some((_, ProfileFields::Hosted(form))) = &mut s.draft {
                        form.exporting = false;
                    }
                    s.write_profile(template, cx)
                },
            )
        };
        col().gap_1()
            .child(div().text_size(px(13.)).text_color(rgb(ORANGE)).child(tr!(
                "Full profiles include passwords and keys in plain text. Templates keep server paths.",
                "Полный профиль хранит пароли и ключи открытым текстом. Шаблон сохраняет пути на сервере."
            )))
            .child(row().flex_wrap()
                .child(export("host-template",tr!("Without credentials","Без данных доступа"),true))
                .child(export("host-full",tr!("Full profile","Полный профиль"),false)))
    }

    pub(super) fn panel(&self, cx: &Cx) -> Div {
        use Hosted::*;
        let host = match self.provider {
            Provider::Storage(store) => return self.storage_panel(store, cx),
            Provider::Web(Paste(kind)) => return self.paste_panel(kind, cx),
            Provider::Web(host) => host,
        };
        let field = |key, label| self.field(key, label);
        let option = |key, label| self.switch(cx, key, label);
        let mut fields = col().flex_shrink_0().gap_3().child(
            row()
                .child(field("Name", tr!("Name", "Название")).w(relative(0.34)))
                .child(field("Server", tr!("Server URL", "Адрес сервера")).flex_1()),
        );
        let api = tr!("API key", "API-ключ");
        let token = tr!("Access token", "Токен доступа");
        let folder = tr!("Folder", "Папка");
        match host {
            OwnCloud | Seafile => {
                if host == OwnCloud {
                    fields = fields.child(
                        row()
                            .child(field("Username", tr!("Username", "Логин")).flex_1())
                            .child(
                                field("Password", tr!("App password", "Пароль приложения"))
                                    .flex_1(),
                            ),
                    );
                } else {
                    fields = fields.child(
                        row()
                            .child(field("Library", tr!("Library ID", "ID библиотеки")).flex_1())
                            .child(field("Token", token).flex_1()),
                    );
                }
                let mut location = row().child(field("Folder", folder).flex_1());
                if self.on("Share") {
                    location = location.child(
                        field(
                            "ExpireDays",
                            tr!("Days · 0 for no expiry", "Дни · 0 без срока"),
                        )
                        .w(px(165.)),
                    );
                }
                fields = fields.child(location).child(self.sharing(host, cx));
                if host == OwnCloud {
                    fields = fields.child(
                        row()
                            .flex_wrap()
                            .child(option(
                                "LegacyWebDAV",
                                tr!("Legacy WebDAV", "Старый WebDAV"),
                            ))
                            .child(muted(if self.on("LegacyWebDAV") {
                                "/remote.php/webdav"
                            } else {
                                "/remote.php/dav/files"
                            })),
                    );
                } else if self.on("Share") && self.on("RequirePassword") {
                    fields = fields.child(field(
                        "SharePassword",
                        tr!("Link password", "Пароль ссылки"),
                    ));
                }
            }
            Immich => {
                fields = fields
                    .child(field("APIKey", api))
                    .child(self.sharing(host, cx))
            }
            Plik => {
                fields = fields
                    .child(
                        row()
                            .child(field("APIKey", api).flex_1())
                            .child(field("Comment", tr!("Comment", "Комментарий")).flex_1()),
                    )
                    .child(self.time(cx))
                    .child(
                        row()
                            .gap_1()
                            .flex_wrap()
                            .child(option("OneShot", tr!("One download", "Одно скачивание")))
                            .child(option(
                                "Removable",
                                tr!("Allow deletion", "Разрешить удаление"),
                            ))
                            .child(option(
                                "IsSecured",
                                tr!("Password link", "Ссылка с паролем"),
                            )),
                    );
                if self.on("IsSecured") {
                    fields = fields.child(
                        row()
                            .child(field("Login", tr!("Link login", "Логин ссылки")).flex_1())
                            .child(
                                field("Password", tr!("Link password", "Пароль ссылки")).flex_1(),
                            ),
                    );
                }
            }
            Pomf | Chevereto => {
                let mut opts = row().flex_wrap().gap_1().child(option(
                    "RequireQuery",
                    tr!("Use URL parameters", "Параметры URL"),
                ));
                if host == Pomf {
                    opts = opts.child(option(
                        "AppendResultQuery",
                        tr!("Publish result parameters", "Включить параметры в ссылку"),
                    ));
                    fields = fields.child(
                        row()
                            .child(
                                field("ResultURL", tr!("Result URL", "Адрес для ссылок")).flex_1(),
                            )
                            .child(
                                field("ResultQuery", tr!("Result parameters", "Параметры ссылки"))
                                    .flex_1(),
                            ),
                    );
                    if self.on("AppendResultQuery") {
                        fields =
                            fields
                                .child(div().text_size(px(13.)).text_color(rgb(ORANGE)).child(tr!(
                                "Anyone with the generated link can read the result parameters.",
                                "Параметры итоговой ссылки будут видны всем, кто её получит."
                            )));
                    }
                } else {
                    fields = fields.child(field("APIKey", api));
                    opts = opts.child(option(
                        "Direct",
                        tr!("Direct image link", "Прямая ссылка на изображение"),
                    ));
                }
                fields = fields.child(opts);
                if self.on("RequireQuery") {
                    fields = fields.child(field(
                        "Query",
                        tr!(
                            "Upload parameters · after ?",
                            "Параметры загрузки · после ?"
                        ),
                    ));
                }
            }
            Hastebin => {
                fields = fields.child(
                    row()
                        .flex_wrap()
                        .gap_1()
                        .child(option(
                            "UseExtension",
                            tr!("Use file extension", "Расширение файла"),
                        ))
                        .child(option("RequireToken", tr!("Use token", "С токеном"))),
                );
                let mut values = row().child(
                    field("Syntax", tr!("Syntax extension", "Подсветка синтаксиса")).flex_1(),
                );
                if self.on("RequireToken") {
                    values = values.child(field("Token", token).flex_1());
                }
                fields = fields.child(values);
            }
            Public(_) | Paste(_) => unreachable!(),
        }
        self.with_status(fields, cx)
    }

    fn with_status(&self, mut fields: Div, cx: &Cx) -> Div {
        let status = match self.read(cx) {
            Ok(p) => {
                let url = p.host();
                let missing = match self.provider {
                    Provider::Storage(store) => crate::hosted::storage::warning(store, &p),
                    Provider::Web(host) => host.missing_access(&p),
                };
                let warning = missing.is_some()
                    || self.on("SetPublicACL")
                    || self.on("AllowPlainFTP")
                    || self.on("Encrypted")
                    || self.on("ShowMetadata") && self.on("Share");
                row()
                    .flex_wrap()
                    .child(icon(I::CloudUpload))
                    .child(div().truncate().min_w_0().flex_1().child(url))
                    .child(
                        muted(match missing {
                            Some(reason) => reason,
                            None => p.label(),
                        })
                        .text_color(rgb(if warning {
                            ORANGE
                        } else {
                            MUTED
                        })),
                    )
            }
            Err(error) => div()
                .text_color(rgb(ORANGE))
                .text_size(px(13.))
                .child(error.to_string()),
        };
        fields = fields.child(status.p_2().rounded_md().bg(rgb(PANEL)));
        col()
            .flex_1()
            .gap_2()
            .child(self.header(cx))
            .when(self.exporting, |b| {
                b.child(self.export_options(cx).flex_shrink_0())
            })
            .child(
                col()
                    .id("hosted-form")
                    .min_h_0()
                    .flex_1()
                    .overflow_y_scroll()
                    .child(fields),
            )
    }

    #[cfg(feature = "visual-tests")]
    pub(crate) fn exercise(&mut self, w: &mut Window, cx: &mut Cx) {
        use Hosted::*;
        let host = match self.provider {
            Provider::Storage(store) => return self.exercise_storage(store, w, cx),
            Provider::Web(host) => host,
        };
        for (key, field) in &self.fields {
            let v = match *key {
                "Name" => continue,
                "Server" => match host {
                    Chevereto => "https://images.example.org/api/1/upload",
                    Pomf => "https://files.example.org/upload.php",
                    Plik => "https://send.example.org",
                    Immich => "https://photos.example.org/api",
                    Hastebin => "https://paste.example.org",
                    Paste(PasteHost::PrivateBin) => "https://paste.example.org/private/",
                    _ => "https://cloud.example.org",
                },
                "ResultURL" => "https://cdn.example.org/screenshots",
                "ResultQuery" => "key=demo",
                "Query" => "upload=demo",
                "Username" if host == Paste(PasteHost::OneTimeSecret) => "sample@example.org",
                "Username" | "Login" => "demo",
                "Library" => "demo-library",
                "Folder" => "/Screenshots",
                "ExpireDays" => "7",
                "TTL" => "1.5",
                "Comment" => "Design review",
                "Title" => "Build log",
                "Syntax" if matches!(host, Paste(_)) => "rust",
                "Syntax" => "rs",
                _ => "demo-secret",
            };
            field.update(cx, |field, cx| field.set_value(v, w, cx));
        }
        let options = &mut self.options.0;
        match host {
            OwnCloud => {
                options["Share"] = true.into();
                options["Direct"] = true.into();
            }
            Seafile => {
                options["Share"] = true.into();
                options["RequirePassword"] = true.into();
            }
            Plik => {
                options["TTLUnit"] = 1.into();
                options["IsSecured"] = true.into();
                options["OneShot"] = true.into();
            }
            Immich => {
                options["Share"] = true.into();
                options["AllowDownload"] = false.into();
            }
            Chevereto | Pomf => {
                options["RequireQuery"] = true.into();
                if host == Pomf {
                    options["AppendResultQuery"] = true.into();
                }
            }
            Hastebin => options["RequireToken"] = true.into(),
            Paste(PasteHost::Pastebin) => {
                options["Exposure"] = "Private".into();
                options["RequireUser"] = true.into();
                options["RawURL"] = true.into();
                options["Expiration"] = "W1".into();
            }
            Paste(PasteHost::PasteEe) => {
                options["Encrypted"] = true.into();
                options["Expiration"] = "H1".into();
            }
            Paste(PasteHost::OneTimeSecret) => {
                options["RequireUser"] = true.into();
                options["Region"] = "eu".into();
                options["Expiration"] = "M10".into();
            }
            Paste(PasteHost::Paste2) => {}
            Paste(PasteHost::Upaste) => {
                options["Exposure"] = "Private".into();
                options["RawURL"] = true.into();
                options["Expiration"] = "D1".into();
            }
            Paste(PasteHost::PrivateBin) => {
                options["RequirePassword"] = true.into();
                options["RequireUser"] = true.into();
                options["BurnAfterReading"] = true.into();
                options["Format"] = "Markdown".into();
            }
            Public(_) => unreachable!(),
        }
        let p = self.read(cx).unwrap();
        assert_eq!(host.missing_access(&p), None);
        let mut fresh = Self::new(host, p.clone(), w, cx);
        assert_eq!(fresh.read(cx).unwrap().0, p.0);
        if host == Paste(PasteHost::PrivateBin) {
            fresh.stale_login =
                paste::changed(PasteHost::PrivateBin, "Server", &mut fresh.options, false);
            assert!(fresh.read(cx).is_err());
            assert!(fresh.on("RequireUser") && fresh.on("RequirePassword"));
        }
        let template = host.template(&p);
        assert!(!template.json().contains("demo-secret") && !template.json().contains("=demo"));
        assert_eq!(
            host.missing_access(&template).is_some(),
            host != Paste(PasteHost::Paste2)
        );
        template.validate().unwrap();
        if host == Plik {
            assert_eq!(p.0["TTL"], 1.5);
            assert!(self.on("IsSecured"));
        }
    }
}
