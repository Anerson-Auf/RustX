#![windows_subsystem = "windows"]
#[macro_use]
mod i18n;
mod batch;
mod clips;
mod cloud;
mod config;
mod connectivity;
mod cutout;
mod darkroom;
mod download;
mod editor;
mod effects;
mod file_clipboard;
mod file_rules;
mod frames;
mod highlight;
mod history;
mod hosted;
mod indexer;
mod inspector;
mod jobs;
mod launcher;
mod links;
mod media;
mod native;
mod photos;
mod pixels;
mod post;
#[cfg(feature = "visual-tests")]
mod preview;
mod recognize;
mod recording;
mod region;
mod sequence;
mod sharing;
mod shorteners;
mod startup;
mod storage;
mod transfer;
mod updates;
mod upload;
mod utilities;
mod view;
mod vision;
mod watch;
mod workflow;

use anyhow::Result;
use config::{Config, Entry};
use gpui_kit::{
    component::{Theme, ThemeMode, TitleBar},
    *,
};
#[cfg(feature = "visual-tests")]
use native::Rect;
use std::{path::PathBuf, sync::Arc, time::Duration};

#[derive(PartialEq, Clone, Copy)]
enum Page {
    Capture,
    Servers,
    Tools,
    Settings,
}
type Cx<'a> = Context<'a, Shell>;

fn selection_finished(
    last: &mut Option<region::Remembered>,
    choice: Option<&region::Choice>,
    restore: bool,
    show: impl FnOnce(),
    minimize: impl FnOnce(),
) {
    let live = choice.is_some_and(|c| c.action.live());
    if let Some(c) = choice {
        c.remember_capture(last);
    }
    if restore {
        if live { minimize() } else { show() }
    }
}

