use super::*;
use component::input::{Textarea, TextareaState};

#[derive(Default)]
pub(crate) struct ResponseTest {
    pub(crate) input: Option<Entity<TextareaState>>,
    revision: u64,
    pub(crate) output: Option<Result<upload::Uploaded, String>>,
}

impl ResponseTest {
    pub(super) fn prepare(&mut self, w: &mut Window, cx: &mut Cx) {
        if self.input.is_none() {
            let input = cx.new(|cx| TextareaState::new(w, cx).rows(6));
            cx.subscribe(
                &input,
                |s, source, event: &component::input::InputEvent, cx| {
                    if matches!(event, component::input::InputEvent::Change)
                        && let Some(test) = &mut s.response_test
                        && test.input.as_ref() == Some(&source)
                    {
                        test.output = None;
                        test.revision += 1;
                        cx.notify();
                    }
                },
            )
            .detach();
            self.input = Some(input);
        }
    }

    pub(super) fn panel(&self, cx: &Cx) -> Div {
        let mut panel = col()
            .flex_1()
            .gap_2()
            .child(
                row()
                    .child(tool(
                        cx,
                        "exit-test",
                        tr!("Back to profile · Esc", "К профилю · Esc"),
                        I::Undo2,
                        |s, cx| {
                            s.response_test = None;
                            s.message("", cx)
                        },
                    ))
                    .child(title(tr!("Test response", "Проверка ответа")))
                    .child(div().flex_1())
                    .child(primary(btn(
                        cx,
                        "parse-response",
                        tr!("Parse", "Разобрать"),
                        I::Play,
                        |s, cx| s.parse_response(cx),
                    ))),
            )
            .child(muted(tr!(
                "Paste a sample HTTP response. Remove secrets first. No data is sent.",
                "Вставьте HTTP-ответ без секретных данных. Проверка без отправки."
            )));
        if let Some(input) = &self.input {
            panel = panel.child(
                div().flex_1().min_h_0().child(
                    Textarea::new(input)
                        .aria_label(tr!("Sample HTTP response", "Пример HTTP-ответа"))
                        .h_full(),
                ),
            );
        }
        let Some(result) = &self.output else {
            return panel;
        };
        let Ok(parsed) = result else {
            if let Err(message) = result {
                panel = panel.child(div().text_color(rgb(0xff9990)).child(message.clone()));
            }
            return panel;
        };
        let mut links = col()
            .flex_shrink_0()
            .rounded_md()
            .bg(rgb(PANEL))
            .px_2()
            .py_1();
        for (i, (name, icon, value)) in [
            (tr!("Link", "Ссылка"), I::Link2, Some(&parsed.url)),
            (
                tr!("Thumbnail", "Миниатюра"),
                I::Image,
                parsed.related.thumbnail.as_ref(),
            ),
            (
                tr!("Delete link", "Удаление"),
                I::KeyRound,
                parsed.related.deletion.as_ref(),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let Some(url) = value else { continue };
            let text = if i == 2 {
                tr!("Private", "Скрытая ссылка").to_owned()
            } else {
                url.clone()
            };
            let copy = url.clone();
            links = links.child(
                row()
                    .child(super::icon(icon).text_color(rgb(MUTED)))
                    .child(div().w(px(100.)).child(muted(name)))
                    .child(div().flex_1().min_w_0().truncate().child(text))
                    .child(tool(
                        cx,
                        ("sample-link", i),
                        tr!("Copy result", "Скопировать результат"),
                        I::Copy,
                        move |s, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()));
                            s.message(tr!("Copied", "Скопировано"), cx)
                        },
                    )),
            );
        }
        panel.child(links)
    }
}

impl Shell {
    pub(crate) fn parse_response(&mut self, cx: &mut Cx) {
        if self.busy {
            return;
        }
        let Some((_, ProfileFields::Json(draft))) = &self.draft else {
            return;
        };
        let Some(test) = self.response_test.as_mut() else {
            return;
        };
        let Some(input) = test.input.clone() else {
            return;
        };
        test.output = None;
        let revision = test.revision;
        let sample = input.read(cx).value();
        if sample.len() > 1_048_576 {
            self.fail(
                tr!("Response exceeds 1 MB", "Ответ сервера больше 1 МБ"),
                cx,
            );
            return;
        }
        let raw = draft.read(cx).value().to_string();
        self.run(
            tr!("Parsing locally…", "Проверяю локально…"),
            cx,
            move || {
                Ok(config::parse_profile(&raw)
                    .and_then(|p| upload::preview(&p, &sample))
                    .map_err(|e| e.to_string()))
            },
            move |s, result, cx| {
                if let Some(test) = &mut s.response_test
                    && test.input.as_ref() == Some(&input)
                    && test.revision == revision
                {
                    test.output = Some(result);
                    s.message(
                        tr!(
                            "Local test · No request sent",
                            "Локальная проверка · Данные не отправлялись"
                        ),
                        cx,
                    )
                }
            },
        );
    }
}
