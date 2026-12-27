use super::*;

const KINDS: [&str; 3] = ["img", "file", "text"];

fn title_for(slot: usize) -> &'static str {
    match slot {
        0 => tr!("Images", "Снимки"),
        1 => tr!("Files & recordings", "Файлы и записи"),
        _ => tr!("Text", "Текст"),
    }
}

impl Shell {
    pub(super) fn routes_changed(&mut self, cx: &mut Cx) {
        self.config.auto = false;
        self.config.trust_shortener = false;
        self.config.pause_folders();
        self.refresh_folders(cx);
        self.listen(cx);
        self.message(
            tr!(
                "Server changed · automatic uploads off",
                "Сервер изменён · автоотправка отключена"
            ),
            cx,
        );
        self.save(cx);
    }

    pub(super) fn route_panel(&self, i: usize, selected: usize, cx: &Cx) -> Div {
        let binding = &self.config.keys[i];
        let current = self.config.routes_for(Some(binding));
        let overrides = binding.workflow.routes.is_some() || binding.profile.is_some();
        let top = row()
            .child(btn(
                cx,
                "route-back",
                tr!("Back", "Назад"),
                I::ChevronUp,
                |s, cx| {
                    s.edit_route = None;
                    cx.notify()
                },
            ))
            .child(div().truncate().flex_1().child(title(label(&binding.job))))
            .child(muted(binding.keys.replace(", ", " + ")));
        let mut tabs = col().gap_1();
        for (slot, server) in current.into_iter().enumerate() {
            let name = server
                .map(|n| format!("{} · {}", n + 1, self.config.profiles[n].name()))
                .unwrap_or_else(|| tr!("No server", "Нет сервера").into());
            let item = button(
                cx,
                ("route", slot),
                format!("{} · {name}", title_for(slot)),
                move |s, cx| {
                    s.edit_route = Some(slot);
                    cx.notify()
                },
            )
            .w_full()
            .child(div().w(px(144.)).child(title_for(slot)))
            .child(div().flex_1().truncate().child(name.clone()))
            .tooltip(move |w, cx| Tooltip::new(name.clone()).build(w, cx))
            .when(slot == selected, |d| {
                d.bg(rgb(HOVER)).text_color(rgb(TEXT)).child(icon(I::Check))
            });
            tabs = tabs.child(item);
        }
        let active = current[selected];
        let choices: Vec<_> = std::iter::once(active)
            .chain(active.map(|_| None))
            .chain(
                self.config
                    .profiles
                    .iter()
                    .enumerate()
                    .filter(|(n, p)| Some(*n) != active && p.supports(KINDS[selected]))
                    .map(|(n, _)| Some(n)),
            )
            .collect();
        let list = uniform_list(
            ("route-list", selected + 3 * active.map_or(0, |n| n + 1)),
            choices.len(),
            cx.processor(move |s, range: std::ops::Range<usize>, _, cx| {
                range
                    .filter_map(|row| {
                        let index = *choices.get(row)?;
                        let name = if let Some(n) = index {
                            let p = s.config.profiles.get(n)?;
                            let host = p.host();
                            let name = p.name();
                            if host.is_empty() || host == name {
                                format!("{} · {name}", n + 1)
                            } else {
                                format!("{} · {name}  ·  {host}", n + 1)
                            }
                        } else {
                            tr!("No server", "Нет сервера").to_owned()
                        };
                        Some(
                            button(
                                cx,
                                ("choose-route", index.map_or(0, |n| n + 1)),
                                name.clone(),
                                move |s, cx| {
                                    if s.config.set_route(i, selected, index) {
                                        s.routes_changed(cx)
                                    }
                                },
                            )
                            .w_full()
                            .child(icon(if index.is_some() { I::Server } else { I::X }))
                            .child(div().flex_1().truncate().child(name.clone()))
                            .tooltip(move |w, cx| Tooltip::new(name.clone()).build(w, cx))
                            .when(current[selected] == index, |b| {
                                b.bg(rgb(0x3c271d))
                                    .text_color(rgb(ORANGE))
                                    .child(icon(I::Check))
                            }),
                        )
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .w_full()
        .min_h_0()
        .flex_1();
        col()
            .gap_2()
            .flex_1()
            .child(top)
            .child(tabs)
            .child(
                line()
                    .flex_wrap()
                    .child(title(title_for(selected)))
                    .when(overrides, |d| {
                        d.child(btn(
                            cx,
                            "route-default",
                            tr!("Reset all to defaults", "Вернуть общие настройки"),
                            I::RotateCcw,
                            move |s, cx| {
                                if let Some(key) = s.config.keys.get_mut(i) {
                                    key.profile = None;
                                    key.workflow.routes = None;
                                    s.routes_changed(cx);
                                }
                            },
                        ))
                    }),
            )
            .child(list)
            .child(muted(tr!(
                "Choosing a server saves all three destinations for this shortcut.",
                "Выбор сохраняет все три назначения для этого сочетания."
            )))
    }
}
