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
    fn editable_tools(&self) -> region::ToolLayout {
        self.config.tool_layout.as_deref().map_or_else(
            || region::ToolLayout::default().editable(),
            region::ToolLayout::editable,
        )
    }
    fn edit_tools(
        &mut self,
        cx: &mut Cx,
        edit: impl FnOnce(&mut region::ToolLayout, usize) -> usize,
    ) {
        let Some(index) = self.guide_tool else { return };
        let mut layout = self.editable_tools();
        self.guide_tool = Some(edit(&mut layout, index));
        self.config.tool_layout = Some(std::sync::Arc::new(layout));
        self.config.guides.use_layout = Some(true);
        self.save(cx);
    }
    fn tool_order(&self, cx: &Cx, index: usize) -> Div {
        let layout = self.editable_tools();
        let mut icons = row().gap_1().flex_wrap();
        let buttons = layout.buttons().collect::<Vec<_>>();
        let (name, _, visible, group) = buttons[index];
        for (i, &(name, icon, shown, start)) in buttons.iter().enumerate() {
            let label = if shown {
                name.to_string()
            } else {
                tr_format!("{name} · Hidden", "{name} · Скрыто")
            };
            icons = icons.child(
                tool(cx, ("pick-toolbar-item", i), name, icon, move |s, cx| {
                    s.guide_tool = Some(i);
                    cx.notify()
                })
                .aria_label(label.clone())
                .tooltip(move |w, cx| Tooltip::new(label.clone()).build(w, cx))
                .when(i == index, |b| {
                    b.bg(rgb(0x3c271d))
                        .border_color(rgb(ORANGE))
                        .text_color(rgb(ORANGE))
                })
                .when(i != index && shown, |b| {
                    b.bg(rgb(PANEL)).text_color(rgb(TEXT))
                })
                .when(!shown, |b| {
                    b.child(
                        div()
                            .absolute()
                            .bottom(px(3.))
                            .w(px(20.))
                            .h(px(1.))
                            .bg(rgb(MUTED)),
                    )
                })
                .when(start && i > 0, |b| b.ml_2()),
            );
        }
        let mut controls = row()
            .gap_1()
            .flex_wrap()
            .child(title(name).text_size(px(14.)))
            .child(muted(layout.shortcuts(index)))
            .child(div().flex_1());
        if index > 0 {
            controls = controls.child(tool(
                cx,
                "item-earlier",
                tr!("Move earlier", "Сдвинуть влево"),
                I::ChevronLeft,
                |s, cx| {
                    s.edit_tools(cx, |layout, i| {
                        let previous = i.saturating_sub(1);
                        layout.swap(i, previous);
                        previous
                    })
                },
            ));
        }
        if index + 1 < buttons.len() {
            controls = controls.child(tool(
                cx,
                "item-later",
                tr!("Move later", "Сдвинуть вправо"),
                I::ChevronRight,
                |s, cx| {
                    s.edit_tools(cx, |layout, i| {
                        let next = (i + 1).min(layout.buttons().count() - 1);
                        layout.swap(i, next);
                        next
                    })
                },
            ));
        }
        controls = controls.child(btn(
            cx,
            "item-visibility",
            if visible {
                tr!("Hide", "Скрыть")
            } else {
                tr!("Show", "Показать")
            },
            if visible { I::EyeOff } else { I::Eye },
            |s, cx| {
                s.edit_tools(cx, |layout, i| {
                    layout.toggle_visible(i);
                    i
                })
            },
        ));
        if index > 0 {
            controls = controls.child(chip(
                cx,
                "item-group",
                tr!("New group", "Новая группа"),
                group,
                |s, cx| {
                    s.edit_tools(cx, |layout, i| {
                        layout.toggle_group(i);
                        i
                    })
                },
            ));
        }
        col().flex_shrink_0().gap_2().child(div().text_size(px(13.)).text_color(rgb(MUTED)).child(tr!(
            "Select a tool to change the default order. Press F5 during capture to reveal hidden tools.",
            "Выберите инструмент для настройки панели. F5 при захвате покажет скрытые кнопки."
        ))).child(icons).child(controls)
    }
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
        if let Some(i) = self.guide_tool {
            body = col().gap_1().child(self.tool_order(cx, i));
            setting!(tr!("Compact toolbar", "Компактная панель"), compact, false);
            if g.toolbar_position.is_some_and(|p| p != (0, 0)) {
                setting!(
                    tr!("Use ShareX position", "Позиция из ShareX"),
                    use_position,
                    true
                );
            }
            setting!(
                tr!("Custom button size", "Размер кнопок вручную"),
                custom_size,
                false
            );
            if g.custom_size == Some(true) {
                body = body.child(control(
                    cx,
                    tr!("Button size", "Размер кнопок"),
                    format!("{} px", g.tool_size()),
                    |g, d| g.button_size = Some((g.tool_size() + 4 * d).clamp(16, 96)),
                ));
            }
            let mut layouts = self.config.tool_layout.iter().chain(
                self.config
                    .keys
                    .iter()
                    .filter_map(|k| k.workflow.tool_layout.as_ref()),
            );
            if layouts.clone().any(|l| !l.is_empty()) {
                setting!(tr!("Custom layout", "Своя раскладка"), use_layout, true);
                if g.use_layout != Some(false) && layouts.any(|l| l.has_keys()) {
                    setting!(
                        tr!("ShareX tool keys · F6", "Клавиши ShareX · F6"),
                        tool_keys,
                        false
                    );
                    body=body.child(div().text_size(px(13.)).text_color(rgb(MUTED)).child(tr!(
                    "Imported keys can replace actions like V for video. F6 switches back for this capture.",
                    "Клавиши из профиля могут заменить V и другие команды. F6 вернёт их для текущего снимка."
                )));
                }
            }
        }
        let content = if self.guide_tool.is_some() {
            body
        } else if let Some(i) = self.guide_button {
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
                                self.guide_button.is_none() && self.guide_tool.is_none(),
                                |s, cx| {
                                    s.guide_button = None;
                                    s.guide_tool = None;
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
                                    s.guide_tool = None;
                                    cx.notify()
                                },
                            ))
                            .child(chip(
                                cx,
                                "guide-tools",
                                tr!("Toolbar", "Панель"),
                                self.guide_tool.is_some(),
                                |s, cx| {
                                    s.guide_button = None;
                                    s.guide_tool.get_or_insert(0);
                                    cx.notify()
                                },
                            )),
                    ),
            )
            .child(content.flex_1().id("guide-settings").overflow_y_scroll())
    }
}
