use super::*;
use crate::{
    cutout,
    vision::{Options, Provider},
};
use component::input::{Textarea, TextareaState};

#[derive(Default, PartialEq, Eq, Clone, Copy)]
pub(super) enum Mode {
    #[default]
    Browse,
    Cutout,
    Analyze,
}
impl Mode {
    pub(super) fn from_job(job: &str) -> Self {
        match job {
            "BackgroundRemover" => Self::Cutout,
            "AnalyzeImage" => Self::Analyze,
            _ => Self::Browse,
        }
    }
}

struct Form {
    provider: Provider,
    model: Entity<InputState>,
    url: Entity<InputState>,
    key: Entity<InputState>,
    key_url: String,
    prompt: Entity<TextareaState>,
    base: Options,
    confirmation: Option<Options>,
    reply: Option<String>,
}
impl Form {
    fn new(mut base: Options, w: &mut Window, cx: &mut Cx) -> Self {
        if base.prompt.is_empty() {
            base.prompt = tr!("Describe this image.", "Опиши изображение.").into();
        }
        let provider = base.provider;
        let model = cx.new(|cx| {
            InputState::new(w, cx)
                .default_value(base.model.clone())
                .placeholder(tr!("Model", "Модель"))
        });
        let url = cx.new(|cx| {
            InputState::new(w, cx)
                .default_value(base.url.clone())
                .placeholder("https://api.openai.com")
        });
        let key = cx.new(|cx| {
            InputState::new(w, cx)
                .masked(true)
                .default_value(std::mem::take(&mut base.key))
                .placeholder(tr!("API key", "Ключ API"))
        });
        let prompt = cx.new(|cx| {
            TextareaState::new(w, cx)
                .rows(2)
                .default_value(base.prompt.clone())
        });
        Self {
            provider,
            model,
            url,
            key,
            key_url: base.url.trim().to_owned(),
            prompt,
            base,
            confirmation: None,
            reply: None,
        }
    }
    fn options(&self, cx: &Cx) -> Options {
        let mut opt = Options {
            provider: self.provider,
            model: self.model.read(cx).value().trim().into(),
            url: self.url.read(cx).value().trim().into(),
            prompt: self.prompt.read(cx).value().trim().into(),
            ..Default::default()
        };
        // A URL edit can precede both InputEvent::Change and the next paint.
        if opt.url == self.key_url {
            opt.key = self.key.read(cx).value().trim().into();
        }
        if opt.model == self.base.model && opt.url == self.base.url {
            opt.effort.clone_from(&self.base.effort);
            opt.verbosity.clone_from(&self.base.verbosity);
        }
        opt
    }
    fn focused(&self, w: &Window, cx: &Cx) -> bool {
        [&self.model, &self.url, &self.key]
            .iter()
            .any(|f| f.focus_handle(cx).is_focused(w))
            || self.prompt.focus_handle(cx).is_focused(w)
    }
    fn panel(&self, cx: &Cx, busy: bool) -> Div {
        let mut providers = row().flex_wrap().gap_1();
        for (i, p) in [
            Provider::OpenAI,
            Provider::Legacy,
            Provider::Gemini,
            Provider::OpenRouter,
        ]
        .into_iter()
        .enumerate()
        {
            providers = providers.child(chip(
                cx,
                ("provider", i),
                p.label(),
                p == self.provider,
                move |s, cx| {
                    if !s.busy
                        && let Some(v) = &mut s.viewer
                        && v.studio.provider != Some(p)
                    {
                        let prompt = v
                            .studio
                            .form
                            .take()
                            .map(|f| f.prompt.read(cx).value().to_string());
                        v.studio.provider = Some(p);
                        v.studio.prompt = prompt;
                        s.message("", cx)
                    }
                },
            ))
        }
        let panel = col().gap_2().flex_1();
        if let Some(reply) = &self.reply {
            return panel
                .child(title(self.provider.label()))
                .child(
                    div()
                        .id("reply-body")
                        .min_h_0()
                        .flex_1()
                        .overflow_y_scroll()
                        .text_size(px(14.))
                        .child(reply.clone()),
                )
                .child(
                    row()
                        .child(btn(
                            cx,
                            "another",
                            tr!("Edit prompt", "Изменить запрос"),
                            I::Pen,
                            |s, cx| {
                                if let Some(f) = s.analysis() {
                                    f.reply = None;
                                    s.message("", cx);
                                }
                            },
                        ))
                        .child(primary(btn(
                            cx,
                            "reply-copy",
                            tr!("Copy reply", "Копировать ответ"),
                            I::Copy,
                            |s, cx| {
                                if let Some(reply) = s.analysis().and_then(|f| f.reply.clone()) {
                                    cx.write_to_clipboard(ClipboardItem::new_string(reply));
                                    s.message(tr!("Copied", "Скопировано"), cx);
                                }
                            },
                        ))),
                );
        }
        if let Some(opt) = &self.confirmation {
            let Ok(endpoint) = opt.endpoint() else {
                return panel;
            };
            let url = endpoint.to_string();
            return panel
                .child(title(tr!(
                    "Send the full image and prompt?",
                    "Отправить всё изображение и запрос?"
                )))
                .child(
                    div()
                        .id("review-send")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .child(
                            col()
                                .gap_2()
                                .child(
                                    div()
                                        .id("destination")
                                        .text_color(rgb(ORANGE))
                                        .overflow_x_scroll()
                                        .whitespace_nowrap()
                                        .child(url.clone())
                                        .tooltip(move |w, cx| {
                                            Tooltip::new(url.clone()).build(w, cx)
                                        }),
                                )
                                .child(div().child(format!(
                                    "{} · {}",
                                    opt.provider.label(),
                                    opt.model
                                )))
                                .child(div().child(opt.prompt.clone())),
                        ),
                )
                .child(
                    row()
                        .flex_wrap()
                        .child(btn(
                            cx,
                            "change",
                            tr!("Back", "Назад"),
                            I::Undo2,
                            |s, cx| {
                                if let Some(f) = s.analysis() {
                                    f.confirmation = None;
                                    cx.notify();
                                }
                            },
                        ))
                        .child(primary(btn(
                            cx,
                            "send-vision",
                            tr!("Send PNG", "Отправить PNG"),
                            I::ArrowUpRight,
                            |s, cx| s.send_analysis(cx),
                        ))),
                );
        }
        let mut inputs = row().child(
            div()
                .flex_1()
                .child(Input::new(&self.model).aria_label(tr!("Model", "Модель"))),
        );
        if self.provider.custom() {
            inputs = inputs.child(
                div()
                    .flex_1()
                    .child(Input::new(&self.url).aria_label(tr!("Server", "Сервер"))),
            );
        }
        inputs = inputs.child(
            div()
                .flex_1()
                .child(Input::new(&self.key).aria_label(tr!("API key", "Ключ API"))),
        );
        let actions = row()
            .flex_wrap()
            .gap_1()
            .child(btn(
                cx,
                "save-defaults",
                tr!("Save defaults", "Запомнить настройки"),
                I::Save,
                |s, cx| s.review_analysis(true, cx),
            ))
            .child(div().flex_1())
            .child(primary(btn(
                cx,
                "review-vision",
                if busy {
                    tr!("Waiting…", "Жду ответ…")
                } else {
                    tr!("Review", "Проверить")
                },
                I::Eye,
                |s, cx| s.review_analysis(false, cx),
            )));
        panel
            .child(providers)
            .child(inputs)
            .child(
                div().flex_1().min_h_0().child(
                    Textarea::new(&self.prompt)
                        .aria_label(tr!("Prompt", "Запрос"))
                        .h_full(),
                ),
            )
            .child(actions)
    }
}

