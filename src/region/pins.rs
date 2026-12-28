use super::*;
use crate::{Shell, config::Config, media, workflow::Output};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct PinOptions {
    pub scale: u16,
    pub step: u16,
    pub opacity: u8,
    pub opacity_step: u8,
    pub preview: [u16; 2],
    pub top: bool,
    pub border: bool,
    pub border_size: u8,
    pub border_color: u32,
    pub background: Option<u32>,
    pub placement: u8,
    pub offset: u16,
    pub keep_center: bool,
}
impl Default for PinOptions {
    fn default() -> Self {
        Self {
            scale: 100,
            step: 10,
            opacity: 100,
            opacity_step: 10,
            preview: [100, 100],
            top: true,
            border: false,
            border_size: 2,
            border_color: 0xff852b,
            background: None,
            placement: 4,
            offset: 10,
            keep_center: false,
        }
    }
}
fn color(s: &str) -> Option<u32> {
    match s.to_ascii_lowercase().as_str() {
        "white" => Some(0xffffff),
        "black" => Some(0),
        "red" => Some(0xff0000),
        "blue" => Some(0x0000ff),
        "green" => Some(0x008000),
        "cornflowerblue" => Some(0x6495ed),
        _ if s.starts_with('#') && s.len() == 7 => u32::from_str_radix(&s[1..], 16).ok(),
        _ => {
            let rgb = s
                .split(',')
                .map(|c| c.trim().parse::<u8>().ok())
                .collect::<Option<Vec<_>>>()?;
            match rgb.as_slice() {
                [r, g, b] | [255, r, g, b] => Some(u32::from_be_bytes([0, *r, *g, *b])),
                _ => None,
            }
        }
    }
}
impl PinOptions {
    pub fn from_sharex(v: &Value) -> Option<Self> {
        if !v.is_object() {
            return None;
        }
        let mut opts = Self::default();
        let number = |key: &str, fallback: u16, min, max| {
            v[key]
                .as_u64()
                .unwrap_or(u64::from(fallback))
                .clamp(min, max) as u16
        };
        opts.scale = number("InitialScale", 100, 20, 500);
        opts.step = number("ScaleStep", 10, 1, 100);
        opts.opacity = number("InitialOpacity", 100, 10, 100) as u8;
        opts.opacity_step = number("OpacityStep", 10, 1, 90) as u8;
        opts.top = v["TopMost"].as_bool().unwrap_or(true);
        opts.keep_center = v["KeepCenterLocation"].as_bool().unwrap_or(false);
        opts.offset = number("PlacementOffset", 10, 0, 500);
        opts.placement = [
            "TopLeft",
            "TopCenter",
            "TopRight",
            "MiddleLeft",
            "MiddleCenter",
            "MiddleRight",
            "BottomLeft",
            "BottomCenter",
            "BottomRight",
        ]
        .iter()
        .position(|k| v["Placement"] == *k)
        .unwrap_or(4) as u8;
        opts.border = v["Border"].as_bool().unwrap_or(false);
        opts.border_size = number("BorderSize", 2, 1, 16) as u8;
        opts.border_color = v["BorderColor"]
            .as_str()
            .and_then(color)
            .unwrap_or(opts.border_color);
        opts.background = v["BackgroundColor"].as_str().and_then(color);
        let size = &v["MinimizeSize"];
        let pair = if let Some(raw) = size.as_str() {
            raw.split_once(',').and_then(|(a, b)| {
                Some((a.trim().parse::<u64>().ok()?, b.trim().parse::<u64>().ok()?))
            })
        } else {
            size["Width"].as_u64().zip(size["Height"].as_u64())
        };
        if let Some((w, h)) = pair {
            opts.preview = [w.clamp(24, 1024) as u16, h.clamp(24, 1024) as u16];
        }
        Some(opts)
    }
}

