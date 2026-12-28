use super::*;
use crate::{config::Profile, hosted::PublicHost};
use component::input::{Input, InputState};
use serde_json::Value;

mod photos;

pub(crate) struct PublicForm {
    host: PublicHost,
    fields: Vec<(&'static str, Entity<InputState>)>,
    anonymous: bool,
    exporting: bool,
    photo: photos::Options,
}

impl PublicForm {
    pub(super) fn new(host: PublicHost, profile: &Profile, w: &mut Window, cx: &mut Cx) -> Self {
        let keys: &[&str] = match host {
            PublicHost::ImgFish => &["Name", "APIKey", "FileIDLength"],
            PublicHost::Vgyme | PublicHost::Sul | PublicHost::Lithiio | PublicHost::Puush => {
                &["Name", "APIKey"]
            }
            PublicHost::ImageShack => &[
                "Name",
                "APIKey",
                "AuthToken",
                "ThumbnailWidth",
                "ThumbnailHeight",
            ],
            PublicHost::Flickr => &[
                "Name",
                "APIKey",
                "ConsumerSecret",
                "UserToken",
                "UserSecret",
                "Title",
                "Description",
                "Tags",
            ],
            PublicHost::Transfersh => &["Name", "Server", "MaxDays", "MaxDownloads"],
            PublicHost::Uguu => &["Name", "Server"],
        };
        let fields = keys
            .iter()
            .map(|&key| {
                let value = match &profile.0[key] {
                    Value::String(s) if !s.starts_with("$DPAPIEncrypted$") => s.to_owned(),
                    Value::Number(n) => n.to_string(),
                    _ => String::new(),
                };
                let hint = match key {
                    "Name" => host.title(),
                    "Server" => host.default_url(),
                    "FileIDLength" => "8–32",
                    "APIKey" => tr!("Paste a key", "Вставьте ключ"),
                    "AuthToken" | "UserToken" => tr!("Access token", "Токен доступа"),
                    "UserSecret" | "ConsumerSecret" => tr!("Secret", "Секрет"),
                    "ThumbnailWidth" | "ThumbnailHeight" => tr!("0 for auto", "0 — авто"),
                    "Tags" => tr!("Separate with spaces", "Через пробел"),
                    "Title" | "Description" => tr!("Optional", "Необязательно"),
                    _ => tr!("Server default", "Как на сервере"),
                };
                let field = cx.new(|cx| {
                    InputState::new(w, cx)
                        .masked(photos::sensitive(key))
                        .default_value(value)
                        .placeholder(hint)
                });
                cx.subscribe(
                    &field,
                    move |s, field, event: &component::input::InputEvent, cx| {
                        if matches!(event, component::input::InputEvent::Change)
                            && let Some((_, ProfileFields::Public(form))) = &mut s.draft
                            && form.fields.iter().any(|(_, f)| f == &field)
                        {
                            form.exporting = false;
                            if form.host.is_photo_account() && photos::sensitive(key) {
                                form.photo.reset();
                            }
                            cx.notify();
                        }
                    },
                )
                .detach();
                (key, field)
            })
            .collect();
        Self {
            host,
            fields,
            anonymous: host.allow_anonymous() && profile.0["Anonymous"] == true,
            exporting: false,
            photo: photos::Options::read(profile),
        }
    }

    pub(super) fn read(&self, cx: &App) -> anyhow::Result<Profile> {
        let mut p = self.host.profile(&Value::Null);
        if self.host.allow_anonymous() {
            p.0["Anonymous"] = self.anonymous.into();
        }
        if self.host.is_photo_account() {
            self.photo.write(self.host, &mut p);
        }
        for (key, field) in &self.fields {
            let input = field.read(cx).value();
            let raw = input.trim();
            match *key {
                "APIKey" if self.anonymous => (),
                "MaxDays" | "MaxDownloads" if raw.is_empty() => (),
                "ThumbnailWidth" | "ThumbnailHeight" if raw.is_empty() => p.0[*key] = 0.into(),
                "FileIDLength" | "MaxDays" | "MaxDownloads" | "ThumbnailWidth"
                | "ThumbnailHeight" => {
                    let n = raw.parse::<u32>().map_err(|_| {
                        anyhow::anyhow!(tr!("Enter a whole number", "Введите целое число"))
                    })?;
                    p.0[*key] = n.into();
                }
                _ => p.0[*key] = raw.into(),
            }
        }
        p.validate()?;
        Ok(p)
    }

