use super::*;
use crate::transfer::{Content, Review};
use component::input::{Input, InputState, Textarea, TextareaState};
use std::{io::Write, path::Path};

const LIMIT: usize = 8 << 20;

struct Fields {
    text: Entity<TextareaState>,
    name: Entity<InputState>,
}

pub struct Draft {
    format: Option<crate::indexer::Format>,
    review: Review,
    fields: Option<Fields>,
    counts: (usize, usize),
    changed: bool,
    confirm: bool,
}

fn checked_name(value: &str) -> anyhow::Result<Option<String>> {
    let value = value.trim();
    if value.is_empty() {
        return Ok(None);
    }
    anyhow::ensure!(
        crate::file_rules::valid(value),
        tr!(
            "Enter a filename without a path",
            "Укажите имя файла без пути"
        )
    );
    Ok(Some(value.into()))
}
fn save_copy(
    cfg: &Config,
    text: &str,
    format: Option<crate::indexer::Format>,
) -> anyhow::Result<PathBuf> {
    let output = media::output(cfg, format.map_or("txt", |f| f.extension()), None)?;
    let mut tmp = tempfile::NamedTempFile::new_in(&cfg.folder)?;
    tmp.write_all(text.as_bytes())?;
    tmp.as_file().sync_all()?;
    tmp.persist_noclobber(&output)?;
    Ok(output)
}
fn counts(text: &str) -> (usize, usize) {
    (text.chars().count(), text.len())
}
impl Draft {
    pub(super) fn listing(index: crate::indexer::Listing, plan: Arc<Config>) -> Self {
        let mut draft = Self::new(Review::new(Content::Text(index.text), plan));
        draft.format = Some(index.format);
        draft
    }
    fn new(review: Review) -> Self {
        Self {
            format: None,
            review,
            fields: None,
            counts: (0, 0),
            changed: false,
            confirm: false,
        }
    }
    pub(super) fn prepare(&mut self, w: &mut Window, cx: &mut Cx) {
        if self.fields.is_some() {
            return;
        }
        let Content::Text(value) = &mut self.review.content else {
            return;
        };
        self.counts = counts(value);
        let seed = std::mem::take(value);
        let text = cx.new(|cx| TextareaState::new(w, cx).rows(10).default_value(seed));
        let name = cx.new(|cx| {
            InputState::new(w, cx)
                .default_value(
                    self.format
                        .map(|f| format!("index.{}", f.extension()))
                        .unwrap_or_default(),
                )
                .placeholder(tr!("Optional · notes.md", "Необязательно · notes.md"))
        });
        cx.subscribe(
            &text,
            |s, field, event: &component::input::InputEvent, cx| {
                if matches!(event, component::input::InputEvent::Change)
                    && let Some(t) = &mut s.text_draft
                    && t.fields.as_ref().is_some_and(|f| f.text == field)
                {
                    t.counts = counts(&field.read(cx).value());
                    t.changed = true;
                    t.confirm = false;
                    cx.notify();
                }
            },
        )
        .detach();
        cx.subscribe(
            &name,
            |s, field, event: &component::input::InputEvent, cx| {
                if matches!(event, component::input::InputEvent::Change)
                    && let Some(t) = &mut s.text_draft
                    && t.fields.as_ref().is_some_and(|f| f.name == field)
                {
                    t.changed = true;
                    t.confirm = false;
                    cx.notify();
                }
            },
        )
        .detach();
        text.update(cx, |state, cx| {
            state.focus(w, cx);
            state.select_all(w, cx);
        });
        self.fields = Some(Fields { text, name });
    }
    pub(super) fn header(&self, cx: &Cx) -> Div {
        row()
            .px_3()
            .py_2()
            .child(tool(
                cx,
                "text-back",
                tr!("Back · Esc", "Назад · Esc"),
                I::Undo2,
                |s, cx| s.leave_text(cx),
            ))
            .child(title(if self.format.is_some() {
                label("IndexFolder")
            } else {
                label("UploadText")
            }))
            .child(div().flex_1())
            .child(muted(tr_format!(
                "{} characters · {} bytes",
                "Символов {} · Байт {}",
                self.counts.0,
                self.counts.1
            )))
    }
    pub(super) fn panel(&self, busy: bool, cx: &Cx) -> Div {
        let Some(fields) = &self.fields else {
            return col();
        };
        let mut panel = col().gap_2().flex_1();
        if busy {
            return panel.child(muted(tr!("Sending the reviewed text…", "Отправляю текст…")));
        }
        let name_label = tr!("Remote filename", "Имя на сервере");
        let override_name = self.review.plan.files.rename == Some(true);
        if override_name {
            panel = panel.child(muted(tr!(
                "The shortcut's naming rules set the remote filename.",
                "Имя файла задают правила переименования."
            )));
        } else {
            panel = panel.child(
                row().child(muted(name_label)).child(
                    div()
                        .flex_1()
                        .max_w(px(280.))
                        .child(Input::new(&fields.name).aria_label(name_label)),
                ),
            );
        }
        panel = panel.child(
            div().flex_1().min_h_0().child(
                Textarea::new(&fields.text)
                    .aria_label(tr!("Text to upload", "Текст для отправки"))
                    .h_full(),
            ),
        );
        let mut footer = row().gap_1().flex_wrap();
        if self.confirm {
            footer = footer
                .child(tr!("Discard edits?", "Сбросить правки?"))
                .child(div().flex_1())
                .child(btn(
                    cx,
                    "keep-text",
                    tr!("Keep editing", "Продолжить"),
                    I::Undo2,
                    |s, cx| s.leave_text(cx),
                ))
                .child(
                    btn(
                        cx,
                        "drop-text",
                        tr!("Discard", "Сбросить"),
                        I::Trash,
                        |s, cx| {
                            s.text_draft = None;
                            s.message("", cx)
                        },
                    )
                    .text_color(rgb(0xff8888)),
                );
        } else {
            footer = footer
                .child(btn(
                    cx,
                    "save-text",
                    format!(
                        "{} .{}",
                        tr!("Save", "Сохранить"),
                        self.format.map_or("txt", |f| f.extension())
                    ),
                    I::Download,
                    |s, cx| s.submit_text(true, cx),
                ))
                .child(tool(
                    cx,
                    "copy-draft",
                    tr!("Copy all text", "Копировать весь текст"),
                    I::Copy,
                    |s, cx| {
                        if let Some(fields) = s.text_draft.as_ref().and_then(|d| d.fields.as_ref())
                        {
                            let text = fields.text.read(cx).value().to_string();
                            cx.write_to_clipboard(ClipboardItem::new_string(text));
                            s.message(tr!("Text copied", "Текст скопирован"), cx)
                        }
                    },
                ))
                .child(div().flex_1());
            if self.review.plan.profiles.iter().any(|p| p.supports("text")) {
                let target = self
                    .review
                    .profile
                    .as_ref()
                    .map(|p| format!("{} · {}", p.host(), p.name()))
                    .unwrap_or_else(|| tr!("Choose server", "Выберите сервер").into());
                footer = footer.child(
                    button(cx, "text-destination", target.clone(), |s, cx| {
                        if let Some(draft) = &mut s.text_draft {
                            draft.review.next();
                            cx.notify();
                        }
                    })
                    .max_w(px(242.))
                    .child(icon(I::Server))
                    .child(div().truncate().child(target.clone()))
                    .tooltip(move |w, cx| Tooltip::new(target.clone()).build(w, cx))
                    .child(icon(I::RefreshCw)),
                );
                if self.review.profile.is_some() && self.counts.1 > 0 && self.counts.1 <= LIMIT {
                    footer = footer.child(primary(btn(
                        cx,
                        "send-text-draft",
                        tr!("Upload", "Отправить"),
                        I::CloudUpload,
                        |s, cx| s.submit_text(false, cx),
                    )));
                }
            } else {
                footer = footer.child(muted(tr!(
                    "No text server · add one in Servers",
                    "Нет сервера для текста · раздел «Серверы»"
                )));
            }
        }
        panel.child(footer)
    }
    pub(super) fn hint(&self) -> &'static str {
        if self.confirm {
            tr!(
                "Keep editing to return to the draft",
                "Нажмите «Продолжить», чтобы вернуться к тексту"
            )
        } else if self.counts.1 > LIMIT {
            tr!("Text exceeds 8 MB", "Текст больше 8 МБ")
        } else {
            tr!(
                "Ctrl + Enter to upload · Ctrl + S to save a local copy",
                "Ctrl + Enter для отправки · Ctrl + S для сохранения на диске"
            )
        }
    }
}

