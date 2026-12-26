use super::*;
use crate::transfer::{Content, Review};

const CHUNK: usize = 4096;

fn slice(text: &str, offset: usize) -> &str {
    let start = text.floor_char_boundary(offset);
    let end = text.floor_char_boundary(offset + CHUNK);
    &text[start..end]
}

impl Review {
    pub(super) fn view(&self, cx: &Cx) -> Div {
        let mut top = row()
            .child(title(tr!("Review clipboard", "Проверка буфера")))
            .child(div().flex_1());
        let preview = match &self.content {
            Content::Picture {
                preview,
                width,
                height,
                png,
            } => {
                let kb = png.len().div_ceil(1024);
                top = top.child(muted(tr_format!(
                    "{width} × {height} · PNG · {kb} KB",
                    "{width} × {height} · PNG · {kb} КБ"
                )));
                col().size_full().child(
                    img(preview.clone())
                        .size_full()
                        .object_fit(ObjectFit::Contain),
                )
            }
            Content::File(path) => {
                top = top.child(muted(tr!("File", "Файл")));
                col()
                    .gap_3()
                    .items_center()
                    .justify_center()
                    .size_full()
                    .child(icon(I::FileUp))
                    .child(
                        div()
                            .w_full()
                            .text_center()
                            .child(path.display().to_string()),
                    )
            }
            Content::Text(value) | Content::Link(value) => {
                let text = slice(value, self.offset);
                if value.len() > CHUNK {
                    let current = self.offset / CHUNK + 1;
                    let count = value.len().div_ceil(CHUNK);
                    top = top
                        .when(self.offset > 0, |r| {
                            r.child(btn(
                                cx,
                                "clip-prev",
                                tr!("Previous", "Назад"),
                                I::ChevronUp,
                                |s, cx| {
                                    if let Some(review) = &mut s.review {
                                        review.offset = review.offset.saturating_sub(CHUNK);
                                        cx.notify()
                                    }
                                },
                            ))
                        })
                        .child(muted(format!("{current} / {count}")))
                        .when(current < count, |r| {
                            r.child(btn(
                                cx,
                                "clip-next",
                                tr!("Next", "Далее"),
                                I::ArrowDown,
                                |s, cx| {
                                    if let Some(review) = &mut s.review {
                                        review.offset += CHUNK;
                                        cx.notify()
                                    }
                                },
                            ))
                        });
                }
                col().w_full().child(div().w_full().child(text.to_owned()))
            }
        };
        let panel = col()
            .flex_1()
            .min_h_0()
            .bg(rgb(PANEL))
            .rounded(px(7.))
            .p_3()
            .overflow_hidden()
            .child(
                col()
                    .id(("clipboard-scroll", self.offset))
                    .size_full()
                    .overflow_y_scroll()
                    .child(preview.flex_shrink_0()),
            );
        let mut controls = row()
            .child(btn(
                cx,
                "cancel-clipboard",
                tr!("Cancel", "Отмена"),
                I::X,
                |s, cx| {
                    s.clear_review(cx);
                    s.message(tr!("Upload cancelled", "Отправка отменена"), cx)
                },
            ))
            .child(div().flex_1());
        let kind = self.content.route(&self.plan).0;
        if self.plan.profiles.iter().any(|p| p.supports(kind)) {
            let label = self
                .profile
                .as_ref()
                .map(|p| format!("{}  ·  {}", p.host(), p.name()))
                .unwrap_or_else(|| tr!("Choose server", "Выберите сервер").into());
            controls = controls.child(
                button(cx, "clip-server", label.clone(), |s, cx| {
                    if let Some(r) = &mut s.review {
                        r.next();
                        cx.notify()
                    }
                })
                .max_w(px(280.))
                .child(icon(I::Server))
                .child(div().truncate().child(label.clone()))
                .tooltip(move |w, cx| Tooltip::new(label.clone()).build(w, cx))
                .child(icon(I::RefreshCw)),
            );
            if self.profile.is_some() {
                let action = if kind == "shorten" {
                    tr!("Shorten", "Сократить")
                } else {
                    tr!("Upload", "Отправить")
                };
                controls = controls.child(primary(btn(
                    cx,
                    "send-clipboard",
                    action,
                    I::CloudUpload,
                    |s, cx| s.send_review(cx),
                )));
            }
        } else {
            controls = controls.child(btn(
                cx,
                "configure-clipboard",
                tr!("Set up server", "Настроить сервер"),
                I::Server,
                |s, cx| {
                    s.clear_review(cx);
                    s.page = Page::Servers;
                    s.message("", cx)
                },
            ));
        }
        col()
            .flex_1()
            .gap_2()
            .child(top)
            .child(panel)
            .child(controls)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn text_pages_are_utf8_safe_and_lossless() {
        let text = "a🚀б".repeat(3000);
        let rebuilt = (0..text.len())
            .step_by(super::CHUNK)
            .map(|offset| super::slice(&text, offset))
            .collect::<String>();
        assert_eq!(text, rebuilt);
    }
}