struct Shell {
    config: Config,
    locked: bool,
    page: Page,
    status: String,
    error: bool,
    busy: bool,
    last: Option<region::Remembered>,
    sources: Option<(Vec<native::CaptureSource>, Arc<Config>)>,
    recording: Option<recording::Controls>,
    countdown: Option<async_channel::Sender<bool>>,
    series: Option<Arc<std::sync::atomic::AtomicBool>>,
    auto_scroll: Option<Arc<std::sync::atomic::AtomicBool>>,
    inputs: Vec<String>,
    encoder_probe: Option<view::EncoderProbe>,
    keys: Option<native::Hotkeys>,
    start_with_windows: bool,
    exit_requested: bool,
    failed: Vec<usize>,
    focus: FocusHandle,
    window: isize,
    update: Option<String>,
    checking: bool,
    confirm: Option<usize>,
    editing: Option<usize>,
    new_binding: Option<&'static str>,
    job_group: Option<usize>,
    workflow_key: Option<usize>,
    edit_route: Option<usize>,
    history_filter: history::Filter,
    draft: Option<(usize, view::ProfileFields)>,
    response_test: Option<view::ResponseTest>,
    download: Option<view::DownloadForm>,
    inbox: watch::Inbox,
    prompt: Option<view::Prompt>,
    pin_menu: Option<config::Binding>,
    pin_settings: bool,
    click_settings: bool,
    highlights: highlight::State,
    guide_settings: bool,
    guide_button: Option<usize>,
    guide_tool: Option<usize>,
    sheet: Option<links::Sheet>,
    last_link: Option<Arc<links::Link>>,
    link_settings: bool,
    file_form: Option<view::FileForm>,
    open_profile: Option<usize>,
    new_server: bool,
    review: Option<transfer::Review>,
    batch: Option<batch::Queue>,
    new_template: Option<view::Template>,
    text_draft: Option<view::Draft>,
    trim: Option<view::Trim>,
    photos: Option<view::Photos>,
    viewer: Option<view::Viewer>,
    index_panel: Option<view::IndexPanel>,
    frames: Arc<std::sync::Mutex<frames::Session>>,
    window_panel: Option<view::WindowPanel>,
    bar_editor: bool,
    clip_inputs: Option<[Entity<component::input::InputState>; 2]>,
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
        if cfg!(feature = "visual-tests") {
            cx.notify();
            return;
        }
        if self.locked {
            self.fail(
                tr!(
                    "Damaged configuration. Original file preserved",
                    "Конфигурация повреждена. Исходный файл сохранён"
                ),
                cx,
            )
        } else if let Err(e) = self.config.save() {
            self.fail(e, cx)
        }
        cx.notify();
    }
    fn tray_ready(&self) -> bool {
        self.keys.as_ref().is_some_and(native::Hotkeys::tray_ready)
    }

    fn hide_to_tray(&mut self, cx: &mut Cx) {
        if cfg!(feature = "visual-tests") || !self.tray_ready() {
            return;
        }
        if self.editing.take().is_some() {
            self.new_binding = None;
            self.listen(cx);
            self.message("", cx);
        }
        native::hide_main(self.window);
    }

    fn tray_unavailable(&mut self, cx: &mut Cx) {
        if !cfg!(feature = "visual-tests") {
            native::reveal_if_hidden(self.window);
        }
        self.fail(
            tr!(
                "System tray unavailable. RustX will stay on the taskbar.",
                "Трей недоступен. RustX останется на панели задач."
            ),
            cx,
        );
    }

    fn pause_bindings(&mut self, _cx: &mut Cx) {
        if let Some(keys) = &self.keys {
            keys.bind(&[], true);
        }
    }

    fn listen(&mut self, _cx: &mut Cx) {
        if let Some(keys) = &self.keys {
            keys.bind(&self.config.keys, self.config.keys_paused);
        }
    }

    fn start_desktop(&mut self, instance: native::Instance, cx: &mut Cx) {
        let (tx, rx) = async_channel::bounded(8);
        let Ok(keys) =
            native::Hotkeys::start(instance, tx, &self.config.keys, self.config.keys_paused)
        else {
            self.tray_unavailable(cx);
            return;
        };
        self.keys = Some(keys);
        cx.spawn(async move |weak, cx| {
            while let Ok(event) = rx.recv().await {
                if weak.update(cx, |s, cx| s.desktop_event(event, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn desktop_event(&mut self, event: native::DesktopEvent, cx: &mut Cx) {
        use native::DesktopEvent;
        match event {
            DesktopEvent::Tray(false) => self.tray_unavailable(cx),
            DesktopEvent::Tray(true) => cx.notify(),
            DesktopEvent::Bindings(failed) => {
                self.failed = failed;
                if self.failed.is_empty() {
                    cx.notify();
                } else {
                    self.fail(
                        tr!(
                            "Some shortcuts are taken. Check Settings",
                            "Некоторые сочетания заняты. Проверьте настройки"
                        ),
                        cx,
                    );
                }
            }
            DesktopEvent::Action(job) => self.capture(job, None, cx),
            DesktopEvent::Shortcut(binding) => {
                if self.editing.is_none()
                    && (binding.job == "AutoScrollingCapture" && self.auto_scroll.is_some()
                        || native::allowed(
                            &binding.job,
                            self.config.keys_paused,
                            self.config.pause_fullscreen,
                        ))
                    && let Some(current) = self
                        .config
                        .keys
                        .iter()
                        .find(|b| b.keys == binding.keys && b.job == binding.job)
                        .cloned()
                {
                    self.capture(&current.job, Some(&current), cx);
                }
            }
        }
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
                s.prompt = None;
                match result {
                    Ok(value) => done(s, value, cx),
                    Err(e) => s.fail(e, cx),
                }
            });
        })
        .detach();
    }
    fn export_profile(&mut self, cx: &mut Cx) {
        self.write_profile(false, cx)
    }
    fn write_profile(&mut self, template: bool, cx: &mut Cx) {
        let Some((_, draft)) = &self.draft else {
            return;
        };
        let profile = match draft.read(cx) {
            Ok(p) => p,
            Err(e) => return self.fail(e, cx),
        };
        let profile = if template {
            if let Some(provider) = cloud::Service::of(&profile) {
                provider.template(&profile)
            } else if let Some(provider) = hosted::Hosted::of(&profile) {
                provider.template(&profile)
            } else if let Some(kind) = hosted::storage::kind(&profile) {
                hosted::storage::template(kind, &profile)
            } else {
                return;
            }
        } else {
            profile
        };
        let shared = profile.shared_folder();
        let dir = dirs::document_dir().unwrap_or_else(config::root);
        let save = cx.prompt_for_new_path(
            &dir,
            Some(if template {
                "Cloud-template.json"
            } else if profile.0.get("RequestURL").is_some() {
                "Uploader.sxcu"
            } else {
                "Storage.json"
            }),
        );
        cx.spawn(async move |weak, cx| {
            let selection = save.await;
            let _ = weak.update(cx, move |s, cx| match selection {
                Ok(Ok(Some(path))) => s.run(
                    tr!("Exporting profile…", "Экспортирую профиль…"),
                    cx,
                    move || profile.export(&path),
                    move |s, _, cx| {
                        s.message(
                            if template {
                                tr!(
                                    "Template saved without credentials",
                                    "Шаблон сохранён без данных доступа"
                                )
                            } else if shared {
                                tr!("Folder profile exported", "Профиль папки экспортирован")
                            } else {
                                tr!(
                                    "Saved profile with credentials",
                                    "Профиль сохранён с ключами доступа"
                                )
                            },
                            cx,
                        )
                    },
                ),
                Ok(Ok(None)) => s.message(tr!("Export cancelled", "Экспорт отменён"), cx),
                _ => s.fail(
                    tr!(
                        "Could not select the file location",
                        "Не удалось выбрать место для файла"
                    ),
                    cx,
                ),
            });
        })
        .detach()
    }
    fn commit_profile(&mut self, cx: &mut Cx) {
        let Some((i, state)) = &self.draft else {
            return;
        };
        let mut profile = match state.read(cx) {
            Ok(p) => p,
            Err(e) => {
                self.fail(e, cx);
                return;
            }
        };
        if profile.shared_folder() {
            if !matches!(state, view::ProfileFields::Folder(_)) {
                return self.fail(
                    tr!(
                        "Use the Shared folder template",
                        "Выберите шаблон «Общая папка»"
                    ),
                    cx,
                );
            }
            profile.0["RustXFolderApproved"] = true.into();
        }
        let mut cfg = self.config.clone();
        if *i < cfg.profiles.len() {
            if !profile.shortens_urls() && cfg.shortener == Some(*i) {
                cfg.shortener = None;
            }
            if !profile.shares_urls() && cfg.sharer == Some(links::ShareVia::Profile(*i)) {
                cfg.sharer = None;
            }
            for (kind, slot) in [
                ("img", &mut cfg.image),
                ("file", &mut cfg.file),
                ("text", &mut cfg.text),
            ] {
                if *slot == Some(*i) && !profile.supports(kind) {
                    *slot = None;
                }
            }
            cfg.profiles[*i] = profile.into()
        } else {
            if profile.shortens_urls() {
                cfg.shortener.get_or_insert(cfg.profiles.len());
            }
            if profile.shares_urls() {
                cfg.sharer
                    .get_or_insert(links::ShareVia::Profile(cfg.profiles.len()));
            }
            if !profile.links_only()
                && !profile.shared_folder()
                && cloud::Service::of(&profile).is_none()
                && hosted::Hosted::of(&profile).is_none()
                && hosted::storage::kind(&profile).is_none()
            {
                if profile.supports("img") {
                    cfg.image.get_or_insert(cfg.profiles.len());
                }
                if profile.supports("file") {
                    cfg.file.get_or_insert(cfg.profiles.len());
                }
            }
            cfg.profiles.push(profile.into());
        }
        cfg.auto = false;
        cfg.trust_shortener = false;
        cfg.pause_folders();
        if self.locked {
            self.fail(
                tr!(
                    "Could not open the profile store",
                    "Не удалось открыть хранилище профилей"
                ),
                cx,
            );
            return;
        }
        if let Err(e) = cfg.save() {
            self.fail(e, cx);
            return;
        }
        self.config = cfg;
        self.refresh_folders(cx);
        self.draft = None;
        self.message(
            tr!(
                "Profile saved · automatic uploads off",
                "Профиль сохранён · автоотправка выключена"
            ),
            cx,
        )
    }
    fn import(&mut self, path: PathBuf, cx: &mut Cx) {
        let cfg = self.config.clone();
        self.run(
            tr!("Reading settings…", "Читаю настройки…"),
            cx,
            move || cfg.import(&path),
            |s, (cfg, msg), cx| {
                s.config = cfg;
                s.inbox.leave();
                s.refresh_folders(cx);
                s.workflow_key = None;
                s.edit_route = None;
                s.page = Page::Servers;
                s.message(msg, cx);
                s.listen(cx);
                s.save(cx)
            },
        )
    }
    fn pick(&mut self, kind: &'static str, cx: &mut Cx) {
        self.pick_with(kind, self.config.snapshot(None), cx)
    }
    fn pick_with(&mut self, kind: &'static str, plan: Arc<Config>, cx: &mut Cx) {
        let folder = matches!(kind, "folder" | "flow-folder" | "send-folder" | "watch");
        let workflow_key = self.workflow_key;
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: !folder,
            directories: folder,
            multiple: kind == "file",
            prompt: Some(
                match kind {
                    "send-folder" => tr!("Upload folder", "Отправить папку"),
                    "watch" => tr!("Watch folder", "Отслеживать папку"),
                    "folder" | "flow-folder" => tr!("Capture folder", "Папка снимков"),
                    "import" => tr!("ShareX settings", "Настройки ShareX"),
                    "effect-preset" => tr!(
                        "ShareX effects · .sxie or JSON",
                        "Эффекты ShareX · .sxie или JSON"
                    ),
                    "history" => tr!("ShareX History.json", "История ShareX · History.json"),
                    "edit" | "effects" | "beautify" => tr!("Open image", "Открыть изображение"),
                    "pin" => tr!("Pin image", "Закрепить изображение"),
                    _ => tr!("Upload file", "Загрузить файл"),
                }
                .into(),
            ),
        });
        cx.spawn(async move |weak, cx| {
            if let Ok(Ok(Some(mut paths))) = picker.await {
                if matches!(kind, "file" | "send-folder") {
                    let _ = weak.update(cx, move |s, cx| s.review_files(paths, plan, cx));
                    return;
                }
                let Some(path) = paths.pop() else { return };
                let _ = weak.update(cx, move |s, cx| match kind {
                    "import" => s.import(path, cx),
                    "watch" => s.add_folder(path, cx),
                    "effect-preset" => s.run(
                        tr!("Reading preset…", "Читаю пресет…"),
                        cx,
                        move || effects::load(&path),
                        |s, steps, cx| {
                            s.config.preset = steps;
                            s.message(tr!("Preset saved", "Пресет сохранён"), cx);
                            s.save(cx)
                        },
                    ),
                    "flow-folder" => {
                        if let Some(i) = workflow_key
                            && s.workflow_key == workflow_key
                            && let Some(b) = s.config.keys.get_mut(i)
                        {
                            b.workflow.folder = Some(path);
                            s.save(cx)
                        }
                    }
                    "history" => s.run(
                        tr!("Reading history…", "Читаю историю…"),
                        cx,
                        move || history::read(&path),
                        |s, rows, cx| {
                            let added = history::merge(&mut s.config.history, rows);
                            s.history_filter = history::Filter::All;
                            if added > 0 {
                                s.message(
                                    tr_format!(
                                        "Added {added} entries from ShareX",
                                        "Записей из ShareX добавлено · {added}"
                                    ),
                                    cx,
                                );
                                s.save(cx)
                            } else if s.config.history.len() >= history::LIMIT {
                                s.fail(
                                    tr!(
                                        "History full. Remove entries before importing",
                                        "История заполнена. Освободите место перед импортом"
                                    ),
                                    cx,
                                )
                            } else {
                                s.message(
                                    tr!(
                                        "No new local captures in this file",
                                        "В этом файле нет новых локальных снимков"
                                    ),
                                    cx,
                                )
                            }
                        },
                    ),
                    "edit" => s.edit_input(region::Input::File(path), plan, cx),
                    "effects" | "beautify" => {
                        s.edit_input(region::Input::Effects(path, kind == "beautify"), plan, cx)
                    }
                    "pin" => s.pin_input(region::Input::File(path), plan.pin_options, cx),
                    "folder" => {
                        s.config.folder = path;
                        s.save(cx)
                    }
                    _ => unreachable!(),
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
            if e.key == "," {
                keys.push_str("OemComma");
            } else {
                keys.push_str(&e.key.to_ascii_uppercase());
            }
            if let Some(combo) = native::combo(&keys) {
                if self
                    .config
                    .keys
                    .iter()
                    .enumerate()
                    .any(|(n, b)| n != i && native::combo(&b.keys) == Some(combo))
                {
                    self.fail(
                        tr!(
                            "RustX already uses this shortcut",
                            "Это сочетание уже назначено в RustX"
                        ),
                        cx,
                    );
                    self.listen(cx);
                    return;
                }
                if let Some(job) = new_job {
                    self.job_group = None;
                    self.config.keys.push(config::Binding {
                        workflow: Default::default(),
                        keys,
                        job: job.into(),
                        profile: None,
                    });
                } else if let Some(binding) = self.config.keys.get_mut(i) {
                    binding.keys = keys;
                }
                self.message(tr!("Shortcut saved", "Сочетание сохранено"), cx);
                self.save(cx)
            } else {
                self.fail(
                    tr!(
                        "Use a letter or digit with Ctrl, Shift or Alt, or F1–F24",
                        "Используйте букву или цифру с Ctrl, Shift, Alt либо F1–F24"
                    ),
                    cx,
                )
            }
        } else {
            self.message("", cx)
        }
        self.listen(cx);
    }
    fn clip(&mut self, format: clips::Format, cx: &mut Cx) {
        let Some([start, duration]) = &self.clip_inputs else {
            return;
        };
        match clips::Clip::new(format, &start.read(cx).value(), &duration.read(cx).value()) {
            Ok(clip) => self.utility(utilities::Operation::Clip(clip), cx),
            Err(error) => self.fail(error, cx),
        }
    }
    fn utility(&mut self, op: utilities::Operation, cx: &mut Cx) {
        self.utility_with(op, self.config.snapshot(None), cx)
    }
    fn utility_with(&mut self, op: utilities::Operation, cfg: Arc<Config>, cx: &mut Cx) {
        if self.busy {
            return;
        }
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: op.multiple(),
            prompt: Some(
                if op.multiple() {
                    tr!("Select images", "Выберите изображения")
                } else {
                    tr!("Choose a file", "Выберите файл")
                }
                .into(),
            ),
        });
        cx.spawn(async move |weak, cx| {
            if let Ok(Ok(Some(paths))) = picker.await
                && !paths.is_empty()
            {
                let _ = weak.update(cx, move |s, cx| {
                    s.run(
                        tr!("Processing…", "Обрабатываю…"),
                        cx,
                        move || utilities::apply(op, &paths, &cfg),
                        |s, out, cx| match out {
                            utilities::Output::Text(text) => {
                                cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                                s.message(tr_format!("Copied · {text}", "В буфере · {text}"), cx)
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
                    related: Default::default(),
                    when: chrono::Local::now().format("%d.%m  %H:%M").to_string(),
                    path,
                    url: None,
                },
            );
        }
        self.config.history.truncate(history::LIMIT);
        self.history_filter = history::Filter::All;
        self.page = Page::Capture;
        self.message(
            tr_format!("Saved locally · {n}", "Сохранено локально · {n}"),
            cx,
        );
        self.save(cx)
    }
    fn qr(&mut self, cx: &mut Cx) {
        let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) else {
            self.fail(
                tr!("Copy text or a link first", "Скопируйте текст или ссылку"),
                cx,
            );
            return;
        };
        self.show_qr(text, cx)
    }
    fn show_qr(&mut self, text: String, cx: &mut Cx) {
        self.run(
            tr!("Creating QR code…", "Создаю QR-код…"),
            cx,
            move || recognize::encode(&text),
            |s, image, cx| {
                region::center_pin(
                    editor::render(image::DynamicImage::ImageRgb8(image).into_rgba8()),
                    s.config.pin_options,
                    cx,
                );
                s.message(
                    tr!(
                        "QR code pinned · right-click to close",
                        "QR-код закреплён · ПКМ закрывает"
                    ),
                    cx,
                )
            },
        )
    }
    fn paste_image(&mut self, cx: &mut Cx) {
        self.paste_with(self.config.snapshot(None), cx)
    }
    fn paste_with(&mut self, plan: Arc<Config>, cx: &mut Cx) {
        if self.busy {
            return;
        }
        let image = region::Input::clipboard(cx);
        if let Some(input) = image {
            self.edit_input(input, plan, cx)
        } else {
            self.fail(
                tr!("Copy an image first", "Сначала скопируйте изображение"),
                cx,
            )
        }
    }
    fn pin_input(&mut self, input: region::Input, options: region::PinOptions, cx: &mut Cx) {
        self.run(
            tr!("Opening image…", "Открываю изображение…"),
            cx,
            move || input.decode().map(editor::render),
            move |s, img, cx| {
                region::center_pin(img, options, cx);
                s.message(
                    tr!(
                        "Pinned · right-click to close",
                        "Фрагмент закреплён · ПКМ закрывает"
                    ),
                    cx,
                )
            },
        )
    }
    fn edit(&mut self, path: PathBuf, cx: &mut Cx) {
        self.edit_input(region::Input::File(path), self.config.snapshot(None), cx)
    }
    fn edit_input(&mut self, path: region::Input, plan: Arc<Config>, cx: &mut Cx) {
        self.edit_input_at(path, plan, None, cx)
    }
    fn edit_input_at(
        &mut self,
        path: region::Input,
        plan: Arc<Config>,
        location: Option<native::Rect>,
        cx: &mut Cx,
    ) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.message(tr!("Opening editor…", "Открываю редактор…"), cx);
        let direct_effects = matches!(path, region::Input::Effects(..));
        let task = region::select(
            cx,
            plan.output.finish(),
            false,
            false,
            0,
            Some(path),
            region::EditorOptions {
                guides: plan.guides,
                pixel_template: plan.pixel_template.clone(),
                effects: plan.effects,
                preset: if plan.effects || direct_effects {
                    plan.preset.clone()
                } else {
                    Vec::new()
                },
                ..Default::default()
            },
        );
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |s, cx| {
                s.busy = false;
                match result {
                    Ok(Some(mut choice)) => {
                        choice.finish_review(location, &mut s.last);
                        s.finish_region(choice, plan, false, cx)
                    }
                    Ok(None) => s.message(tr!("Editor closed", "Редактор закрыт"), cx),
                    Err(e) => s.fail(e, cx),
                }
            });
        })
        .detach()
    }
    fn finish_frame(&mut self, out: post::FrameResult, plan: Arc<Config>, cx: &mut Cx) {
        self.finish_frame_at(out, plan, None, cx)
    }
    fn finish_frame_at(
        &mut self,
        out: post::FrameResult,
        plan: Arc<Config>,
        location: Option<native::Rect>,
        cx: &mut Cx,
    ) {
        use post::FrameResult;
        let pin = |image, cx: &mut Cx| match location {
            Some(rect) => region::pin(image, rect, plan.pin_options, cx),
            None => region::center_pin(image, plan.pin_options, cx),
        };
        match out {
            FrameResult::Saved(path) => self.add(path, plan, false, false, cx),
            FrameResult::SaveAs(frame) => self.save_as(
                move || image::DynamicImage::ImageRgb8(frame).into_rgba8(),
                plan,
                cx,
            ),
            FrameResult::Review(frame) => {
                self.edit_input_at(region::Input::Frame(frame), plan, location, cx)
            }
            FrameResult::Photo(doc) => self.edit_capture_photo(doc, cx),
            FrameResult::Clipboard(item) => {
                cx.write_to_clipboard(item);
                self.message(
                    tr!(
                        "Copied without saving a file",
                        "Скопировано без сохранения файла"
                    ),
                    cx,
                )
            }
            FrameResult::PinAndCopy(image, item) => {
                cx.write_to_clipboard(item);
                pin(image, cx);
                self.message(tr!("Pinned and copied", "Закреплено и скопировано"), cx)
            }
            FrameResult::Pin(image) => {
                pin(image, cx);
                self.message(
                    tr!(
                        "Pinned without saving a file",
                        "Закреплено без сохранения файла"
                    ),
                    cx,
                )
            }
        }
    }
    fn choose_source(&mut self, plan: Arc<Config>, cx: &mut Cx) {
        self.sources = Some((native::sources(self.window), plan));
        self.page = Page::Capture;
        self.message(
            tr!(
                "Choose a display or an open window · Esc to cancel",
                "Выберите монитор или открытое окно · Esc для отмены"
            ),
            cx,
        );
    }
    fn capture_source(&mut self, source: native::CaptureSource, cx: &mut Cx) {
        if self.busy {
            return;
        }
        let plan = self
            .sources
            .take()
            .map(|(_, plan)| plan)
            .unwrap_or_else(|| self.config.snapshot(None));
        self.capture_target(source, plan, false, cx)
    }
    fn capture_target(
        &mut self,
        source: native::CaptureSource,
        plan: Arc<Config>,
        require_title: bool,
        cx: &mut Cx,
    ) {
        let id = self.window;
        let restore = native::hide(id);
        let cfg = plan.clone();
        let initial = source.activate();
        self.run(
            tr!("Capturing selection…", "Снимаю выбранную область…"),
            cx,
            move || {
                let result = (|| {
                    initial?;
                    media::wait_for_capture(cfg.delay.millis());
                    let r = source.current()?;
                    if require_title {
                        source.check_title()?;
                    }
                    let frame = native::grab(r, cfg.cursor)?;
                    if require_title {
                        source.check_title()?;
                    }
                    anyhow::ensure!(
                        source.current()? == r,
                        tr!(
                            "The selection changed during capture",
                            "Во время захвата область изменилась"
                        )
                    );
                    post::finish_frame(frame, &cfg)
                })();
                if restore {
                    native::show(id)
                }
                result
            },
            move |s, out, cx| s.finish_frame(out, plan, cx),
        )
    }
    fn capture(&mut self, job: &str, binding: Option<&config::Binding>, cx: &mut Cx) {
        if matches!(job, "Restore" | "OpenMainWindow") {
            if !cfg!(feature = "visual-tests") {
                native::show(self.window);
            }
            return;
        }
        let auto_scroll = job == "AutoScrollingCapture";
        if auto_scroll && (self.stop_auto_scroll(cx) || cfg!(any(test, feature = "visual-tests"))) {
            return;
        }
        if matches!(
            job,
            "ToggleActionsToolbar" | "ToggleTrayMenu" | "ExitShareX"
        ) {
            return self.popup(job, cx);
        }
        if job == "PhotoEditor" {
            return self.photo_editor(cx);
        }
        if job == "PixelEditor" {
            return self.pixel_editor(cx);
        }
        if job == "NetworkMonitor" {
            return self.network_monitor(cx);
        }
        if job == "MonitorTest" {
            if self.busy || self.recording.is_some() {
                return self.message(
                    tr!(
                        "Finish the current task first",
                        "Сначала завершите текущую задачу"
                    ),
                    cx,
                );
            }
            return self.monitor_test(cx);
        }
        if job == "DisableHotkeys" {
            if self.editing.is_some() {
                return;
            }
            self.config.keys_paused = !self.config.keys_paused;
            self.message(
                if self.config.keys_paused {
                    tr!("Shortcuts paused", "Горячие клавиши отключены")
                } else {
                    tr!("Shortcuts enabled", "Горячие клавиши включены")
                },
                cx,
            );
            self.listen(cx);
            self.save(cx);
            return;
        }
        if job == "MouseHighlighter" {
            return self.toggle_highlights(self.config.snapshot(binding).highlighter, cx);
        }
        if job == "StopUploads" {
            let folders = self.config.watches.iter().any(|r| r.automatic);
            if folders {
                self.config.pause_folders();
                self.refresh_folders(cx);
                self.save(cx);
            }
            if self.download.is_some() {
                return self.close_download(cx);
            }
            if folders && !self.batch.as_ref().is_some_and(|q| q.active) {
                return self.message(
                    tr!(
                        "Watch folders switched to review · current transfer can finish",
                        "Папки переведены на проверку · начатая отправка завершится"
                    ),
                    cx,
                );
            }
            return self.stop_batch(cx);
        }
        if job == "StopAutoCapture" || (job == "AutoCapture" && self.series.is_some()) {
            if let Some(stop) = &self.series {
                stop.store(true, std::sync::atomic::Ordering::Relaxed);
                self.message(tr!("Stopping timed captures…", "Останавливаю серию…"), cx);
            } else {
                self.message(
                    tr!("No timed captures in progress", "Нет активной серии"),
                    cx,
                );
            }
            return;
        }
        let recording = jobs::Recorder::from_job(job);
        let video = recording.is_some();
        if let Some(tx) = &self.countdown {
            if matches!(job, "StopScreenRecording" | "AbortScreenRecording")
                || recording.is_some_and(|r| !r.start_only)
            {
                let _ = tx.try_send(false);
            }
            return;
        }
        if self.recording.is_some() && recording.is_some_and(|r| r.start_only) {
            return self.message(tr!("Already recording", "Уже идёт запись"), cx);
        }
        if (video && self.recording.is_some())
            || matches!(
                job,
                "StopScreenRecording"
                    | "PauseScreenRecording"
                    | "AbortScreenRecording"
                    | "ReframeRecording"
            )
        {
            return self.recording_action(job, cx);
        }
        if self.text_draft.is_some() {
            if !cfg!(feature = "visual-tests") {
                native::show(self.window);
            }
            if !self.busy {
                self.message(
                    tr!(
                        "Finish the text draft or press Esc",
                        "Завершите работу с текстом или нажмите Esc"
                    ),
                    cx,
                );
            }
            return;
        }
        if self.index_panel.is_some() {
            if !cfg!(feature = "visual-tests") {
                native::show(self.window);
            }
            if !matches!(job, "Restore" | "OpenMainWindow") && !self.busy {
                self.message(
                    tr!(
                        "Finish the folder list or press Esc",
                        "Завершите работу со списком или нажмите Esc"
                    ),
                    cx,
                );
            }
            return;
        }
        if self.viewer.is_some() {
            if !cfg!(feature = "visual-tests") {
                native::show(self.window);
            }
            if matches!(
                job,
                "Metadata" | "ImageViewer" | "BackgroundRemover" | "AnalyzeImage"
            ) {
                return self.pick_viewer(job, self.config.snapshot(binding), cx);
            }
            if !matches!(job, "Restore" | "OpenMainWindow") && !self.busy {
                self.message(
                    tr!(
                        "Close the viewer with Esc first",
                        "Сначала закройте просмотр клавишей Esc"
                    ),
                    cx,
                );
            }
            return;
        }
        if self.photos.is_some() {
            if !cfg!(feature = "visual-tests") {
                native::show(self.window);
            }
            if !matches!(job, "Restore" | "OpenMainWindow") && !self.busy {
                self.message(
                    tr!(
                        "Finish editing the images or press Esc",
                        "Завершите обработку изображений или нажмите Esc"
                    ),
                    cx,
                );
            }
            return;
        }
        if self.trim.is_some() && !matches!(job, "Restore" | "OpenMainWindow") {
            if !cfg!(feature = "visual-tests") {
                native::show(self.window);
            }
            return self.message(
                tr!(
                    "Finish trimming or press Esc",
                    "Завершите обрезку или нажмите Esc"
                ),
                cx,
            );
        }
        if self.busy {
            return;
        }
        if self.batch.is_some() {
            native::show(self.window);
            self.message(
                tr!(
                    "Close the upload queue first",
                    "Сначала закройте очередь отправки"
                ),
                cx,
            );
            return;
        }
        if self.file_form.as_ref().is_some_and(|f| f.dirty(cx)) {
            if !cfg!(feature = "visual-tests") {
                native::show(self.window);
            }
            return self.message(
                tr!(
                    "Save file rules or press Esc first",
                    "Сохраните правила или нажмите Esc"
                ),
                cx,
            );
        }
        self.file_form = None;
        self.sheet = None;
        self.download = None;
        self.inbox.leave();
        let plan = self.config.snapshot(binding);
        self.pin_menu = None;
        self.bar_editor = false;
        if jobs::window_tool(job) {
            return self.desktop_action(job, &plan, cx);
        }
        self.window_panel = None;
        if job == "IndexFolder" {
            if !cfg!(feature = "visual-tests") {
                native::show(self.window);
            }
            return self.pick_index(plan, cx);
        }
        if job == "UploadText" {
            return self.open_text(plan, cx);
        }
        if job == "PinToScreenMenu" {
            self.clear_review(cx);
            self.sources = None;
            self.page = Page::Capture;
            self.pin_menu = Some(binding.cloned().unwrap_or_else(|| config::Binding {
                workflow: Default::default(),
                job: job.into(),
                keys: String::new(),
                profile: None,
            }));
            native::show(self.window);
            self.message(
                tr!(
                    "Choose an image to pin · Esc to cancel",
                    "Выберите изображение · Esc для отмены"
                ),
                cx,
            );
            return;
        }
        if matches!(
            job,
            "Metadata" | "ImageViewer" | "BackgroundRemover" | "AnalyzeImage"
        ) {
            if !cfg!(feature = "visual-tests") {
                native::show(self.window);
            }
            return self.pick_viewer(job, plan, cx);
        }
        if let Some(kind) = photos::Kind::from_job(job) {
            if !cfg!(feature = "visual-tests") {
                native::show(self.window);
            }
            return self.pick_photos(kind, plan, cx);
        }
        if let Some(action) = clips::timeline::Action::parse(job) {
            if !cfg!(feature = "visual-tests") {
                native::show(self.window);
            }
            return self.pick_trim(action, plan, cx);
        }
        if let Some(op) = jobs::utility(job) {
            native::show(self.window);
            return self.utility_with(op, plan, cx);
        }
        match job {
            "PinToScreenFromClipboard" => {
                if let Some(input) = region::Input::clipboard(cx) {
                    self.pin_input(input, plan.pin_options, cx)
                } else {
                    self.fail(
                        tr!("Copy an image first", "Сначала скопируйте изображение"),
                        cx,
                    )
                }
                return;
            }
            "PinToScreenFromFile" => return self.pick_with("pin", plan, cx),
            "PinToScreenCloseAll" => {
                region::close_pins(cx);
                return;
            }
            "FileUpload" => return self.pick_with("file", plan, cx),
            "UploadURL" => return self.open_download(plan, None, cx),
            "FolderUpload" => return self.pick_with("send-folder", plan, cx),
            "DragDropUpload" => {
                native::show(self.window);
                self.clear_review(cx);
                self.sources = None;
                self.batch = Some(batch::Queue::new(plan));
                self.page = Page::Capture;
                return self.message(
                    tr!(
                        "Drop files or a folder here",
                        "Перетащите сюда файлы или папку"
                    ),
                    cx,
                );
            }
            "ClipboardUpload" | "ClipboardUploadWithContentViewer" | "ShortenURL" => {
                return self.review_clipboard(plan, job == "ShortenURL", cx);
            }
            "FormatClipboardURL" | "LastUpload" => {
                native::show(self.window);
                let link = if job == "LastUpload" {
                    let Some(last) = self.last_link.clone() else {
                        return self.message(
                            tr!("No uploads this session", "В этом сеансе ещё нет загрузок"),
                            cx,
                        );
                    };
                    last
                } else {
                    let text = cx
                        .read_from_clipboard()
                        .and_then(|item| item.text())
                        .unwrap_or_default();
                    let url = text.trim();
                    if let Err(e) = upload::check_url(url) {
                        return self.fail(e, cx);
                    }
                    Arc::new(links::Link {
                        url: url.into(),
                        time: chrono::Local::now(),
                        ..Default::default()
                    })
                };
                self.clear_review(cx);
                self.sources = None;
                self.page = Page::Capture;
                return self.show_link_with(link, &plan, cx);
            }
            "OpenScreenshotsFolder" => {
                if let Err(e) = std::fs::create_dir_all(&plan.folder) {
                    self.fail(e, cx)
                } else {
                    cx.reveal_path(&plan.folder)
                }
                return;
            }
            "OpenHistory" | "OpenImageHistory" => {
                self.history_filter = if job == "OpenHistory" {
                    history::Filter::All
                } else {
                    history::Filter::Photos
                };
                self.page = Page::Capture;
                self.sources = None;
                native::show(self.window);
                cx.notify();
                return;
            }
            "WindowMenu" => {
                if let Some(title) = binding.and_then(|b| b.workflow.window_title.as_deref()) {
                    self.sources = None;
                    return match native::CaptureSource::named(native::sources(self.window), title) {
                        Ok(source) => self.capture_target(source, plan, true, cx),
                        Err(error) => self.fail(error, cx),
                    };
                }
                native::show(self.window);
                return self.choose_source(plan, cx);
            }
            "RectangleTransparent" => return self.live_capture(plan, cx),
            "QRCode" => return self.qr(cx),
            "ImageEditor" => return self.pick_with("edit", plan, cx),
            "ImageEffects" => return self.pick_with("effects", plan, cx),
            "ImageBeautifier" => return self.pick_with("beautify", plan, cx),
            "ImageEditorFromClipboard" => return self.paste_with(plan, cx),
            _ => {}
        }
        let region = video
            || matches!(
                job,
                "RectangleRegion"
                    | "ScrollingCapture"
                    | "AutoScrollingCapture"
                    | "AutoCapture"
                    | "StartAutoCapture"
                    | "OCR"
                    | "PinToScreen"
                    | "ScanQR"
                    | "ColorPicker"
                    | "Ruler"
            );
        let mut review = None;
        if matches!(job, "AutoCapture" | "StartAutoCapture") {
            review = plan.series_region.map(region::Input::Preset);
        }
        if let Some(rec) = recording {
            match rec.area {
                jobs::Area::Choose => {}
                jobs::Area::FollowWindow => return self.begin_window_recording(plan, rec.gif, cx),
                jobs::Area::Window => match native::active() {
                    Ok(r) => review = Some(region::Input::Preset(r)),
                    Err(e) => {
                        self.fail(e, cx);
                        return;
                    }
                },
                jobs::Area::Fixed => match &plan.region {
                    Some(area) if area.shaped() => {
                        self.fail(
                            tr!(
                                "Save a rectangular region for recording",
                                "Для записи сохраните прямоугольную область"
                            ),
                            cx,
                        );
                        return;
                    }
                    Some(area) => review = Some(region::Input::Preset(area.rect)),
                    None => {
                        self.fail(
                            tr!(
                                "Save a region in Settings first",
                                "Сначала сохраните область в настройках"
                            ),
                            cx,
                        );
                        return;
                    }
                },
            }
        }
        let target = match job {
            "LastRegion" | "CustomRegion" => match if job == "LastRegion" {
                &self.last
            } else {
                &plan.region
            } {
                Some(saved) => {
                    review = saved.review_input(plan.cursor, plan.delay.millis());
                    Some(saved.rect)
                }
                None => {
                    self.fail(
                        tr!(
                            "Select a region and save its position first",
                            "Сначала выделите область и сохраните её координаты"
                        ),
                        cx,
                    );
                    return;
                }
            },
            "Monitor" => Some(native::monitor()),
            "ActiveWindow" => None,
            _ => Some(native::desktop()),
        };
        let restore = native::hide(self.window);
        if region || review.is_some() {
            // Remember the active client before the overlay takes focus. Never
            // redirect a wheel request to whichever window happens to be next.
            let scroll_root = if auto_scroll {
                match native::RecordingWindow::active() {
                    Ok(root) => Some(root),
                    Err(_) => {
                        if restore {
                            native::show_inactive(self.window);
                        }
                        let error = tr!(
                            "Activate the window to scroll and try again.",
                            "Активируйте окно для прокрутки и повторите."
                        );
                        self.fail(error, cx);
                        if let Some(keys) = &self.keys {
                            keys.notice(error);
                        }
                        return;
                    }
                }
            } else {
                None
            };
            let action = match job {
                "ScrollingCapture" | "AutoScrollingCapture" => region::Finish::Scroll,
                "AutoCapture" | "StartAutoCapture" => region::Finish::Interval,
                "OCR" => region::Finish::Ocr,
                "ScanQR" => region::Finish::ScanQr,
                "ColorPicker" => region::Finish::Pick,
                "Ruler" => region::Finish::Measure,
                "PinToScreen" => region::Finish::Pin,
                _ if recording.is_some_and(|r| r.gif) => region::Finish::Gif,
                _ if video => region::Finish::Video,
                _ => plan.output.finish(),
            };
            let select = region::select(
                cx,
                action,
                !auto_scroll && plan.quick && !plan.review && review.is_none(),
                plan.cursor,
                if video { 0 } else { plan.delay.millis() },
                review,
                region::EditorOptions {
                    auto_scroll,
                    last: self.last.clone(),
                    windows: plan.detect_windows,
                    controls: plan.detect_controls,
                    guides: plan.guides,
                    tool_layout: plan.tool_layout.clone(),
                    pixel_template: plan.pixel_template.clone(),
                    effects: plan.effects
                        && matches!(job, "RectangleRegion" | "LastRegion" | "CustomRegion"),
                    preset: if plan.effects {
                        plan.preset.clone()
                    } else {
                        Vec::new()
                    },
                },
            );
            self.busy = true;
            cx.spawn(async move |weak, cx| {
                let result = select.await;
                let _ = weak.update(cx, move |s, cx| {
                    s.busy = false;
                    let id = s.window;
                    selection_finished(
                        &mut s.last,
                        result.as_ref().ok().and_then(Option::as_ref),
                        restore,
                        || native::show(id),
                        || native::minimize(id),
                    );
                    match result {
                        Ok(Some(choice)) => {
                            if let Some(root) = scroll_root
                                && choice.action == region::Finish::Scroll
                            {
                                s.begin_auto_scroll(root, choice.rect, plan, restore, cx);
                            } else {
                                s.finish_region(choice, plan, restore, cx);
                            }
                        }
                        Err(e) => {
                            if video && !restore {
                                native::show(id);
                            }
                            s.fail(e, cx)
                        }
                        Ok(None) => s.message(tr!("Selection cancelled", "Выделение отменено"), cx),
                    }
                });
            })
            .detach();
            return;
        }
        let location = match job {
            "LastRegion" | "CustomRegion" => target,
            _ => None,
        };
        let cfg = plan.clone();
        let id = self.window;
        self.run(
            tr!("Capturing screen…", "Снимаю экран…"),
            cx,
            move || {
                let result = media::capture_frame(target, cfg.cursor, cfg.delay.millis())
                    .and_then(|frame| post::finish_frame(frame, &cfg));
                if restore {
                    native::show(id)
                }
                result
            },
            move |s, out, cx| s.finish_frame_at(out, plan, location, cx),
        )
    }
    fn stop_auto_scroll(&mut self, cx: &mut Cx) -> bool {
        let Some(stop) = &self.auto_scroll else {
            return false;
        };
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        self.message(
            tr!("Finishing scrolling capture…", "Завершаю длинный снимок…"),
            cx,
        );
        true
    }

    fn begin_auto_scroll(
        &mut self,
        root: native::RecordingWindow,
        area: native::Rect,
        plan: Arc<Config>,
        restore: bool,
        cx: &mut Cx,
    ) {
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.auto_scroll = Some(stop.clone());
        self.run(
            tr!(
                "Auto-scrolling · repeat shortcut to save · Esc to cancel",
                "Автопрокрутка · повторите сочетание для сохранения · Esc отменяет"
            ),
            cx,
            move || Ok(sequence::automatic(root, area, &plan, &stop)),
            move |s, result, cx| {
                s.auto_scroll = None;
                if restore {
                    native::show_inactive(s.window);
                }
                let notice = match result {
                    Ok(Some((path, end, height))) => {
                        s.last = Some(region::Remembered::live(area));
                        s.local_files(vec![path], cx);
                        let text = if let Some(warning) = end.warning() {
                            warning.to_owned()
                        } else {
                            tr_format!(
                                "Scrolling capture saved · {height} px",
                                "Длинный снимок сохранён · {height} пкс"
                            )
                        };
                        if s.error {
                            s.fail(format!("{text} · {}", s.status), cx);
                        } else if end.warning().is_some() {
                            s.fail(&text, cx);
                        } else {
                            s.message(text.clone(), cx);
                        }
                        text
                    }
                    Ok(None) => {
                        let text = tr!("Scrolling capture cancelled", "Длинный снимок отменён");
                        s.message(text, cx);
                        text.into()
                    }
                    Err(error) => {
                        s.fail(error, cx);
                        tr!(
                            "Auto-scroll stopped. Open RustX for details.",
                            "Автопрокрутка остановлена. Подробности в RustX."
                        )
                        .into()
                    }
                };
                if let Some(keys) = &s.keys {
                    keys.notice(&notice);
                }
            },
        )
    }

    fn finish_region(
        &mut self,
        choice: region::Choice,
        plan: Arc<Config>,
        restore: bool,
        cx: &mut Cx,
    ) {
        use region::Finish::*;
        let remembered = region::Remembered::live(choice.rect);
        let region::Choice {
            scene,
            rect,
            action,
        } = choice;
        let mut plan = plan;
        if scene.effects.is_some() && plan.auto {
            Arc::make_mut(&mut plan).auto = false;
        }
        let cfg = plan.clone();
        match action {
            Pick => {}
            Measure => self.message(tr!("Measurement copied", "Размеры скопированы"), cx),
            Interval => {
                let id = self.window;
                let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
                self.series = Some(stop.clone());
                self.run(
                    tr!(
                        "Timed captures · Esc to stop",
                        "Серия снимков · Esc для остановки"
                    ),
                    cx,
                    move || {
                        let res = sequence::interval(rect, &cfg, &stop);
                        if restore {
                            native::show(id);
                        }
                        Ok(res)
                    },
                    move |s, (paths, result), cx| {
                        s.series = None;
                        if !paths.is_empty() {
                            s.last = Some(remembered);
                            s.local_files(paths, cx)
                        } else {
                            s.message(tr!("Timed captures cancelled", "Серия отменена"), cx)
                        }
                        if let Err(e) = result {
                            s.fail(e, cx)
                        }
                    },
                )
            }
            Scroll => {
                let id = self.window;
                self.run(
                    tr!("Capturing · Esc to stop", "Идёт съёмка · Esc для остановки"),
                    cx,
                    move || {
                        let res = sequence::scroll(rect, &cfg);
                        if restore {
                            native::show(id);
                        }
                        res
                    },
                    move |s, (path, end), cx| {
                        s.last = Some(remembered);
                        s.local_files(vec![path], cx);
                        if let Some(warning) = end.warning() {
                            if s.error {
                                s.fail(format!("{warning} · {}", s.status), cx)
                            } else {
                                s.fail(warning, cx)
                            }
                        }
                    },
                )
            }
            Ocr | ScanQr => self.run(
                tr!("Recognizing…", "Распознаю…"),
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
                    s.message(tr!("Result copied", "Результат скопирован"), cx)
                },
            ),
            Video | Gif => {
                if self.recording.is_some() {
                    if restore {
                        native::show(self.window)
                    }
                    self.fail(tr!("Already recording", "Уже идёт запись"), cx);
                    return;
                }
                self.begin_recording(remembered, plan, action == Gif, restore, cx);
            }
            Pin => self.run(
                tr!("Pinning…", "Закрепляю фрагмент…"),
                cx,
                move || post::pin_frame(scene.flatten(), &cfg),
                move |s, result, cx| s.finish_frame_at(result, plan, Some(rect), cx),
            ),
            Copy => self.run(
                tr!("Copying…", "Копирую…"),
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
                    s.message(tr!("Selection copied", "Фрагмент в буфере обмена"), cx)
                },
            ),
            Choose => self.message(tr!("Choose an action", "Выберите действие"), cx),
            SaveAs => self.save_as(move || scene.flatten(), plan, cx),
            Save if plan.output == workflow::Output::PhotoEditor => self.run(
                tr!("Opening photo editor…", "Открываю фоторедактор…"),
                cx,
                move || darkroom::Photo::from_image(scene.flatten()),
                |s, doc, cx| s.edit_capture_photo(doc, cx),
            ),
            Save | Upload => self.run(
                tr!("Saving…", "Сохраняю…"),
                cx,
                move || media::save_scene(&scene, &cfg),
                move |s, path, cx| {
                    s.add(path, plan, false, action == Upload, cx);
                },
            ),
        }
    }
    fn save_as(
        &mut self,
        draw: impl FnOnce() -> image::RgbaImage + Send + 'static,
        plan: Arc<Config>,
        cx: &mut Cx,
    ) {
        let name = format!("{}.png", plan.files.stem(None));
        let start = if plan.folder.is_dir() {
            plan.folder.clone()
        } else {
            dirs::picture_dir().unwrap_or_else(config::root)
        };
        let dialog = cx.prompt_for_new_path(&start, Some(&name));
        self.busy = true;
        cx.spawn(async move |weak, cx| {
            let result = dialog.await;
            let _ = weak.update(cx, move |s, cx| {
                s.busy = false;
                let quality = plan.quality;
                match result {
                    Ok(Ok(Some(path))) => s.run(
                        tr!("Saving…", "Сохраняю…"),
                        cx,
                        move || media::save_as(draw(), path, quality),
                        move |s, path, cx| s.add(path, plan, false, false, cx),
                    ),
                    Ok(Ok(None)) => s.message(tr!("Save cancelled", "Сохранение отменено"), cx),
                    _ => s.fail(
                        tr!(
                            "Cannot open the save dialog",
                            "Не удалось открыть окно сохранения"
                        ),
                        cx,
                    ),
                }
            });
        })
        .detach()
    }
    fn add(&mut self, path: PathBuf, plan: Arc<Config>, video: bool, upload: bool, cx: &mut Cx) {
        self.config.history.insert(
            0,
            Entry {
                related: Default::default(),
                when: chrono::Local::now().format("%d.%m  %H:%M").to_string(),
                path: path.clone(),
                url: None,
            },
        );
        self.config.history.truncate(history::LIMIT);
        self.history_filter = history::Filter::All;
        self.page = Page::Capture;
        self.message(
            if video {
                tr!("Recording saved", "Запись сохранена")
            } else {
                tr!("Screenshot saved", "Снимок сохранён")
            },
            cx,
        );
        self.save(cx);
        if plan.tasks.reveal {
            cx.reveal_path(&path)
        }
        if plan.copy || (!video && (plan.tasks.pin || plan.tasks.thumbnail)) {
            let cfg = plan.clone();
            let original = path.clone();
            self.run(
                tr!("Processing capture…", "Обрабатываю снимок…"),
                cx,
                move || post::process(&original, &cfg, video),
                move |s, result, cx| {
                    if plan.copy && plan.tasks.clipboard == post::Clipboard::Attachment {
                        match file_clipboard::copy(s.window, &path) {
                            Ok(()) => s.message(tr!("File copied", "Файл в буфере обмена"), cx),
                            Err(e) => s.fail(e, cx),
                        }
                    } else if let Some(item) = result.item {
                        cx.write_to_clipboard(item);
                        s.message(tr!("Saved and copied", "Сохранено и скопировано"), cx)
                    } else {
                        s.message(tr!("Saved", "Сохранено"), cx)
                    }
                    if let Some(image) = result.pin {
                        region::center_pin(image, plan.pin_options, cx)
                    }
                    s.send_capture(path, plan, video, upload, cx)
                },
            )
        } else {
            self.send_capture(path, plan, video, upload, cx)
        }
    }
    fn copy(&mut self, path: PathBuf, cx: &mut Cx) {
        self.run(
            tr!("Copying screenshot…", "Копирую снимок…"),
            cx,
            move || media::clipboard(&path),
            |s, image, cx| {
                cx.write_to_clipboard(ClipboardItem::new_image(&image));
                s.message(tr!("Screenshot copied", "Снимок в буфере обмена"), cx);
            },
        )
    }
    fn send_capture(
        &mut self,
        path: PathBuf,
        plan: Arc<Config>,
        video: bool,
        manual: bool,
        cx: &mut Cx,
    ) {
        match plan
            .output
            .delivery(plan.auto && self.config.auto, video, manual)
        {
            workflow::Delivery::Local => return,
            workflow::Delivery::ReviewRecording => {
                if self.busy || self.batch.as_ref().is_some_and(|q| !q.items.is_empty()) {
                    return self.message(
                        tr!(
                            "Recording saved locally. Finish the current queue to upload it.",
                            "Запись сохранена. Перед отправкой завершите текущую очередь."
                        ),
                        cx,
                    );
                }
                return self.review_files(vec![path], plan.recording_review(), cx);
            }
            workflow::Delivery::Send => {}
        }
        let dest = plan.checked_destination(&self.config, video);
        let remote = plan.files.clean_name(&path);
        self.upload_with(path, dest, plan, remote, cx)
    }
    fn upload(&mut self, path: PathBuf, dest: Option<usize>, cx: &mut Cx) {
        let remote = self.config.files.remote(&path);
        self.upload_with(path, dest, self.config.snapshot(None), remote, cx)
    }
    fn upload_with(
        &mut self,
        path: PathBuf,
        dest: Option<usize>,
        plan: Arc<Config>,
        remote: Option<String>,
        cx: &mut Cx,
    ) {
        let Some(profile) = dest.and_then(|i| self.config.profiles.get(i)).cloned() else {
            self.page = Page::Servers;
            self.fail(
                tr!(
                    "Choose a destination for this type of content",
                    "Выберите сервер для этого типа данных"
                ),
                cx,
            );
            return;
        };
        let task = links::Pending::new(plan, Some(path.clone()));
        let session = self.upload_session(&profile, cx);
        self.run(
            tr!("Uploading…", "Отправляю…"),
            cx,
            move || session.send(&profile, upload::Source::File(&path, remote.as_deref())),
            move |s, uploaded, cx| s.uploaded(uploaded, task, cx),
        )
    }
    fn check(&mut self, manual: bool, cx: &mut Cx) {
        if self.checking {
            return;
        }
        self.checking = true;
        if manual {
            self.message(tr!("Checking for updates…", "Проверяю обновления…"), cx)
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
                        s.message(
                            tr_format!("Version {version} available", "Доступна версия {version}"),
                            cx,
                        )
                    }
                    Err(e) if manual => s.fail(e, cx),
                    Ok(None) if manual => {
                        s.message(tr!("Up to date", "Установлена последняя версия"), cx)
                    }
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
        if self.recording.is_some() || self.countdown.is_some() {
            self.fail(
                tr!("Finish recording first", "Сначала завершите запись"),
                cx,
            );
            return;
        }
        let (tx, mut rx) = tokio::sync::watch::channel(updates::UpdateProgress::Connecting);
        cx.spawn(async move |weak, cx| {
            while rx.changed().await.is_ok() {
                let status = match *rx.borrow_and_update() {
                    updates::UpdateProgress::Downloading {
                        bytes,
                        bytes_per_second,
                    } => tr_format!(
                        "Downloaded {} KB · {} KB/s",
                        "Загружено {} КБ · {} КБ/с",
                        bytes / 1024,
                        bytes_per_second / 1024
                    ),
                    updates::UpdateProgress::Verifying => {
                        tr!("Verifying signature…", "Проверяю подпись…").into()
                    }
                    _ => continue,
                };
                let _ = weak.update(cx, |s, cx| s.message(status, cx));
            }
        })
        .detach();
        self.run(
            tr!("Downloading update…", "Загружаю обновление…"),
            cx,
            move || {
                tokio::runtime::Builder::new_current_thread()
                    .build()?
                    .block_on(updates::prepare(version, tx))
                    .map_err(anyhow::Error::msg)
            },
            |s, apply, cx| {
                if !view::pixels::close_for_exit(cx) || !view::darkroom::close_for_exit(cx) {
                    return s.message(
                        tr!(
                            "Finish editing before updating",
                            "Закончите редактирование перед обновлением"
                        ),
                        cx,
                    );
                }
                match apply() {
                    Ok(()) => cx.quit(),
                    Err(e) => s.fail(e, cx),
                }
            },
        )
    }
}
gpui_kit::assets::icon_assets!(
    AppIcons,
    [
        Minimize,
        FlipHorizontal2,
        FlipVertical2,
        Pencil,
        Blend,
        Contrast,
        FolderPlus,
        FolderMinus,
        SlidersHorizontal,
        Stamp,
        CircleOff,
        Sun,
        Slash,
        Lock,
        PaintBucket,
        Layers,
        RotateCw,
        Activity,
        Timer,
        ArrowDown,
        SendToBack,
        BringToFront,
        CopyPlus,
        Camera,
        Monitor,
        Scan,
        Video,
        Play,
        Pause,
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
        KeyRound,
        MousePointer2,
        MessageSquare,
        Eraser,
        ImagePlus,
        Sticker,
        Hand,
        Ruler,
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
        Radius,
        Pentagon,
        ListFilter,
        List,
        ArrowUpRight,
        Highlighter,
        Paintbrush,
        Pipette,
        Type,
        Grid2x2,
        Minus,
        ZoomIn,
        ZoomOut,
        Eye,
        Info,
        ChevronLeft,
        ChevronRight,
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
fn start_hidden(requested: bool, desktop: bool, settings_ok: bool) -> bool {
    requested && desktop && settings_ok
}

#[derive(Debug, PartialEq, Eq)]
enum CloseAction {
    Hide,
    Close,
    Quit,
}

fn close_action(enabled: bool, ready: bool, exit_requested: &mut bool) -> CloseAction {
    if std::mem::take(exit_requested) {
        CloseAction::Quit
    } else if enabled && ready {
        CloseAction::Hide
    } else {
        CloseAction::Close
    }
}

#[cfg(test)]
mod desktop_tests {
    use super::{CloseAction, close_action, start_hidden};

    #[test]
    fn background_launch_and_close_have_a_visible_fallback() {
        assert!(start_hidden(true, true, true));
        assert!(!start_hidden(false, true, true));
        assert!(!start_hidden(true, false, true));
        assert!(!start_hidden(true, true, false));
        let mut exit = false;
        assert_eq!(close_action(true, true, &mut exit), CloseAction::Hide);
        assert_eq!(close_action(false, true, &mut exit), CloseAction::Close);
        assert_eq!(close_action(true, false, &mut exit), CloseAction::Close);
        exit = true;
        assert_eq!(close_action(true, true, &mut exit), CloseAction::Quit);
        // A vetoed quit must not turn the next ordinary close into an exit.
        assert_eq!(close_action(true, true, &mut exit), CloseAction::Hide);
    }
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--apply-update") {
        let _ = updates::windows::run_update_helper();
        return;
    }
    let background = std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--tray");
    let instance = if cfg!(any(test, feature = "visual-tests"))
        || std::env::var_os("RUSTX_DATA_DIR").is_some()
    {
        None
    } else {
        let Some(first) = native::Instance::claim(background) else {
            return;
        };
        Some(first)
    };
    let cfg = if cfg!(feature = "visual-tests") {
        Ok(Config::default())
    } else {
        Config::load()
    };
    let hidden = start_hidden(background, instance.is_some(), cfg.is_ok());
    let mut language = cfg.as_ref().map(|c| c.language).unwrap_or_default();
    if cfg!(feature = "visual-tests") {
        language = if std::env::args().any(|a| a == "--system") {
            i18n::Language::System
        } else if std::env::args().any(|a| a == "--ru") {
            i18n::Language::Russian
        } else {
            i18n::Language::English
        };
    }
    language.apply();
    gpui_kit::application()
        .with_assets(AppIcons)
        .run(move |cx| {
            gpui_kit::init(cx);
            Theme::change(ThemeMode::Dark, None, cx);
            cx.on_window_closed(|cx, _| {
                if !region::has_visible_windows(cx) {
                    cx.quit()
                }
            })
            .detach();
            let options = WindowOptions {
                show: !hidden && !cfg!(feature = "visual-tests"),
                focus: !hidden && !cfg!(feature = "visual-tests"),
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
                        countdown: None,
                        series: None,
                        auto_scroll: None,
                        inputs: vec![],
                        encoder_probe: None,
                        keys: None,
                        start_with_windows: startup::enabled().unwrap_or_default(),
                        exit_requested: false,
                        failed: vec![],
                        window,
                        focus,
                        update: None,
                        checking: false,
                        confirm: None,
                        editing: None,
                        new_binding: None,
                        job_group: None,
                        workflow_key: None,
                        edit_route: None,
                        history_filter: history::Filter::All,
                        draft: None,
                        response_test: None,
                        download: None,
                        inbox: Default::default(),
                        prompt: None,
                        pin_menu: None,
                        pin_settings: false,
                        click_settings: false,
                        highlights: Default::default(),
                        guide_settings: false,
                        guide_button: None,
                        guide_tool: None,
                        sheet: None,
                        last_link: None,
                        link_settings: false,
                        file_form: None,
                        open_profile: None,
                        new_server: false,
                        review: None,
                        batch: None,
                        new_template: None,
                        text_draft: None,
                        trim: None,
                        photos: None,
                        viewer: None,
                        index_panel: None,
                        frames: Default::default(),
                        window_panel: None,
                        bar_editor: false,
                        clip_inputs: None,
                    };
                    if let Some(first) = instance {
                        s.start_desktop(first, cx);
                    }
                    if !cfg!(feature = "visual-tests") {
                        s.refresh_folders(cx)
                    }
                    if s.locked {
                        s.fail(
                            tr!(
                                "Could not open settings. Saving disabled",
                                "Не удалось открыть настройки. Запись отключена"
                            ),
                            cx,
                        )
                    }
                    if !cfg!(feature = "visual-tests")
                        && s.config.updates
                        && updates::directory().is_ok()
                    {
                        s.check(false, cx)
                    }
                    Shell::bind_pin_actions(cx);
                    let weak = cx.weak_entity();
                    w.on_window_should_close(cx, move |_, cx| {
                        weak.update(cx, |s, cx| {
                            let action = close_action(
                                s.config.close_to_tray,
                                s.tray_ready(),
                                &mut s.exit_requested,
                            );
                            if action == CloseAction::Hide {
                                s.hide_to_tray(cx);
                                return false;
                            }
                            if s.stop_auto_scroll(cx) {
                                return false;
                            }
                            if s.text_draft.is_some() {
                                s.leave_text(cx);
                                return false;
                            }
                            if s.inbox.sending {
                                s.message(
                                    tr!(
                                        "Wait for the current folder upload",
                                        "Дождитесь отправки текущего файла"
                                    ),
                                    cx,
                                );
                                return false;
                            }
                            if s.download.as_ref().is_some_and(|d| d.active()) {
                                s.close_download(cx);
                                return false;
                            }
                            if s.batch.as_ref().is_some_and(|q| q.active) {
                                s.stop_batch(cx);
                                return false;
                            }
                            if let Some(tx) = &s.countdown {
                                let _ = tx.try_send(false);
                                return false;
                            }
                            if s.recording.is_some() {
                                s.message(
                                    tr!(
                                        "Save or discard the recording before closing",
                                        "Перед выходом сохраните или удалите запись"
                                    ),
                                    cx,
                                );
                                return false;
                            }
                            if s.busy
                                && (s.window_panel.is_some()
                                    || s.photos.is_some()
                                    || s.viewer.is_some()
                                    || s.index_panel.is_some())
                            {
                                s.message(
                                    tr!(
                                        "Finish the current operation first",
                                        "Сначала завершите текущую операцию"
                                    ),
                                    cx,
                                );
                                return false;
                            }
                            if !view::pixels::close_for_exit(cx)
                                || !view::darkroom::close_for_exit(cx)
                            {
                                return false;
                            }
                            view::dismiss_all(cx);
                            s.clear_review(cx);
                            if action == CloseAction::Quit {
                                // Pins and auxiliary windows may outlive the main window.
                                cx.quit();
                            }
                            true
                        })
                        .unwrap_or(true)
                    });
                    let weak = cx.weak_entity();
                    w.on_next_frame(move |_, cx| {
                        if !cfg!(feature = "visual-tests") {
                            let _ = weak.update(cx, |s, cx| {
                                if !hidden && s.config.toolbar.startup {
                                    s.popup("ToggleActionsToolbar", cx)
                                }
                            });
                        }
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
