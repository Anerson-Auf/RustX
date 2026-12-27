use super::*;
mod studio;
use crate::{
    clips::process,
    inspector::{self, Document},
};
use component::input::{Input, InputState};
use std::{cell::Cell, rc::Rc};
use studio::{Mode, Studio};

#[derive(Default, Clone, Copy)]
pub(super) struct Camera {
    // Ratio of logical screen pixels to source pixels. None follows the viewport.
    pub(super) zoom: Option<f32>,
    pub(super) offset: [f32; 2],
    pub(super) grab: Option<Point<Pixels>>,
}
impl Camera {
    pub(super) fn scale(&self, b: Bounds<Pixels>, size: [f32; 2], dpi: f32) -> f32 {
        self.zoom.unwrap_or_else(|| {
            (f32::from(b.size.width) / size[0])
                .min(f32::from(b.size.height) / size[1])
                .min(1. / dpi)
                .max(0.0001)
        })
    }
    pub(super) fn clamp(&mut self, b: Bounds<Pixels>, size: [f32; 2], zoom: f32) {
        let area = [f32::from(b.size.width), f32::from(b.size.height)];
        for i in 0..2 {
            let limit = ((zoom * size[i] - area[i]) * 0.5).max(0.);
            self.offset[i] = self.offset[i].clamp(-limit, limit);
        }
    }
    pub(super) fn image(mut self, b: Bounds<Pixels>, size: [f32; 2], dpi: f32) -> Bounds<Pixels> {
        let zoom = self.scale(b, size, dpi);
        self.clamp(b, size, zoom);
        let center = b.center();
        let [w, h] = size.map(|n| px(n * zoom));
        Bounds::new(
            point(
                center.x - w * 0.5 + px(self.offset[0]),
                center.y - h * 0.5 + px(self.offset[1]),
            ),
            gpui_kit::size(w, h),
        )
    }
    pub(super) fn adjust(
        &mut self,
        b: Bounds<Pixels>,
        size: [f32; 2],
        dpi: f32,
        anchor: Point<Pixels>,
        factor: f32,
    ) {
        let old = self.scale(b, size, dpi);
        let fit = Self::default().scale(b, size, dpi);
        let new = (old * factor).clamp(fit.min(0.05 / dpi), 32. / dpi);
        let anchor = anchor - b.center();
        self.clamp(b, size, old);
        for (off, p) in self
            .offset
            .iter_mut()
            .zip([f32::from(anchor.x), f32::from(anchor.y)])
        {
            *off = p - (p - *off) * new / old;
        }
        self.zoom = Some(new);
        self.clamp(b, size, new);
    }
}
pub struct Viewer {
    files: Vec<PathBuf>,
    pos: usize,
    pub(super) plan: Arc<Config>,
    doc: Option<Document>,
    pub(super) meta: bool,
    studio: Studio,
    camera: Camera,
    area: Rc<Cell<Bounds<Pixels>>>,
    dpi: f32,
    search: Option<Entity<InputState>>,
    query: String,
    export: Option<Arc<process::Control>>,
    saved: Option<PathBuf>,
}
impl Viewer {
    fn new((files, pos): (Vec<PathBuf>, usize), plan: Arc<Config>, meta: bool) -> Self {
        Self {
            files,
            pos,
            plan,
            doc: None,
            meta,
            studio: Default::default(),
            camera: Default::default(),
            area: Default::default(),
            dpi: 1.,
            search: None,
            query: String::new(),
            export: None,
            saved: None,
        }
    }
    fn tags(&self) -> bool {
        self.meta || self.doc.as_ref().is_some_and(|d| d.frame.is_none())
    }
    fn path(&self) -> &std::path::Path {
        &self.files[self.pos]
    }
    fn frame(&self) -> Option<&Arc<RenderImage>> {
        if self.studio.mode == Mode::Cutout
            && !self.studio.original
            && !self.meta
            && let Some(img) = self.studio.result.as_ref()
        {
            return Some(img);
        }
        self.doc.as_ref()?.frame.as_ref()
    }
    fn dimensions(&self) -> Option<[f32; 2]> {
        let s = self.frame()?.size(0);
        Some([s.width.0 as f32, s.height.0 as f32])
    }
    fn clear(&mut self, cx: &mut Cx) {
        self.studio.clear(cx);
        if let Some(img) = self.doc.take().and_then(|d| d.frame) {
            cx.drop_image(img, None)
        }
        self.camera = Camera::default();
        self.saved = None;
        self.export = None;
    }
    pub(super) fn prepare(&mut self, w: &mut Window, cx: &mut Cx) {
        self.studio.prepare(&self.plan, w, cx);
        self.dpi = w.scale_factor();
        if self.search.is_none() && self.tags() {
            let field = cx.new(|cx| {
                InputState::new(w, cx)
                    .placeholder(tr!("Filter tags or values", "Поиск по тегам и значениям"))
            });
            cx.subscribe(&field, |s, field, e: &component::input::InputEvent, cx| {
                if matches!(e, component::input::InputEvent::Change)
                    && let Some(v) = &mut s.viewer
                    && v.search.as_ref() == Some(&field)
                {
                    v.query = field
                        .read(cx)
                        .value()
                        .chars()
                        .take(128)
                        .collect::<String>()
                        .to_lowercase();
                    cx.notify();
                }
            })
            .detach();
            self.search = Some(field);
        }
    }
    fn zoom(&mut self, factor: f32, mouse: Option<Point<Pixels>>) {
        let b = self.area.get();
        if let Some(size) = self.dimensions() {
            self.camera.adjust(
                b,
                size,
                self.dpi,
                mouse.unwrap_or_else(|| b.center()),
                factor,
            )
        }
    }
    pub(super) fn hint(&self) -> String {
        if let Some(p) = &self.saved {
            return format!("{} · {}", tr!("Saved", "Сохранено"), p.display());
        }
        if !self.tags()
            && let Some(hint) = self.studio_hint()
        {
            return hint;
        }
        if let Some(d) = &self.doc {
            if let Some(t) = d.note {
                return t.into();
            }
            if d.video {
                return tr!(
                    "Local copy · audio and video only, no chapters or subtitles",
                    "Локальная копия · только видео и звук, без глав и субтитров"
                )
                .into();
            }
            if d.first_frame {
                return tr!(
                    "Preview and PNG export use the first frame",
                    "Для просмотра и экспорта в PNG используется первый кадр"
                )
                .into();
            }
        }
        if self.tags() {
            return tr!(
                "Click a row to copy its value · Ctrl + F to filter",
                "Нажмите на строку для копирования · Ctrl + F для поиска"
            )
            .into();
        }
        tr!(
            "Wheel to zoom · drag to pan · double-click for 1:1",
            "Колесо — масштаб · потяните для сдвига · двойной клик — 1:1"
        )
        .into()
    }
    pub(super) fn header(&self, cx: &Cx) -> Div {
        let name = self
            .path()
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let mut h = row()
            .px_3()
            .py_2()
            .gap_1()
            .child(tool(
                cx,
                "viewer-close",
                tr!("Back · Esc", "Назад · Esc"),
                I::Undo2,
                |s, cx| s.close_viewer(cx),
            ))
            .child(
                title(name.clone())
                    .truncate()
                    .flex_1()
                    .id("viewer-name")
                    .tooltip(move |w, cx| Tooltip::new(name.clone()).build(w, cx)),
            )
            .child(tool(
                cx,
                "browse-files",
                tr!("Open files · Ctrl + O", "Открыть файлы · Ctrl + O"),
                I::FolderOpen,
                |s, cx| {
                    if let Some(v) = &s.viewer {
                        s.pick_viewer(v.job(), v.plan.clone(), cx);
                    }
                },
            ));
        if self.files.len() > 1 {
            h = h
                .child(tool(
                    cx,
                    "viewer-prev",
                    tr!("Previous · ←", "Назад · ←"),
                    I::ChevronLeft,
                    |s, cx| s.step_viewer(-1, cx),
                ))
                .child(muted(format!("{} / {}", self.pos + 1, self.files.len())))
                .child(tool(
                    cx,
                    "viewer-next",
                    tr!("Next · →", "Далее · →"),
                    I::ChevronRight,
                    |s, cx| s.step_viewer(1, cx),
                ));
        }
        if self
            .doc
            .as_ref()
            .is_some_and(|d| !d.video && d.note.is_none())
        {
            h = h.child(chip(
                cx,
                "metadata",
                label("Metadata"),
                self.tags(),
                |s, cx| s.toggle_tags(cx),
            ))
        }
        self.studio_header(h, cx)
    }
    fn job(&self) -> &'static str {
        if self.meta {
            return "Metadata";
        }
        match self.studio.mode {
            Mode::Browse => "ImageViewer",
            Mode::Cutout => "BackgroundRemover",
            Mode::Analyze => "AnalyzeImage",
        }
    }
    fn picture(&self, cx: &Cx, img: Arc<RenderImage>) -> Div {
        let bounds = self.area.clone();
        let camera = self.camera;
        let size = self.dimensions().unwrap();
        let surface = canvas(
            move |b, w, _| {
                bounds.set(b);
                camera.image(b, size, w.scale_factor())
            },
            move |b, img_bounds, w, _| {
                let _ = w.paint_image(b, img_bounds, Default::default(), img, 0, false);
            },
        )
        .size_full();
        let end = |s: &mut Shell, _: &MouseUpEvent, _: &mut Window, cx: &mut Cx| {
            if let Some(v) = &mut s.viewer {
                v.camera.grab = None;
                cx.notify();
            }
        };
        let canvas = div()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .bg(rgb(
                if self.studio.mode == Mode::Cutout && self.studio.light {
                    0xefefef
                } else {
                    0x08090c
                },
            ))
            .cursor(if self.studio.sample {
                CursorStyle::Crosshair
            } else if self.camera.grab.is_some() {
                CursorStyle::ClosedHand
            } else {
                CursorStyle::OpenHand
            })
            .child(surface)
            .on_scroll(cx.listener(|s, e: &ScrollEvent, _, cx| {
                let d = e.delta.pixel_delta(px(1.)).y;
                if let Some(v) = &mut s.viewer
                    && d != px(0.)
                {
                    v.zoom(if d > px(0.) { 1.25 } else { 0.8 }, Some(e.position));
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, e: &MouseDownEvent, w, cx| {
                    if s.sample_at(e.position, cx) {
                        return;
                    }
                    if let Some(v) = &mut s.viewer {
                        w.focus(&s.focus, cx);
                        if e.click_count == 2 {
                            v.camera = Camera {
                                zoom: v.camera.zoom.is_none().then_some(1. / v.dpi),
                                ..Default::default()
                            };
                        } else {
                            v.camera.grab = Some(e.position);
                        }
                        cx.notify();
                    }
                }),
            )
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
                if let Some(v) = &mut s.viewer
                    && let Some(size) = v.dimensions()
                    && let Some(last) = v.camera.grab
                {
                    v.camera.grab = None;
                    if e.pressed_button == Some(MouseButton::Left) {
                        let b = v.area.get();
                        let d = e.position - last;
                        v.camera.offset[0] += f32::from(d.x);
                        v.camera.offset[1] += f32::from(d.y);
                        v.camera.clamp(b, size, v.camera.scale(b, size, v.dpi));
                        v.camera.grab = Some(e.position);
                    }
                    cx.notify();
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(end))
            .on_mouse_up_out(MouseButton::Left, cx.listener(end));
        let z = if let Some(z) = self.camera.zoom {
            format!("{:.0}%", z * self.dpi * 100.)
        } else {
            tr!("Fit", "Вписать").into()
        };
        let mut bar = row()
            .gap_1()
            .flex_wrap()
            .child(muted(format!("{} × {}", size[0], size[1])))
            .child(div().flex_1())
            .child(tool(
                cx,
                "smaller",
                tr!("Zoom out · −", "Уменьшить · −"),
                I::ZoomOut,
                |s, cx| s.viewer_scale(0.8, cx),
            ))
            .child(btn(cx, "viewer-fit", z, I::Maximize2, |s, cx| {
                s.viewer_scale(0., cx)
            }))
            .child(tool(
                cx,
                "larger",
                tr!("Zoom in · +", "Увеличить · +"),
                I::ZoomIn,
                |s, cx| s.viewer_scale(1.25, cx),
            ))
            .child(button(cx, "one-pixel", "1:1", |s, cx| s.viewer_scale(1., cx)).child("1:1"))
            .child(div().flex_1())
            .child(tool(
                cx,
                "viewer-copy",
                tr!("Copy image · Ctrl + C", "Копировать изображение · Ctrl + C"),
                I::Copy,
                |s, cx| s.copy_viewer(cx),
            ))
            .child(tool(
                cx,
                "viewer-pin",
                tr!("Pin image · P", "Закрепить · P"),
                I::Pin,
                |s, cx| s.viewer_action(false, cx),
            ))
            .child(tool(
                cx,
                "viewer-edit",
                tr!("Edit a copy · E", "Изменить копию · E"),
                I::Pen,
                |s, cx| s.viewer_action(true, cx),
            ));
        if self
            .path()
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("gif"))
        {
            bar = bar.child(tool(
                cx,
                "viewer-gif",
                tr!("Play or trim GIF", "Воспроизвести или обрезать GIF"),
                I::Play,
                |s, cx| s.viewer_trim(cx),
            ))
        }
        col().flex_1().gap_2().child(canvas).child(bar)
    }
    fn table(&self, cx: &Cx, doc: &Document) -> Div {
        let selected = doc
            .tags
            .iter()
            .enumerate()
            .filter(|(_, r)| r.matches(&self.query))
            .map(|(i, _)| i)
            .collect::<Vec<_>>();
        let count = selected.len();
        let mut top = row()
            .gap_1()
            .child(
                div().flex_1().child(
                    Input::new(self.search.as_ref().unwrap())
                        .aria_label(tr!("Filter metadata", "Поиск по метаданным")),
                ),
            )
            .child(muted(format!(
                "{count} / {}{}",
                doc.tags.len(),
                if doc.clipped { "+" } else { "" }
            )))
            .child(tool(
                cx,
                "copy-tags",
                tr!("Copy filtered rows", "Копировать найденные строки"),
                I::Copy,
                |s, cx| s.copy_viewer(cx),
            ));
        if let Some(path) = self.saved.clone() {
            top = top.child(tool(
                cx,
                "show-clean",
                tr!("Show saved copy", "Показать копию"),
                I::FolderOpen,
                move |_, cx| cx.reveal_path(&path),
            ))
        }
        let export_label = if doc.video {
            process::clean_extension(self.path()).map(|_| tr!("Clean AV copy", "Копия без тегов"))
        } else if doc.note.is_none() {
            Some(if doc.first_frame {
                tr!("First frame PNG", "Первый кадр PNG")
            } else {
                tr!("Clean PNG", "PNG без тегов")
            })
        } else {
            None
        };
        if let Some(name) = export_label {
            top = top.child(primary(btn(cx, "save-clean", name, I::Save, |s, cx| {
                s.save_viewer(cx)
            })))
        }
        let mut body = col().flex_1().gap_2().child(top);
        if count == 0 {
            return body.child(muted(tr!("No matching tags", "Совпадений нет")));
        }
        let rows = uniform_list(
            "tags",
            count,
            cx.processor(move |s, range: std::ops::Range<usize>, _, cx| {
                let Some(doc) = s.viewer.as_ref().and_then(|v| v.doc.as_ref()) else {
                    return Vec::new();
                };
                range
                    .filter_map(|index| {
                        let i = *selected.get(index)?;
                        let item = doc.tags.get(i)?;
                        let name = format!("{} · {}", item.group, item.name);
                        let value = item.value.clone();
                        let hover =
                            format!("{name}\n{}", value.chars().take(240).collect::<String>());
                        Some(
                            button(cx, ("tag", i), name.clone(), move |s, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(value.clone()));
                                s.message(tr!("Value copied", "Значение скопировано"), cx)
                            })
                            .w_full()
                            .justify_start()
                            .gap_2()
                            .child(
                                div()
                                    .w(px(102.))
                                    .flex_shrink_0()
                                    .truncate()
                                    .text_color(rgb(ORANGE))
                                    .child(item.group.clone()),
                            )
                            .child(div().w(relative(0.29)).truncate().child(item.name.clone()))
                            .child(
                                div()
                                    .flex_1()
                                    .truncate()
                                    .text_color(rgb(TEXT))
                                    .child(item.value.clone()),
                            )
                            .tooltip(move |w, cx| Tooltip::new(hover.clone()).build(w, cx)),
                        )
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .flex_1()
        .min_h_0()
        .w_full();
        body = body.child(rows);
        if doc.video
            && self.path().extension().is_some_and(|ext| {
                ["mp4", "mkv", "mov", "avi", "webm"]
                    .iter()
                    .any(|e| ext.eq_ignore_ascii_case(e))
            })
        {
            body = body.child(row().child(btn(
                cx,
                "play-video",
                tr!("Preview or trim", "Просмотр и обрезка"),
                I::Play,
                |s, cx| s.viewer_trim(cx),
            )))
        }
        body
    }
    pub(super) fn body(&self, cx: &Cx, busy: bool) -> Div {
        if let Some(doc) = &self.doc {
            if !self.tags()
                && let Some(img) = self.frame()
            {
                return self.studio_body(cx, busy, img.clone());
            }
            return self.table(cx, doc);
        }
        let mut empty = col().flex_1().justify_center().items_center().gap_2();
        if busy {
            for width in [0.6, 0.5, 0.7] {
                empty = empty.child(
                    div()
                        .bg(rgb(PANEL))
                        .rounded_md()
                        .w(relative(width))
                        .h(px(18.)),
                );
            }
        } else {
            empty = empty.child(icon(I::Image)).child(muted(tr!(
                "Open another file or drop it here",
                "Выберите другой файл или перетащите его сюда"
            )));
        }
        empty
    }
}
impl Shell {
    pub(super) fn view_history(&mut self, i: usize, cx: &mut Cx) {
        if let Some(entry) = self.config.history.get(i) {
            let path = entry.path.clone();
            let media = path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("mp4"));
            self.open_viewer(vec![path], media, self.config.snapshot(None), cx);
        }
    }
    pub(crate) fn pick_viewer(&mut self, job: &str, plan: Arc<Config>, cx: &mut Cx) {
        let meta = job == "Metadata";
        let mode = Mode::from_job(job);
        if self.busy {
            return;
        }
        let pick = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(
                if meta {
                    tr!("Inspect files", "Свойства файлов")
                } else {
                    tr!("Open images", "Открыть изображения")
                }
                .into(),
            ),
        });
        cx.spawn(async move |weak, cx| {
            if let Ok(Ok(Some(files))) = pick.await {
                let _ = weak.update(cx, |s, cx| s.open_mode(files, meta, mode, plan, cx));
            }
        })
        .detach()
    }
    pub(crate) fn open_viewer(
        &mut self,
        files: Vec<PathBuf>,
        meta: bool,
        plan: Arc<Config>,
        cx: &mut Cx,
    ) {
        let mode = self
            .viewer
            .as_ref()
            .map(|v| v.studio.mode)
            .unwrap_or_default();
        self.open_mode(files, meta, mode, plan, cx)
    }
    fn open_mode(
        &mut self,
        files: Vec<PathBuf>,
        meta: bool,
        mode: Mode,
        plan: Arc<Config>,
        cx: &mut Cx,
    ) {
        if self.busy
            || files.is_empty()
            || self.photos.is_some()
            || self.trim.is_some()
            || self.batch.is_some()
            || self.prompt.is_some()
            || self.text_draft.is_some()
            || self.editing.is_some()
            || self.file_form.is_some()
            || self.download.is_some()
        {
            return;
        }
        self.bar_editor = false;
        self.window_panel = None;
        self.clear_review(cx);
        if !cfg!(feature = "visual-tests") {
            native::show(self.window);
        }
        self.run(
            tr!("Reading file list…", "Читаю список файлов…"),
            cx,
            move || inspector::browse(files, !meta),
            move |s, files, cx| {
                s.close_viewer(cx);
                let mut v = Viewer::new(files, plan, meta);
                v.studio.mode = mode;
                s.viewer = Some(v);
                s.load_viewer(cx);
            },
        )
    }
    fn load_viewer(&mut self, cx: &mut Cx) {
        let Some(v) = &mut self.viewer else {
            return;
        };
        let path = v.path().to_owned();
        let metadata = v.meta;
        v.clear(cx);
        self.run(
            tr!("Opening file…", "Открываю файл…"),
            cx,
            move || {
                if metadata {
                    Document::inspect(&path, false)
                } else {
                    Document::open(&path)
                }
            },
            |s, doc, cx| {
                if let Some(v) = &mut s.viewer {
                    v.doc = Some(doc);
                    s.message("", cx)
                }
            },
        )
    }
    pub(crate) fn close_viewer(&mut self, cx: &mut Cx) {
        if self.busy {
            if let Some(control) = self.viewer.as_ref().and_then(|v| v.export.as_ref()) {
                control.stop();
                self.message(tr!("Cancelling…", "Отменяю…"), cx);
            }
            return;
        }
        if let Some(mut v) = self.viewer.take() {
            v.clear(cx);
        }
        self.message("", cx);
    }
    fn step_viewer(&mut self, by: isize, cx: &mut Cx) {
        if let Some(v) = &mut self.viewer
            && !self.busy
            && v.files.len() > 1
        {
            v.pos = (v.pos as isize + by).rem_euclid(v.files.len() as isize) as usize;
            self.load_viewer(cx)
        }
    }
    fn toggle_tags(&mut self, cx: &mut Cx) {
        if let Some(v) = &mut self.viewer
            && !self.busy
            && v.doc.as_ref().is_some_and(|d| !d.video && d.note.is_none())
        {
            if v.studio.mode != Mode::Browse {
                v.studio.clear(cx);
                v.studio.mode = Mode::Browse;
                v.saved = None;
            }
            v.meta = !v.meta;
            v.camera.grab = None;
            if !v.meta && v.frame().is_none() {
                return self.load_viewer(cx);
            }
            self.message("", cx);
        }
    }
    fn viewer_scale(&mut self, n: f32, cx: &mut Cx) {
        if let Some(v) = &mut self.viewer {
            if n == 0. || n == 1. {
                v.camera = Camera {
                    zoom: (n == 1.).then_some(1. / v.dpi),
                    ..Default::default()
                };
            } else {
                v.zoom(n, None);
            }
            cx.notify()
        }
    }
    fn viewer_trim(&mut self, cx: &mut Cx) {
        let Some(v) = &self.viewer else {
            return;
        };
        if self.busy {
            return;
        }
        let path = v.path().to_owned();
        let plan = v.plan.clone();
        let gif = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("gif"));
        self.close_viewer(cx);
        self.load_trim(
            path,
            if gif {
                clips::timeline::Action::Gif
            } else {
                clips::timeline::Action::Video
            },
            plan,
            cx,
        );
    }
    fn viewer_action(&mut self, edit: bool, cx: &mut Cx) {
        let Some(v) = &self.viewer else {
            return;
        };
        if self.busy || v.tags() {
            return;
        }
        let Some(frame) = v.frame().cloned() else {
            return;
        };
        let plan = v.plan.clone();
        if edit {
            if frame.size(0).width.0 < 2 || frame.size(0).height.0 < 2 {
                return self.fail(
                    tr!(
                        "Editor needs at least 2 × 2 pixels",
                        "Нужно хотя бы 2 × 2 пикселя"
                    ),
                    cx,
                );
            }
            self.close_viewer(cx);
            self.edit_input(region::Input::Viewed(frame), plan, cx);
        } else {
            region::center_pin(frame, plan.pin_options, cx);
            self.message(
                tr!(
                    "Pinned · right-click to close",
                    "Закреплено · ПКМ для закрытия"
                ),
                cx,
            )
        }
    }
    fn copy_viewer(&mut self, cx: &mut Cx) {
        let Some(v) = &self.viewer else {
            return;
        };
        if v.tags() {
            if let Some(doc) = &v.doc {
                let report = doc.report(&v.query);
                if report.is_empty() {
                    return;
                }
                cx.write_to_clipboard(ClipboardItem::new_string(report));
                self.message(tr!("Tags copied", "Теги скопированы"), cx)
            }
        } else if let Some(frame) = v.frame().cloned() {
            self.run(
                tr!("Copying…", "Копирую…"),
                cx,
                move || inspector::encode(&frame),
                |s, image, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_image(&image));
                    s.message(tr!("Image copied", "Изображение скопировано"), cx)
                },
            )
        }
    }
    fn save_viewer(&mut self, cx: &mut Cx) {
        let Some(v) = &mut self.viewer else {
            return;
        };
        let Some(doc) = &v.doc else {
            return;
        };
        if self.busy || doc.note.is_some() {
            return;
        }
        let video = doc.video;
        let stamp = doc.stamp;
        let image = v.frame().cloned();
        if video && process::clean_extension(v.path()).is_none() {
            return;
        }
        let path = v.path().to_owned();
        let cfg = v.plan.clone();
        let stop = Arc::new(process::Control::default());
        if video {
            v.export = Some(stop.clone());
        }
        self.run(
            tr!("Saving a local copy…", "Сохраняю копию…"),
            cx,
            move || {
                if let Some(frame) = image {
                    return media::save_alpha(inspector::rgba(&frame)?, &cfg);
                }
                anyhow::ensure!(
                    stamp == Some(batch::Stamp::from(&path.metadata()?)),
                    tr!(
                        "File changed. Reopen it first",
                        "Файл изменился. Откройте его заново"
                    )
                );
                if video {
                    process::clean_copy(&path, &cfg, &stop)
                } else {
                    media::save_alpha(utilities::read_oriented(&path)?, &cfg)
                }
            },
            |s, path, cx| {
                if let Some(v) = &mut s.viewer {
                    v.export = None;
                    v.saved = Some(path);
                    s.message("", cx);
                }
            },
        )
    }
    pub(super) fn viewer_key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Cx) {
        let Some(v) = &self.viewer else {
            return;
        };
        let ctrl = e.keystroke.modifiers.control;
        let in_search = v.studio.focused(w, cx)
            || v.tags()
                && v.search
                    .as_ref()
                    .is_some_and(|f| f.focus_handle(cx).is_focused(w));
        match e.keystroke.key.as_str() {
            "escape" if v.studio.reviewing() && !self.busy => {
                self.viewer.as_mut().unwrap().studio.dismiss_review();
                w.focus(&self.focus, cx);
                self.message("", cx);
            }
            "escape" if in_search => w.focus(&self.focus, cx),
            "escape" if v.studio.mode != Mode::Browse && !self.busy => {
                self.change_mode(Mode::Browse, cx);
                w.focus(&self.focus, cx);
            }
            "escape" => {
                self.close_viewer(cx);
                w.focus(&self.focus, cx);
            }
            "o" if ctrl => self.pick_viewer(v.job(), v.plan.clone(), cx),
            "f" if ctrl && v.tags() => {
                if let Some(f) = &v.search {
                    f.update(cx, |f, cx| f.focus(w, cx));
                }
            }
            _ if in_search || v.studio.reviewing() => return,
            "left" => self.step_viewer(-1, cx),
            "right" => self.step_viewer(1, cx),
            "i" => self.toggle_tags(cx),
            "s" if ctrl
                && (v.tags()
                    || v.studio.mode == Mode::Cutout
                        && v.studio.result.is_some()
                        && !v.studio.original) =>
            {
                self.save_viewer(cx)
            }
            "c" if ctrl => self.copy_viewer(cx),
            "p" => self.viewer_action(false, cx),
            "e" => self.viewer_action(true, cx),
            "0" | "space" if !v.tags() => self.viewer_scale(0., cx),
            "1" if !v.tags() => self.viewer_scale(1., cx),
            "=" | "+" if !v.tags() => self.viewer_scale(1.25, cx),
            "-" if !v.tags() => self.viewer_scale(0.8, cx),
            _ => return,
        }
        cx.stop_propagation();
    }
}

