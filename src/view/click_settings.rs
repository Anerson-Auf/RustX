use super::*;

impl Shell {
    pub(super) fn click_settings_view(&self, cx: &Cx) -> Div {
        let o = self.config.highlighter;
        let mut options = col()
            .gap_1()
            .child(toggle(
                cx,
                tr!(
                    "Start with GIF and MP4 recording",
                    "Включать при записи GIF и MP4"
                ),
                self.config.record_highlight,
                |c| c.record_highlight = !c.record_highlight,
            ))
            .child(
                line().flex_wrap().child(tr!("Style", "Стиль")).child(
                    row()
                        .gap_1()
                        .child(chip(
                            cx,
                            "pulse",
                            tr!("Ripple", "Волна"),
                            o.ripple,
                            |s, cx| {
                                s.config.highlighter.ripple = true;
                                s.save(cx)
                            },
                        ))
                        .child(chip(
                            cx,
                            "spot",
                            tr!("Circle", "Круг"),
                            !o.ripple,
                            |s, cx| {
                                s.config.highlighter.ripple = false;
                                s.save(cx)
                            },
                        )),
                ),
            );
        macro_rules! choices {
            ($label:expr, $field:ident, $suffix:expr, $numbers:expr) => {{
                let mut items = row().flex_wrap().gap_1();
                for n in $numbers {
                    items = items.child(chip(
                        cx,
                        (stringify!($field), n as usize),
                        format!("{n}{}", $suffix),
                        o.$field == n,
                        move |s, cx| {
                            s.config.highlighter.$field = n;
                            s.save(cx)
                        },
                    ));
                }
                options = options.child(
                    line()
                        .flex_wrap()
                        .child(format!("{} · {}{}", $label, o.$field, $suffix))
                        .child(items),
                );
            }};
        }
        let ms = tr!(" ms", " мс");
        if o.ripple {
            choices!(tr!("Size", "Размер"), size, " px", [30, 45, 60, 90, 120]);
            choices!(
                tr!("Duration", "Длительность"),
                duration,
                ms,
                [200, 350, 500, 750]
            );
            choices!(
                tr!("Intensity", "Яркость"),
                intensity,
                "%",
                [35, 50, 70, 100, 135]
            );
        } else {
            choices!(tr!("Radius", "Радиус"), radius, " px", [10, 15, 20, 30, 45]);
            choices!(
                tr!("Hold after release", "Задержка"),
                delay,
                ms,
                [0, 250, 500, 750]
            );
            choices!(tr!("Fade", "Затухание"), fade, ms, [0, 150, 250, 500]);
        }
        options = options.child(toggle(
            cx,
            tr!(
                "Follow the pointer while dragging",
                "Следовать за курсором при перетаскивании"
            ),
            o.follow,
            |c| c.highlighter.follow = !c.highlighter.follow,
        ));
        for (i, label) in [
            tr!("Primary", "Основная кнопка"),
            tr!("Secondary", "Дополнительная кнопка"),
            tr!("Middle", "Средняя кнопка"),
        ]
        .into_iter()
        .enumerate()
        {
            let mut colors = row().gap_1();
            for (idx, color) in [
                0x36a9e1a6u32,
                0x59b86aa6,
                0xf2c14ea6,
                0xfd716ba6,
                0xce90ffa6,
            ]
            .into_iter()
            .enumerate()
            {
                let name = format!("{label} · #{:06X}", color >> 8);
                colors = colors.child(
                    button(
                        cx,
                        ("click-color", i * 10 + idx),
                        name.clone(),
                        move |s, cx| {
                            s.config.highlighter.colors[i] = color;
                            s.save(cx)
                        },
                    )
                    .w(px(28.))
                    .px_0()
                    .child(
                        div()
                            .rounded_full()
                            .size(px(15.))
                            .bg(rgb(color >> 8))
                            .when(o.colors[i] == color, |b| {
                                b.border_2().border_color(rgb(TEXT))
                            }),
                    )
                    .tooltip(move |w, cx| Tooltip::new(name.clone()).build(w, cx)),
                );
            }
            options = options.child(
                line()
                    .flex_wrap()
                    .child(
                        row()
                            .child(div().rounded_full().size(px(10.)).bg(rgba(o.colors[i])))
                            .child(label),
                    )
                    .child(
                        row()
                            .gap_1()
                            .flex_wrap()
                            .child(colors)
                            .child(chip(
                                cx,
                                ("click-cross", i),
                                tr!("Crosshair", "Прицел"),
                                o.cross[i],
                                move |s, cx| {
                                    s.config.highlighter.cross[i] = !s.config.highlighter.cross[i];
                                    s.save(cx)
                                },
                            ))
                            .child(chip(
                                cx,
                                ("click-btn", i),
                                if o.enabled[i] {
                                    tr!("On", "Вкл.")
                                } else {
                                    tr!("Off", "Выкл.")
                                },
                                o.enabled[i],
                                move |s, cx| {
                                    s.config.highlighter.enabled[i] =
                                        !s.config.highlighter.enabled[i];
                                    s.save(cx)
                                },
                            )),
                    ),
            );
        }
        col()
            .flex_1()
            .gap_2()
            .child(
                row()
                    .flex_wrap()
                    .child(tool(
                        cx,
                        "back-to-record",
                        tr!("Back · Esc", "Назад · Esc"),
                        I::Undo2,
                        |s, cx| {
                            s.click_settings = false;
                            cx.notify()
                        },
                    ))
                    .child(title(label("MouseHighlighter")))
                    .child(div().flex_1())
                    .child(btn(
                        cx,
                        "reset-click",
                        tr!("Reset", "Сбросить"),
                        I::RotateCcw,
                        |s, cx| {
                            s.config.highlighter = Default::default();
                            s.save(cx)
                        },
                    ))
                    .child(primary(btn(
                        cx,
                        "click-run",
                        if self.highlights.on() {
                            tr!("Stop", "Стоп")
                        } else {
                            tr!("Start", "Включить")
                        },
                        if self.highlights.on() {
                            I::Square
                        } else {
                            I::Play
                        },
                        |s, cx| s.capture("MouseHighlighter", None, cx),
                    ))),
            )
            .child(muted(tr!(
                "Changes apply next time. Crosshairs appear on release.",
                "Изменения применятся при следующем запуске. Прицел виден при отпускании."
            )))
            .child(options.flex_1().id("click-options").overflow_y_scroll())
    }
}
