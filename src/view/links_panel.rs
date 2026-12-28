use super::*;
use crate::links::{self, Link, ShareVia, Sheet};
use crate::workflow::LinkRoute;

#[derive(Clone, Copy)]
pub(super) enum Target {
    Result,
    Settings,
    Shortcut(usize),
}
impl Shell {
    fn select_sharing(&mut self, target: Target, choice: LinkRoute<ShareVia>, cx: &mut Cx) {
        let value = match choice {
            LinkRoute::Profile(via) => Some(via),
            LinkRoute::Inherit => self.config.sharer,
            LinkRoute::Missing => None,
        };
        match target {
            Target::Result => {
                if let Some(sheet) = &mut self.sheet {
                    sheet.choose(value, &self.config);
                    cx.notify();
                }
                return;
            }
            Target::Settings => self.config.sharer = value,
            Target::Shortcut(i) => {
                if let Some(binding) = self.config.keys.get_mut(i) {
                    binding.workflow.sharer = choice;
                }
            }
        }
        self.save(cx);
    }

    pub(super) fn share_options(&self, cx: &Cx, target: Target) -> Div {
        let selected = match target {
            Target::Result => self
                .sheet
                .as_ref()
                .and_then(|sh| sh.share_target(&self.config))
                .map_or(LinkRoute::Missing, LinkRoute::Profile),
            Target::Settings => self
                .config
                .sharer
                .map_or(LinkRoute::Missing, LinkRoute::Profile),
            Target::Shortcut(i) => self.config.keys[i].workflow.sharer,
        };
        let mut options = row().flex_wrap().gap_1().flex_shrink_0();
        let add = |id: usize, label: String, choice: LinkRoute<ShareVia>, tip: String| {
            chip(
                cx,
                ("share-choice", id),
                label.clone(),
                selected == choice,
                move |s, cx| s.select_sharing(target, choice, cx),
            )
            .aria_label(label)
            .h(px(28.))
            .max_w(px(240.))
            .overflow_hidden()
            .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
        };
        if matches!(target, Target::Shortcut(_)) {
            options = options.child(add(
                0,
                tr!("Default", "Общее").into(),
                LinkRoute::Inherit,
                tr!(
                    "Follow After upload settings",
                    "Как в настройках после загрузки"
                )
                .into(),
            ));
        }
        options = options.child(add(
            1,
            tr!("None", "Нет").into(),
            LinkRoute::Missing,
            tr!("No preset service", "Без выбранного сервиса").into(),
        ));
        for (n, service) in crate::sharing::ALL.into_iter().enumerate() {
            options = options.child(add(
                n + 2,
                service.title().into(),
                LinkRoute::Profile(ShareVia::Service(service)),
                service.host().into(),
            ));
        }
        for (i, p) in self
            .config
            .profiles
            .iter()
            .enumerate()
            .filter(|(_, p)| p.shares_urls())
        {
            options = options.child(add(
                2 + crate::sharing::ALL.len() + i,
                p.name(),
                LinkRoute::Profile(ShareVia::Profile(i)),
                p.host(),
            ));
        }
        let mut block = col().gap_1().flex_shrink_0();
        if !matches!(target, Target::Result) {
            block = block.child(title(tr!("Share URL", "Отправка ссылки")).mt_2());
        }
        block
            .child(options)
            .child(muted(if matches!(target, Target::Result) {
                tr!(
                    "Choose for this link only. Nothing is sent on selection.",
                    "Только для этой ссылки. Выбор сервиса ничего не отправляет."
                )
            } else {
                tr!(
                    "The result screen asks before sharing the full URL.",
                    "В окне результата вы сами подтверждаете отправку полного адреса."
                )
            }))
    }

