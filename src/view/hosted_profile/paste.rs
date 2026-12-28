use super::*;

// Keep login required until a fresh password is entered, including while
// the masked input is being cleared on the next window update.
pub(super) fn changed(host: PasteHost, key: &str, p: &mut Profile, stale: bool) -> bool {
    match (host, key) {
        (PasteHost::PrivateBin, "Server" | "Username") => true,
        (PasteHost::PrivateBin, "Password") => false,
        (PasteHost::Upaste, "APIKey") if p.field("Exposure") == "Public" => {
            p.0["Exposure"] = "Unlisted".into();
            false
        }
        _ => stale,
    }
}

impl HostedForm {
    pub(super) fn paste(host: PasteHost, mut p: Profile, w: &mut Window, cx: &mut Cx) -> Self {
        if !p.field("UserKey").is_empty()
            || (host == PasteHost::OneTimeSecret
                && (!p.field("Username").is_empty() || !p.field("APIKey").is_empty()))
        {
            p.0["RequireUser"] = true.into();
        }
        let keys: &[&str] = match host {
            PasteHost::Pastebin => &["Name", "APIKey", "UserKey", "Title", "Syntax"],
            PasteHost::PasteEe | PasteHost::Upaste => &["Name", "APIKey", "Title", "Syntax"],
            PasteHost::OneTimeSecret => &["Name", "Username", "APIKey"],
            PasteHost::Paste2 => &["Name", "Title", "Syntax"],
            PasteHost::PrivateBin => &["Name", "Server", "Username", "Password", "SharePassword"],
        };
        Self::inputs(
            Provider::Web(Hosted::Paste(host)),
            p,
            keys.iter().copied(),
            w,
            cx,
        )
    }

    fn paste_options(
        &self,
        cx: &Cx,
        key: &'static str,
        caption: &'static str,
        values: &[(&'static str, &'static str)],
    ) -> Div {
        let mut options = row().gap_1().flex_wrap();
        for (i, &(value, label)) in values.iter().enumerate() {
            options = options.child(chip(
                cx,
                (key, i),
                label,
                self.options.field(key) == value,
                move |s, cx| {
                    if let Some((_, ProfileFields::Hosted(form))) = &mut s.draft {
                        form.exporting = false;
                        form.options.0[key] = value.into();
                        cx.notify()
                    }
                },
            ));
        }
        col().gap_1().child(muted(caption)).child(options)
    }