#[derive(Default)]
pub(super) struct Studio {
    pub(super) mode: Mode,
    pub(super) result: Option<Arc<RenderImage>>,
    pub(super) original: bool,
    pub(super) light: bool,
    pub(super) sample: bool,
    seed: Option<(u32, u32)>,
    tolerance: Option<u8>,
    model: Option<PathBuf>,
    device: Option<cutout::Device>,
    invert: bool,
    provider: Option<Provider>,
    prompt: Option<String>,
    form: Option<Form>,
    reset_key: bool,
}
impl Studio {
    #[cfg(feature = "visual-tests")]
    pub(super) fn exercise_address(&mut self, w: &mut Window, cx: &mut Cx) {
        let f = self.form.as_mut().unwrap();
        assert!(f.confirmation.take().is_some());
        f.key
            .update(cx, |field, cx| field.set_value("local-test", w, cx));
        assert!(f.options(cx).key == "local-test");
        f.url.update(cx, |field, cx| {
            field.set_value("http://127.0.0.1:8080", w, cx);
            cx.emit(component::input::InputEvent::Change);
        });
        assert!(f.options(cx).key.is_empty());
        cx.notify();
    }
    #[cfg(feature = "visual-tests")]
    pub(super) fn check_address(&self, cx: &Cx) {
        let form = self.form.as_ref().unwrap();
        assert!(form.key.read(cx).value().is_empty() && form.confirmation.is_none());
    }
    pub(super) fn reviewing(&self) -> bool {
        self.mode == Mode::Analyze
            && self
                .form
                .as_ref()
                .is_some_and(|f| f.confirmation.is_some() || f.reply.is_some())
    }
    pub(super) fn dismiss_review(&mut self) {
        if let Some(f) = &mut self.form {
            f.confirmation = None;
            f.reply = None;
        }
    }
    pub(super) fn clear(&mut self, cx: &mut Cx) {
        if let Some(img) = self.result.take() {
            cx.drop_image(img, None);
        }
        self.sample = false;
        self.seed = None;
        self.original = false;
        if let Some(f) = &mut self.form {
            f.reply = None;
            f.confirmation = None;
        }
    }
    pub(super) fn focused(&self, w: &Window, cx: &Cx) -> bool {
        self.mode == Mode::Analyze && self.form.as_ref().is_some_and(|f| f.focused(w, cx))
    }
    pub(super) fn prepare(&mut self, plan: &Config, w: &mut Window, cx: &mut Cx) {
        if self.mode != Mode::Analyze {
            return;
        }
        if self.form.is_none() {
            let provider = self.provider.unwrap_or(plan.vision.provider);
            let mut base = if provider == plan.vision.provider {
                (*plan.vision).clone()
            } else {
                Options {
                    provider,
                    ..Default::default()
                }
            };
            if let Some(prompt) = self.prompt.take() {
                base.prompt = prompt;
            }
            let form = Form::new(base, w, cx);
            cx.subscribe(
                &form.url,
                |s, field, e: &component::input::InputEvent, cx| {
                    if matches!(e, component::input::InputEvent::Change)
                        && let Some(v) = &mut s.viewer
                        && v.studio.form.as_ref().is_some_and(|f| f.url == field)
                    {
                        v.studio.reset_key = true;
                        cx.notify();
                    }
                },
            )
            .detach();
            self.provider = Some(provider);
            self.form = Some(form);
        }
        if let Some(f) = &mut self.form
            && (std::mem::take(&mut self.reset_key) || f.url.read(cx).value().trim() != f.key_url)
        {
            f.key_url = f.url.read(cx).value().trim().to_owned();
            f.key = cx.new(|cx| {
                InputState::new(w, cx)
                    .masked(true)
                    .placeholder(tr!("API key", "Ключ API"))
            });
            f.confirmation = None;
        }
    }
}