    fn field(&self, key: &str, label: &'static str) -> Div {
        let (_, input) = self.fields.iter().find(|(k, _)| *k == key).unwrap();
        col()
            .min_w_0()
            .gap_1()
            .child(muted(label))
            .child(Input::new(input).aria_label(label))
    }

    pub(super) fn panel(&self, cx: &Cx) -> Div {
        let has_key = self.host.has_key();
        let header = row()
            .flex_wrap()
            .child(title(self.host.title()))
            .child(div().flex_1())
            .child(tool(
                cx,
                "public-export",
                tr!("Export profile", "Экспорт профиля"),
                I::Download,
                |s, cx| {
                    if let Some((_, ProfileFields::Public(form))) = &mut s.draft
                        && form.host.has_key()
                        && !form.anonymous
                    {
                        form.exporting = !form.exporting;
                        cx.notify()
                    } else {
                        s.export_profile(cx)
                    }
                },
            ))
            .child(btn(
                cx,
                "cancel-public",
                tr!("Cancel", "Отмена"),
                I::X,
                |s, cx| {
                    s.draft = None;
                    s.message("", cx)
                },
            ))
            .child(primary(btn(
                cx,
                "save-public",
                tr!("Save", "Сохранить"),
                I::Check,
                |s, cx| s.commit_profile(cx),
            )));
        let mut fields = col().flex_shrink_0().gap_3();
        if self.exporting {
            fields = fields.child(
                row()
                    .flex_wrap()
                    .child(
                        muted(tr!(
                            "Full exports include the key in plain text.",
                            "В полном профиле ключ сохраняется открытым текстом."
                        ))
                        .text_color(rgb(ORANGE)),
                    )
                    .child(btn(
                        cx,
                        "no-key",
                        tr!("Without key", "Без ключа"),
                        I::File,
                        |s, cx| s.write_profile(true, cx),
                    ))
                    .child(btn(
                        cx,
                        "include-key",
                        tr!("Full profile", "Полный профиль"),
                        I::Download,
                        |s, cx| s.export_profile(cx),
                    )),
            );
        }
        let name = self.field("Name", tr!("Name", "Название"));
        fields = fields.child(if self.host == PublicHost::ImgFish {
            row().child(name.flex_1()).child(
                self.field("FileIDLength", tr!("ID length · 8–32", "Длина ID · 8–32"))
                    .w(px(150.)),
            )
        } else {
            name
        });
        if self.host.is_photo_account() {
            fields = self.photo_fields(fields, cx);
        } else if has_key {
            let mode = |id, label, anon| {
                chip(cx, id, label, self.anonymous == anon, move |s, cx| {
                    if let Some((_, ProfileFields::Public(form))) = &mut s.draft {
                        form.anonymous = anon;
                        form.exporting = false;
                        cx.notify();
                    }
                })
            };
            if self.host.allow_anonymous() {
                fields = fields.child(
                    row()
                        .flex_wrap()
                        .child(mode("public-auth", tr!("Use key", "С ключом"), false))
                        .child(mode("public-anon", tr!("Anonymous", "Анонимно"), true)),
                );
            }
            if !self.anonymous {
                fields = fields.child(self.field(
                    "APIKey",
                    if self.host == PublicHost::Vgyme {
                        tr!("User key", "Ключ пользователя")
                    } else {
                        tr!("API key", "API-ключ")
                    },
                ));
            }
        } else {
            fields = fields.child(self.field("Server", tr!("Upload endpoint", "Адрес загрузки")));
            if self.host == PublicHost::Transfersh {
                fields = fields.child(
                    row()
                        .child(
                            self.field("MaxDays", tr!("Days to keep", "Срок в днях"))
                                .flex_1(),
                        )
                        .child(
                            self.field("MaxDownloads", tr!("Download limit", "Лимит скачиваний"))
                                .flex_1(),
                        ),
                );
            }
        }
        let preview = match self.read(cx) {
            Ok(p) => {
                let url = p.endpoint().unwrap().to_string();
                let note = if self.host.is_photo_account() {
                    self.photo_note(&p)
                } else if self.host == PublicHost::Puush {
                    tr!(
                        "Existing puush accounts only. Anyone with the link can open the file.",
                        "Только для существующих аккаунтов puush. Файл доступен по ссылке."
                    )
                } else if self.host.needs_key(&p) && !self.host.allow_anonymous() {
                    tr!(
                        "Paste the API key from your account before uploading.",
                        "Перед загрузкой вставьте API-ключ из своего аккаунта."
                    )
                } else if self.host.needs_key(&p) {
                    tr!(
                        "Enter a key or choose Anonymous before uploading.",
                        "Перед отправкой введите ключ или выберите «Анонимно»."
                    )
                } else if self.host == PublicHost::Sul {
                    tr!(
                        "Anyone with the link can open the file. Delete files in your s-ul account.",
                        "Файл доступен по ссылке. Удалять файлы можно в аккаунте s-ul."
                    )
                } else if self.host == PublicHost::Lithiio {
                    tr!(
                        "Anyone with the link can open the file. Supported formats depend on your plan.",
                        "Файл доступен по ссылке. Допустимые форматы зависят от тарифа."
                    )
                } else if self.host == PublicHost::Transfersh {
                    tr!(
                        "Anyone with the link can open the file. The server enforces the limits.",
                        "Файл доступен по ссылке. Соблюдение лимитов зависит от сервера."
                    )
                } else if self.host == PublicHost::Vgyme {
                    tr!(
                        "Images only. Anyone with the link can open the image.",
                        "Только изображения. Картинка доступна всем, у кого есть ссылка."
                    )
                } else {
                    tr!(
                        "Anyone with the link can open the file.",
                        "Файл доступен всем, у кого есть ссылка."
                    )
                };
                col()
                    .gap_1()
                    .child(
                        row().child(icon(I::CloudUpload)).child(
                            div()
                                .id("public-endpoint")
                                .flex_1()
                                .truncate()
                                .child(url.clone())
                                .tooltip(move |w, cx| Tooltip::new(url.clone()).build(w, cx)),
                        ),
                    )
                    .child(muted(note).text_color(rgb(if self.host.needs_key(&p) {
                        ORANGE
                    } else {
                        MUTED
                    })))
            }
            Err(e) => muted(e.to_string()).text_color(rgb(ORANGE)),
        };
        fields = fields.child(preview.rounded_md().bg(rgb(PANEL)).p_2());
        col().flex_1().gap_2().child(header).child(
            col()
                .id("public-form")
                .min_h_0()
                .flex_1()
                .overflow_y_scroll()
                .child(fields),
        )
    }