    pub(super) fn paste_panel(&self, host: PasteHost, cx: &Cx) -> Div {
        if host == PasteHost::PrivateBin {
            return self.private_bin_panel(cx);
        }
        if host == PasteHost::OneTimeSecret {
            return self.onetime_panel(cx);
        }
        let bin = host == PasteHost::Pastebin;
        let mut header = row().child(self.field("Name", tr!("Name", "Название")).flex_1());
        if host != PasteHost::Paste2 {
            header = header.child(
                self.field(
                    "APIKey",
                    if bin {
                        tr!("Developer key", "Ключ разработчика")
                    } else {
                        tr!("API key", "API-ключ")
                    },
                )
                .flex_1(),
            );
        }
        let mut fields = col().flex_shrink_0().gap_3().child(header).child(
            row()
                .child(
                    self.field("Title", tr!("Paste title", "Заголовок текста"))
                        .flex_1(),
                )
                .child(
                    self.field("Syntax", tr!("Syntax", "Подсветка"))
                        .w(relative(0.35)),
                ),
        );
        if host == PasteHost::Paste2 {
            fields = fields.child(div().text_size(px(13.)).text_color(rgb(ORANGE)).child(tr!(
                "Paste2 publishes text publicly. Keep private data out.",
                "Текст на Paste2 виден всем. Не отправляйте личные данные."
            )));
            return self.with_status(fields, cx);
        }
        if bin || host == PasteHost::Upaste {
            let privacy = self.options.field("Exposure");
            fields = fields.child(self.paste_options(
                cx,
                "Exposure",
                tr!("Visibility", "Доступ"),
                &[
                    ("Private", tr!("Private", "Только я")),
                    ("Unlisted", tr!("Unlisted", "По ссылке")),
                    ("Public", tr!("Public", "Публичный")),
                ],
            ));
            let mut opts = row().flex_wrap().gap_1().child(self.switch(
                cx,
                "RawURL",
                tr!("Raw link", "Ссылка на текст"),
            ));
            if bin && privacy != "Private" {
                opts = opts.child(self.switch(
                    cx,
                    "RequireUser",
                    tr!("Post as user", "От своего имени"),
                ));
            }
            fields = fields.child(opts);
            if bin && (privacy == "Private" || self.on("RequireUser")) {
                fields = fields.child(self.field("UserKey", tr!("User key", "Ключ пользователя")));
            }
            if privacy == "Public" {
                fields = fields.child(div().text_size(px(13.)).text_color(rgb(ORANGE)).child(tr!(
                    "Anyone can find this paste.",
                    "Текст будет виден всем, даже без ссылки."
                )));
            }
        } else {
            fields=fields.child(row().flex_wrap().child(self.switch(cx,"Encrypted",tr!("Ask Paste.ee to encrypt","Запросить шифрование Paste.ee"))))
                .child(div().text_size(px(13.)).text_color(rgb(MUTED)).child(if self.on("Encrypted"){
                    tr!("Paste.ee receives the original text. Share the link only with people you trust.",
                        "Paste.ee получает исходный текст. Передавайте ссылку только доверенным людям.")
                }else{
                    tr!("Anyone with the link can read the paste.","Любой, у кого есть ссылка, сможет прочитать текст.")
                }));
        }
        fields = fields.child(self.paste_options(
            cx,
            "Expiration",
            tr!("Expires after", "Срок хранения"),
            &[
                ("M10", tr!("10 min", "10 мин")),
                ("H1", tr!("1 h", "1 ч")),
                ("D1", tr!("1 day", "1 день")),
                ("W1", tr!("1 week", "Неделя")),
                ("W2", tr!("2 weeks", "2 недели")),
                (
                    "M1",
                    if bin {
                        tr!("1 month", "Месяц")
                    } else {
                        tr!("30 days", "30 дней")
                    },
                ),
                ("N", tr!("Never", "Бессрочно")),
            ],
        ));
        if host == PasteHost::Upaste {
            fields = fields.child(div().text_size(px(13.)).text_color(rgb(MUTED)).child(tr!(
                "Use your uPaste API key. One paste every 30 seconds. Standard accounts accept up to 500 KB.",
                "Укажите свой API-ключ uPaste. Один текст за 30 секунд. Для обычного аккаунта — до 500 КБ."
            )));
        }
        if host == PasteHost::PasteEe && self.options.field("Expiration") != "N" {
            fields = fields.child(div().text_size(px(13.)).text_color(rgb(MUTED)).child(tr!(
                "Paste.ee controls deletion. The requested expiry is not guaranteed.",
                "Срок удаления зависит от Paste.ee. Сервис может сохранить текст дольше."
            )));
        }
        self.with_status(fields, cx)
    }

