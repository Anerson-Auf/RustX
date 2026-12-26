use super::*;
use region::PinOptions;

fn control(cx: &Cx, name: &'static str, value: String, adjust: fn(&mut PinOptions, i32)) -> Div {
    let mut bar = row().gap_1();
    for (delta, i) in [(-1, I::Minus), (1, I::Plus)] {
        if delta == 1 {
            bar = bar.child(div().w(px(100.)).text_center().child(value.clone()))
        }
        let label = if delta == 1 {
            format!("{name} +")
        } else {
            format!("{name} −")
        };
        bar = bar.child(
            button(cx, label.clone(), label.clone(), move |s, cx| {
                adjust(&mut s.config.pin_options, delta);
                s.save(cx)
            })
            .child(icon(i))
            .bg(rgb(PANEL))
            .tooltip(move |w, cx| Tooltip::new(label.clone()).build(w, cx)),
        );
    }
    line().child(name).child(bar)
}

impl Shell {
    pub(super) fn pin_menu_view(&self, cx: &Cx) -> Div {
        let mut list = col().flex_1().gap_2().child(
            row()
                .child(tool(
                    cx,
                    "pins-back",
                    tr!("Back · Esc", "Назад · Esc"),
                    I::Undo2,
                    |s, cx| {
                        s.pin_menu = None;
                        s.message("", cx)
                    },
                ))
                .child(title(tr!("Pin to screen", "Закрепить на экране")))
                .child(div().flex_1())
                .child(tool(
                    cx,
                    "pin-settings",
                    tr!("Pin options", "Параметры закрепления"),
                    I::Settings2,
                    |s, cx| {
                        s.page = Page::Settings;
                        s.pin_settings = true;
                        s.pin_menu = None;
                        s.message("", cx)
                    },
                )),
        );
        for (job, glyph) in [
            ("PinToScreen", I::Crop),
            ("PinToScreenFromClipboard", I::Clipboard),
            ("PinToScreenFromFile", I::FolderOpen),
            ("PinToScreenCloseAll", I::X),
        ] {
            list = list.child(
                btn(cx, job, label(job), glyph, move |s, cx| {
                    let binding = s.pin_menu.take();
                    s.capture(job, binding.as_ref(), cx);
                    if job == "PinToScreenCloseAll" {
                        s.message(tr!("Pins closed", "Закреплённые окна закрыты"), cx)
                    }
                })
                .w_full()
                .h(px(42.))
                .justify_start()
                .bg(rgb(PANEL))
                .text_color(rgb(TEXT))
                .child(div().flex_1())
                .child(icon(I::ArrowUpRight)),
            );
        }
        list
    }
    pub(super) fn pin_settings_view(&self, cx: &Cx) -> Div {
        let o = self.config.pin_options;
        let mut anchors = col().gap_1();
        for row_idx in 0..3 {
            let mut r = row().gap_1();
            for col_idx in 0..3 {
                let i = row_idx * 3 + col_idx;
                let marker = ["↖", "↑", "↗", "←", "•", "→", "↙", "↓", "↘"][i];
                let label = [
                    tr!("Top left", "Слева сверху"),
                    tr!("Top", "Сверху"),
                    tr!("Top right", "Справа сверху"),
                    tr!("Left", "Слева"),
                    tr!("Center", "По центру"),
                    tr!("Right", "Справа"),
                    tr!("Bottom left", "Слева снизу"),
                    tr!("Bottom", "Снизу"),
                    tr!("Bottom right", "Справа снизу"),
                ][i];
                r = r.child(
                    button(cx, ("pin-placement", i), label, move |s, cx| {
                        s.config.pin_options.placement = i as u8;
                        s.save(cx)
                    })
                    .w(px(32.))
                    .bg(rgb(PANEL))
                    .when(i == o.placement as usize, |b| {
                        b.border_color(rgb(ORANGE))
                            .text_color(rgb(ORANGE))
                            .font_weight(FontWeight::BOLD)
                    })
                    .child(marker)
                    .tooltip(move |w, cx| Tooltip::new(label).build(w, cx)),
                );
            }
            anchors = anchors.child(r);
        }
        col()
            .flex_1()
            .gap_1()
            .child(
                row()
                    .child(tool(
                        cx,
                        "pin-settings-back",
                        tr!("Back · Esc", "Назад · Esc"),
                        I::Undo2,
                        |s, cx| {
                            s.pin_settings = false;
                            cx.notify()
                        },
                    ))
                    .child(title(tr!("Pinned images", "Закреплённые снимки")))
                    .child(div().flex_1())
                    .child(btn(
                        cx,
                        "pin-default-reset",
                        tr!("Reset", "Сбросить"),
                        I::RotateCcw,
                        |s, cx| {
                            s.config.pin_options = PinOptions::default();
                            s.save(cx)
                        },
                    )),
            )
            .child(muted(tr!(
                "Applies to new pins. Ctrl + wheel changes opacity. Middle click resets.",
                "Для новых окон. Ctrl + колесо меняет прозрачность. СКМ — сброс."
            )))
            .child(
                col()
                    .flex_1()
                    .id("pin-options")
                    .overflow_y_scroll()
                    .child(control(
                        cx,
                        tr!("Initial scale", "Начальный масштаб"),
                        format!("{}%", o.scale),
                        |o, d| o.scale = (i32::from(o.scale) + 10 * d).clamp(20, 500) as u16,
                    ))
                    .child(control(
                        cx,
                        tr!("Scale step", "Шаг масштаба"),
                        format!("{}%", o.step),
                        |o, d| o.step = (i32::from(o.step) + d).clamp(1, 100) as u16,
                    ))
                    .child(control(
                        cx,
                        tr!("Opacity", "Непрозрачность"),
                        format!("{}%", o.opacity),
                        |o, d| o.opacity = (i32::from(o.opacity) + 5 * d).clamp(10, 100) as u8,
                    ))
                    .child(control(
                        cx,
                        tr!("Opacity step", "Шаг непрозрачности"),
                        format!("{}%", o.opacity_step),
                        |o, d| o.opacity_step = (i32::from(o.opacity_step) + d).clamp(1, 90) as u8,
                    ))
                    .child(toggle(
                        cx,
                        tr!("Always on top", "Поверх окон"),
                        o.top,
                        |c| c.pin_options.top = !c.pin_options.top,
                    ))
                    .child(toggle(
                        cx,
                        tr!("Zoom around center", "Масштаб от центра"),
                        o.keep_center,
                        |c| c.pin_options.keep_center = !c.pin_options.keep_center,
                    ))
                    .child(
                        line()
                            .child(tr!(
                                "File and clipboard position",
                                "Положение для файлов и буфера"
                            ))
                            .child(anchors),
                    )
                    .child(control(
                        cx,
                        tr!("Distance from edge", "Отступ от края"),
                        format!("{} px", o.offset),
                        |o, d| o.offset = (i32::from(o.offset) + d * 5).clamp(0, 500) as u16,
                    ))
                    .child(control(
                        cx,
                        tr!("Minimized preview", "Миниатюра"),
                        format!("{} × {}", o.preview[0], o.preview[1]),
                        |o, d| {
                            o.preview = o
                                .preview
                                .map(|n| (i32::from(n) + d * 10).clamp(24, 1024) as u16)
                        },
                    ))
                    .child(toggle(
                        cx,
                        tr!("Image border", "Рамка"),
                        o.border,
                        |c| c.pin_options.border = !c.pin_options.border,
                    ))
                    .when(o.border, |b| {
                        b.child(control(
                            cx,
                            tr!("Border width", "Ширина рамки"),
                            format!("{} px", o.border_size),
                            |o, d| {
                                o.border_size = (i32::from(o.border_size) + d).clamp(1, 16) as u8
                            },
                        ))
                    }),
            )
    }
}
