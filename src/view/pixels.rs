use super::*;
use crate::pixels::{Area, Color, Format, History, Pos, Sprite, Stroke, Tool, hex, parse};
use component::input::{Input, InputState};
use image::RgbaImage;
use std::{cell::Cell, rc::Rc};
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
    pub(crate) fn pixel_editor(&mut self, cx: &mut Cx) {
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
        size(px(940.), px(684.))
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
        w.set_window_title(label("PixelEditor"));
        native::icon(native::hwnd(w));
        let handle = w.window_handle();
        cx.new(|cx| {
            let weak = cx.weak_entity();
            cx.default_global::<Current>().0 = Some((handle, weak.clone()));
            w.on_window_should_close(cx, move |_, cx| {
                weak.update(cx, |p, cx| p.close(cx)).unwrap_or(true)
            });
            cx.on_release(move |p: &mut Panel, cx| {
                if let Some(img) = p.preview.take() {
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
            let doc = Sprite::new(32, 32).unwrap();
            let color = doc.palette[9];
            let secondary = doc.palette[0];
            Panel {
                focus,
                doc,
                history: History::default(),
                dirty: false,
                busy: false,
                playing: None,
                ask: None,
                note: String::new(),
                color,
                secondary,
                field: cx.new(|cx| InputState::new(w, cx).default_value(hex(color))),
                dimensions: cx.new(|cx| InputState::new(w, cx).default_value("32x32")),
                tool: Tool::Pen,
                radius: 1,
                solid: false,
                mirror: 0,
                grid: true,
                onion: false,
                selection: None,
                copy: None,
                drag: None,
                pan: None,
                viewport: Default::default(),
                offset: point(px(0.), px(0.)),
                zoom: None,
                preview: None,
                flat: None,
                scale: 0,
                hover: None,
                page: 0,
            }
        })
    })
}
struct Panel {
    focus: FocusHandle,
    doc: Sprite,
    history: History,
    dirty: bool,
    busy: bool,
    playing: Option<Task<()>>,
    ask: Option<Action>,
    note: String,
    color: Color,
    secondary: Color,
    field: Entity<InputState>,
    dimensions: Entity<InputState>,
    tool: Tool,
    radius: i32,
    solid: bool,
    mirror: u8,
    grid: bool,
    onion: bool,
    selection: Option<Area>,
    copy: Option<RgbaImage>,
    drag: Option<surface::Drag>,
    pan: Option<Point<Pixels>>,
    viewport: Rc<Cell<Bounds<Pixels>>>,
    offset: Point<Pixels>,
    zoom: Option<f32>,
    preview: Option<Arc<RenderImage>>,
    flat: Option<Arc<RgbaImage>>,
    scale: u32,
    hover: Option<Pos>,
    page: usize,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Action {
    New,
    Open,
    Save(Format),
    Close,
    Cancel,
    Confirm,
    Undo,
    Redo,
    Fit,
    Zoom(bool),
    Grid,
    Onion,
    Mirror,
    Solid,
    Size(i32),
    Use(Tool),
    Swap,
    Pick(usize),
    Hex,
    Page,
    Copy,
    Cut,
    Paste,
    Clear,
    All,
    Crop,
    Flip(bool),
    Rotate,
    Layer(usize),
    Add(bool),
    Remove,
    Toggle(usize),
    Lock,
    Raise(bool),
    Opacity,
    Frame(usize),
    Next(bool),
    Insert(bool),
    Delete,
    Delay(i32),
    Play,
}
use self::Action as A;
impl Panel {
    fn close(&mut self, cx: &mut Context<Self>) -> bool {
        self.playing = None;
        if self.busy {
            return false;
        }
        self.end(cx);
        if self.dirty {
            self.ask = Some(A::Close);
            cx.notify();
            return false;
        }
        true
    }
    fn invalidate(&mut self, cx: &mut Context<Self>) {
        self.flat = None;
        if let Some(img) = self.preview.take() {
            cx.drop_image(img, None)
        }
        cx.notify();
    }
    fn set_color(&mut self, c: Color, w: &mut Window, cx: &mut Context<Self>) {
        self.color = c;
        self.field.update(cx, |f, cx| f.set_value(hex(c), w, cx));
    }
    fn reset(&mut self, doc: Sprite, cx: &mut Context<Self>) {
        self.doc = doc;
        self.history = History::default();
        self.selection = None;
        self.page = 0;
        self.fit();
        self.dirty = false;
        self.invalidate(cx);
    }
    fn load(&mut self, cx: &mut Context<Self>) {
        let pick = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr!("Open image or .sxpixel", "Открыть изображение или .sxpixel").into()),
        });
        self.busy = true;
        cx.spawn(async move |weak, cx| {
            let res = if let Ok(Ok(Some(files))) = pick.await
                && let Some(path) = files.into_iter().next()
            {
                Some(
                    cx.background_spawn(async move { Sprite::open(&path) })
                        .await,
                )
            } else {
                None
            };
            let _ = weak.update(cx, |p, cx| {
                p.busy = false;
                match res {
                    Some(Ok(doc)) => p.reset(doc, cx),
                    Some(Err(e)) => {
                        p.note = tr_format!("Cannot open · {e}", "Не удалось открыть · {e}")
                    }
                    None => {}
                }
                cx.notify()
            });
        })
        .detach()
    }
    fn save(&mut self, kind: Format, cx: &mut Context<Self>) {
        let dir = dirs::picture_dir().unwrap_or_else(config::root);
        let name = format!(
            "Sprite-{}.{}",
            chrono::Local::now().format("%Y%m%d-%H%M%S"),
            kind.extension()
        );
        let pick = cx.prompt_for_new_path(&dir, Some(&name));
        self.busy = true;
        let doc = self.doc.clone();
        cx.spawn(async move |weak, cx| {
            let result = if let Ok(Ok(Some(mut path))) = pick.await {
                path.set_extension(kind.extension());
                Some(
                    cx.background_spawn(async move { doc.save(&path, kind).map(|_| path) })
                        .await,
                )
            } else {
                None
            };
            let _ = weak.update(cx, |p, cx| {
                p.busy = false;
                match result {
                    Some(Ok(path)) => {
                        if kind == Format::Project {
                            p.history.mark_saved();
                            p.dirty = false
                        }
                        let file = path.file_name().unwrap_or_default().to_string_lossy();
                        p.note = tr_format!("Saved {file}", "Сохранено · {file}");
                    }
                    Some(Err(_)) => {
                        p.note = tr!(
                            "Cannot save. Choose a new filename",
                            "Не удалось сохранить. Выберите новое имя"
                        )
                        .into()
                    }
                    None => {}
                }
                cx.notify()
            });
        })
        .detach()
    }
    fn play(&mut self, cx: &mut Context<Self>) {
        if self.playing.take().is_some() {
            return;
        }
        if self.doc.times.len() < 2 {
            self.note = tr!("Add a second frame first", "Сначала добавьте второй кадр").into();
            return;
        }
        let mut delay = self.doc.times[self.doc.frame];
        self.playing = Some(cx.spawn(async move |weak, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(delay.max(16) as u64))
                    .await;
                let Ok(ms) = weak.update(cx, |p, cx| {
                    p.doc.frame = (p.doc.frame + 1) % p.doc.times.len();
                    p.invalidate(cx);
                    p.doc.times[p.doc.frame]
                }) else {
                    break;
                };
                delay = ms;
            }
        }))
    }
    fn act(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.end(cx);
        self.note.clear();
        w.focus(&self.focus, cx);
        cx.notify();
        if action != A::Play {
            self.playing = None
        }
        let ask = self.ask.take();
        let action = if action == A::Confirm {
            let Some(a) = ask else { return };
            a
        } else if matches!(action, A::New | A::Open | A::Close) && self.dirty {
            self.ask = Some(action);
            return;
        } else {
            action
        };
        let frame = self.doc.frame;
        let count = self.doc.times.len();
        let layer = self.doc.layer;
        let a = self.selection.unwrap_or(self.doc.area());
        match action {
            A::Close => w.remove_window(),
            A::New => {
                let value = self.dimensions.read(cx).value().to_string();
                let Some((x, y)) = value.split_once(['x', 'X', '×', 'х', 'Х', ' ']) else {
                    self.note = tr!("Enter width × height", "Введите ширину × высоту").into();
                    return;
                };
                match Sprite::new(x.trim().parse().unwrap_or(0), y.trim().parse().unwrap_or(0)) {
                    Ok(doc) => self.reset(doc, cx),
                    Err(e) => self.note = e.to_string(),
                }
            }
            A::Open => self.load(cx),
            A::Save(kind) => self.save(kind, cx),
            A::Undo | A::Redo => {
                let size = (self.doc.w, self.doc.h);
                if self.history.step(&mut self.doc, action == A::Redo) {
                    if size != (self.doc.w, self.doc.h) {
                        self.fit()
                    }
                    self.selection = None;
                    self.dirty = self.history.dirty();
                    self.page = 0;
                } else {
                    self.note = tr!("No more changes", "Изменений больше нет").into()
                }
            }
            A::Fit => self.fit(),
            A::Zoom(up) => self.zoom_at(self.viewport.get().center(), up),
            A::Grid => self.grid = !self.grid,
            A::Onion => self.onion = !self.onion,
            A::Mirror => self.mirror = (self.mirror + 1) % 4,
            A::Solid => self.solid = !self.solid,
            A::Size(n) => self.radius = (self.radius + n).clamp(1, 16),
            A::Use(t) => self.tool = t,
            A::Swap => {
                let old = self.color;
                self.set_color(self.secondary, w, cx);
                self.secondary = old
            }
            A::Pick(i) => self.set_color(self.doc.palette[i], w, cx),
            A::Page => self.page = (self.page + 1) % self.doc.palette.len().div_ceil(24),
            A::Hex => {
                let Some(c) = parse(&self.field.read(cx).value()) else {
                    self.note = tr!("Use RRGGBB or RRGGBBAA", "Формат RRGGBB или RRGGBBAA").into();
                    return;
                };
                self.set_color(c, w, cx);
                if let Some(i) = self.doc.palette.iter().position(|v| *v == c) {
                    self.page = i / 24
                } else if self.doc.palette.len() < 4096 {
                    self.history.push(self.doc.clone());
                    self.page = self.doc.palette.len() / 24;
                    self.doc.palette.push(c);
                    self.dirty = true
                }
            }
            A::All => self.selection = Some(self.doc.area()),
            A::Copy => self.copy = Some(self.doc.copy(a)),
            A::Frame(i) => self.doc.frame = i,
            A::Next(next) => self.doc.frame = (frame + if next { 1 } else { count - 1 }) % count,
            A::Layer(i) => self.doc.layer = i,
            A::Play => self.play(cx),
            A::Cancel => {
                if ask.is_none() {
                    self.selection = None
                }
            }
            A::Confirm => {}
            _ => {
                let before = self.doc.clone();
                let res = match action {
                    A::Add(copy) => self.doc.add_layer(copy),
                    A::Remove => self.doc.remove_layer(),
                    A::Toggle(i) => {
                        self.doc.layers[i].visible = !self.doc.layers[i].visible;
                        Ok(())
                    }
                    A::Lock => {
                        self.doc.layers[layer].locked = !self.doc.current().locked;
                        Ok(())
                    }
                    A::Raise(up) => {
                        let target = if up {
                            (layer + 1).min(self.doc.layers.len() - 1)
                        } else {
                            layer.saturating_sub(1)
                        };
                        if target == layer {
                            return;
                        }
                        self.doc.layers.swap(layer, target);
                        self.doc.layer = target;
                        Ok(())
                    }
                    A::Opacity => {
                        self.doc.layers[layer].opacity = match self.doc.current().opacity {
                            193.. => 192,
                            129.. => 128,
                            65.. => 64,
                            _ => 255,
                        };
                        Ok(())
                    }
                    A::Insert(copy) => self.doc.add_frame(copy),
                    A::Delete => self.doc.remove_frame(),
                    A::Delay(d) => {
                        self.doc.times[frame] =
                            (self.doc.times[frame] as i32 + d).clamp(10, 655350) as u32;
                        Ok(())
                    }
                    A::Rotate => self.doc.rotate().map(|_| {
                        self.selection = None;
                        self.fit()
                    }),
                    A::Crop => {
                        if self.selection.is_none() {
                            self.note =
                                tr!("Select an area first", "Сначала выделите область").into();
                            return;
                        }
                        self.doc.crop(a).map(|_| {
                            self.selection = None;
                            self.fit()
                        })
                    }
                    _ if !self.doc.editable() => {
                        self.locked();
                        return;
                    }
                    A::Cut | A::Clear => {
                        if action == A::Cut {
                            self.copy = Some(self.doc.copy(a))
                        }
                        self.doc.clear(a);
                        Ok(())
                    }
                    A::Paste => {
                        let Some(patch) = &self.copy else {
                            self.note =
                                tr!("Copy pixels first", "Сначала скопируйте пиксели").into();
                            return;
                        };
                        self.doc.paste((a.x as i32, a.y as i32), patch);
                        self.selection = Some(Area {
                            x: a.x,
                            y: a.y,
                            w: patch.width().min(self.doc.w - a.x),
                            h: patch.height().min(self.doc.h - a.y),
                        });
                        self.tool = Tool::Move;
                        Ok(())
                    }
                    A::Flip(vertical) => {
                        self.doc.flip(a, vertical);
                        Ok(())
                    }
                    _ => return,
                };
                match res {
                    Ok(()) => {
                        self.history.push(before);
                        self.dirty = true
                    }
                    Err(e) => self.note = e.to_string(),
                }
            }
        }
        self.invalidate(cx);
    }
    fn locked(&mut self) {
        self.note = tr!(
            "Show and unlock the layer first",
            "Сначала покажите и разблокируйте слой"
        )
        .into()
    }
}