#[cfg(test)]
mod tests {
    use super::{Bounds, Camera, point, px, size};
    #[test]
    fn cursor_is_fixed_when_zooming_on_a_scaled_display() {
        let mut c = Camera::default();
        let b = Bounds::new(point(px(20.), px(10.)), size(px(500.), px(300.)));
        let anchor = point(px(100.), px(50.));
        let size = [1500., 900.];
        let before = c.image(b, size, 1.5);
        c.adjust(b, size, 1.5, anchor, 2.);
        let after = c.image(b, size, 1.5);
        assert!(
            ((anchor.x - before.origin.x) / before.size.width
                - (anchor.x - after.origin.x) / after.size.width)
                .abs()
                < 0.0001
        );
        assert!(
            ((anchor.y - before.origin.y) / before.size.height
                - (anchor.y - after.origin.y) / after.size.height)
                .abs()
                < 0.0001
        );
        assert_eq!(after.size.width, px(1000.));
        c.offset = [1e6, -1e6];
        c.clamp(b, size, c.scale(b, size, 1.5));
        assert_eq!(c.offset, [250., -150.]);
        let small = Camera::default().image(b, [150., 90.], 1.5);
        assert_eq!(small.size.width, px(100.));
    }
}

#[cfg(feature = "visual-tests")]
pub(crate) async fn exercise_viewer(
    window: &AnyWindowHandle,
    shell: &Entity<Shell>,
    cx: &mut AsyncApp,
) {
    async fn wait(shell: &Entity<Shell>, cx: &mut AsyncApp) {
        for _ in 0..100 {
            if !shell.update(cx, |s, _| s.busy) {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_millis(20))
                .await;
        }
        shell.update(cx, |s, _| assert!(!s.busy && !s.error, "{}", s.status));
    }
    let dir = tempfile::tempdir_in("target").unwrap();
    let source = dir.path().join("Sunset.png");
    let graphic = image::open("docs/readme/cover.webp").unwrap().into_rgba8();
    {
        let mut encoder = png::Encoder::new(
            std::fs::File::create(&source).unwrap(),
            graphic.width(),
            graphic.height(),
        );
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .add_text_chunk("Author".into(), "Example".into())
            .unwrap();
        encoder
            .add_itxt_chunk(
                "Title".into(),
                "An example with a very long title · ".repeat(18),
            )
            .unwrap();
        encoder
            .add_ztxt_chunk("Comment".into(), "Test file".into())
            .unwrap();
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&graphic)
            .unwrap();
    }
    let path = dir
        .path()
        .join(format!("{}.png", "A long file name ".repeat(7)));
    std::fs::copy("target/home.png", &path).unwrap();
    shell.update(cx, |s, cx| {
        let mut plan = s.config.snapshot(None);
        Arc::make_mut(&mut plan).folder = dir.path().into();
        Arc::make_mut(&mut plan).auto = true;
        s.open_viewer(vec![source.clone(), path], false, plan, cx);
    });
    wait(shell, cx).await;
    for name in [
        "viewer",
        "viewer-zoom",
        "metadata",
        "tag-search",
        "viewer-next",
    ] {
        window
            .update(cx, |_, w, cx| {
                shell.update(cx, |s, cx| match name {
                    "viewer-zoom" => s.viewer_scale(1., cx),
                    "metadata" => s.toggle_tags(cx),
                    "tag-search" => {
                        let f = s.viewer.as_ref().unwrap().search.clone().unwrap();
                        f.update(cx, |field, cx| {
                            field.set_value("author", w, cx);
                            cx.emit(component::input::InputEvent::Change);
                        });
                    }
                    "viewer-next" => {
                        s.toggle_tags(cx);
                        s.step_viewer(1, cx);
                    }
                    _ => {}
                })
            })
            .unwrap();
        wait(shell, cx).await;
        window
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                let image = w.render_to_image().unwrap();
                image.save(format!("target/{name}.png")).unwrap();
            })
            .unwrap();
        if name == "tag-search" {
            shell.update(cx, |s, cx| {
                let v = s.viewer.as_ref().unwrap();
                assert_eq!(
                    v.doc.as_ref().unwrap().report(&v.query),
                    "PNG\tAuthor\tExample\n"
                );
                s.save_viewer(cx);
            });
            wait(shell, cx).await;
            let file = shell.update(cx, |s, _| s.viewer.as_ref().unwrap().saved.clone().unwrap());
            assert!(Document::open(&file).unwrap().report("author").is_empty());
            assert!(
                Document::open(&source)
                    .unwrap()
                    .report("author")
                    .contains("Example")
            );
        }
    }
    shell.update(cx, |s, cx| {
        let v = s.viewer.as_ref().unwrap();
        assert_eq!(v.pos, 1);
        assert!(v.camera.zoom.is_none());
        let plan = v.plan.clone();
        s.open_viewer(vec![source.clone()], true, plan, cx);
    });
    wait(shell, cx).await;
    shell.update(cx, |s, cx| {
        let v = s.viewer.as_ref().unwrap();
        assert!(v.tags() && v.frame().is_none());
        s.save_viewer(cx);
    });
    wait(shell, cx).await;
    shell.update(cx, |s, cx| {
        let v = s.viewer.as_ref().unwrap();
        assert!(v.saved.as_ref().unwrap().is_file() && v.frame().is_none());
        s.toggle_tags(cx);
    });
    wait(shell, cx).await;
    shell.update(cx, |s, cx| {
        let v = s.viewer.as_ref().unwrap();
        assert!(!v.tags() && v.frame().is_some());
        s.change_mode(Mode::Cutout, cx);
        s.remove_background(cx);
    });
    wait(shell, cx).await;
    for name in ["cutout", "analysis", "analysis-review"] {
        window
            .update(cx, |_, w, cx| {
                shell.update(cx, |s, cx| {
                    match name {
                        "analysis" => {
                            let v = s.viewer.as_mut().unwrap();
                            assert!(v.studio.result.is_some());
                            assert!(v.saved.as_ref().unwrap().is_file());
                            Arc::make_mut(&mut v.plan).vision = Arc::new(crate::vision::Options {
                                provider: crate::vision::Provider::Legacy,
                                url: "http://127.0.0.1:1234/v1".into(),
                                model: "local-vision".into(),
                                prompt: tr!(
                                    "Describe the colors in this image.",
                                    "Опиши цвета на этом изображении."
                                )
                                .into(),
                                ..Default::default()
                            });
                            s.change_mode(Mode::Analyze, cx);
                        }
                        "analysis-review" => {
                            s.viewer_scale(1., cx);
                            s.review_analysis(false, cx)
                        }
                        _ => {}
                    }
                    assert!(!s.error, "{}", s.status);
                });
                w.draw(cx).clear(cx);
                w.render_to_image()
                    .unwrap()
                    .save(format!("target/{name}.png"))
                    .unwrap();
            })
            .unwrap();
        if name == "cutout" {
            shell.update(cx, |s, cx| s.save_viewer(cx));
            wait(shell, cx).await;
        }
    }
    window
        .update(cx, |_, w, cx| {
            shell.update(cx, |s, cx| {
                s.viewer.as_mut().unwrap().studio.exercise_address(w, cx)
            });
        })
        .unwrap();
    window.update(cx, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
    shell.update(cx, |s, cx| {
        s.viewer.as_ref().unwrap().studio.check_address(cx);
        s.close_viewer(cx);
        assert!(s.viewer.is_none());
    });
}