impl Viewer {
    pub(super) fn studio_header(&self, mut h: Div, cx: &Cx) -> Div {
        if self.tags() || self.frame().is_none() {
            return h;
        }
        for (mode, job, i) in [
            (Mode::Cutout, "BackgroundRemover", I::Eraser),
            (Mode::Analyze, "AnalyzeImage", I::MessageSquare),
        ] {
            h = h.child(
                tool(cx, job, label(job), i, move |s, cx| s.change_mode(mode, cx)).when(
                    self.studio.mode == mode,
                    |b| {
                        b.bg(rgb(HOVER))
                            .text_color(rgb(ORANGE))
                            .border_color(rgb(ORANGE))
                    },
                ),
            );
        }
        h
    }
    pub(super) fn studio_body(&self, cx: &Cx, busy: bool, frame: Arc<RenderImage>) -> Div {
        match self.studio.mode {
            Mode::Browse => self.picture(cx, frame),
            Mode::Cutout => col()
                .gap_2()
                .flex_1()
                .child(self.cutout_bar(cx))
                .child(self.picture(cx, frame)),
            Mode::Analyze => {
                let form = self.studio.form.as_ref().unwrap();
                let top = if self.studio.reviewing() {
                    let size = self.dimensions().unwrap();
                    div()
                        .h(relative(0.39))
                        .overflow_hidden()
                        .bg(rgb(0x08090c))
                        .child(
                            canvas(
                                move |b, w, _| Camera::default().image(b, size, w.scale_factor()),
                                move |b, bounds, w, _| {
                                    w.paint_quad(fill(bounds, rgb(0xffffff)));
                                    let _ = w.paint_image(
                                        b,
                                        bounds,
                                        Default::default(),
                                        frame,
                                        0,
                                        false,
                                    );
                                },
                            )
                            .size_full(),
                        )
                } else {
                    self.picture(cx, frame)
                };
                col()
                    .gap_2()
                    .flex_1()
                    .child(top)
                    .child(form.panel(cx, busy))
            }
        }
    }
    fn cutout_bar(&self, cx: &Cx) -> Div {
        let c = &self.studio;
        let mut controls = row()
            .gap_1()
            .flex_wrap()
            .child(chip(
                cx,
                "flat",
                tr!("Color", "Цвет"),
                c.model.is_none(),
                |s, cx| s.update_cutout(cx, |v| v.model = None),
            ))
            .child(btn(cx, "onnx", "ONNX", I::FolderOpen, |s, cx| {
                s.pick_model(cx)
            }));
        if let Some(path) = &c.model {
            let device = c.device.unwrap_or(self.plan.cutout.device);
            controls = controls
                .child(
                    muted(
                        path.file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .to_string(),
                    )
                    .max_w(px(125.)),
                )
                .child(btn(
                    cx,
                    "device",
                    device.label(),
                    I::Monitor,
                    move |s, cx| s.update_cutout(cx, |v| v.device = Some(device.next())),
                ));
        } else {
            let t = c.tolerance.unwrap_or(24);
            controls = controls
                .child(
                    tool(
                        cx,
                        "sample",
                        tr!("Sample background on image", "Выбрать цвет на изображении"),
                        I::Pipette,
                        |s, cx| {
                            s.update_cutout(cx, |v| {
                                v.sample = !v.sample;
                                v.original = v.sample;
                            })
                        },
                    )
                    .when(c.sample || c.seed.is_some(), |b| {
                        b.bg(rgb(HOVER)).text_color(rgb(ORANGE))
                    }),
                )
                .child(tool(
                    cx,
                    "less",
                    tr!("Lower tolerance", "Снизить допуск"),
                    I::Minus,
                    move |s, cx| s.update_cutout(cx, |v| v.tolerance = Some(t.saturating_sub(4))),
                ))
                .child(muted(format!("±{t}")))
                .child(tool(
                    cx,
                    "more",
                    tr!("Raise tolerance", "Повысить допуск"),
                    I::Plus,
                    move |s, cx| {
                        s.update_cutout(cx, |v| v.tolerance = Some(t.saturating_add(4).min(128)))
                    },
                ))
                .child(tool(
                    cx,
                    "reset-color",
                    tr!("Use corners", "По углам"),
                    I::RotateCcw,
                    |s, cx| {
                        s.update_cutout(cx, |v| {
                            v.seed = None;
                            v.sample = false;
                            v.original = false;
                        })
                    },
                ));
        }
        controls = controls
            .child(chip(
                cx,
                "invert",
                tr!("Invert", "Инверсия"),
                c.invert,
                |s, cx| s.update_cutout(cx, |v| v.invert = !v.invert),
            ))
            .child(primary(btn(
                cx,
                "remove",
                tr!("Remove", "Убрать фон"),
                I::Eraser,
                |s, cx| s.remove_background(cx),
            )));
        if c.result.is_some() {
            controls = controls
                .child(chip(
                    cx,
                    "compare",
                    tr!("Original", "Оригинал"),
                    c.original,
                    |s, cx| {
                        s.update_cutout(cx, |v| {
                            v.original = !v.original;
                            v.sample = false;
                        })
                    },
                ))
                .child(tool(
                    cx,
                    "canvas-color",
                    tr!("Light or dark backdrop", "Светлая или тёмная подложка"),
                    I::Circle,
                    |s, cx| s.update_cutout(cx, |v| v.light = !v.light),
                ));
            if !c.original {
                controls = controls.child(btn(cx, "save-cutout", "PNG", I::Save, |s, cx| {
                    s.save_viewer(cx)
                }));
            }
        }
        controls
    }
    pub(super) fn studio_hint(&self) -> Option<String> {
        match self.studio.mode {
            Mode::Browse => None,
            Mode::Analyze if self.studio.reviewing() => Some(
                tr!(
                    "Full frame · up to 1280 px · Esc to return",
                    "Весь кадр до 1280 px · Esc для возврата"
                )
                .into(),
            ),
            Mode::Analyze => Some(
                tr!(
                    "Full frame · up to 1280 px · Save defaults includes the API key",
                    "Весь кадр до 1280 px · настройки сохраняются вместе с ключом API"
                )
                .into(),
            ),
            Mode::Cutout if self.studio.sample => Some(
                tr!(
                    "Click the background to sample a color",
                    "Нажмите на фон, чтобы выбрать цвет"
                )
                .into(),
            ),
            Mode::Cutout if self.studio.model.is_none() && !self.plan.cutout.model.is_empty() => {
                Some(format!(
                    "{} · {}",
                    tr!("Choose a trusted ONNX file", "Выберите доверенный ONNX"),
                    self.plan.cutout.model
                ))
            }
            Mode::Cutout => Some(
                tr!(
                    "Remove uses the original · Ctrl + S saves the result as PNG",
                    "Обработка оригинала · Ctrl + S сохраняет результат в PNG"
                )
                .into(),
            ),
        }
    }
}