    pub(super) fn formats(&self, cx: &Cx, selected: Option<&str>, target: Target) -> Div {
        let cfg = &self.config;
        let mut list = links::presets().to_vec();
        for f in cfg.link_templates.iter() {
            if !list.iter().any(|(_, _, t)| *t == f.template) {
                list.push(("ShareX", &f.name, &f.template))
            }
        }
        if let Some(t) = selected
            && !list.iter().any(|(_, _, s)| *s == t)
        {
            list.push(("ShareX", tr!("Custom", "Свой"), t))
        }
        let mut result = col().flex_shrink_0().gap_1();
        if let Target::Shortcut(i) = target {
            result = result.child(row().child(chip(
                cx,
                "common-link",
                tr!("Use default", "Использовать общее"),
                selected.is_none(),
                move |s, cx| {
                    s.config.keys[i].workflow.after.format = None;
                    s.save(cx)
                },
            )))
        }
        let mut group = "";
        let mut buttons = row();
        for (id, (category, name, template)) in list.into_iter().enumerate() {
            if let Target::Result = target
                && let Some(sheet) = &self.sheet
                && sheet.link.format(template).is_none()
            {
                continue;
            }
            if group != category {
                if !group.is_empty() {
                    result = result.child(buttons)
                }
                group = category;
                buttons = row()
                    .flex_shrink_0()
                    .gap_1()
                    .flex_wrap()
                    .child(muted(group).w(px(94.)).flex_shrink_0())
            }
            let t = template.to_owned();
            let hint = t.clone();
            let active = selected == Some(template);
            buttons = buttons.child(
                chip(
                    cx,
                    ("result-template", id),
                    name,
                    active,
                    move |s, cx| match target {
                        Target::Shortcut(i) => {
                            s.config.keys[i].workflow.after.format = Some(t.clone());
                            s.save(cx)
                        }
                        Target::Settings => {
                            s.config.after.format = Some(t.clone());
                            s.save(cx)
                        }
                        Target::Result => {
                            if let Some(sh) = s.sheet.as_mut() {
                                sh.template = t.clone();
                                cx.notify()
                            }
                        }
                    },
                )
                .aria_label(format!("{group} · {name}"))
                .h(px(28.))
                .max_w(px(280.))
                .overflow_hidden()
                .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx)),
            );
        }
        result.child(buttons)
    }
}

fn preview(link: &Link, template: &str) -> Stateful<Div> {
    let value = link
        .format(template)
        .unwrap_or_else(|| link.best().to_owned());
    div()
        .id("link-value")
        .w_full()
        .flex_shrink_0()
        .bg(rgb(PANEL))
        .rounded(px(8.))
        .border_1()
        .border_color(rgb(LINE))
        .p_3()
        .overflow_x_scroll()
        .whitespace_nowrap()
        .child(value)
}

