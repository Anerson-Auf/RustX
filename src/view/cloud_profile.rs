use super::*;
use crate::{cloud::Service, config::Profile};
use component::input::{Input, InputState};

pub(crate) struct CloudForm {
    provider: Service,
    profile: Profile,
    fields: Vec<(&'static str, Entity<InputState>)>,
    confirm_export: bool,
}

impl CloudForm {
    pub(super) fn new(
        provider: Service,
        mut profile: Profile,
        w: &mut Window,
        cx: &mut Cx,
    ) -> Self {
        use Service::*;
        let extra: &[&str] = match provider {
            Box | GoogleDrive | OneDrive => &["FolderID"],
            GoogleCloudStorage => &["Bucket", "ObjectPrefix", "Domain"],
            Dropbox => &["Folder"],
            Imgur => &["Album", "ClientID"],
            Gist => &[],
        };
        let fields = ["Name", "AccessToken"]
            .into_iter()
            .chain(extra.iter().copied())
            .map(|key| {
                let value = profile
                    .0
                    .as_object_mut()
                    .unwrap()
                    .remove(key)
                    .and_then(|v| match v {
                        serde_json::Value::String(value)
                            if !value.starts_with("$DPAPIEncrypted$") =>
                        {
                            Some(value)
                        }
                        _ => None,
                    })
                    .unwrap_or_default();
                let hint = match key {
                    "AccessToken" => tr!("Paste an access token", "Вставьте токен доступа"),
                    "FolderID" if provider == Box => "0",
                    "Bucket" => "example-bucket",
                    "Folder" | "ObjectPrefix" => "screens/%y/%mo",
                    "Domain" => "cdn.example.org",
                    "Name" => provider.name(),
                    _ => tr!("Optional", "Необязательно"),
                };
                let field = cx.new(|cx| {
                    InputState::new(w, cx)
                        .masked(key == "AccessToken")
                        .default_value(value)
                        .placeholder(hint)
                });
                cx.subscribe(
                    &field,
                    |s, field, event: &component::input::InputEvent, cx| {
                        if matches!(event, component::input::InputEvent::Change)
                            && let Some((_, ProfileFields::Cloud(form))) = &mut s.draft
                            && form.fields.iter().any(|(_, input)| input == &field)
                        {
                            form.confirm_export = false;
                            cx.notify()
                        }
                    },
                )
                .detach();
                (key, field)
            })
            .collect();
        Self {
            provider,
            profile,
            fields,
            confirm_export: false,
        }
    }
    fn values(&self, cx: &App, token: bool) -> Profile {
        let mut p = self.profile.clone();
        for (key, field) in &self.fields {
            if *key != "AccessToken" || token {
                p.0[*key] = field.read(cx).value().trim().into();
            }
        }
        p
    }
    pub(super) fn read(&self, cx: &App) -> anyhow::Result<Profile> {
        let p = self.values(cx, true);
        p.validate()?;
        Ok(p)
    }
    fn field(&self, key: &str, label: &'static str) -> Div {
        let field = &self.fields.iter().find(|(k, _)| *k == key).unwrap().1;
        col()
            .gap_1()
            .min_w_0()
            .child(muted(label))
            .child(Input::new(field).aria_label(label))
    }
    pub(super) fn panel(&self, cx: &Cx) -> Div {
        use Service::*;
        let provider = self.provider;
        let name = match provider {
            GoogleDrive => "Google Drive",
            GoogleCloudStorage => "Google Cloud Storage",
            Gist => "GitHub Gist",
            _ => provider.name(),
        };
        let header = row()
            .flex_wrap()
            .child(title(name))
            .child(div().flex_1())
            .child(tool(
                cx,
                "cloud-export",
                tr!("Export options", "Параметры экспорта"),
                I::Download,
                |s, cx| {
                    if let Some((_, ProfileFields::Cloud(f))) = &mut s.draft {
                        f.confirm_export = !f.confirm_export;
                        cx.notify()
                    }
                },
            ))
            .child(btn(
                cx,
                "cancel-cloud",
                tr!("Cancel", "Отмена"),
                I::X,
                |s, cx| {
                    s.draft = None;
                    s.message("", cx)
                },
            ))
            .child(primary(btn(
                cx,
                "save-cloud",
                tr!("Save", "Сохранить"),
                I::Check,
                |s, cx| s.commit_profile(cx),
            )));
        let field = |key, label| self.field(key, label);
        let mut fields = col().flex_shrink_0().gap_3().child(
            row()
                .child(field("Name", tr!("Name", "Название")).flex_1())
                .child(field("AccessToken", tr!("Access token", "Токен доступа")).flex_1()),
        );
        let folder = tr!("Folder ID", "ID папки");
        match provider {
            Box | GoogleDrive | OneDrive => fields = fields.child(field("FolderID", folder)),
            GoogleCloudStorage => {
                fields = fields
                    .child(
                        row()
                            .child(field("Bucket", tr!("Bucket", "Бакет")).flex_1())
                            .child(
                                field("ObjectPrefix", tr!("Object prefix", "Префикс объекта"))
                                    .flex_1(),
                            ),
                    )
                    .child(field(
                        "Domain",
                        tr!("Link root · optional", "Адрес для ссылок · необязательно"),
                    ))
            }
            Dropbox => fields = fields.child(field("Folder", tr!("Folder", "Папка"))),
            Imgur => {
                fields = fields.child(
                    row()
                        .child(field("Album", tr!("Album ID", "ID альбома")).flex_1())
                        .child(field("ClientID", "Client ID").flex_1()),
                )
            }
            Gist => {}
        }
        let choice = |key: &'static str, title: &'static str| {
            let selected = self.profile.0[key] == true;
            button(cx, key, title, move |s, cx| {
                if let Some((_, ProfileFields::Cloud(form))) = &mut s.draft {
                    form.confirm_export = false;
                    form.profile.0[key] = (form.profile.0[key] != true).into();
                    cx.notify()
                }
            })
            .bg(rgb(PANEL))
            .when(selected, |b| b.bg(rgb(0x3c271d)).text_color(rgb(0xffac70)))
            .child(icon(if selected { I::Check } else { I::Square }))
            .child(title)
        };
        let mut options = row().flex_wrap().gap_1();
        if provider != Imgur {
            let label = match provider {
                GoogleCloudStorage => tr!("Public read", "Всем на чтение"),
                Gist => tr!("Public Gist", "Публичный Gist"),
                _ => tr!("Create shared link", "Создать общую ссылку"),
            };
            options = options.child(choice("Share", label));
        }
        if matches!(provider, GoogleDrive | Dropbox | Imgur | Gist) {
            options = options.child(choice("Direct", tr!("Direct link", "Прямая ссылка")));
        }
        if provider == Box && self.profile.0["Share"] == true {
            for (id, label) in [
                ("collaborators", tr!("Invited people", "Приглашённые")),
                ("company", tr!("Company", "Компания")),
                ("open", tr!("Anyone", "Все")),
            ] {
                options = options.child(chip(
                    cx,
                    id,
                    label,
                    self.profile.field("Access").eq_ignore_ascii_case(id),
                    move |s, cx| {
                        if let Some((_, ProfileFields::Cloud(f))) = &mut s.draft {
                            f.confirm_export = false;
                            f.profile.0["Access"] = id.into();
                            cx.notify()
                        }
                    },
                ));
            }
        }
        fields = fields.child(options);
        if provider == GoogleCloudStorage {
            fields = fields.child(
                row()
                    .gap_1()
                    .flex_wrap()
                    .child(muted(tr!("Remove extension", "Без расширения")))
                    .child(choice("RemoveExtensionImage", tr!("Images", "Снимки")))
                    .child(choice("RemoveExtensionVideo", tr!("Video", "Видео")))
                    .child(choice("RemoveExtensionText", tr!("Text", "Текст"))),
            );
        }
        let sample = self.values(cx, false);
        let preview = match self.provider.sample_link(&sample) {
            Ok(value) => row()
                .child(icon(if provider == GoogleCloudStorage {
                    I::Link2
                } else {
                    I::CloudUpload
                }))
                .child(
                    div()
                        .flex_1()
                        .truncate()
                        .child(value.clone())
                        .id("cloud-preview")
                        .tooltip(move |w, cx| Tooltip::new(value.clone()).build(w, cx)),
                ),
            Err(error) => muted(error.to_string()).text_color(rgb(ORANGE)),
        };
        let note = match provider {
            GoogleCloudStorage if sample.0["Share"] == true => tr!(
                "Anyone can read the object if the bucket allows public ACLs.",
                "Объект будет доступен всем, если бакет разрешает публичные ACL."
            ),
            GoogleCloudStorage => tr!(
                "Existing names are protected. Access follows bucket permissions.",
                "Без перезаписи. Доступ определяется правами бакета."
            ),
            Box => tr!(
                "Folder 0 is the root. Upload files up to 50 MB.",
                "Папка 0 — корневая. Размер файла до 50 МБ."
            ),
            Imgur | Gist => tr!(
                "Anyone with the link may read the content.",
                "Любой, у кого есть ссылка, может открыть файл."
            ),
            _ => tr!(
                "Sharing creates a link for anyone. Leave it off to keep existing permissions.",
                "Общую ссылку может открыть любой. Отключите её, чтобы сохранить текущие права."
            ),
        };
        fields = fields.child(
            col()
                .gap_1()
                .p_2()
                .rounded_md()
                .bg(rgb(PANEL))
                .child(preview)
                .child(div().text_size(px(13.)).text_color(rgb(MUTED)).child(note)),
        );
        let mut panel = col().flex_1().gap_2().child(header);
        if self.confirm_export {
            panel = panel.child(
                row()
                    .flex_wrap()
                    .child(div().text_color(rgb(ORANGE)).text_size(px(13.)).child(tr!(
                        "A full profile includes the token in plain text.",
                        "В полном профиле токен виден открытым текстом."
                    )))
                    .child(btn(
                        cx,
                        "cloud-template",
                        tr!("Without token", "Без токена"),
                        I::File,
                        |s, cx| {
                            if let Some((_, ProfileFields::Cloud(f))) = &mut s.draft {
                                f.confirm_export = false;
                            }
                            s.write_profile(true, cx)
                        },
                    ))
                    .child(btn(
                        cx,
                        "confirm-cloud-export",
                        tr!("Full profile", "Полный профиль"),
                        I::Download,
                        |s, cx| {
                            if let Some((_, ProfileFields::Cloud(f))) = &mut s.draft {
                                f.confirm_export = false;
                            }
                            s.export_profile(cx)
                        },
                    )),
            );
        }
        panel.child(
            col()
                .id("cloud-form")
                .overflow_y_scroll()
                .min_h_0()
                .flex_1()
                .child(fields),
        )
    }