impl Shell {
    pub(crate) fn open_text(&mut self, plan: Arc<Config>, cx: &mut Cx) {
        if cfg!(feature = "visual-tests") {
            return;
        }
        native::show(self.window);
        let seed = cx
            .read_from_clipboard()
            .and_then(|item| {
                item.entries.into_iter().find_map(|entry| {
                    if let ClipboardEntry::String(s) = entry {
                        Some(s.into_text())
                    } else {
                        None
                    }
                })
            })
            .filter(|text| {
                text.len() > LIMIT || !crate::hosted::PasteHost::contains_private_link(text)
            })
            .unwrap_or_default();
        let too_large = seed.len() > LIMIT;
        self.clear_review(cx);
        self.text_draft = Some(Draft::new(Review::new(
            Content::Text(if too_large { String::new() } else { seed }),
            plan,
        )));
        if too_large {
            self.fail(
                tr!(
                    "Clipboard exceeds 8 MB. Paste a smaller fragment.",
                    "В буфере больше 8 МБ. Вставьте фрагмент."
                ),
                cx,
            )
        } else {
            self.message("", cx)
        }
    }
    pub(super) fn edit_text(&mut self, cx: &mut Cx) {
        if self.busy {
            return;
        }
        if self
            .review
            .as_ref()
            .is_some_and(|r| matches!(r.content, Content::Text(_)))
        {
            self.text_draft = Some(Draft::new(self.review.take().unwrap()));
            self.message("", cx)
        }
    }
    pub(crate) fn leave_text(&mut self, cx: &mut Cx) {
        if self.busy {
            return;
        }
        if let Some(t) = &mut self.text_draft
            && t.changed
        {
            t.confirm = !t.confirm;
        } else {
            self.text_draft = None;
        }
        self.message("", cx)
    }
    pub(super) fn submit_text(&mut self, local: bool, cx: &mut Cx) {
        if self.busy {
            return;
        }
        let Some(t) = &self.text_draft else { return };
        let Some(fields) = &t.fields else { return };
        if t.confirm {
            return;
        }
        let content = fields.text.read(cx).value();
        if content.len() > LIMIT || content.trim().is_empty() {
            return self.fail(tr!("Enter text up to 8 MB", "Введите текст до 8 МБ"), cx);
        }
        let plan = t.review.plan.clone();
        let format = t.format;
        if local {
            return self.run(
                tr!("Saving text…", "Сохраняю текст…"),
                cx,
                move || save_copy(&plan, &content, format),
                |s, file, cx| {
                    s.text_draft = None;
                    cx.reveal_path(&file);
                    s.message(tr!("Text saved locally", "Текст сохранён на диске"), cx)
                },
            );
        }
        let Some(profile) = t
            .review
            .profile
            .as_ref()
            .filter(|p| {
                p.supports("text") && self.config.profiles.iter().any(|item| Arc::ptr_eq(item, p))
            })
            .cloned()
        else {
            return self.fail(
                tr!(
                    "Choose an available text server",
                    "Выберите доступный сервер для текста"
                ),
                cx,
            );
        };
        let name = match checked_name(&fields.name.read(cx).value()) {
            Ok(name) => name,
            Err(e) => return self.fail(e, cx),
        };
        let remote = plan
            .files
            .remote(Path::new(name.as_deref().unwrap_or("text.txt")))
            .or(name);
        let task = links::Pending::new(plan, None);
        let session = self.upload_session(&profile, cx);
        self.run(
            tr!("Sending text…", "Отправляю текст…"),
            cx,
            move || session.send(&profile, upload::Source::Text(&content, remote.as_deref())),
            |s, out, cx| {
                s.text_draft = None;
                s.uploaded(out, task, cx)
            },
        )
    }
}

