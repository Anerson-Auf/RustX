use super::viewer::Camera;
use super::*;
use crate::darkroom::{
    Adjustment, Blend, Content, Format, History, Layer, Photo, Setting, Stroke, Tool, Transform,
};
use crate::pixels::{Area, Color, Pos, hex, parse};
use component::input::{Input, InputState};
use std::cell::Cell;
use std::rc::Rc;
mod controls;
#[cfg(feature = "visual-tests")]
mod demo;
mod surface;
#[cfg(feature = "visual-tests")]
pub(crate) use demo::exercise;

#[derive(Default)]
struct Current(Option<(AnyWindowHandle, WeakEntity<Panel>)>);
impl Global for Current {}
pub(crate) fn close_for_exit(cx: &mut App) -> bool {
    let Some((handle, weak)) = cx.default_global::<Current>().0.clone() else {
        return true;
    };
    let close = weak.update(cx, |p, cx| p.close(cx)).unwrap_or(true);
    let _ = handle.update(cx, |_, w, _| {
        if close {
            w.remove_window()
        } else if !cfg!(feature = "visual-tests") {
            native::show(native::hwnd(w))
        }
    });
    close
}
impl Shell {
    pub(crate) fn edit_capture_photo(&mut self, doc: Photo, cx: &mut Cx) {
        if let Some((handle, weak)) = cx.default_global::<Current>().0.clone()
            && let Some(view) = weak.upgrade()
            && let Ok(id) = handle.update(cx, |_, w, _| native::hwnd(w))
        {
            if !cfg!(feature = "visual-tests") {
                native::show(id);
            }
            if !view.update(cx, |p, cx| p.accept_capture(doc, cx)) {
                self.fail(
                    tr!(
                        "Finish the current photo edit before capturing again",
                        "Завершите действие в фоторедакторе и повторите снимок"
                    ),
                    cx,
                );
            } else {
                self.message(tr!("Capture in photo editor", "Снимок в фоторедакторе"), cx);
            }
            return;
        }
        let task = open(cx);
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |s, cx| match result {
                Ok((_, view)) => {
                    view.update(cx, |p, cx| p.accept_capture(doc, cx));
                    s.message(tr!("Capture in photo editor", "Снимок в фоторедакторе"), cx);
                }
                Err(e) => s.fail(e, cx),
            });
        })
        .detach();
    }

    pub(crate) fn photo_editor(&mut self, cx: &mut Cx) {
        if let Some((handle, _)) = cx.default_global::<Current>().0.clone()
            && let Ok(id) = handle.update(cx, |_, w, _| native::hwnd(w))
        {
            if !cfg!(feature = "visual-tests") {
                native::show(id)
            }
            return;
        }
        let task = open(cx);
        cx.spawn(async move |weak, cx| {
            if let Err(e) = task.await {
                let _ = weak.update(cx, |s, cx| s.fail(e, cx));
            }
        })
        .detach()
    }
}
fn window_size() -> Size<Pixels> {
    if cfg!(feature = "visual-tests") && std::env::args().any(|a| a == "--compact") {
        size(px(590.), px(450.))
    } else if cfg!(feature = "visual-tests") && std::env::args().any(|a| a == "--tall") {
        size(px(610.), px(1000.))
    } else {
        size(px(988.), px(698.))
    }
}
fn open(cx: &mut App) -> Task<Result<(AnyWindowHandle, Entity<Panel>)>> {
    let options = WindowOptions {
        window_min_size: Some(size(px(590.), px(450.))),
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            window_size(),
            cx,
        ))),
        show: !cfg!(feature = "visual-tests"),
        focus: !cfg!(feature = "visual-tests"),
        ..TitleBar::window_options()
    };
    gpui_kit::open_window(options, cx, |w, cx| {
        w.set_window_title(label("PhotoEditor"));
        native::icon(native::hwnd(w));
        let handle = w.window_handle();
        cx.new(|cx| {
            let weak = cx.weak_entity();
            cx.default_global::<Current>().0 = Some((handle, weak.clone()));
            w.on_window_should_close(cx, move |_, cx| {
                weak.update(cx, |p, cx| p.close(cx)).unwrap_or(true)
            });
            cx.on_release(move |p: &mut Panel, cx| {
                if let Some((_, img)) = p.preview.take() {
                    cx.drop_image(img, None)
                }
                let slot = &mut cx.default_global::<Current>().0;
                if slot
                    .as_ref()
                    .is_some_and(|(h, _)| h.window_id() == handle.window_id())
                {
                    *slot = None
                }
            })
            .detach();
            let focus = cx.focus_handle();
            w.focus(&focus, cx);

            let doc = Photo::new(1024, 768).unwrap();
            let color = parse("FF963B").unwrap();
            let mut history = History::default();
            history.save();
            Panel {
                doc,
                history,
                focus,
                tool: Tool::Move,
                field: cx.new(|cx| InputState::new(w, cx).default_value(hex(color))),
                dimensions: cx.new(|cx| InputState::new(w, cx).default_value("1024x768")),
                color,
                radius: 20,
                flow: 255,
                soft: true,
                solo: false,
                tab: Tab::Layers,
                selection: None,
                ask: None,
                pending_capture: None,
                busy: false,
                note: String::new(),
                camera: Camera::default(),
                viewport: Default::default(),
                preview: None,
                rendering: false,
                revision: 0,
                drag: None,
                hover: None,
            }
        })
    })
}
struct Panel {
    doc: Photo,
    history: History,
    focus: FocusHandle,
    tool: Tool,
    field: Entity<InputState>,
    dimensions: Entity<InputState>,
    color: Color,
    radius: i32,
    flow: u8,
    soft: bool,
    solo: bool,
    tab: Tab,
    selection: Option<Area>,
    ask: Option<A>,
    pending_capture: Option<Photo>,
    busy: bool,
    note: String,
    camera: Camera,
    viewport: Rc<Cell<Bounds<Pixels>>>,
    preview: Option<(surface::Key, Arc<RenderImage>)>,
    rendering: bool,
    revision: u64,
    drag: Option<surface::Drag>,
    hover: Option<Pos>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    Layers,
    Adjust,
    Filters,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum A {
    New,
    Capture,
    Open,
    AddFile,
    Preset,
    Save(Format),
    Copy,
    Paste,
    Cancel,
    Confirm,
    Close,
    Undo,
    Redo,
    Tool(Tool),
    Tab(Tab),
    Fit,
    Zoom(bool),
    Brush(i32),
    Soft,
    Flow,
    Color,
    Swatch(usize),
    Layer(usize),
    Visible(usize),
    Lock,
    Raise(bool),
    Duplicate,
    Delete,
    Group,
    Blank,
    Fill,
    Solo,
    Opacity(i32),
    Blend(bool),
    Clip,
    Mask,
    Enable,
    Invert,
    DropMask,
    Adjust(Setting),
    Value(usize, i32),
    Reset(usize),
    Move(i32, i32),
    Crop,
    Transform(Transform),
    Scale(i32),
    Rasterize,
    Stamp,
}
enum Change {
    Replace(Photo),
    Edit(Photo),
    Copy(gpui_kit::Image),
    Saved(Format, PathBuf),
}
impl Panel {
    fn accept_capture(&mut self, doc: Photo, cx: &mut Context<Self>) -> bool {
        if self.busy || self.drag.is_some() || self.ask.is_some() {
            return false;
        }
        if self.history.dirty() {
            self.pending_capture = Some(doc);
            self.ask = Some(A::Capture);
            cx.notify();
        } else {
            self.load_capture(doc, cx);
        }
        true
    }
    fn load_capture(&mut self, doc: Photo, cx: &mut Context<Self>) {
        self.reset(doc, cx);
        // A capture has no backing project yet. Closing must ask before discarding it.
        self.history = History::default();
        self.note = tr!("Captured image · unsaved", "Снимок · не сохранён").into();
    }