    #[cfg(feature = "visual-tests")]
    pub(crate) fn exercise(&mut self, w: &mut Window, cx: &mut Cx) {
        for (key, field) in &self.fields {
            let value = match *key {
                "Bucket" => "example-archive",
                "Domain" => "cdn.example.org",
                "AccessToken" => "sample-token-123",
                "FolderID" => "12457",
                "Name" => {
                    if self.provider == Service::Box {
                        "Design team"
                    } else {
                        "Screen archive"
                    }
                }
                _ => continue,
            };
            field.update(cx, |field, cx| field.set_value(value, w, cx));
        }
        if self.provider == Service::Box {
            self.profile.0["Share"] = true.into();
            self.profile.0["Access"] = "company".into();
        }
        let profile = self.read(cx).unwrap();
        assert_eq!(profile.field("AccessToken"), "sample-token-123");
        assert!(
            self.provider
                .template(&profile)
                .field("AccessToken")
                .is_empty()
        );
        assert!(!self.values(cx, false).json().contains("sample-token-123"));
        assert!(
            !self
                .provider
                .sample_link(&profile)
                .unwrap()
                .contains("sample-token-123")
        );
    }

    #[cfg(feature = "visual-tests")]
    pub(crate) fn preview_export(&mut self) {
        self.confirm_export = true;
    }
}