    #[cfg(feature = "visual-tests")]
    pub(crate) fn exercise(&mut self, w: &mut Window, cx: &mut Cx) {
        for (key, field) in &self.fields {
            let value = match *key {
                "Server" if self.host == PublicHost::Transfersh => "https://files.example.org/",
                "APIKey" => "demo-key-example",
                "AuthToken" | "UserToken" => "demo-token-example",
                "ConsumerSecret" | "UserSecret" => "demo-secret-example",
                "Title" => "Workspace",
                "Description" => "Window capture",
                "Tags" => "capture desktop",
                "ThumbnailWidth" => "256",
                "ThumbnailHeight" => "144",
                "FileIDLength" => "16",
                "MaxDays" => "7",
                "MaxDownloads" => "3",
                _ => continue,
            };
            field.update(cx, |field, cx| field.set_value(value, w, cx));
        }
        let p = self.read(cx).unwrap();
        if self.host.is_photo_account() {
            assert!(!self.host.needs_key(&p));
            assert_eq!(p.0["Public"], false);
            assert!(!self.host.template(&p).json().contains("demo-"));
        }
        if self.host.has_key() {
            assert_eq!(p.field("APIKey"), "demo-key-example");
            assert!(self.host.needs_key(&self.host.template(&p)));
            if self.host.allow_anonymous() {
                self.anonymous = true;
                assert_eq!(self.read(cx).unwrap().field("APIKey"), "");
                self.anonymous = false;
            } else {
                let fresh = Self::new(self.host, &p, w, cx);
                assert_eq!(fresh.read(cx).unwrap().0, p.0);
                assert_eq!(p.endpoint().unwrap().as_str(), self.host.default_url());
            }
        }
        if self.host == PublicHost::Transfersh {
            assert_eq!(p.0["MaxDownloads"], 3);
        }
    }
}