#[derive(Clone, Copy)]
struct Layout {
    original: Pt,
    rect: Rect,
    options: PinOptions,
    zoom: f32,
    opacity: u8,
    mini: bool,
}
fn fit((w, h): Pt, (max_w, max_h): Pt) -> f32 {
    (max_w as f32 / w as f32).min(max_h as f32 / h as f32)
}
fn size((w, h): Pt, zoom: f32) -> Pt {
    (
        (w as f32 * zoom).round().max(1.) as i32,
        (h as f32 * zoom).round().max(1.) as i32,
    )
}
fn max_scale((w, h): Pt) -> f32 {
    // Bound the Windows swap chain, independently of the size of the source.
    5f32.min(8192. / w.max(h) as f32)
        .min((16_777_216. / (w as f32 * h as f32)).sqrt())
}
fn visible(mut r: Rect, d: Rect) -> Rect {
    let inset_x = r.w.min(d.w).min(32);
    let inset_y = r.h.min(d.h).min(32);
    r.x = r.x.clamp(d.x - r.w + inset_x, d.x + d.w - inset_x);
    r.y = r.y.clamp(d.y - r.h + inset_y, d.y + d.h - inset_y);
    r
}
impl Layout {
    fn new(original: Pt, d: Rect, location: Option<Rect>, options: PinOptions) -> Self {
        let scale = (options.scale as f32 / 100.)
            .max(0.2)
            .min(max_scale(original));
        let zoom = if location.is_some() {
            scale
        } else {
            scale.min(fit(original, (d.w, d.h)) * 0.9)
        };
        let (w, h) = size(original, zoom);
        let position = |start: i32, span: i32, length: i32, anchor: u8| {
            let margin = i32::from(options.offset).min((span - length).max(0) / 2);
            start
                + match anchor {
                    0 => margin,
                    2 => span - length - margin,
                    _ => (span - length) / 2,
                }
        };
        let (x, y) = location.map_or_else(
            || {
                (
                    position(d.x, d.w, w, options.placement % 3),
                    position(d.y, d.h, h, options.placement / 3),
                )
            },
            |r| (r.x, r.y),
        );
        Self {
            original,
            rect: visible(Rect { x, y, w, h }, d),
            options,
            zoom,
            opacity: options.opacity.clamp(10, 100),
            mini: false,
        }
    }
    fn resize(&mut self, anchor: Option<Pt>, d: Rect) {
        let zoom = if self.mini {
            fit(
                self.original,
                (
                    self.options.preview[0] as i32,
                    self.options.preview[1] as i32,
                ),
            )
            .min(self.zoom)
        } else {
            self.zoom
        };
        let (w, h) = size(self.original, zoom);
        let r = self.rect;
        let (ax, ay) = anchor.unwrap_or((r.x + r.w / 2, r.y + r.h / 2));
        let preserve = |a, base, len, new_len| {
            a - ((a - base) as f32 * new_len as f32 / len as f32).round() as i32
        };
        self.rect = visible(
            Rect {
                x: preserve(ax, r.x, r.w, w),
                y: preserve(ay, r.y, r.h, h),
                w,
                h,
            },
            d,
        )
    }
    fn adjust(&mut self, direction: i32, fade: bool, anchor: Option<Pt>, d: Rect) {
        if fade {
            self.opacity = (i32::from(self.opacity)
                + direction * i32::from(self.options.opacity_step))
            .clamp(10, 100) as u8;
        } else {
            self.mini = false;
            self.zoom = ((self.zoom * 100.).round() + direction as f32 * self.options.step as f32)
                .max(20.)
                .min(100. * max_scale(self.original))
                / 100.;
            self.resize(
                if self.options.keep_center {
                    None
                } else {
                    anchor
                },
                d,
            )
        }
    }
    fn reset(&mut self, d: Rect) {
        self.zoom = max_scale(self.original).min(1.);
        self.opacity = 100;
        self.mini = false;
        self.resize(None, d);
    }
}
#[derive(Default)]
struct Pins {
    shell: Option<WeakEntity<Shell>>,
    active: Vec<AnyWindowHandle>,
    idle: Option<AnyWindowHandle>,
}
impl Global for Pins {}

impl Shell {
    pub(crate) fn bind_pin_actions(cx: &mut crate::Cx) {
        let owner = cx.weak_entity();
        cx.default_global::<Pins>().shell = Some(owner);
    }
}

