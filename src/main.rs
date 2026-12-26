#![windows_subsystem = "windows"]
mod config;
mod editor;
mod media;
mod native;
#[cfg(feature = "visual-tests")]
mod preview;
mod recognize;
mod region;
mod sequence;
mod updates;
mod upload;
mod utilities;
mod view;

use anyhow::{Context as _, Result};
use config::{Config, Entry};
use gpui_kit::{
    component::{Theme, ThemeMode, TitleBar},
    *,
};
use native::Rect;
use std::{path::PathBuf, time::Duration};

#[derive(PartialEq, Clone, Copy)]
enum Page {
    Capture,
    Servers,
    Tools,
    Settings,
}
type Cx<'a> = Context<'a, Shell>;
struct Shell {
    config: Config,
    locked: bool,
    page: Page,
    status: String,
    error: bool,
    busy: bool,
    last: Option<Rect>,
    sources: Option<Vec<native::CaptureSource>>,
    recording: Option<media::Recording>,
    keys: Option<native::Hotkeys>,
    failed: Vec<usize>,
    focus: FocusHandle,
    window: isize,
    update: Option<String>,
    checking: bool,
    confirm: Option<usize>,
    editing: Option<usize>,
    new_binding: Option<&'static str>,
    recording_profile: Option<usize>,
    draft: Option<(usize, Entity<component::input::TextareaState>)>,
    open_profile: Option<usize>,
}
impl Shell {
    fn message(&mut self, notice: impl Into<String>, cx: &mut Cx) {
        self.status = notice.into();
        self.error = false;
        cx.notify()
    }
    fn fail(&mut self, err: impl std::fmt::Display, cx: &mut Cx) {
        self.status = err.to_string();
        self.error = true;
        cx.notify()
    }
    fn save(&mut self, cx: &mut Cx) {
        if self.locked {
            self.fail("Конфигурация повреждена. Исходный файл сохранён", cx)
        } else if let Err(e) = self.config.save() {
            self.fail(e, cx)
        }
        cx.notify();
    }
    fn listen(&mut self, cx: &mut Cx) {
        self.keys.take();
        if std::env::var_os("RUSTX_DATA_DIR").is_some() {
            return;
        }
        let (tx, rx) = async_channel::bounded(2);
        let (keys, failed) = native::register(self.config.keys.clone(), tx);
        self.keys = Some(keys);
        self.failed = failed;
        if !self.failed.is_empty() {
            self.fail("Некоторые сочетания заняты. Проверьте настройки", cx)
        }
        cx.spawn(async move |weak, cx| {
            while let Ok(binding) = rx.recv().await {
                if weak
                    .update(cx, |s, cx| s.capture(&binding.job, binding.profile, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }
    fn run<T: Send + 'static>(
        &mut self,
        msg: &str,
        cx: &mut Cx,
        work: impl FnOnce() -> Result<T> + Send + 'static,
        done: impl FnOnce(&mut Self, T, &mut Cx) + 'static,
    ) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.message(msg, cx);
        let job = cx.background_spawn(async move { work() });
        cx.spawn(async move |weak, cx| {
            let result = job.await;
            let _ = weak.update(cx, move |s, cx| {
                s.busy = false;
                match result {
                    Ok(value) => done(s, value, cx),
                    Err(e) => s.fail(e, cx),
                }
            });
        })
        .detach();
    }
    fn export_profile(&mut self, cx: &mut Cx) {
        let Some((_, draft)) = &self.draft else {
            return;
        };
        let profile = match config::parse_profile(&draft.read(cx).value()) {
            Ok(p) => p,
            Err(e) => return self.fail(e, cx),
        };
        let dir = dirs::document_dir().unwrap_or_else(config::root);
        let save = cx.prompt_for_new_path(&dir, Some("Uploader.sxcu"));
        cx.spawn(async move |weak, cx| {
            let selection = save.await;
            let _ = weak.update(cx, move |s, cx| match selection {
                Ok(Ok(Some(path))) => s.run(
                    "Экспортирую профиль…",
                    cx,
                    move || profile.export(&path),
                    |s, _, cx| s.message("Файл .sxcu сохранён с ключами доступа", cx),
                ),
                Ok(Ok(None)) => s.message("Экспорт отменён", cx),
                _ => s.fail("Не удалось выбрать место для файла", cx),
            });
        })
        .detach()
    }
    fn commit_profile(&mut self, cx: &mut Cx) {
        let Some((i, state)) = &self.draft else {
            return;
        };
        let raw = state.read(cx).value();
        let profile = match config::parse_profile(&raw) {
            Ok(p) => p,
            Err(e) => {
                self.fail(e, cx);
                return;
            }
        };
        let mut cfg = self.config.clone();
        if *i < cfg.profiles.len() {
            cfg.profiles[*i] = profile
        } else {
            cfg.image.get_or_insert(cfg.profiles.len());
            cfg.file.get_or_insert(cfg.profiles.len());
            cfg.profiles.push(profile);
        }
        cfg.auto = false;
        if self.locked {
            self.fail("Не удалось открыть хранилище профилей", cx);
            return;
        }
        if let Err(e) = cfg.save() {
            self.fail(e, cx);
            return;
        }
        self.config = cfg;
        self.draft = None;
        self.message("Профиль сохранён · автоотправка выключена", cx)
    }
    fn import(&mut self, path: PathBuf, cx: &mut Cx) {
        let cfg = self.config.clone();
        self.run(
            "Читаю настройки…",
            cx,
            move || cfg.import(&path),
            |s, (cfg, msg), cx| {
                s.config = cfg;
                s.page = Page::Servers;
                s.message(msg, cx);
                s.listen(cx);
                s.save(cx)
            },
        )
    }
    fn pick(&mut self, kind: &'static str, cx: &mut Cx) {
        let folder = kind == "folder";
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: !folder,
            directories: folder,
            multiple: false,
            prompt: Some(
                match kind {
                    "folder" => "Папка снимков",
                    "import" => "Настройки ShareX",
                    "edit" => "Открыть изображение",
                    _ => "Загрузить файл",
                }
                .into(),
            ),
        });
        cx.spawn(async move |weak, cx| {
            if let Ok(Ok(Some(mut paths))) = picker.await
                && let Some(path) = paths.pop()
            {
                let _ = weak.update(cx, move |s, cx| match kind {
                    "import" => s.import(path, cx),
                    "edit" => s.edit(path, cx),
                    "folder" => {
                        s.config.folder = path;
                        s.save(cx)
                    }
                    _ => s.upload(Some(path), s.config.file, cx),
                });
            }
        })
        .detach();
    }
    fn bind(&mut self, e: &Keystroke, cx: &mut Cx) {
        let Some(i) = self.editing.take() else { return };
        let new_job = self.new_binding.take();
        if e.key != "escape" {
            let m = e.modifiers;
            let mut keys = String::new();
            for (pressed, name) in [
                (m.control, "Ctrl"),
                (m.alt, "Alt"),
                (m.shift, "Shift"),
                (m.platform, "Win"),
            ] {
                if pressed {
                    keys.push_str(name);
                    keys.push_str(", ")
                }
            }
            keys.push_str(&e.key.to_ascii_uppercase());
            if let Some(combo) = native::combo(&keys) {
                if self
                    .config
                    .keys
                    .iter()
                    .enumerate()
                    .any(|(n, b)| n != i && native::combo(&b.keys) == Some(combo))
                {
                    self.fail("Это сочетание уже назначено в RustX", cx);
                    self.listen(cx);
                    return;
                }
                if let Some(job) = new_job {
                    self.config.keys.push(config::Binding {
                        keys,
                        job: job.into(),
                        profile: None,
                    });
                } else if let Some(binding) = self.config.keys.get_mut(i) {
                    binding.keys = keys;
                }
                self.message("Сочетание сохранено", cx);
                self.save(cx)
            } else {
                self.fail(
                    "Используйте букву или цифру с Ctrl, Shift, Alt либо F1–F24",
                    cx,
                )
            }
        } else {
            self.message("", cx)
        }
        self.listen(cx);
    }
    fn utility(&mut self, op: utilities::Operation, cx: &mut Cx) {
        if self.busy {
            return;
        }
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: op.multiple(),
            prompt: Some(
                if op.multiple() {
                    "Выберите изображения"
                } else {
                    "Выберите файл"
                }
                .into(),
            ),
        });
        cx.spawn(async move |weak, cx| {
            if let Ok(Ok(Some(paths))) = picker.await
                && !paths.is_empty()
            {
                let _ = weak.update(cx, move |s, cx| {
                    let cfg = s.config.clone();
                    s.run(
                        "Обрабатываю…",
                        cx,
                        move || utilities::apply(op, &paths, &cfg),
                        |s, out, cx| match out {
                            utilities::Output::Text(text) => {
                                cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                                s.message(format!("В буфере · {text}"), cx)
                            }
                            utilities::Output::File(path) => s.local_files(vec![path], cx),
                        },
                    );
                });
            }
        })
        .detach()
    }
    fn local_files(&mut self, paths: Vec<PathBuf>, cx: &mut Cx) {
        let n = paths.len();
        for path in paths {
            self.config.history.insert(
                0,
                Entry {
                    when: chrono::Local::now().format("%d.%m  %H:%M").to_string(),
                    path,
                    url: None,
                },
            );
        }
        self.config.history.truncate(100);
        self.page = Page::Capture;
        self.message(format!("Сохранено локально · {n}"), cx);
        self.save(cx)
    }
    fn qr(&mut self, cx: &mut Cx) {
        let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) else {
            self.fail("Скопируйте текст или ссылку", cx);
            return;
        };
        self.run(
            "Создаю QR-код…",
            cx,
            move || recognize::encode(&text),
            |s, image, cx| {
                let d = native::monitor();
                let (w, h) = (image.width() as i32, image.height() as i32);
                let area = Rect {
                    x: d.x + (d.w - w) / 2,
                    y: d.y + (d.h - h) / 2,
                    w,
                    h,
                };
                region::pin(
                    editor::render(image::DynamicImage::ImageRgb8(image).into_rgba8()),
                    area,
                    cx,
                );
                s.message("QR-код закреплён · ПКМ закрывает", cx)
            },
        )
    }
    fn edit(&mut self, path: PathBuf, cx: &mut Cx) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.message("Открываю редактор…", cx);
        let task = region::select(cx, region::Finish::Save, false, false, 0, Some(path));
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |s, cx| {
                s.busy = false;
                match result {
                    Ok(Some(choice)) => {
                        let last = s.last;
                        s.finish_region(choice, None, cx);
                        s.last = last
                    }
                    Ok(None) => s.message("Редактор закрыт", cx),
                    Err(e) => s.fail(e, cx),
                }
            });
        })
        .detach()
    }
    fn choose_source(&mut self, cx: &mut Cx) {
        self.sources = Some(native::sources(self.window));
        self.page = Page::Capture;
        self.message("Выберите монитор или открытое окно · Esc для отмены", cx);
    }
    fn capture_source(&mut self, source: native::CaptureSource, cx: &mut Cx) {
        if self.busy {
            return;
        }
        self.sources = None;
        let id = self.window;
        let restore = native::hide(id);
        let cfg = self.config.clone();
        let initial = source.activate();
        self.run(
            "Снимаю выбранную область…",
            cx,
            move || {
                let result = (|| {
                    initial?;
                    std::thread::sleep(Duration::from_millis(170 + cfg.delay as u64 * 1000));
                    let r = source.current()?;
                    let frame = native::grab(r, cfg.cursor)?;
                    anyhow::ensure!(
                        source.current()? == r,
                        "Во время захвата область изменилась"
                    );
                    media::save(frame, &cfg)
                })();
                if restore {
                    native::show(id)
                }
                result
            },
            |s, path, cx| s.add(path, None, false, false, cx),
        )
    }
    fn capture(&mut self, job: &str, profile: Option<usize>, cx: &mut Cx) {
        if self.busy {
            return;
        }
        if job == "Restore" {
            native::show(self.window);
            return;
        }
        match job {
            "WindowMenu" => {
                native::show(self.window);
                return self.choose_source(cx);
            }
            "QRCode" => return self.qr(cx),
            "ImageEditor" => return self.pick("edit", cx),
            _ => {}
        }
        let video = matches!(job, "ScreenRecorder" | "ScreenRecorderGIF");
        if video && let Some(rec) = self.recording.take() {
            let dest = self.recording_profile.take();
            self.run(
                "Завершаю запись…",
                cx,
                move || rec.stop(),
                move |s, path, cx| s.add(path, dest, true, false, cx),
            );
            return;
        }
        let region = video
            || matches!(
                job,
                "RectangleRegion"
                    | "ScrollingCapture"
                    | "AutoCapture"
                    | "OCR"
                    | "PinToScreen"
                    | "ScanQR"
                    | "ColorPicker"
            );
        let target = match job {
            "LastRegion" | "CustomRegion" => match if job == "LastRegion" {
                self.last
            } else {
                self.config.region
            } {
                Some(r) => Some(r),
                None => {
                    self.fail("Сначала выделите область и сохраните её координаты", cx);
                    return;
                }
            },
            "Monitor" => Some(native::monitor()),
            "ActiveWindow" => None,
            _ => Some(native::desktop()),
        };
        let restore = native::hide(self.window);
        if region {
            let action = match job {
                "ScrollingCapture" => region::Finish::Scroll,
                "AutoCapture" => region::Finish::Interval,
                "OCR" => region::Finish::Ocr,
                "ScanQR" => region::Finish::ScanQr,
                "ColorPicker" => region::Finish::Pick,
                "PinToScreen" => region::Finish::Pin,
                "ScreenRecorder" => region::Finish::Video,
                "ScreenRecorderGIF" => region::Finish::Gif,
                _ => region::Finish::Save,
            };
            let select = region::select(
                cx,
                action,
                self.config.quick,
                self.config.cursor,
                self.config.delay,
                None,
            );
            self.busy = true;
            cx.spawn(async move |weak, cx| {
                let result = select.await;
                let _ = weak.update(cx, move |s, cx| {
                    s.busy = false;
                    match result {
                        Ok(Some(choice)) => {
                            if restore {
                                if matches!(
                                    choice.action,
                                    region::Finish::Video
                                        | region::Finish::Gif
                                        | region::Finish::Scroll
                                        | region::Finish::Interval
                                ) {
                                    native::minimize(s.window)
                                } else {
                                    native::show(s.window)
                                }
                            }
                            s.finish_region(choice, profile, cx)
                        }
                        other => {
                            if restore {
                                native::show(s.window)
                            }
                            match other {
                                Err(e) => s.fail(e, cx),
                                _ => s.message("Выделение отменено", cx),
                            }
                        }
                    }
                });
            })
            .detach();
            return;
        }
        let cfg = self.config.clone();
        let id = self.window;
        self.run(
            "Снимаю экран…",
            cx,
            move || {
                let result = media::capture(target, &cfg);
                if restore {
                    native::show(id)
                }
                result
            },
            move |s, path, cx| s.add(path, profile, false, false, cx),
        )
    }
    fn finish_region(&mut self, choice: region::Choice, profile: Option<usize>, cx: &mut Cx) {
        use region::Finish::*;
        let region::Choice {
            scene,
            rect,
            action,
        } = choice;
        if action != Pick {
            self.last = Some(rect);
        }
        let mut cfg = self.config.clone();
        match action {
            Pick => {}
            Scroll | Interval => {
                let id = self.window;
                self.run(
                    "Идёт съёмка · Esc для остановки",
                    cx,
                    move || {
                        let res = if action == Scroll {
                            sequence::scroll(rect, &cfg).map(|p| vec![p])
                        } else {
                            sequence::interval(rect, &cfg)
                        };
                        native::show(id);
                        res
                    },
                    Self::local_files,
                )
            }
            Ocr | ScanQr => self.run(
                "Распознаю…",
                cx,
                move || {
                    let image = scene.flatten();
                    if action == Ocr {
                        recognize::text(image)
                    } else {
                        recognize::qr(image)
                    }
                },
                |s, text, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                    s.message("Результат скопирован", cx)
                },
            ),
            Video | Gif => {
                if self.recording.is_some() {
                    self.fail("Уже идёт запись", cx);
                    return;
                }
                self.run(
                    "Запускаю запись…",
                    cx,
                    move || {
                        std::thread::sleep(Duration::from_millis(220));
                        media::Recording::start(rect, &cfg, action == Gif)
                    },
                    move |s, rec, cx| {
                        s.recording_profile = profile;
                        s.recording = Some(rec);
                        s.message("Идёт запись · нажмите «Стоп» для сохранения", cx)
                    },
                )
            }
            Pin => self.run(
                "Закрепляю фрагмент…",
                cx,
                move || Ok(editor::render(scene.flatten())),
                move |s, img, cx| {
                    region::pin(img, rect, cx);
                    s.message("Фрагмент закреплён · ПКМ закрывает", cx)
                },
            ),
            Copy => self.run(
                "Копирую…",
                cx,
                move || {
                    let mut out = std::io::Cursor::new(Vec::new());
                    scene
                        .flatten()
                        .write_to(&mut out, image::ImageFormat::Png)?;
                    Ok(Image::from_bytes(ImageFormat::Png, out.into_inner()))
                },
                |s, image, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_image(&image));
                    s.message("Фрагмент в буфере обмена", cx)
                },
            ),
            Save | Upload => self.run(
                "Сохраняю…",
                cx,
                move || {
                    let rgba = scene.flatten();
                    if scene.crop.tool != editor::Tool::Crop
                        || scene
                            .marks
                            .iter()
                            .any(|m| matches!(m.tool, editor::Tool::Cut | editor::Tool::Lift(_)))
                    {
                        cfg.format = "PNG".to_string();
                        media::save_alpha(rgba, &cfg)
                    } else {
                        media::save(image::DynamicImage::ImageRgba8(rgba).into_rgb8(), &cfg)
                    }
                },
                move |s, path, cx| {
                    s.add(path, profile, false, action == Upload, cx);
                },
            ),
        }
    }
    fn add(
        &mut self,
        path: PathBuf,
        profile: Option<usize>,
        video: bool,
        upload: bool,
        cx: &mut Cx,
    ) {
        self.config.history.insert(
            0,
            Entry {
                when: chrono::Local::now().format("%d.%m  %H:%M").to_string(),
                path: path.clone(),
                url: None,
            },
        );
        self.config.history.truncate(100);
        self.page = Page::Capture;
        self.message(
            if video {
                "Запись сохранена"
            } else {
                "Снимок сохранён"
            },
            cx,
        );
        self.save(cx);
        let dest = profile.or(if video {
            self.config.file
        } else {
            self.config.image
        });
        if self.config.copy && !video {
            self.copy(path, (self.config.auto || upload).then_some(dest), cx);
        } else if self.config.auto || upload {
            self.upload(Some(path), dest, cx)
        }
    }
    fn copy(&mut self, path: PathBuf, next: Option<Option<usize>>, cx: &mut Cx) {
        let file = path.clone();
        self.run(
            "Копирую снимок…",
            cx,
            move || media::clipboard(&file),
            move |s, image, cx| {
                cx.write_to_clipboard(ClipboardItem::new_image(&image));
                s.message("Снимок в буфере обмена", cx);
                if let Some(dest) = next {
                    s.upload(Some(path), dest, cx)
                }
            },
        );
    }
    fn upload(&mut self, path: Option<PathBuf>, dest: Option<usize>, cx: &mut Cx) {
        let Some(profile) = dest.and_then(|i| self.config.profiles.get(i)).cloned() else {
            self.page = Page::Servers;
            self.fail("Выберите сервер для этого типа данных", cx);
            return;
        };
        let text = if path.is_none() {
            cx.read_from_clipboard().and_then(|c| c.text())
        } else {
            None
        };
        let source = path.clone();
        self.run(
            "Отправляю…",
            cx,
            move || {
                let data = if let Some(file) = &source {
                    upload::Source::File(file)
                } else {
                    upload::Source::Text(text.as_deref().context("Нет текста в буфере")?)
                };
                upload::send(&profile, data)
            },
            move |s, url, cx| {
                if let Some(file) = path
                    && let Some(row) = s.config.history.iter_mut().find(|r| r.path == file)
                {
                    row.url = Some(url.clone());
                    s.save(cx);
                }
                if s.config.copy_url {
                    cx.write_to_clipboard(ClipboardItem::new_string(url));
                    s.message("Загружено · ссылка скопирована", cx)
                } else {
                    s.message(url, cx)
                }
            },
        )
    }
    fn check(&mut self, manual: bool, cx: &mut Cx) {
        if self.checking {
            return;
        }
        self.checking = true;
        if manual {
            self.message("Проверяю обновления…", cx)
        }
        let job = cx.background_spawn(async move {
            tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap()
                .block_on(updates::check(manual))
        });
        cx.spawn(async move |weak, cx| {
            let res = job.await;
            let _ = weak.update(cx, |s, cx| {
                s.checking = false;
                match res {
                    Ok(Some(version)) => {
                        s.update = Some(version.clone());
                        s.message(format!("Доступна версия {version}"), cx)
                    }
                    Err(e) if manual => s.fail(e, cx),
                    Ok(None) if manual => s.message("Установлена последняя версия", cx),
                    _ => {}
                }
            });
        })
        .detach()
    }
    fn upgrade(&mut self, cx: &mut Cx) {
        let Some(version) = self.update.clone() else {
            return;
        };
        if self.recording.is_some() {
            self.fail("Сначала завершите запись", cx);
            return;
        }
        let (tx, mut rx) = tokio::sync::watch::channel(updates::UpdateProgress::Connecting);
        cx.spawn(async move |weak, cx| {
            while rx.changed().await.is_ok() {
                let status = match *rx.borrow_and_update() {
                    updates::UpdateProgress::Downloading {
                        bytes,
                        bytes_per_second,
                    } => format!(
                        "Загружено {} КБ · {} КБ/с",
                        bytes / 1024,
                        bytes_per_second / 1024
                    ),
                    updates::UpdateProgress::Verifying => "Проверяю подпись…".into(),
                    _ => continue,
                };
                let _ = weak.update(cx, |s, cx| s.message(status, cx));
            }
        })
        .detach();
        self.run(
            "Загружаю обновление…",
            cx,
            move || {
                tokio::runtime::Builder::new_current_thread()
                    .build()?
                    .block_on(updates::prepare(version, tx))
                    .map_err(anyhow::Error::msg)
            },
            |s, apply, cx| match apply() {
                Ok(()) => cx.quit(),
                Err(e) => s.fail(e, cx),
            },
        )
    }
}
gpui_kit::assets::icon_assets!(
    AppIcons,
    [
        Minimize,
        Timer,
        ArrowDown,
        Camera,
        Monitor,
        Scan,
        Video,
        Square,
        AppWindow,
        Clock,
        Check,
        CircleCheck,
        Image,
        FileUp,
        Download,
        RefreshCw,
        Settings2,
        Server,
        Clipboard,
        Copy,
        FolderOpen,
        CloudUpload,
        Link2,
        Plus,
        RotateCcw,
        X,
        Keyboard,
        Pin,
        Pen,
        Save,
        Undo2,
        Redo2,
        Move,
        RectangleHorizontal,
        Circle,
        Lasso,
        ArrowUpRight,
        Highlighter,
        Paintbrush,
        Pipette,
        Type,
        Grid2x2,
        Minus,
        ZoomIn,
        Focus,
        EyeOff,
        Crop,
        Scissors,
        QrCode,
        ScanText,
        ChevronDown,
        ChevronUp,
        Maximize2,
        Minimize2,
        Ellipsis,
        Settings,
        File,
        Trash
    ]
);
fn main() {
    if std::env::args().nth(1).as_deref() == Some("--apply-update") {
        let _ = updates::windows::run_update_helper();
        return;
    }
    let cfg = if cfg!(feature = "visual-tests") {
        Ok(Config::default())
    } else {
        Config::load()
    };
    gpui_kit::application()
        .with_assets(AppIcons)
        .run(move |cx| {
            gpui_kit::init(cx);
            Theme::change(ThemeMode::Dark, None, cx);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit()
                }
            })
            .detach();
            let options = WindowOptions {
                show: !cfg!(feature = "visual-tests"),
                focus: !cfg!(feature = "visual-tests"),
                window_min_size: Some(size(px(590.), px(450.))),
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    if std::env::args().any(|a| a == "--compact") {
                        size(px(590.), px(450.))
                    } else {
                        size(px(824.), px(568.))
                    },
                    cx,
                ))),
                ..TitleBar::window_options()
            };
            let open = gpui_kit::open_window(options, cx, move |w, cx| {
                w.set_window_title("RustX");
                let window = native::hwnd(w);
                native::icon(window);
                cx.new(|cx: &mut Cx| {
                    let focus = cx.focus_handle();
                    w.focus(&focus, cx);
                    let mut s = Shell {
                        locked: cfg.is_err(),
                        config: cfg.unwrap_or_default(),
                        page: Page::Capture,
                        status: String::new(),
                        error: false,
                        busy: false,
                        last: None,
                        sources: None,
                        recording: None,
                        keys: None,
                        failed: vec![],
                        window,
                        focus,
                        update: None,
                        checking: false,
                        confirm: None,
                        editing: None,
                        new_binding: None,
                        recording_profile: None,
                        draft: None,
                        open_profile: None,
                    };
                    if !cfg!(feature = "visual-tests") {
                        s.listen(cx)
                    }
                    if s.locked {
                        s.fail("Не удалось открыть настройки. Запись отключена", cx)
                    }
                    if !cfg!(feature = "visual-tests")
                        && s.config.updates
                        && updates::directory().is_ok()
                    {
                        s.check(false, cx)
                    }
                    let weak = cx.weak_entity();
                    w.on_next_frame(move |_, cx| {
                        if let Some(msg) = updates::windows::window_ready(None) {
                            let _ = weak.update(cx, |s, cx| s.message(msg, cx));
                        }
                    });
                    s
                })
            });
            #[cfg(not(feature = "visual-tests"))]
            open.detach_and_log_err(cx);
            #[cfg(feature = "visual-tests")]
            preview::run(open, cx);
        })
}