impl Shell {
    pub(super) fn change_mode(&mut self, mode: Mode, cx: &mut Cx) {
        if let Some(v) = &mut self.viewer
            && !self.busy
            && !v.tags()
        {
            let next = if v.studio.mode == mode {
                Mode::Browse
            } else {
                mode
            };
            v.studio.clear(cx);
            v.studio.mode = next;
            v.saved = None;
            v.camera = Default::default();
            self.message("", cx)
        }
    }
    fn update_cutout(&mut self, cx: &mut Cx, edit: impl FnOnce(&mut Studio)) {
        if let Some(v) = &mut self.viewer
            && !self.busy
            && v.studio.mode == Mode::Cutout
        {
            edit(&mut v.studio);
            v.saved = None;
            self.message("", cx)
        }
    }
    pub(super) fn sample_at(&mut self, pos: Point<Pixels>, cx: &mut Cx) -> bool {
        let Some(v) = &mut self.viewer else {
            return false;
        };
        if !v.studio.sample || self.busy {
            return false;
        }
        if let Some(size) = v.dimensions() {
            let b = v.camera.image(v.area.get(), size, v.dpi);
            let d = pos - b.origin;
            let x = (d.x / b.size.width) * size[0];
            let y = (d.y / b.size.height) * size[1];
            if x >= 0. && y >= 0. && x < size[0] && y < size[1] {
                v.studio.seed = Some((x as u32, y as u32));
                v.studio.sample = false;
                self.remove_background(cx);
            }
        }
        true
    }
    fn pick_model(&mut self, cx: &mut Cx) {
        if self.busy {
            return;
        }
        let pick = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(
                tr!(
                    "Choose trusted ONNX model",
                    "Выберите доверенную модель ONNX"
                )
                .into(),
            ),
        });
        cx.spawn(async move |weak, cx| {
            if let Ok(Ok(Some(mut paths))) = pick.await
                && let Some(path) = paths.pop()
            {
                let _ = weak.update(cx, |s, cx| {
                    s.update_cutout(cx, |v| {
                        v.model = Some(path);
                        v.sample = false;
                        v.original = false;
                    });
                });
            }
        })
        .detach()
    }
    pub(super) fn remove_background(&mut self, cx: &mut Cx) {
        let Some(v) = &mut self.viewer else {
            return;
        };
        if self.busy || v.studio.mode != Mode::Cutout {
            return;
        }
        let Some(source) = v.doc.as_ref().and_then(|d| d.frame.clone()) else {
            return;
        };
        let c = &mut v.studio;
        c.sample = false;
        let (path, invert, t, seed) =
            (c.model.clone(), c.invert, c.tolerance.unwrap_or(24), c.seed);
        let device = c.device.unwrap_or(v.plan.cutout.device);
        self.run(
            tr!("Removing background…", "Убираю фон…"),
            cx,
            move || {
                let rgba = inspector::rgba(&source)?;
                let out = if let Some(path) = path {
                    cutout::model(rgba, &path, device, invert)?
                } else {
                    cutout::flat(rgba, seed, t, invert)?
                };
                Ok(editor::render(out))
            },
            |s, img, cx| {
                if let Some(v) = &mut s.viewer {
                    if let Some(old) = v.studio.result.replace(img) {
                        cx.drop_image(old, None);
                    }
                    v.studio.original = false;
                    v.saved = None;
                    s.message("", cx);
                }
            },
        );
    }
    fn analysis(&mut self) -> Option<&mut Form> {
        self.viewer.as_mut()?.studio.form.as_mut()
    }
    pub(super) fn review_analysis(&mut self, save: bool, cx: &mut Cx) {
        if self.busy {
            return;
        }
        let Some(v) = &mut self.viewer else {
            return;
        };
        if v.studio.reset_key {
            return;
        }
        let Some(form) = &mut v.studio.form else {
            return;
        };
        let opt = form.options(cx);
        if save {
            if let Err(e) = opt.endpoint() {
                return self.fail(e, cx);
            }
            if opt.prompt.len() > 8192 || opt.key.len() > 4096 || opt.model.len() > 256 {
                return self.fail(
                    tr!(
                        "Shorten the prompt, model or key",
                        "Сократите запрос, имя модели или ключ"
                    ),
                    cx,
                );
            }
            self.config.vision = Arc::new(opt);
            Arc::make_mut(&mut v.plan).vision = self.config.vision.clone();
            self.message(
                tr!(
                    "Defaults saved for image analysis",
                    "Настройки анализа сохранены"
                ),
                cx,
            );
            self.save(cx);
        } else {
            if let Err(e) = opt.validate() {
                return self.fail(e, cx);
            }
            form.confirmation = Some(opt);
            self.message("", cx);
        }
    }
    fn send_analysis(&mut self, cx: &mut Cx) {
        if self.busy {
            return;
        }
        let Some(v) = &mut self.viewer else {
            return;
        };
        if v.studio.mode != Mode::Analyze || v.tags() || v.studio.reset_key {
            return;
        }
        let Some(frame) = v.frame().cloned() else {
            return;
        };
        let Some(f) = v.studio.form.as_mut() else {
            return;
        };
        let Some(request) = f.confirmation.take() else {
            return;
        };
        if request != f.options(cx) {
            cx.notify();
            return;
        }
        self.run(
            tr!("Waiting for model…", "Ожидание ответа…"),
            cx,
            move || request.send(inspector::rgba(&frame)?),
            |s, text, cx| {
                if let Some(f) = s.analysis() {
                    f.reply = Some(text);
                }
                s.message("", cx);
            },
        );
    }
}