struct EmptyPin;
impl Render for EmptyPin {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

pub fn has_visible_windows(cx: &App) -> bool {
    let spare = cx
        .try_global::<Pins>()
        .and_then(|pins| pins.idle)
        .map(|w| w.window_id());
    cx.windows().iter().any(|w| Some(w.window_id()) != spare)
}

// Keep one empty surface for successive pins. Replacing the root releases the
// previous image, focus handle and pending callbacks before the next capture.
fn dismiss(w: &mut Window, cx: &mut App) {
    if cx.default_global::<Pins>().idle.is_some() || cx.windows().len() <= 1 {
        w.remove_window();
        return;
    }
    native::hide(native::hwnd(w));
    cx.default_global::<Pins>().idle = Some(w.window_handle());
    w.replace_root(cx, |w, cx| {
        gpui_kit::base::Root::new(cx.new(|_| EmptyPin), w, cx).bg(transparent_black())
    });
    w.resize(gpui_kit::size(px(32.), px(32.)));
    let handle = w.window_handle();
    cx.defer(move |cx| {
        if cx
            .default_global::<Pins>()
            .idle
            .is_some_and(|h| h.window_id() == handle.window_id())
        {
            let _ = handle.update(cx, |_, w, cx| w.draw(cx).clear(cx));
        }
    });
}

fn open_pin(
    image: Arc<RenderImage>,
    location: Option<Rect>,
    options: PinOptions,
    cx: &mut App,
) -> Task<anyhow::Result<(AnyWindowHandle, Entity<Pin>)>> {
    let s = image.size(0);
    let bounds = if location.is_some() {
        native::desktop()
    } else {
        native::monitor()
    };
    let layout = Layout::new((s.width.0, s.height.0), bounds, location, options);
    if let Some(handle) = cx.default_global::<Pins>().idle.take() {
        let reused = handle.update(cx, |_, w, cx| {
            let pin = pin_view(image.clone(), layout, w, cx);
            w.replace_root(cx, |w, cx| {
                gpui_kit::base::Root::new(pin.clone(), w, cx).bg(transparent_black())
            });
            if !cfg!(feature = "visual-tests") {
                native::reveal_pin(native::hwnd(w));
            } else {
                w.resize(gpui_kit::size(
                    px(layout.rect.w as f32),
                    px(layout.rect.h as f32),
                ));
            }
            pin
        });
        if let Ok(pin) = reused {
            return Task::ready(Ok((handle, pin)));
        }
    }
    transparent_window(popup(), cx, move |w, cx| pin_view(image, layout, w, cx))
}
fn pin_view(image: Arc<RenderImage>, layout: Layout, w: &mut Window, cx: &mut App) -> Entity<Pin> {
    if !cfg!(feature = "visual-tests") {
        native::place_pin(native::hwnd(w), layout.rect, layout.options.top);
    }
    let handle = w.window_handle();
    cx.default_global::<Pins>().active.push(handle);
    cx.new(|cx| {
        let focus = cx.focus_handle();
        w.focus(&focus, cx);
        cx.on_release(move |s: &mut Pin, app| {
            app.drop_image(s.image.clone(), None);
            app.default_global::<Pins>()
                .active
                .retain(|h| h.window_id() != handle.window_id());
        })
        .detach();
        Pin {
            image,
            focus,
            layout,
            hover: false,
            drag: None,
            busy: false,
            status: None,
            serial: 0,
        }
    })
}
pub fn center_pin(image: Arc<RenderImage>, options: PinOptions, cx: &mut App) {
    open_pin(image, None, options, cx).detach_and_log_err(cx)
}
pub fn pin(image: Arc<RenderImage>, rect: Rect, options: PinOptions, cx: &mut App) {
    open_pin(image, Some(rect), options, cx).detach_and_log_err(cx)
}
pub fn close_pins(cx: &mut App) {
    for handle in std::mem::take(&mut cx.default_global::<Pins>().active) {
        let _ = handle.update(cx, |_, w, cx| dismiss(w, cx));
    }
}

fn original_png(src: &RenderImage) -> anyhow::Result<Vec<u8>> {
    let rgba = crate::inspector::rgba(src)?;
    let mut png = Vec::new();
    use image::ImageEncoder;
    image::codecs::png::PngEncoder::new(&mut png).write_image(
        &rgba,
        rgba.width(),
        rgba.height(),
        image::ExtendedColorType::Rgba8,
    )?;
    Ok(png)
}

fn local_plan(cfg: &Config) -> Arc<Config> {
    let mut plan = cfg.snapshot(None);
    let local = Arc::make_mut(&mut plan);
    local.auto = false;
    local.output = Output::Save;
    local.tasks.pin = false;
    local.effects = false;
    plan
}

fn edit_original(image: &Arc<RenderImage>, cfg: &Config) -> (Input, Arc<Config>) {
    (Input::Viewed(image.clone()), local_plan(cfg))
}

fn save_original(src: &RenderImage, cfg: &Config) -> anyhow::Result<std::path::PathBuf> {
    let data = src
        .as_bytes(0)
        .ok_or_else(|| anyhow::anyhow!("Empty pin"))?;
    if data.as_chunks::<4>().0.iter().any(|pixel| pixel[3] != 255) {
        return media::save_alpha(crate::inspector::rgba(src)?, cfg);
    }
    // Drop alpha while reordering BGRA, avoiding an intermediate RGBA image.
    let size = src.size(0);
    let mut rgb = image::RgbImage::new(size.width.0 as u32, size.height.0 as u32);
    for (out, &[b, g, r, _]) in rgb.pixels_mut().zip(data.as_chunks::<4>().0) {
        out.0 = [r, g, b];
    }
    media::save(rgb, cfg)
}

struct Pin {
    image: Arc<RenderImage>,
    focus: FocusHandle,
    layout: Layout,
    hover: bool,
    drag: Option<Pt>,
    busy: bool,
    status: Option<&'static str>,
    serial: u64,
}

#[derive(Clone, Copy)]
enum Action {
    Copy,
    Save,
    Edit,
    Reset,
    Collapse,
    Top,
    Border,
    Close,
}

impl Pin {
    fn place(&self, w: &Window, cx: &mut Context<Self>) {
        if !cfg!(feature = "visual-tests") {
            native::place_pin(native::hwnd(w), self.layout.rect, self.layout.options.top)
        }
        cx.notify();
    }
    fn sync(&mut self, w: &Window) {
        if !cfg!(feature = "visual-tests") {
            (self.layout.rect.x, self.layout.rect.y) = native::origin(native::hwnd(w));
        }
    }
    fn notice(&mut self, text: &'static str, cx: &mut Context<Self>) {
        self.serial += 1;
        let serial = self.serial;
        self.status = Some(text);
        cx.notify();
        cx.spawn(async move |weak, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(1800))
                .await;
            let _ = weak.update(cx, |s, cx| {
                if s.serial == serial {
                    s.status = None;
                    cx.notify()
                }
            });
        })
        .detach()
    }
    fn start(&mut self, text: &'static str, cx: &mut Context<Self>) {
        self.busy = true;
        self.serial += 1;
        self.status = Some(text);
        cx.notify();
    }
    fn copy(&mut self, cx: &mut Context<Self>) {
        self.start(tr!("Copying…", "Копирую…"), cx);
        let image = self.image.clone();
        let task = cx.background_spawn(async move { original_png(&image) });
        cx.spawn(async move |weak, cx| {
            let bytes = task.await;
            let _ = weak.update(cx, move |s, cx| {
                s.busy = false;
                let message = match bytes {
                    Ok(bytes) => {
                        cx.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(
                            ImageFormat::Png,
                            bytes,
                        )));
                        tr!("Copied", "Скопировано")
                    }
                    Err(_) => tr!("Copy failed", "Ошибка копирования"),
                };
                s.notice(message, cx)
            });
        })
        .detach()
    }
    fn local_action(&mut self, edit: bool, cx: &mut Context<Self>) {
        let unavailable = tr!("Open RustX first", "Откройте RustX");
        let Some(owner) = cx.default_global::<Pins>().shell.clone() else {
            return self.notice(unavailable, cx);
        };
        if edit {
            let size = self.image.size(0);
            if size.width.0 < 2 || size.height.0 < 2 {
                return self.notice(tr!("Need 2 × 2 px", "Нужно 2 × 2 пкс"), cx);
            }
            let message = owner
                .update(cx, |s, cx| {
                    if s.busy {
                        return tr!("Editor busy", "Редактор занят");
                    }
                    let (input, plan) = edit_original(&self.image, &s.config);
                    s.edit_input(input, plan, cx);
                    tr!("Opening editor…", "Открываю редактор…")
                })
                .unwrap_or(unavailable);
            return self.notice(message, cx);
        }
        let Ok(cfg) = owner.update(cx, |s, _| local_plan(&s.config)) else {
            return self.notice(unavailable, cx);
        };
        self.start(tr!("Saving…", "Сохраняю…"), cx);
        let image = self.image.clone();
        let task = cx.background_spawn(async move { save_original(&image, &cfg) });
        cx.spawn(async move |weak, cx| {
            // A save already in progress must finish even if the pin closes.
            let result = task.await;
            let message = if result.is_ok() {
                tr!("Saved locally", "Сохранено")
            } else {
                tr!("Save failed", "Ошибка записи")
            };
            let _ = owner.update(cx, move |s, cx| match result {
                Ok(path) => {
                    let (page, filter) = (s.page, s.history_filter);
                    s.local_files(vec![path], cx);
                    (s.page, s.history_filter) = (page, filter);
                }
                Err(error) => s.fail(error, cx),
            });
            let _ = weak.update(cx, |s, cx| {
                s.busy = false;
                s.notice(message, cx)
            });
        })
        .detach();
    }
    fn invoke(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        self.sync(w);
        self.drag = None;
        match action {
            Action::Copy | Action::Save | Action::Edit if self.busy => return,
            Action::Copy => return self.copy(cx),
            Action::Save => return self.local_action(false, cx),
            Action::Edit => return self.local_action(true, cx),
            Action::Close => return dismiss(w, cx),
            Action::Reset => self.layout.reset(native::desktop()),
            Action::Collapse => {
                self.layout.mini = !self.layout.mini;
                self.layout.resize(None, native::desktop())
            }
            Action::Top => self.layout.options.top = !self.layout.options.top,
            Action::Border => self.layout.options.border = !self.layout.options.border,
        }
        self.place(w, cx);
    }
    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let mods = e.keystroke.modifiers;
        self.sync(w);
        let step = if mods.shift { 10 } else { 1 };
        let r = &mut self.layout.rect;
        match e.keystroke.key.as_str() {
            "escape" => return self.invoke(Action::Close, w, cx),
            "c" if mods.control => return self.invoke(Action::Copy, w, cx),
            "s" if mods.control && !mods.shift && !mods.alt && !mods.platform && !e.is_held => {
                return self.invoke(Action::Save, w, cx);
            }
            "e" if !mods.control && !mods.shift && !mods.alt && !mods.platform && !e.is_held => {
                return self.invoke(Action::Edit, w, cx);
            }
            "0" => return self.invoke(Action::Reset, w, cx),
            "b" => return self.invoke(Action::Border, w, cx),
            "t" => return self.invoke(Action::Top, w, cx),
            "space" => return self.invoke(Action::Collapse, w, cx),
            "up" => r.y -= step,
            "down" => r.y += step,
            "left" => r.x -= step,
            "right" => r.x += step,
            "=" | "+" | "add" => self.layout.adjust(1, mods.control, None, native::desktop()),
            "-" | "subtract" => self
                .layout
                .adjust(-1, mods.control, None, native::desktop()),
            _ => return,
        }
        self.layout.rect = visible(self.layout.rect, native::desktop());
        self.place(w, cx);
    }
    fn toolbar(&self, cx: &Context<Self>, width: f32) -> Div {
        let mut bar = strip()
            .absolute()
            .right(px(6.))
            .top(px(6.))
            .flex_nowrap()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        if width >= 390. {
            bar = bar.child(
                div()
                    .px_1()
                    .text_size(px(12.))
                    .text_color(rgb(0xeeeeee))
                    .child(format!(
                        "{:.0}% · α {}%",
                        self.layout.zoom * 100.,
                        self.layout.opacity
                    )),
            );
        }
        for (cmd, label, icon, selected) in [
            (
                Action::Copy,
                tr!("Copy original · Ctrl+C", "Копировать оригинал · Ctrl+C"),
                I::Copy,
                false,
            ),
            (
                Action::Save,
                tr!(
                    "Save original locally · Ctrl+S",
                    "Сохранить оригинал локально · Ctrl+S"
                ),
                I::Save,
                false,
            ),
            (
                Action::Edit,
                tr!("Edit original · E", "Открыть оригинал в редакторе · E"),
                I::Pen,
                false,
            ),
            (
                Action::Reset,
                tr!("Reset · Middle click", "Сбросить · Средняя кнопка"),
                I::RotateCcw,
                false,
            ),
            (
                Action::Top,
                tr!("Always on top · T", "Поверх окон · T"),
                I::Pin,
                self.layout.options.top,
            ),
            (
                Action::Border,
                tr!("Border · B", "Рамка · B"),
                I::RectangleHorizontal,
                self.layout.options.border,
            ),
            (
                Action::Collapse,
                tr!(
                    "Minimize or restore · Space",
                    "Свернуть или вернуть · Пробел"
                ),
                I::Minimize2,
                self.layout.mini,
            ),
            (
                Action::Close,
                tr!("Close · Esc", "Закрыть · Esc"),
                I::X,
                false,
            ),
        ] {
            if width < 210.
                && !matches!(
                    cmd,
                    Action::Copy | Action::Save | Action::Edit | Action::Close
                )
            {
                continue;
            }
            bar = bar.child(
                div()
                    .id(label)
                    .aria_label(label)
                    .tab_index(0)
                    .size(px(if width < 264. { 21. } else { 28. }))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .rounded_md()
                    .text_color(rgb(if selected { 0xff903d } else { 0xeeeeee }))
                    .when(selected, |b| b.bg(rgb(0x442d1c)))
                    .hover(|b| b.bg(rgb(0x44464c)))
                    .active(|b| b.opacity(0.7))
                    .focus(|b| b.border_1().border_color(rgb(0xff852b)))
                    .tooltip(move |w, cx| Tooltip::new(label).build(w, cx))
                    .on_click(cx.listener(move |s, _, w, cx| s.invoke(cmd, w, cx)))
                    .on_key_down(cx.listener(move |s, e: &KeyDownEvent, w, cx| {
                        if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                            cx.stop_propagation();
                            s.invoke(cmd, w, cx)
                        }
                    }))
                    .child(Icon::new(icon).size(px(if width < 264. { 14. } else { 16. }))),
            );
        }
        bar
    }
}
impl Render for Pin {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = f32::from(w.viewport_size().width);
        let height = f32::from(w.viewport_size().height);
        let opts = self.layout.options;
        let show = (self.hover || cfg!(feature = "visual-tests"))
            && self.drag.is_none()
            && width >= 120.
            && height >= 54.;
        div()
            .id("pin")
            .size_full()
            .relative()
            .overflow_hidden()
            .track_focus(&self.focus)
            .cursor(if self.drag.is_some() {
                CursorStyle::ClosedHand
            } else {
                CursorStyle::OpenHand
            })
            .on_hover(cx.listener(|s, inside: &bool, _, cx| {
                s.hover = *inside;
                cx.notify()
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, e: &MouseDownEvent, w, cx| {
                    w.focus(&s.focus, cx);
                    if e.click_count == 2 {
                        return s.invoke(Action::Collapse, w, cx);
                    }
                    s.sync(w);
                    let (x, y) = native::cursor();
                    s.drag = Some((x - s.layout.rect.x, y - s.layout.rect.y));
                    cx.notify()
                }),
            )
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, w, cx| {
                if let Some((dx, dy)) = s.drag {
                    if e.pressed_button != Some(MouseButton::Left) {
                        s.drag = None;
                        cx.notify();
                        return;
                    }
                    let (x, y) = native::cursor();
                    let rect = visible(
                        Rect {
                            x: x - dx,
                            y: y - dy,
                            ..s.layout.rect
                        },
                        native::desktop(),
                    );
                    if rect != s.layout.rect {
                        s.layout.rect = rect;
                        s.place(w, cx)
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|s, _, _, cx| {
                    s.drag = None;
                    cx.notify()
                }),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(|s, _, w, cx| s.invoke(Action::Reset, w, cx)),
            )
            .on_mouse_down(MouseButton::Right, |_, w, cx| dismiss(w, cx))
            .on_key_down(cx.listener(Self::key))
            .on_scroll(cx.listener(|s, e: &ScrollEvent, w, cx| {
                let delta = e.delta.pixel_delta(px(1.)).y;
                if delta == px(0.) {
                    return;
                }
                s.sync(w);
                s.layout.adjust(
                    if delta > px(0.) { 1 } else { -1 },
                    e.modifiers.control,
                    Some(native::cursor()),
                    native::desktop(),
                );
                s.place(w, cx)
            }))
            .child(
                div()
                    .size_full()
                    .relative()
                    .opacity(self.layout.opacity as f32 / 100.)
                    .when_some(opts.background, |b, color| b.bg(rgb(color)))
                    .child(
                        img(self.image.clone())
                            .size_full()
                            .object_fit(ObjectFit::Fill),
                    )
                    .when(opts.border, |b| {
                        b.child(
                            div()
                                .absolute()
                                .inset_0()
                                .border(px(opts.border_size as f32))
                                .border_color(rgb(opts.border_color)),
                        )
                    }),
            )
            .when(show, |b| b.child(self.toolbar(cx, width)))
            .when_some(self.status, |b, status| {
                b.child(
                    strip()
                        .absolute()
                        .bottom(px(4.))
                        .left(px(4.))
                        .max_w(px((width - 8.).max(1.)))
                        .text_size(px(12.))
                        .text_color(rgb(0xffffff))
                        .child(div().truncate().child(status)),
                )
            })
    }
}
#[cfg(feature = "visual-tests")]
async fn exercise_local_actions(
    window: AnyWindowHandle,
    view: &Entity<Pin>,
    cx: &mut AsyncApp,
) -> anyhow::Result<()> {
    let temp = tempfile::tempdir_in("target")?;
    let owner = cx
        .update(|cx| cx.default_global::<Pins>().shell.clone())
        .unwrap();
    let old = owner.update(cx, |s, _| {
        let before = (s.busy, s.page, s.history_filter, s.config.clone());
        s.busy = true;
        s.config.folder = temp.path().to_owned();
        s.config.format = "PNG".into();
        s.config.auto = true;
        s.config.files = Default::default();
        s.config.history.clear();
        before
    })?;
    window.update(cx, |_, w, cx| {
        view.update(cx, |s, cx| {
            let key = |name| KeyDownEvent {
                keystroke: Keystroke::parse(name).unwrap(),
                is_held: false,
                prefer_character_input: false,
            };
            // Exercise the shortcut without opening a second editor in the test window.
            s.key(&key("e"), w, cx);
            assert_eq!(s.status, Some(tr!("Editor busy", "Редактор занят")));
            s.key(&key("ctrl-s"), w, cx);
            assert!(s.busy);
            s.key(&key("ctrl-s"), w, cx);
        })
    })?;
    for _ in 0..200 {
        if !view.update(cx, |s, _| s.busy) {
            break;
        }
        cx.background_executor()
            .timer(std::time::Duration::from_millis(25))
            .await;
    }
    let original = view.update(cx, |s, _| {
        assert!(!s.busy);
        assert_eq!(s.status, Some(tr!("Saved locally", "Сохранено")));
        s.image.clone()
    });
    let saved = owner.update(cx, |s, _| {
        assert!(s.page == old.1 && s.history_filter == old.2);
        assert_eq!(s.config.history.len(), 1);
        let path = s.config.history[0].path.clone();
        s.busy = old.0;
        s.config = old.3;
        path
    })?;
    assert_eq!(saved.parent(), Some(temp.path()));
    assert_eq!(temp.path().read_dir()?.count(), 1);
    cx.background_spawn(async move {
        let image = image::open(saved)?.into_rgba8();
        assert_eq!(image, crate::inspector::rgba(&original)?);
        Ok::<(), anyhow::Error>(())
    })
    .await?;
    temp.close()?;
    Ok(())
}

#[cfg(feature = "visual-tests")]
pub(in crate::region) fn exercise(cx: &mut App) -> Task<anyhow::Result<()>> {
    cx.spawn(async move |cx| {
        let initial = cx.update(|cx| cx.windows().len());
        let img = editor::render(image::open("target/home.png")?.into_rgba8());
        let options = PinOptions {
            border: true,
            opacity: 80,
            ..Default::default()
        };
        let (first, view) = cx
            .update(|cx| open_pin(img.clone(), None, options, cx))
            .await?;
        let (second, other) = cx.update(|cx| open_pin(img, None, options, cx)).await?;
        first.update(cx, |_, w, _| w.resize(gpui_kit::size(px(520.), px(324.))))?;
        second.update(cx, |_, w, _| w.resize(gpui_kit::size(px(98.), px(72.))))?;
        cx.background_executor()
            .timer(std::time::Duration::from_millis(160))
            .await;
        for (window, name) in [(first, "pin"), (second, "pin-small")] {
            window.update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                w.render_to_image()
                    .unwrap()
                    .save(format!("target/{name}.png"))
                    .unwrap();
            })?;
        }
        exercise_local_actions(first, &view, cx).await?;
        first.update(cx, |_, w, cx| {
            view.update(cx, |s, cx| {
                let zoom = s.layout.zoom;
                s.invoke(Action::Collapse, w, cx);
                assert!(s.layout.mini);
                s.invoke(Action::Collapse, w, cx);
                assert!(!s.layout.mini);
                assert_eq!(zoom, s.layout.zoom);
                s.invoke(Action::Reset, w, cx);
                assert_eq!(s.layout.opacity, 100);
                s.invoke(Action::Top, w, cx);
                assert!(!s.layout.options.top);
            })
        })?;
        drop((view, other));
        cx.update(|cx| {
            assert_eq!(cx.default_global::<Pins>().active.len(), 2);
            close_pins(cx);
        });
        cx.background_executor()
            .timer(std::time::Duration::from_millis(100))
            .await;
        cx.update(|cx| {
            assert!(cx.default_global::<Pins>().active.is_empty());
            assert_eq!(cx.windows().len(), initial + 1);
            assert_eq!(
                cx.default_global::<Pins>().idle.unwrap().window_id(),
                first.window_id()
            );
        });
        if std::env::args().any(|arg| arg == "--pin-cycles") {
            let fresh = std::env::args().any(|arg| arg == "--fresh-pins");
            if fresh {
                let spare = cx.update(|cx| cx.default_global::<Pins>().idle.take().unwrap());
                spare.update(cx, |_, w, _| w.remove_window())?;
            }
            for index in 1..=50 {
                let image = cx
                    .background_spawn(async move {
                        let frame = editor::render(image::RgbaImage::from_pixel(
                            3840,
                            2160,
                            image::Rgba([index, 20, 30, 255]),
                        ));
                        let crop = Mark {
                            tool: Tool::Crop,
                            points: vec![(100, 100), (1060, 640)],
                            width: 2,
                            color: 0,
                            text: String::new(),
                            patch: None,
                            picture: None,
                            style: Default::default(),
                        };
                        let patch = Mark {
                            tool: Tool::Lift(Some(Rect {
                                x: 128,
                                y: 128,
                                w: 128,
                                h: 64,
                            })),
                            points: vec![(384, 256), (512, 320)],
                            ..crop.clone()
                        };
                        let scene = Scene {
                            frame,
                            crop,
                            marks: vec![patch],
                            effects: None,
                            font: Default::default(),
                        };
                        let output = scene.flatten();
                        assert_eq!(output[(30, 30)].0, [0; 4]);
                        assert_eq!(output[(290, 160)].0, [index, 20, 30, 255]);
                        editor::render(output)
                    })
                    .await;
                let weak = Arc::downgrade(&image);
                let (window, view) = cx.update(|cx| open_pin(image, None, options, cx)).await?;
                window.update(cx, |_, w, cx| {
                    if fresh {
                        w.resize(gpui_kit::size(px(960.), px(540.)));
                    }
                    w.draw(cx).clear(cx);
                    let output = w.render_to_image().unwrap();
                    assert!(output.width() > 0 && output.height() > 0);
                })?;
                drop(view);
                if fresh {
                    window.update(cx, |_, w, _| w.remove_window())?;
                } else {
                    assert_eq!(window.window_id(), first.window_id());
                    window.update(cx, |_, w, cx| dismiss(w, cx))?;
                }
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(32))
                    .await;
                cx.update(|cx| {
                    assert_eq!(cx.windows().len(), initial + usize::from(!fresh));
                    assert!(cx.default_global::<Pins>().active.is_empty());
                });
                assert!(weak.upgrade().is_none(), "retained pin {index}");
                if matches!(index, 10 | 30 | 50) {
                    eprintln!("Released pins {index}");
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(500))
                        .await;
                }
            }
        }
        Ok(())
    })
}
#[cfg(test)]
mod tests {
    use super::{
        Input, Layout, Output, PinOptions, Rect, edit_original, editor, original_png,
        save_original, visible,
    };
    use crate::{config::Config, workflow::Workflow};
    use serde_json::json;
    const DISPLAY: Rect = Rect {
        x: -1920,
        y: -250,
        w: 1920,
        h: 1080,
    };
    #[test]
    fn options_and_capture_detection_follow_workflow_defaults() {
        let mut cfg = Config::default();
        let data = json!({"ToolsSettings":{"PinToScreenOptions":{"InitialScale":125,"InitialOpacity":60,"ScaleStep":15,"OpacityStep":5,"MinimizeSize":"100, 80","Placement":"BottomRight","PlacementOffset":16,"Border":true,"BorderColor":"CornflowerBlue","TopMost":false}},
            "CaptureSettings":{"RegionCaptureOptions":{"QuickCapture":true,"DetectWindows":true,"DetectControls":false}}});
        let mut ignored = 0;
        Workflow::import(&data, true, &mut ignored).apply(&mut cfg);
        let snap = cfg.snapshot(None);
        assert!(snap.quick && snap.detect_windows && !snap.detect_controls);
        assert_eq!(snap.pin_options.preview, [100, 80]);
        assert_eq!(snap.pin_options.border_color, 0x6495ed);
        assert!(!snap.pin_options.top);
        let pin = Layout::new((400, 240), DISPLAY, None, snap.pin_options);
        assert_eq!(
            pin.rect,
            Rect {
                x: -516,
                y: 514,
                w: 500,
                h: 300
            }
        );
        assert_eq!(pin.opacity, 60);
        let mut special = data;
        special["UseDefaultToolsSettings"] = json!(true);
        special["UseDefaultCaptureSettings"] = json!(false);
        special["CaptureSettings"]["RegionCaptureOptions"]["DetectControls"] = json!(true);
        special["ToolsSettings"]["PinToScreenOptions"]["InitialScale"] = json!(75);
        Workflow::import(&special, false, &mut ignored).apply(&mut cfg);
        assert_eq!(cfg.pin_options.scale, 125);
        assert!(cfg.detect_controls);
        special["UseDefaultToolsSettings"] = json!(false);
        Workflow::import(&special, false, &mut ignored).apply(&mut cfg);
        assert_eq!(cfg.pin_options.scale, 75);
        assert_eq!(ignored, 0);
    }
    #[test]
    fn cursor_anchor_preview_limits_and_reset() {
        let mut pin = Layout::new((800, 400), DISPLAY, None, PinOptions::default());
        let anchor = (pin.rect.x + 100, pin.rect.y + 100);
        pin.adjust(1, false, Some(anchor), DISPLAY);
        assert_eq!((anchor.0 - pin.rect.x, anchor.1 - pin.rect.y), (110, 110));
        let full = pin.rect;
        pin.mini = true;
        pin.resize(None, DISPLAY);
        assert_eq!((pin.rect.w, pin.rect.h), (100, 50));
        for _ in 0..15 {
            pin.adjust(-1, true, None, DISPLAY)
        }
        assert_eq!(pin.opacity, 10);
        pin.mini = false;
        pin.resize(None, DISPLAY);
        assert_eq!(pin.rect, full);
        pin.reset(DISPLAY);
        assert_eq!((pin.rect.w, pin.rect.h, pin.opacity), (800, 400, 100));
        assert_eq!(
            visible(
                Rect {
                    x: 3000,
                    y: -900,
                    ..pin.rect
                },
                DISPLAY
            )
            .x,
            -32
        );
        for _ in 0..60 {
            pin.adjust(1, false, None, DISPLAY)
        }
        assert_eq!(pin.zoom, 5.);
        for _ in 0..60 {
            pin.adjust(-1, false, None, DISPLAY)
        }
        assert_eq!(pin.zoom, 0.2);
        let mut strip = Layout::new((48_000, 32), DISPLAY, Some(DISPLAY), PinOptions::default());
        strip.adjust(1, false, None, DISPLAY);
        assert!(strip.rect.w <= 8192);
    }
    #[test]
    fn editing_a_pin_shares_the_frame_and_never_arms_automatic_uploads() {
        let mut cfg = Config {
            auto: true,
            effects: true,
            output: Output::PinAndCopy,
            ..Default::default()
        };
        cfg.tasks.pin = true;
        let image = editor::render(image::RgbaImage::new(48, 64));
        let (Input::Viewed(frame), plan) = edit_original(&image, &cfg) else {
            panic!("expected direct image input")
        };
        assert!(std::sync::Arc::ptr_eq(&frame, &image));
        assert!(!plan.auto && !plan.effects && !plan.tasks.pin && plan.output == Output::Save);
        assert!(cfg.auto && cfg.effects && cfg.tasks.pin && cfg.output == Output::PinAndCopy);
    }