    fn close(&mut self, cx: &mut Context<Self>) -> bool {
        if self.busy {
            return false;
        }
        if self.history.dirty() || self.drag.is_some() {
            self.pending_capture = None;
            self.ask = Some(A::Close);
            cx.notify();
            return false;
        }
        true
    }
    fn reset(&mut self, doc: Photo, cx: &mut Context<Self>) {
        self.doc = doc;
        self.history = History::default();
        self.history.save();
        self.camera = Camera::default();
        self.selection = None;
        self.solo = false;
        self.tab = Tab::Layers;
        self.hover = None;
        if let Some((_, img)) = self.preview.take() {
            cx.drop_image(img, None)
        }
        self.changed(cx)
    }
    fn changed(&mut self, cx: &mut Context<Self>) {
        self.revision += 1;
        cx.notify()
    }
    fn commit(&mut self, d: Photo, cx: &mut Context<Self>) {
        self.history.push(std::mem::replace(&mut self.doc, d));
        self.changed(cx)
    }
    fn done(&mut self, res: Result<Option<Change>>, cx: &mut Context<Self>) {
        self.busy = false;
        self.note.clear();
        match res {
            Ok(None) => {}
            Ok(Some(Change::Replace(d))) => self.reset(d, cx),
            Ok(Some(Change::Edit(d))) => self.commit(d, cx),
            Ok(Some(Change::Copy(img))) => {
                cx.write_to_clipboard(ClipboardItem::new_image(&img));
                self.note = tr!("Copied visible layers", "Видимые слои скопированы").into()
            }
            Ok(Some(Change::Saved(format, path))) => {
                if format == Format::Project {
                    self.history.save()
                }
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                self.note = tr_format!("Saved {name}", "Сохранено · {name}");
            }
            Err(e) => self.note = e.to_string(),
        }
        cx.notify()
    }
    fn run(
        &mut self,
        cx: &mut Context<Self>,
        f: impl FnOnce(Photo) -> Result<Change> + Send + 'static,
    ) {
        let doc = self.doc.clone();
        self.busy = true;
        cx.notify();
        cx.spawn(async move |weak, cx| {
            let res = cx.background_spawn(async move { f(doc) }).await;
            let _ = weak.update(cx, |p, cx| p.done(res.map(Some), cx));
        })
        .detach()
    }
    fn open_file(&mut self, a: A, cx: &mut Context<Self>) {
        let pick = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(
                match a {
                    A::Open => tr!("Open image or .sxpe", "Изображение или проект .sxpe"),
                    A::Preset => tr!("ShareX effects · .sxie", "Эффекты ShareX · .sxie"),
                    _ => tr!("Add image layer", "Добавить слой из файла"),
                }
                .into(),
            ),
        });
        self.busy = true;
        let mut doc = self.doc.clone();
        cx.spawn(async move |weak, cx| {
            let res = if let Ok(Ok(Some(files))) = pick.await
                && let Some(path) = files.into_iter().next()
            {
                cx.background_spawn(async move {
                    if a == A::Open {
                        return Photo::open(&path).map(|p| Some(Change::Replace(p)));
                    }
                    if a == A::Preset {
                        doc.preset(&path)?
                    } else {
                        doc.add_file(&path)?
                    }
                    Ok(Some(Change::Edit(doc)))
                })
                .await
            } else {
                Ok(None)
            };
            let _ = weak.update(cx, |p, cx| p.done(res, cx));
        })
        .detach()
    }
    fn save(&mut self, kind: Format, cx: &mut Context<Self>) {
        let dir = dirs::picture_dir().unwrap_or_else(config::root);
        let name = format!(
            "Photo-{}.{}",
            chrono::Local::now().format("%Y%m%d-%H%M%S"),
            kind.extension()
        );
        let pick = cx.prompt_for_new_path(&dir, Some(&name));
        self.busy = true;
        let doc = self.doc.clone();
        cx.spawn(async move |weak, cx| {
            let result = if let Ok(Ok(Some(mut path))) = pick.await {
                path.set_extension(kind.extension());
                cx.background_spawn(async move {
                    doc.save(&path, kind)
                        .map(|_| Some(Change::Saved(kind, path)))
                })
                .await
            } else {
                Ok(None)
            };
            let _ = weak.update(cx, |p, cx| p.done(result, cx));
        })
        .detach()
    }
    fn set_color(&mut self, c: Color, w: &mut Window, cx: &mut Context<Self>) {
        self.color = c;
        self.field.update(cx, |f, cx| f.set_value(hex(c), w, cx));
    }
    fn act(&mut self, a: A, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.note.clear();
        cx.notify();
        w.focus(&self.focus, cx);
        if matches!(self.drag.take(), Some(surface::Drag::Move(..))) {
            self.changed(cx);
        }
        self.camera.grab = None;
        let ask = self.ask.take();
        if a != A::Confirm {
            self.pending_capture = None;
        }
        let a = if a == A::Confirm {
            let Some(a) = ask else { return };
            a
        } else if matches!(a, A::New | A::Open | A::Close) && self.history.dirty() {
            self.ask = Some(a);
            return;
        } else {
            a
        };
        match a {
            A::Close => w.remove_window(),
            A::Capture => {
                if let Some(doc) = self.pending_capture.take() {
                    self.load_capture(doc, cx);
                }
            }
            A::Cancel => {
                if ask.is_none() {
                    self.selection = None;
                    self.tab = Tab::Layers
                }
            }
            A::Confirm => {}
            A::New => {
                let size = self.dimensions.read(cx).value().to_string();
                let Some((x, y)) = size.split_once(['x', 'X', '×', 'х', 'Х', ' ']) else {
                    self.note = tr!("Enter width × height", "Введите ширину × высоту").into();
                    return;
                };
                let w = x.trim().parse().unwrap_or(0);
                let h = y.trim().parse().unwrap_or(0);
                self.run(cx, move |_| Photo::new(w, h).map(Change::Replace))
            }
            A::Open | A::AddFile | A::Preset => self.open_file(a, cx),
            A::Save(kind) => self.save(kind, cx),
            A::Copy => self.run(cx, |d| {
                let mut buf = std::io::Cursor::new(Vec::new());
                d.flatten().write_to(&mut buf, image::ImageFormat::Png)?;
                Ok(Change::Copy(gpui_kit::Image::from_bytes(
                    gpui_kit::ImageFormat::Png,
                    buf.into_inner(),
                )))
            }),
            A::Paste => {
                let Some(input) = region::Input::clipboard(cx) else {
                    self.note = tr!("Copy an image first", "Сначала скопируйте изображение").into();
                    return;
                };
                self.run(cx, move |mut d| {
                    let img = input.decode()?;
                    let mut layer = Layer::raster(tr!("Clipboard", "Буфер обмена"), img);
                    if let Content::Raster(data) = &layer.content {
                        layer.offset = (
                            (d.w as i32 - data.width() as i32) / 2,
                            (d.h as i32 - data.height() as i32) / 2,
                        )
                    }
                    d.insert(layer)?;
                    Ok(Change::Edit(d))
                })
            }
            A::Undo | A::Redo => {
                let size = self.doc.size();
                if self.history.step(&mut self.doc, a == A::Redo) {
                    self.selection = None;
                    if self.doc.size() != size {
                        self.camera = Camera::default()
                    }
                    self.changed(cx)
                } else {
                    self.note = tr!("No more changes", "Изменений больше нет").into()
                }
            }
            A::Fit => self.camera = Camera::default(),
            A::Zoom(up) => self.zoom(self.viewport.get().center(), up, w),
            A::Tool(t) => self.tool = t,
            A::Tab(t) => self.tab = t,
            A::Layer(i) => {
                self.doc.active = i;
                if self.solo {
                    self.changed(cx)
                }
            }
            A::Brush(dir) => {
                self.radius = (self.radius + dir * (self.radius / 4).max(1)).clamp(1, 240)
            }
            A::Soft => self.soft = !self.soft,
            A::Flow => {
                self.flow = match self.flow {
                    255 => 192,
                    192 => 128,
                    128 => 64,
                    64 => 32,
                    _ => 255,
                }
            }
            A::Color => {
                if let Some(c) = parse(&self.field.read(cx).value()) {
                    self.set_color(c, w, cx)
                } else {
                    self.note = tr!("Use RRGGBB or RRGGBBAA", "Формат RRGGBB или RRGGBBAA").into()
                }
            }
            A::Swatch(i) => self.set_color(
                image::Rgba(((crate::pixels::PALETTE[i] << 8) | 255).to_be_bytes()),
                w,
                cx,
            ),
            A::Solo => {
                self.solo = !self.solo;
                self.changed(cx)
            }
            A::Rasterize => self.run(cx, |mut d| {
                d.rasterize()?;
                Ok(Change::Edit(d))
            }),
            A::Transform(op) => self.run(cx, move |mut d| {
                d.transform(op)?;
                Ok(Change::Edit(d))
            }),
            A::Stamp => self.run(cx, |mut d| {
                d.insert(Layer::raster(tr!("Merged", "Сведённый слой"), d.flatten()))?;
                Ok(Change::Edit(d))
            }),
            A::Crop => {
                let Some(area) = self.selection else {
                    self.note = tr!("Drag a selection first", "Сначала выделите область").into();
                    return;
                };
                let mut d = self.doc.clone();
                match d.crop(area) {
                    Ok(()) => {
                        self.camera = Camera::default();
                        self.selection = None;
                        self.commit(d, cx)
                    }
                    Err(e) => self.note = e.to_string(),
                }
            }
            _ => match self.edit(a) {
                Ok(d) => {
                    self.commit(d, cx);
                    if matches!(
                        a,
                        A::Blank | A::Fill | A::Adjust(_) | A::Group | A::Duplicate
                    ) {
                        self.tab = Tab::Layers
                    }
                }
                Err(e) => self.note = e.to_string(),
            },
        }
    }
    fn edit(&self, a: A) -> Result<Photo> {
        let mut d = self.doc.clone();
        let i = d.active;
        match a {
            A::Blank => d.blank()?,
            A::Fill => d.insert(Layer::new(
                format!("#{}", hex(self.color)),
                Content::Solid(self.color),
            ))?,
            A::Duplicate => d.insert(d.current().clone())?,
            A::Delete => d.remove()?,
            A::Group => d.group()?,
            A::Lock => d.edit().locked = !d.current().locked,
            A::Visible(n) => d.layers[n].visible = !d.layers[n].visible,
            A::Raise(up) => d.reorder(up)?,
            A::Move(dx, dy) => d.shift(dx, dy)?,
            A::Scale(dir) => d.scale_layer(match dir {
                -1 => Some(0.8),
                1 => Some(1.25),
                _ => None,
            })?,
            A::Adjust(kind) => {
                d.insert(Layer::new(
                    kind.label(),
                    Content::Adjustment(Adjustment::new(kind)),
                ))?;
                if self.selection.is_some() {
                    d.mask(self.selection)?
                }
            }
            _ if d.current().locked => {
                anyhow::bail!(tr!("Unlock this layer first", "Сначала разблокируйте слой"))
            }
            A::Opacity(dir) => {
                d.edit().opacity =
                    ((d.current().opacity * 100.).round() + dir as f32 * 5.).clamp(0., 100.) / 100.
            }
            A::Blend(next) => {
                let modes = Blend::ALL;
                let total =
                    modes.len() - usize::from(!matches!(d.current().content, Content::Group(_)));
                let at = modes
                    .iter()
                    .position(|v| *v == d.current().blend)
                    .unwrap_or(0);
                d.edit().blend = modes[(at + if next { 1 } else { total - 1 }) % total]
            }
            A::Clip => {
                anyhow::ensure!(
                    i > 0,
                    tr!(
                        "A clipping mask needs a layer below",
                        "Для обтравки нужен нижний слой"
                    )
                );
                d.edit().clipped = !d.current().clipped
            }
            A::Mask => d.mask(self.selection)?,
            A::Enable => d.edit().enabled = !d.current().enabled,
            A::Invert => d.invert_mask()?,
            A::DropMask => d.edit().mask = None,
            A::Value(n, _) | A::Reset(n) => {
                if let Content::Adjustment(adj) = &mut d.edit().content {
                    let param = adj.kind.params()[n];
                    let delta = match a {
                        A::Value(_, dir) => dir as f32,
                        _ => 0.,
                    };
                    let step = match param.0 {
                        "gamma" | "exposure" => 0.1,
                        "offset" => 0.01,
                        "levels" => 1.,
                        _ => 5.,
                    };
                    adj.values[n] = if delta == 0. {
                        param.4
                    } else {
                        (adj.values[n] + delta * step).clamp(param.2, param.3)
                    }
                }
            }
            _ => unreachable!(),
        }
        Ok(d)
    }
}