impl Shell {
    pub(super) fn links_panel(&self, sheet: &Sheet, cx: &Cx) -> Div {
        let link = &sheet.link;
        let header = row()
            .child(tool(
                cx,
                "close-result",
                tr!("Back · Esc", "Назад · Esc"),
                I::Undo2,
                |s, cx| {
                    s.sheet = None;
                    s.message("", cx)
                },
            ))
            .child(
                title(if link.restricted() && link.url.contains('#') {
                    tr!("Encrypted paste", "Зашифрованный текст")
                } else if link.restricted() {
                    tr!("One-time link", "Одноразовая ссылка")
                } else {
                    tr!("Link formats", "Форматы ссылки")
                })
                .flex_shrink_0(),
            )
            .child(div().flex_1())
            .when_some(link.path.as_ref().and_then(|p| p.file_name()), |r, name| {
                r.child(muted(name.to_string_lossy().to_string()).max_w(px(238.)))
            })
            .when_some(link.elapsed, |r, n| {
                r.child(muted(tr_format!("{n} ms", "{n} мс")).flex_shrink_0())
            });
        let url = sheet.selected_url();
        let open = url.to_owned();
        let qr = url.to_owned();
        let mut actions = row().flex_wrap().child(primary(btn(
            cx,
            "copy-link-format",
            tr!("Copy · Ctrl+C", "Копировать · Ctrl+C"),
            I::Copy,
            |s, cx| s.copy_result(cx),
        )));
        if link.restricted() {
            let hint = if link.url.contains('#') {
                tr!(
                    "The part after # contains the key. Send the entire link without a preview. Share any password separately.",
                    "Часть после # содержит ключ. Отправьте полную ссылку без предпросмотра, а пароль передайте отдельно."
                )
            } else {
                tr!(
                    "Copy the link and send it directly to the recipient. Opening it or generating a link preview can use it up.",
                    "Скопируйте ссылку и передайте получателю напрямую. При открытии или предпросмотре она может стать недоступной."
                )
            };
            return col()
                .flex_1()
                .gap_3()
                .child(header)
                .child(div().text_size(px(14.)).child(hint))
                .child(
                    actions.child(btn(cx, "one-time-qr", "QR", I::QrCode, move |s, cx| {
                        s.show_qr(qr.clone(), cx)
                    })),
                )
                .child(muted(tr!(
                    "RustX skips History. Your clipboard may keep a copy.",
                    "В истории RustX ссылки не будет. Она может остаться в буфере обмена."
                )));
        }
        if upload::check_url(url).is_ok() {
            actions = actions
                .child(btn(
                    cx,
                    "open-link",
                    tr!("Open link", "Открыть ссылку"),
                    I::Link2,
                    move |_, cx| cx.open_url(&open),
                ))
                .child(btn(cx, "link-qr", "QR", I::QrCode, move |s, cx| {
                    s.show_qr(qr.clone(), cx)
                }));
        }
        let mut body = col()
            .gap_2()
            .child(preview(link, &sheet.template))
            .child(actions.flex_shrink_0());
        if link.issue {
            body = body.child(div().flex_shrink_0().text_color(rgb(ORANGE)).child(tr!(
                "Link not shortened. Check Settings → After upload.",
                "Ссылка не сокращена. Проверьте «Настройки → После загрузки»."
            )))
        }
        if upload::check_url(url).is_ok() {
            let choice = sheet.share_target(&self.config);
            let mut share = line().flex_wrap().child(btn(
                cx,
                "change-share",
                tr!("Share URL", "Отправка ссылки"),
                if sheet.choose_service {
                    I::ChevronUp
                } else {
                    I::ChevronDown
                },
                |s, cx| {
                    if let Some(sheet) = &mut s.sheet {
                        sheet.choose_service = !sheet.choose_service;
                        cx.notify();
                    }
                },
            ));
            if let Some(via) = choice {
                let (host, action) = match via {
                    ShareVia::Profile(i) => (
                        self.config.profiles[i].host(),
                        tr!("Send URL", "Отправить ссылку").into(),
                    ),
                    ShareVia::Service(service) => (
                        service.host().to_string(),
                        match service {
                            crate::sharing::Service::Email => {
                                tr!("New draft", "Создать письмо").to_string()
                            }
                            _ => {
                                let name = service.title();
                                tr_format!("Open {name}", "Открыть {name}")
                            }
                        },
                    ),
                };
                share = share
                    .child(muted(host.clone()).min_w_0().flex_1().truncate())
                    .child(
                        btn(cx, "share-result", action, I::Link2, |s, cx| {
                            s.share_result(cx)
                        })
                        .tooltip(move |w, cx| {
                            Tooltip::new(tr_format!(
                                "Share the full URL with {host}",
                                "Передать полный адрес в {host}"
                            ))
                            .build(w, cx)
                        }),
                    );
            }
            body = body.child(share);
            if sheet.choose_service {
                body = body.child(self.share_options(cx, Target::Result));
            }
        }
        body = body.child(self.formats(cx, Some(&sheet.template), Target::Result));
        if link.short.is_none()
            && upload::check_url(&link.url).is_ok()
            && let Some(p) = links::shortener(&self.config)
        {
            body = body.child(line().child(muted(p.host())).child(btn(
                cx,
                "shorten-result",
                tr!("Send URL to shortener", "Отправить адрес сокращателю"),
                I::Link2,
                |s, cx| s.shorten_result(cx),
            )))
        }
        col()
            .flex_1()
            .gap_3()
            .child(header)
            .child(body.flex_1().id("result-body").overflow_y_scroll())
    }

