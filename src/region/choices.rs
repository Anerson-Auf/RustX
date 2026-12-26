use super::*;

const KEYS: [Finish; 7] = [
    Finish::Copy,
    Finish::Save,
    Finish::SaveAs,
    Finish::Pin,
    Finish::Ocr,
    Finish::ScanQr,
    Finish::Upload,
];

impl Selection {
    pub(super) fn choose_key(&mut self, stroke: &Keystroke, w: &mut Window, cx: &mut Cx) {
        let key = stroke.key.as_str();
        let action = match key {
            "escape" | "e" => {
                self.asking = false;
                cx.notify();
                return;
            }
            "s" if stroke.modifiers.control && stroke.modifiers.shift => Some(Finish::SaveAs),
            "s" if stroke.modifiers.control => Some(Finish::Save),
            "c" if stroke.modifiers.control => Some(Finish::Copy),
            _ => key
                .parse::<usize>()
                .ok()
                .and_then(|i| i.checked_sub(1))
                .and_then(|i| KEYS.get(i))
                .copied(),
        };
        if let Some(action) = action {
            self.finish(action, w)
        }
    }
    pub(super) fn choices(&self, cx: &Cx, scale: f32) -> Div {
        let d = self.desktop;
        let m = self.monitor;
        let area = self.scene.bounds();
        let mut menu = div()
            .flex()
            .flex_col()
            .gap_1()
            .p_2()
            .rounded_lg()
            .bg(rgb(0x16171b))
            .border_1()
            .border_color(rgb(0x34363e))
            .w(px(288.))
            .max_w_full()
            .text_color(rgb(0xf5f6fa))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .px_2()
                    .py_1()
                    .text_size(px(12.))
                    .text_color(rgb(0xb7bac4))
                    .child(tr_format!(
                        "Selection · {} × {} px",
                        "Выделение · {} × {} px",
                        area.w,
                        area.h
                    )),
            );
        for (i, (icon, label)) in [
            (I::Copy, tr!("Copy image", "Скопировать снимок")),
            (I::Save, tr!("Save locally", "Сохранить локально")),
            (I::FolderOpen, tr!("Save as…", "Сохранить как…")),
            (I::Pin, tr!("Pin to screen", "Закрепить на экране")),
            (I::ScanText, tr!("Copy text", "Скопировать текст")),
            (I::QrCode, tr!("Read QR", "Прочитать QR")),
            (
                I::CloudUpload,
                tr!("Save and upload", "Сохранить и отправить"),
            ),
            (I::Pen, tr!("Back to editor", "В редактор")),
        ]
        .into_iter()
        .enumerate()
        {
            let action = KEYS.get(i).copied();
            let key = if action.is_some() {
                (i + 1).to_string()
            } else {
                "Esc".to_string()
            };
            menu = menu.child(
                div()
                    .id(("result", i))
                    .aria_label(label)
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_size(px(14.))
                    .h(px(32.))
                    .px_2()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|b| b.bg(rgb(0x303138)))
                    .active(|b| b.opacity(0.7))
                    .when(action == Some(Finish::Upload), |b| {
                        b.text_color(rgb(0xff9a4f))
                    })
                    .child(Icon::new(icon).size(px(16.)))
                    .child(label)
                    .child(div().flex_1())
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(0xb7bac4))
                            .child(key),
                    )
                    .on_click(cx.listener(move |s, _, w, cx| {
                        if let Some(action) = action {
                            s.finish(action, w)
                        } else {
                            s.asking = false;
                            cx.notify()
                        }
                    })),
            )
        }
        div()
            .absolute()
            .size_full()
            .occlude()
            .bg(rgba(0x090a0d66))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, _, _, cx| {
                    s.asking = false;
                    cx.notify()
                }),
            )
            .child(
                div()
                    .absolute()
                    .left(px((m.x - d.x) as f32 / scale))
                    .top(px((m.y - d.y) as f32 / scale))
                    .w(px(m.w as f32 / scale))
                    .h(px(m.h as f32 / scale))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .id("after-capture")
                            .max_h_full()
                            .overflow_y_scroll()
                            .child(menu),
                    ),
            )
    }
}
