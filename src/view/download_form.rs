use super::*;
use crate::download::{self, Cancel, ClipboardUrl, Progress};
use component::input::{Textarea, TextareaState};
use std::sync::atomic::Ordering;

pub(crate) struct DownloadForm {
    plan: Arc<Config>,
    seed: String,
    input: Option<Entity<TextareaState>>,
    stop: Option<Cancel>,
    progress: Progress,
}
impl DownloadForm {
    pub(crate) fn new(plan: Arc<Config>, seed: String) -> Self {
        Self {
            plan,
            seed,
            input: None,
            stop: None,
            progress: Progress::default(),
        }
    }
    pub(crate) fn active(&self) -> bool {
        self.stop.is_some()
    }
    pub(super) fn prepare(&mut self, w: &mut Window, cx: &mut Cx) {
        if self.input.is_none() {
            let seed = std::mem::take(&mut self.seed);
            let input = cx.new(|cx| TextareaState::new(w, cx).rows(6).default_value(seed));
            self.input = Some(input);
        }
    }
    #[cfg(feature = "visual-tests")]
    pub(crate) fn demo(plan: Arc<Config>, active: bool) -> Self {
        let mut form=Self::new(plan,"https://assets.example.org/maps/parks.webp\nhttps://example.org/releases/field-guide.pdf".into());
        if active {
            form.stop = Some(Cancel::default());
            form.progress = Progress {
                index: 2,
                count: 2,
                origin: "https://example.org".into(),
                bytes: 5_300_000,
                total: Some(8_000_000),
            }
        }
        form
    }
    pub(super) fn panel(&self, cx: &Cx) -> Div {
        let top = row()
            .child(tool(
                cx,
                "download-close",
                tr!("Cancel · Esc", "Отмена · Esc"),
                I::Undo2,
                |s, cx| s.close_download(cx),
            ))
            .child(title(tr!("Upload from URL", "Загрузка по ссылке")))
            .child(div().flex_1());
        let mut panel = col().flex_1().gap_2();
        if self.active() {
            let p = &self.progress;
            let count = format!("{} / {}", p.index, p.count);
            let downloaded = p.bytes as f64 / 1048576.;
            let amount = if let Some(n) = p.total {
                format!("{downloaded:.1} / {:.1} MiB", n as f64 / 1048576.)
            } else {
                format!("{downloaded:.1} MiB")
            };
            let mut card = col()
                .gap_3()
                .bg(rgb(PANEL))
                .rounded_md()
                .p_4()
                .child(
                    row()
                        .child(icon(I::Download))
                        .child(div().flex_1().truncate().child(p.origin.clone()))
                        .child(muted(count)),
                )
                .child(muted(amount));
            if let Some(total) = p.total.filter(|&n| n > 0) {
                let fraction = (p.bytes as f32 / total as f32).min(1.);
                card = card.child(
                    div().w_full().rounded_full().bg(rgb(LINE)).h(px(4.)).child(
                        div()
                            .rounded_full()
                            .bg(rgb(ORANGE))
                            .h_full()
                            .w(relative(fraction)),
                    ),
                )
            }
            return panel
                .child(top.child(btn(
                    cx,
                    "stop-fetch",
                    tr!("Stop", "Стоп"),
                    I::Square,
                    |s, cx| s.close_download(cx),
                )))
                .child(card)
                .child(muted(tr!(
                    "Review the queue before sending. Esc cancels all downloads.",
                    "Перед отправкой откроется очередь. Esc отменит все скачивания."
                )));
        }
        panel=panel.child(top.child(primary(btn(cx,"download",tr!("Download","Скачать"),I::Download,|s,cx|s.begin_download(cx)))))
            .child(muted(tr!("Paste direct file URLs, one per line. You can review each destination before uploading.","Вставьте прямые ссылки по одной на строку. Перед отправкой можно выбрать сервер.")));
        if let Some(input) = &self.input {
            panel = panel.child(
                div().flex_1().min_h_0().child(
                    Textarea::new(input)
                        .aria_label(tr!("File URLs", "Ссылки на файлы"))
                        .h_full(),
                ),
            );
        }
        panel.child(muted(tr!(
            "16 URLs · 128 MiB per file · 256 MiB total · temporary files are removed on close",
            "16 ссылок · 128 МиБ на файл · 256 МиБ всего · файлы удалятся при закрытии"
        )))
    }
}
impl Shell {
    pub(crate) fn open_download(
        &mut self,
        plan: Arc<Config>,
        initial: Option<String>,
        cx: &mut Cx,
    ) {
        if self.busy || self.batch.is_some() {
            return;
        }
        native::show(self.window);
        let seed = initial
            .or_else(|| {
                cx.read_from_clipboard()
                    .and_then(|c| c.text())
                    .filter(|t| download::parse(t).is_ok())
            })
            .unwrap_or_default();
        self.clear_review(cx);
        self.sheet = None;
        self.pin_menu = None;
        self.sources = None;
        self.page = Page::Capture;
        self.download = Some(DownloadForm::new(plan, seed));
        self.message(
            tr!(
                "Check the source before downloading",
                "Проверьте источник перед скачиванием"
            ),
            cx,
        )
    }
    pub(crate) fn close_download(&mut self, cx: &mut Cx) {
        if let Some(stop) = self.download.as_ref().and_then(|d| d.stop.as_ref()) {
            stop.store(true, Ordering::Relaxed);
            return self.message(tr!("Stopping download…", "Останавливаю скачивание…"), cx);
        }
        self.download = None;
        self.message("", cx)
    }
    fn begin_download(&mut self, cx: &mut Cx) {
        if self.busy {
            return;
        }
        let Some(form) = &mut self.download else {
            return;
        };
        let Some(input) = &form.input else { return };
        let urls = match download::parse(&input.read(cx).value()) {
            Ok(u) => u,
            Err(e) => return self.fail(e, cx),
        };
        let stop = Cancel::default();
        form.progress = Progress {
            index: 1,
            count: urls.len(),
            origin: urls[0].origin().ascii_serialization(),
            ..Default::default()
        };
        form.stop = Some(stop.clone());
        let plan = form.plan.clone();
        let (tx, mut rx) = tokio::sync::watch::channel(form.progress.clone());
        let marker = stop.clone();
        cx.spawn(async move |weak, cx| {
            while rx.changed().await.is_ok() {
                let p = rx.borrow_and_update().clone();
                if weak
                    .update(cx, |s, cx| {
                        if let Some(f) = &mut s.download
                            && f.stop
                                .as_ref()
                                .is_some_and(|flag| Arc::ptr_eq(flag, &marker))
                        {
                            f.progress = p;
                            cx.notify()
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        self.run(
            tr!("Downloading files…", "Скачиваю файлы…"),
            cx,
            move || Ok(download::run(plan, urls, tx, stop)),
            |s, result, cx| {
                let Some(form) = &mut s.download else { return };
                if form.stop.take().is_some_and(|v| v.load(Ordering::Relaxed)) {
                    s.download = None;
                    return s.message(tr!("Downloads cancelled", "Скачивание отменено"), cx);
                }
                match result {
                    Ok(q) => {
                        s.download = None;
                        s.batch = Some(q);
                        s.message(
                            tr!(
                                "Check servers · closing the queue removes temporary files",
                                "Проверьте серверы · закрытие очереди удалит временные файлы"
                            ),
                            cx,
                        )
                    }
                    Err(e) => s.fail(e, cx),
                }
            },
        );
    }
    pub(super) fn clipboard_url_options(&self, cx: &Cx, key: Option<usize>) -> Div {
        let value = match key {
            Some(i) => self.config.keys[i].workflow.clipboard_url,
            None => Some(self.config.clipboard_url),
        };
        let mut choices = row().flex_wrap().gap_1();
        if let Some(i) = key {
            choices = choices.child(chip(
                cx,
                "url-common",
                tr!("Default", "Общее"),
                value.is_none(),
                move |s, cx| {
                    s.config.keys[i].workflow.clipboard_url = None;
                    s.save(cx)
                },
            ))
        }
        for (n, mode) in ClipboardUrl::ALL.into_iter().enumerate() {
            choices = choices.child(chip(
                cx,
                ("url-mode", n),
                mode.label(),
                value == Some(mode),
                move |s, cx| {
                    if let Some(i) = key {
                        s.config.keys[i].workflow.clipboard_url = Some(mode)
                    } else {
                        s.config.clipboard_url = mode
                    }
                    s.save(cx)
                },
            ))
        }
        line()
            .flex_wrap()
            .child(tr!(
                "Clipboard upload · URLs",
                "Отправка из буфера · ссылки"
            ))
            .child(choices)
    }
}