    fn private_bin_panel(&self, cx: &Cx) -> Div {
        let mut fields = col()
            .flex_shrink_0()
            .gap_3()
            .child(
                row()
                    .child(self.field("Name", tr!("Name", "Название")).flex_1())
                    .child(
                        self.field("Server", tr!("HTTPS server", "HTTPS-сервер"))
                            .flex_1(),
                    ),
            )
            .child(self.paste_options(
                cx,
                "Format",
                tr!("Format", "Формат"),
                &[
                    ("PlainText", tr!("Plain text", "Текст")),
                    ("SyntaxHighlighting", tr!("Code", "Код")),
                    ("Markdown", "Markdown"),
                ],
            ))
            .child(self.paste_options(
                cx,
                "Expiration",
                tr!("Expires after", "Срок хранения"),
                &[
                    ("M5", tr!("5 min", "5 мин")),
                    ("M10", tr!("10 min", "10 мин")),
                    ("H1", tr!("1 h", "1 ч")),
                    ("D1", tr!("1 day", "1 день")),
                    ("W1", tr!("1 week", "Неделя")),
                    ("M1", tr!("1 month", "Месяц")),
                    ("Y1", tr!("1 year", "Год")),
                    ("N", tr!("Never", "Бессрочно")),
                ],
            ))
            .child(
                row()
                    .flex_wrap()
                    .child(self.switch(
                        cx,
                        "BurnAfterReading",
                        tr!("Burn after reading", "Удалить после чтения"),
                    ))
                    .child(self.switch(
                        cx,
                        "RequirePassword",
                        tr!("Paste password", "Пароль к тексту"),
                    ))
                    .child(self.switch(cx, "RequireUser", tr!("Server login", "Вход на сервер"))),
            );
        if self.on("RequirePassword") {
            fields = fields.child(self.field(
                "SharePassword",
                tr!(
                    "Paste password · send separately",
                    "Пароль к тексту · передайте отдельно"
                ),
            ));
        }
        if self.on("RequireUser") {
            fields = fields.child(
                row()
                    .child(self.field("Username", tr!("Username", "Логин")).flex_1())
                    .child(
                        self.field("Password", tr!("Server password", "Пароль сервера"))
                            .flex_1(),
                    ),
            );
        }
        fields=fields.child(div().text_size(px(13.)).text_color(rgb(MUTED)).child(tr!(
            "RustX encrypts the text on this computer. The link contains the key. Send the entire link to the recipient.",
            "RustX шифрует текст на компьютере. В ссылке находится ключ. Передайте получателю ссылку целиком."
        )));
        self.with_status(fields, cx)
    }
    fn onetime_panel(&self, cx: &Cx) -> Div {
        let mut fields = col()
            .flex_shrink_0()
            .gap_3()
            .child(self.field("Name", tr!("Name", "Название")))
            .child(self.paste_options(
                cx,
                "Region",
                tr!("Server region", "Регион сервера"),
                &[
                    ("auto", tr!("Auto", "Авто")),
                    ("ca", "CA"),
                    ("eu", "EU"),
                    ("nz", "NZ"),
                    ("uk", "UK"),
                    ("us", "US"),
                ],
            ))
            .child(self.paste_options(
                cx,
                "Expiration",
                tr!("Expires after", "Срок хранения"),
                &[
                    ("M10", tr!("10 min", "10 мин")),
                    ("H1", tr!("1 h", "1 ч")),
                    ("D1", tr!("1 day", "1 день")),
                ],
            ))
            .child(row().child(self.switch(
                cx,
                "RequireUser",
                tr!("Use account", "Использовать аккаунт"),
            )));
        if self.on("RequireUser") {
            fields = fields.child(
                row()
                    .child(
                        self.field("Username", tr!("Account email", "Почта аккаунта"))
                            .flex_1(),
                    )
                    .child(self.field("APIKey", tr!("API key", "API-ключ")).flex_1()),
            );
        }
        fields = fields.child(div().text_size(px(13.)).text_color(rgb(MUTED)).child(tr!(
            "Onetime Secret receives the original text. Anyone with the link can read it once.",
            "Onetime Secret получает исходный текст. Любой, у кого есть ссылка, сможет прочитать его один раз."
        )));
        self.with_status(fields, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::{PasteHost, changed};
    #[test]
    fn privatebin_server_or_login_change_requires_another_password() {
        let host = PasteHost::PrivateBin;
        let mut profile = host.profile(&serde_json::json!({"PrivateBinSettings":{
            "Username":"example","Password":"old-password","PastePassword":"separate"
        }}));
        for field in ["Server", "Username"] {
            let stale = changed(host, field, &mut profile, false);
            assert!(stale);
            assert!(changed(host, "SharePassword", &mut profile, stale));
            assert!(!changed(host, "Password", &mut profile, stale));
            assert!(profile.0["RequireUser"] == true && profile.0["RequirePassword"] == true);
        }
    }

    #[test]
    fn replacing_upaste_key_clears_publication_and_keeps_private_mode() {
        let host = PasteHost::Upaste;
        let mut profile = host.profile(&serde_json::json!({"UpasteIsPublic":true}));
        changed(host, "Title", &mut profile, false);
        assert_eq!(profile.field("Exposure"), "Public");
        changed(host, "APIKey", &mut profile, false);
        assert_eq!(profile.field("Exposure"), "Unlisted");
        profile.0["Exposure"] = "Private".into();
        changed(host, "APIKey", &mut profile, false);
        assert_eq!(profile.field("Exposure"), "Private");
    }
}
