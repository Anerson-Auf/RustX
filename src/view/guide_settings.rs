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
        let content = if narrow {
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
                    .child(title(tr!("Region capture", "Захват области"))),
            )
            .child(content.flex_1().id("guide-settings").overflow_y_scroll())
    }
}