    #[test]
    fn pin_save_uses_the_configured_format_and_keeps_transparent_edges() {
        let temp = tempfile::tempdir().unwrap();
        let cfg = Config {
            folder: temp.path().into(),
            format: "BMP".into(),
            ..Default::default()
        };
        let mut source = image::RgbaImage::from_pixel(15, 9, image::Rgba([90, 38, 172, 255]));
        for (alpha, extension) in [(255, "bmp"), (140, "png"), (0, "png")] {
            source[(0, 0)] = image::Rgba([0, 0, 0, alpha]);
            let rendered = editor::render(source.clone());
            let path = save_original(&rendered, &cfg).unwrap();
            assert_eq!(path.parent(), Some(temp.path()));
            assert_eq!(path.extension().unwrap(), extension);
            assert_eq!(image::open(path).unwrap().to_rgba8(), source);
        }
        assert_eq!(temp.path().read_dir().unwrap().count(), 3);
    }

    #[test]
    fn copy_keeps_original_size_channels_and_alpha() {
        let mut source = image::RgbaImage::from_pixel(15, 9, image::Rgba([90, 38, 172, 140]));
        source[(0, 0)] = image::Rgba([0; 4]);
        let rendered = editor::render(source.clone());
        let png = original_png(&rendered).unwrap();
        assert_eq!(image::load_from_memory(&png).unwrap().to_rgba8(), source);
    }
}
