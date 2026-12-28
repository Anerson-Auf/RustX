use super::*;

impl HostedForm {
    pub(super) fn paste(host: PasteHost, mut p: Profile, w: &mut Window, cx: &mut Cx) -> Self {
        if !p.field("UserKey").is_empty() {
            p.0["RequireUser"] = true.into();
        }
        let keys: &[&str] = match host {
            PasteHost::Pastebin => &["Name", "APIKey", "UserKey", "Title", "Syntax"],
            PasteHost::PasteEe => &["Name", "APIKey", "Title", "Syntax"],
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
        let bin = host == PasteHost::Pastebin;
        let mut fields = col()
            .flex_shrink_0()
            .gap_3()
            .child(
                row()
                    .child(self.field("Name", tr!("Name", "Название")).flex_1())
                    .child(
                        self.field(
                            "APIKey",
                            if bin {
                                tr!("Developer key", "Ключ разработчика")
                            } else {
                                tr!("API key", "API-ключ")
                            },
                        )
                        .flex_1(),
                    ),
            )
            .child(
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
        if bin {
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
            if privacy != "Private" {
                opts = opts.child(self.switch(
                    cx,
                    "RequireUser",
                    tr!("Post as user", "От своего имени"),
                ));
            }
            fields = fields.child(opts);
            if privacy == "Private" || self.on("RequireUser") {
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
        if !bin && self.options.field("Expiration") != "N" {
            fields = fields.child(div().text_size(px(13.)).text_color(rgb(MUTED)).child(tr!(
                "Paste.ee controls deletion. The requested expiry is not guaranteed.",
                "Срок удаления зависит от Paste.ee. Сервис может сохранить текст дольше."
            )));
        }
        self.with_status(fields, cx)
    }
}