#[cfg(feature = "visual-tests")]
impl Draft {
    pub(super) fn check_index(&self, cx: &Cx) {
        let fields = self.fields.as_ref().unwrap();
        assert_eq!(fields.name.read(cx).value().as_ref(), "index.json");
        let body = fields.text.read(cx).value();
        let json: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(json["Folders"][0]["Files"][0]["Name"], "notes.txt");
        assert!(!body.contains("file contents"));
    }
    pub(crate) fn demo(plan: Arc<Config>, confirm: bool) -> Self {
        let mut d=Self::new(Review::new(Content::Text("Build notes\n\n- Windows x64\n- English and Russian\n- GIF and MP4 export\n\nDraft for review.".into()),plan));
        d.changed = confirm;
        d.confirm = confirm;
        d
    }
    pub(crate) fn exercise(&mut self, w: &mut Window, cx: &mut Cx) {
        let fields = self.fields.as_ref().unwrap();
        assert!(self.counts.0 > 60);
        fields
            .text
            .update(cx, |state, cx| state.set_value("Test\nфайл 🦀", w, cx));
        fields
            .name
            .update(cx, |state, cx| state.set_value("notes.md", w, cx));
        assert_eq!(fields.text.read(cx).value().as_ref(), "Test\nфайл 🦀");
        assert_eq!(
            checked_name(&fields.name.read(cx).value())
                .unwrap()
                .as_deref(),
            Some("notes.md")
        );
        let before = self.review.profile.clone().unwrap();
        self.review.next();
        assert!(
            self.review
                .profile
                .as_ref()
                .is_some_and(|p| !Arc::ptr_eq(p, &before) && p.supports("text"))
        );
    }
}
#[cfg(test)]
mod tests {
    use super::{Config, checked_name, counts, save_copy};
    #[test]
    fn preserves_unicode_and_never_overwrites() {
        let temp = tempfile::tempdir().unwrap();
        let mut cfg = Config {
            folder: temp.path().into(),
            ..Default::default()
        };
        cfg.files.pattern = Some("sample".into());
        let text = "Привет\n🦀";
        assert_eq!(counts(text), (8, 17));
        let one = save_copy(&cfg, text, None).unwrap();
        let two = save_copy(&cfg, "new text", None).unwrap();
        let listing = save_copy(&cfg, "{}", Some(crate::indexer::Format::Json)).unwrap();
        assert_eq!(listing.extension().unwrap(), "json");
        assert_ne!(one, two);
        assert_eq!(std::fs::read_to_string(one).unwrap(), text);
        assert_eq!(std::fs::read_to_string(two).unwrap(), "new text");
        assert!(checked_name(" ").unwrap().is_none());
        assert_eq!(
            checked_name("пример.md").unwrap().as_deref(),
            Some("пример.md")
        );
        for name in [
            "../file.txt",
            "C:\\file.txt",
            "CON.txt",
            "secret.txt:notes",
            "a\u{202e}txt.exe",
        ] {
            assert!(checked_name(name).is_err());
        }
    }
}
#[cfg(feature = "visual-tests")]
pub(crate) async fn exercise_draft(
    window: &AnyWindowHandle,
    shell: &Entity<Shell>,
    cx: &mut AsyncApp,
) {
    use std::io::Read;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}/paste", listener.local_addr().unwrap());
    let thread = std::thread::spawn(move || {
        for status in ["503 Service Unavailable", "200 OK"] {
            let (mut client, _) = listener.accept().unwrap();
            client
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut data = vec![];
            while !data.ends_with(b"confirmed%20text") && !data.ends_with(b"confirmed+text") {
                let mut bytes = [0u8; 1024];
                let n = client.read(&mut bytes).unwrap();
                assert!(n > 0 && data.len() < 8192);
                data.extend_from_slice(&bytes[..n]);
            }
            assert!(data.starts_with(b"POST /paste?file=notes.md "));
            write!(
                client,
                "HTTP/1.1 {status}\r\nConnection: close\r\n\r\nhttps://example.org/confirmed"
            )
            .unwrap();
        }
    });
    window.update(cx,|_,w,cx|{
        shell.update(cx,|s,cx|{
            s.config.profiles=vec![config::Profile(serde_json::json!({"DestinationType":"TextUploader","RequestURL":endpoint,"Body":"FormUrlEncoded","Arguments":{"note":"{input}"},"Parameters":{"file":"{filename}"}})).into()];
            let mut plan=s.config.snapshot(None);
            let cfg=Arc::make_mut(&mut plan);
            cfg.copy_url=false;cfg.auto=false;cfg.text=Some(0);cfg.tasks=Default::default();
            cfg.after=Default::default();cfg.files=Default::default();
            s.review=Some(Review::new(Content::Text("initial".into()),plan));
            s.edit_text(cx);
            let draft=s.text_draft.as_mut().unwrap();
            draft.prepare(w,cx);
            let f=draft.fields.as_ref().unwrap();
            f.text.update(cx,|state,cx|state.set_value("confirmed text",w,cx));
            f.name.update(cx,|state,cx|state.set_value("notes.md",w,cx));
        });
    }).unwrap();
    for attempt in 0..2 {
        shell.update(cx, |s, cx| s.submit_text(false, cx));
        for _ in 0..100 {
            if !shell.update(cx, |s, _| s.busy) {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_millis(20))
                .await;
        }
        shell.update(cx, |s, cx| {
            assert!(!s.busy);
            if attempt == 0 {
                assert!(s.error);
                let f = s.text_draft.as_ref().unwrap().fields.as_ref().unwrap();
                assert_eq!(f.text.read(cx).value().as_ref(), "confirmed text");
            } else {
                assert!(s.text_draft.is_none());
                assert_eq!(
                    s.last_link.as_ref().unwrap().url,
                    "https://example.org/confirmed"
                );
            }
        });
    }
    thread.join().unwrap();
    eprintln!(
        "Text draft: retained edited content on 503, retry sent the reviewed text and filename to loopback"
    );
}
