use super::*;
use crate::upload::{Dialog, Question, Session};
use component::input::{Textarea, TextareaState};

pub(crate) struct Prompt {
    question: Question,
    input: Option<Entity<TextareaState>>,
    host: String,
}

impl Shell {
    pub(crate) fn upload_session(&self, profile: &config::Profile, cx: &mut Cx) -> Session {
        let (sender, receiver) = async_channel::bounded::<Question>(1);
        let host = profile.host();
        cx.spawn(async move |weak, cx| {
            while let Ok(question) = receiver.recv().await {
                if weak
                    .update(cx, |s, cx| {
                        if s.batch.as_ref().is_some_and(|q| q.active && q.stopping) {
                            return;
                        }
                        s.prompt = Some(Prompt {
                            question,
                            input: None,
                            host: host.clone(),
                        });
                        native::show(s.window);
                        cx.notify()
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        Session {
            questions: Some(sender),
        }
    }

    pub(super) fn answer(&mut self, choice: Option<usize>, cx: &mut Cx) {
        let Some(prompt) = self.prompt.take() else {
            return;
        };
        let answer = if prompt.question.dialog == Dialog::Output {
            Some(String::new())
        } else if let Some(i) = choice {
            prompt.question.args.get(i).cloned()
        } else {
            prompt
                .input
                .as_ref()
                .map(|state| state.read(cx).value().to_string())
        };
        if let Some(value) = answer {
            let _ = prompt.question.reply.try_send(value);
        }
        cx.notify();
    }
}

impl Prompt {
    pub(super) fn panel(&mut self, w: &mut Window, cx: &mut Cx) -> Div {
        let output = self.question.dialog == Dialog::Output;
        let mut panel = col()
            .flex_1()
            .gap_2()
            .child(
                row()
                    .child(title(if output {
                        tr!("Uploader message", "Сообщение профиля")
                    } else {
                        tr!("Uploader prompt", "Запрос профиля")
                    }))
                    .child(div().flex_1().truncate().child(self.host.clone()))
                    .child(btn(
                        cx,
                        "cancel-prompt",
                        tr!("Cancel", "Отмена"),
                        I::X,
                        |s, cx| {
                            s.cancel_prompt(cx);
                            cx.notify();
                        },
                    )),
            )
            .child(muted(if output {
                if self.question.after_send {
                    tr!(
                        "Already sent · Continue to finish reading the response",
                        "Уже отправлено · Продолжить обработку ответа"
                    )
                } else {
                    tr!(
                        "Before upload · Continue to send or cancel to stop",
                        "До отправки · Продолжите для отправки или отмените"
                    )
                }
            } else if self.question.after_send {
                tr!(
                    "Already sent · This choice formats the returned link",
                    "Уже отправлено · Выбор влияет на полученную ссылку"
                )
            } else {
                tr!(
                    "This value goes to the server. Do not enter passwords.",
                    "Значение уйдёт на сервер. Не вводите пароли."
                )
            }));
        if output {
            let args = &self.question.args;
            let message = args.last().cloned().unwrap_or_default();
            if args.len() == 2 && !args[0].is_empty() {
                panel = panel.child(title(args[0].clone()).truncate());
            }
            panel = panel
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .id("output-box")
                        .bg(rgb(PANEL))
                        .rounded_md()
                        .p_3()
                        .overflow_y_scroll()
                        .child(message.clone()),
                )
                .child(
                    row()
                        .child(btn(
                            cx,
                            "output-copy",
                            tr!("Copy message", "Скопировать сообщение"),
                            I::Copy,
                            move |s, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(message.clone()));
                                s.message(tr!("Message copied", "Сообщение скопировано"), cx);
                            },
                        ))
                        .child(div().flex_1())
                        .child(primary(btn(
                            cx,
                            "output-ok",
                            tr!("Continue", "Продолжить"),
                            I::Check,
                            |s, cx| s.answer(None, cx),
                        ))),
                );
        } else if self.question.dialog == Dialog::Select {
            let mut list = col()
                .flex_1()
                .id("upload-options")
                .gap_1()
                .overflow_y_scroll();
            for (i, value) in self.question.args.iter().enumerate() {
                let label = if value.is_empty() {
                    tr!("Empty", "Пусто").to_string()
                } else {
                    value.clone()
                };
                list = list.child(
                    button(cx, ("upload-choice", i), label.clone(), move |s, cx| {
                        s.answer(Some(i), cx)
                    })
                    .bg(rgb(PANEL))
                    .justify_start()
                    .child(div().truncate().child(label.clone()))
                    .tooltip(move |w, cx| Tooltip::new(label.clone()).build(w, cx)),
                );
            }
            panel = panel.child(list);
        } else {
            let name = self
                .question
                .args
                .first()
                .filter(|s| !s.is_empty())
                .map(String::as_str)
                .unwrap_or(tr!("Value", "Значение"))
                .to_string();
            let input = self.input.get_or_insert_with(|| {
                let value = self.question.args.get(1).cloned().unwrap_or_default();
                cx.new(|cx| TextareaState::new(w, cx).rows(2).default_value(value))
            });
            panel = panel
                .child(div().truncate().child(name.clone()))
                .child(
                    div()
                        .h(px(78.))
                        .child(Textarea::new(&*input).aria_label(name).h_full()),
                )
                .child(row().child(primary(btn(
                    cx,
                    "answer-prompt",
                    tr!("Continue", "Продолжить"),
                    I::Check,
                    |s, cx| s.answer(None, cx),
                ))));
        }
        panel
    }
    #[cfg(feature = "visual-tests")]
    pub(crate) fn demo(name: &str) -> Self {
        let select = name == "options";
        let output = name == "output-box";
        let (reply, _) = std::sync::mpsc::sync_channel(1);
        Self {
            host: "https://upload.example.org".into(),
            input: None,
            question: Question {
                reply,
                dialog: if output {
                    Dialog::Output
                } else if select {
                    Dialog::Select
                } else {
                    Dialog::Input
                },
                after_send: select || output,
                args: if output {
                    vec![
                        tr!("File received", "Файл получен").into(),
                        tr!(
                            "The upload will expire in 24 hours.",
                            "Загрузка будет удалена через 24 часа."
                        )
                        .into(),
                    ]
                } else if select {
                    vec![
                        "cdn.example.org".into(),
                        "i.example.org".into(),
                        "images.example.org".into(),
                        "long.example.org/".repeat(12),
                    ]
                } else {
                    vec![tr!("Folder", "Папка").into(), "screenshots".into()]
                },
            },
        }
    }
}
impl Shell {
    pub(crate) fn cancel_prompt(&mut self, cx: &mut Cx) {
        if self.batch.as_ref().is_some_and(|q| q.active) {
            self.stop_batch(cx)
        }
        self.prompt = None;
    }
}
