use super::*;
use region::Guides;
fn control(cx: &Cx, label: &'static str, value: String, adjust: fn(&mut Guides, i32)) -> Div {
    let mut bar = row().gap_1();
    for (delta, glyph) in [(-1, I::Minus), (1, I::Plus)] {
        if delta == 1 {
            bar = bar.child(div().w(px(62.)).text_center().child(value.clone()))
        }
        let action = format!("{label} {}", if delta == 1 { "+" } else { "−" });
        bar = bar.child(
            button(cx, action.clone(), action.clone(), move |s, cx| {
                adjust(&mut s.config.guides, delta);
                s.save(cx)
            })
            .child(icon(glyph))
            .bg(rgb(PANEL))
            .tooltip(move |w, cx| Tooltip::new(action.clone()).build(w, cx)),
        );
    }
    line().flex_wrap().child(label).child(bar)
}
impl Shell {
    fn mouse_options(&self, cx: &Cx, index: usize, narrow: bool) -> Div {
        let guides = self.config.guides;
        let labels = [
            tr!("Right", "Правая"),
            tr!("Middle", "Средняя"),
            tr!("Back · X1", "Назад · X1"),
            tr!("Forward · X2", "Вперёд · X2"),
        ];
        let defaults = [
            tr!("Cancel", "Отмена"),
            tr!("Pan", "Сдвиг"),
            tr!("Disabled", "Отключено"),
            tr!("Disabled", "Отключено"),
        ];
        let mut buttons =
            col()
                .gap_1()
                .flex_shrink_0()
                .w(if narrow { relative(1.) } else { relative(0.43) });
        for (i, label) in labels.into_iter().enumerate() {
            let value = guides.click(i).map_or(defaults[i], region::Click::label);
            buttons = buttons.child(
                button(
                    cx,
                    ("mouse-button", i),
                    format!("{label} · {value}"),
                    move |s, cx| {
                        s.guide_button = Some(i);
                        cx.notify()
                    },
                )
                .h(px(38.))
                .justify_between()
                .text_color(rgb(TEXT))
                .when(i == index, |b| {
                    b.bg(rgb(0x3c271d)).text_color(rgb(0xffac70))
                })
                .child(label)
                .child(
                    row()
                        .child(value)
                        .when(i == index, |b| b.child(icon(I::ChevronRight))),
                ),
            );
        }
        let mut actions = row().flex_wrap().gap_1();
        let current = guides.click(index).or(match index {
            0 => Some(region::Click::CancelCapture),
            1 => None,
            _ => Some(region::Click::None),
        });
        for (i, action) in (index == 1)
            .then_some(None)
            .into_iter()
            .chain(region::Click::ALL.map(Some))
            .enumerate()
        {
            let name = action.map_or_else(
                || tr_format!("Default · {}", "По умолчанию · {}", defaults[index]),
                |a| a.label().to_string(),
            );
            actions = actions.child(chip(
                cx,
                ("mouse-action", i),
                name,
                current == action,
                move |s, cx| {
                    s.config.guides.buttons[index] = action;
                    s.save(cx)
                },
            ));
        }
        let mut wheel = row().flex_wrap().gap_1();
        for (i, (value, label)) in [
            (None, tr!("Canvas zoom", "Масштаб холста")),
            (Some(false), tr!("Lens size", "Размер лупы")),
            (Some(true), tr!("Lens zoom", "Масштаб лупы")),
        ]
        .into_iter()
        .enumerate()
        {
            wheel = wheel.child(chip(
                cx,
                ("lens-wheel", i),
                label,
                guides.wheel_zoom == value,
                move |s, cx| {
                    s.config.guides.wheel_zoom = value;
                    s.save(cx)
                },
            ));
        }
        let tip = match guides.wheel_zoom {
            None => tr!(
                "Ctrl + wheel changes the lens size. Hold Shift as well to zoom the lens.",
                "Ctrl + колесо меняет размер лупы. Добавьте Shift для изменения масштаба лупы."
            ),
            Some(false) => tr!(
                "Ctrl + wheel zooms the lens.",
                "Ctrl + колесо меняет масштаб лупы."
            ),
            Some(true) => tr!(
                "Ctrl + wheel changes the lens size.",
                "Ctrl + колесо меняет размер лупы."
            ),
        };
        col()
            .flex_shrink_0()
            .gap_3()
            .child(div().text_size(px(13.)).text_color(rgb(MUTED)).child(tr!(
                "Select a button to change its action during region capture.",
                "Выберите кнопку, чтобы изменить её действие при захвате области."
            )))
            .child(
                div()
                    .flex()
                    .when(narrow, |b| b.flex_col())
                    .gap_3()
                    .items_start()
                    .child(buttons)
                    .child(actions.when(!narrow, |a| a.flex_1())),
            )
            .child(
                col()
                    .gap_1()
                    .pt_2()
                    .border_t_1()
                    .border_color(rgb(LINE))
                    .child(title(tr!(
                        "Wheel with magnifier",
                        "Колесо при включённой лупе"
                    )))
                    .child(wheel)
                    .child(div().text_size(px(13.)).text_color(rgb(MUTED)).child(tip)),
            )
    }
    pub(super) fn guide_settings_view(&self, cx: &Cx, narrow: bool) -> Div {
        let g = self.config.guides;
        let group = |name: &'static str| {
            col()
                .flex_shrink_0()
                .gap_1()
                .child(title(name).text_size(px(14.)).text_color(rgb(MUTED)))
        };
        let mut body = group(tr!("Pointer", "Указатель"));
        macro_rules! setting {
            ($name:expr,$field:ident,$default:expr) => {
                body = body.child(toggle(cx, $name, g.$field.unwrap_or($default), |c| {
                    c.guides.$field = Some(!c.guides.$field.unwrap_or($default))
                }));
            };
        }
        setting!(tr!("Magnifier · F3", "Лупа · F3"), magnifier, true);
        if g.lens() {
            body = body
                .child(control(
                    cx,
                    tr!("Diameter", "Диаметр"),
                    format!("{} px", g.side()),
                    |g, d| g.size = Some((g.side() + 10 * d).clamp(50, 500)),
                ))
                .child(control(
                    cx,
                    tr!("Pixels across", "Пикселей по ширине"),
                    format!("{}", g.count()),
                    |g, d| g.cells = Some((g.count() + 2 * d).clamp(3, 35)),
                ));
            setting!(tr!("Square magnifier", "Квадратная лупа"), square, false);
            setting!(
                tr!("Highlight center pixel", "Подсвечивать центр"),
                center,
                true
            );
        }
        setting!(
            tr!("Coordinates and color", "Координаты и цвет"),
            info,
            true
        );
        if g.info.unwrap_or(true) {
            setting!(
                tr!("ShareX pixel format", "Формат пикселя ShareX"),
                custom_info,
                false
            );
        }
        let lens = body;
        body = group(tr!("Selection", "Выделение"));
        setting!(
            tr!("Screen crosshair · F4", "Перекрестие · F4"),
            crosshair,
            false
        );
        body = body.child(control(
            cx,
            tr!("Dim outside selection", "Затемнение вокруг"),
            format!("{}%", g.dim_percent()),
            |g, d| g.dim = Some((g.dim_percent() + 5 * d).clamp(0, 100)),
        ));
        setting!(
            tr!("Dim before drawing", "Затемнять до выделения"),
            dim_all,
            false
        );
        setting!(
            tr!(
                "Capture only the active monitor",
                "Захватывать только активный монитор"
            ),
            monitor_only,
            false
        );
        setting!(
            tr!("Select multiple regions", "Выделять несколько областей"),
            multi,
            false
        );
        if g.multiple() {
            body = body.child(div().text_size(px(13.)).text_color(rgb(MUTED)).child(tr!(
                "Each drag adds a region. Press Enter to finish.",
                "Каждое выделение добавляет область. Завершите через Enter."
            )))
        }
        let content = if let Some(i) = self.guide_button {
            self.mouse_options(cx, i, narrow)
        } else if narrow {
            col().gap_4().child(lens).child(body)
        } else {
            div()
                .flex()
                .gap_6()
                .items_start()
                .min_h_0()
                .child(lens.flex_1())
                .child(body.flex_1())
        };
        col()
            .flex_1()
            .gap_2()
            .child(
                row()
                    .child(tool(
                        cx,
                        "guides-back",
                        tr!("Back · Esc", "Назад · Esc"),
                        I::Undo2,
                        |s, cx| {
                            s.guide_settings = false;
                            s.message("", cx)
                        },
                    ))
                    .flex_wrap()
                    .child(title(tr!("Region capture", "Захват области")))
                    .child(div().flex_1())
                    .child(
                        row()
                            .child(chip(
                                cx,
                                "guide-general",
                                tr!("Guides", "Ориентиры"),
                                self.guide_button.is_none(),
                                |s, cx| {
                                    s.guide_button = None;
                                    cx.notify()
                                },
                            ))
                            .child(chip(
                                cx,
                                "guide-mouse",
                                tr!("Mouse", "Мышь"),
                                self.guide_button.is_some(),
                                |s, cx| {
                                    s.guide_button.get_or_insert(0);
                                    cx.notify()
                                },
                            )),
                    ),
            )
            .child(content.flex_1().id("guide-settings").overflow_y_scroll())
    }
}