    pub(super) fn link_settings_view(&self, cx: &Cx) -> Div {
        let c = &self.config;
        let policy = &c.after;
        let sample = Link::sample();
        let mut body = col()
            .gap_1()
            .child(toggle(
                cx,
                tr!("Copy link after upload", "Копировать ссылку после загрузки"),
                c.copy_url,
                |c| c.copy_url = !c.copy_url,
            ))
            .child(toggle(
                cx,
                tr!("Show upload result", "Показывать результат загрузки"),
                policy.panel.unwrap_or(false),
                |c| c.after.panel = Some(!c.after.panel.unwrap_or(false)),
            ))
            .child(toggle(
                cx,
                tr!(
                    "Close result after copying",
                    "Закрывать результат после копирования"
                ),
                policy.close.unwrap_or(false),
                |c| c.after.close = Some(!c.after.close.unwrap_or(false)),
            ))
            .child(toggle(
                cx,
                tr!("Show QR code", "Показывать QR-код"),
                c.tasks.link_qr,
                |c| c.tasks.link_qr = !c.tasks.link_qr,
            ))
            .child(self.share_options(cx, Target::Settings))
            .child(
                muted(tr!(
                    "Clipboard format · example",
                    "Формат для буфера обмена · пример"
                ))
                .mt_3(),
            )
            .child(preview(&sample, policy.template()))
            .child(self.formats(cx, Some(policy.template()), Target::Settings))
            .child(muted(tr!(
                "Missing values fall back to a plain link.",
                "Если нет нужных данных, копируется обычная ссылка."
            )))
            .child(title(tr!("URL shortener", "Сокращение ссылок")).mt_3());
        if let Some(p) = links::shortener(c) {
            body = body
                .child(muted(p.host()))
                .child(toggle(
                    cx,
                    tr!(
                        "Allow automatic URL sharing with this server",
                        "Разрешить автоотправку ссылок этому серверу"
                    ),
                    c.trust_shortener,
                    |c| c.trust_shortener = !c.trust_shortener,
                ))
                .child(toggle(
                    cx,
                    tr!("Shorten every link", "Сокращать все ссылки"),
                    policy.shorten.unwrap_or(false),
                    |c| c.after.shorten = Some(!c.after.shorten.unwrap_or(false)),
                ));
            if !policy.shorten.unwrap_or(false) {
                let n = policy.threshold.unwrap_or_default();
                let mut options = row().gap_1().flex_wrap();
                let mut limits = vec![0, 50, 100, 200];
                if !limits.contains(&n) {
                    limits.push(n)
                }
                for limit in limits {
                    options = options.child(chip(
                        cx,
                        ("limit", limit),
                        if limit == 0 {
                            tr!("Off", "Выкл.").into()
                        } else {
                            format!("> {limit}")
                        },
                        limit == n,
                        move |s, cx| {
                            s.config.after.threshold = Some(limit);
                            s.save(cx)
                        },
                    ));
                }
                body = body.child(
                    line()
                        .flex_wrap()
                        .child(tr!("Shorten by length", "Сокращать по длине"))
                        .child(options),
                )
            }
        } else {
            body = body.child(muted(tr!(
                "Select a URL shortener in Servers.",
                "Выберите сокращатель ссылок в разделе «Серверы»."
            )))
        }
        col()
            .flex_1()
            .gap_2()
            .child(
                row()
                    .child(tool(
                        cx,
                        "link-settings-back",
                        tr!("Back · Esc", "Назад · Esc"),
                        I::Undo2,
                        |s, cx| {
                            s.link_settings = false;
                            s.message("", cx)
                        },
                    ))
                    .child(title(tr!("After upload", "После загрузки"))),
            )
            .child(body.flex_1().id("links-settings-body").overflow_y_scroll())
    }
}
