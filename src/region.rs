use crate::{
    editor::{self, Mark, Pt, Scene, Tool},
    native::{self, Rect},
};
use gpui_kit::{
    assets::IconName as I,
    component::{Icon, tooltip::Tooltip},
    prelude::*,
    *,
};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq)]
pub enum Finish {
    Save,
    Copy,
    Pin,
    Gif,
    Video,
    Upload,
    Ocr,
    ScanQr,
    Pick,
    Scroll,
    Interval,
}
pub struct Choice {
    pub scene: Scene,
    pub rect: Rect,
    pub action: Finish,
}
enum Drag {
    Draw(Mark),
    Move(Pt, Mark, Option<usize>),
    Resize(Pt, Mark),
}
struct Selection {
    scene: Scene,
    preview: Option<Arc<RenderImage>>,
    desktop: Rect,
    monitor: Rect,
    file: bool,
    tool: Tool,
    drag: Option<Drag>,
    active: bool,
    extend: bool,
    focus: FocusHandle,
    done: async_channel::Sender<Choice>,
    quick: bool,
    default: Finish,
    color: u32,
    width: i32,
    redo: Vec<Mark>,
    hint: String,
    generation: u64,
    repainting: bool,
    preview_bounds: Option<Rect>,
    bottom: bool,
    typing: bool,
}
fn popup() -> WindowOptions {
    WindowOptions {
        show: !cfg!(feature = "visual-tests"),
        focus: !cfg!(feature = "visual-tests"),
        kind: WindowKind::PopUp,
        titlebar: None,
        is_resizable: false,
        is_minimizable: false,
        is_movable: false,
        ..Default::default()
    }
}
pub enum Input {
    File(std::path::PathBuf),
    Clipboard(Vec<u8>),
}
impl Input {
    fn decode(self) -> anyhow::Result<image::RgbaImage> {
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(16384);
        limits.max_image_height = Some(16384);
        limits.max_alloc = Some(160_000_000);
        let img = match self {
            Self::File(path) => {
                let (w, h) = image::image_dimensions(&path)?;
                anyhow::ensure!(
                    u64::from(w) * u64::from(h) <= 40_000_000,
                    tr!("Image too large", "Изображение слишком велико")
                );
                let mut reader = image::ImageReader::open(path)?;
                reader.limits(limits);
                reader.decode()?
            }
            Self::Clipboard(bytes) => {
                anyhow::ensure!(
                    bytes.len() <= 100 << 20,
                    tr!("Image exceeds 100 MB", "Изображение больше 100 МБ")
                );
                let mut reader =
                    image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()?;
                reader.limits(limits);
                reader.decode()?
            }
        };
        anyhow::ensure!(
            img.width() > 1
                && img.height() > 1
                && u64::from(img.width()) * u64::from(img.height()) <= 40_000_000,
            tr!("Unsupported dimensions", "Недопустимый размер изображения")
        );
        Ok(img.into_rgba8())
    }
}
pub fn select(
    cx: &mut App,
    default: Finish,
    quick: bool,
    cursor: bool,
    delay: u32,
    input: Option<Input>,
) -> Task<anyhow::Result<Option<Choice>>> {
    let d = native::desktop();
    let m = native::monitor();
    let file = input.is_some();
    let capture = cx.background_spawn(async move {
        if let Some(input) = input {
            return Ok(editor::render(input.decode()?));
        }
        std::thread::sleep(std::time::Duration::from_millis(170 + delay as u64 * 1000));
        native::grab(d, cursor)
            .map(|p| editor::render(image::DynamicImage::ImageRgb8(p).into_rgba8()))
    });
    cx.spawn(async move |cx| {
        let frame = capture.await?;
        let d = if file { m } else { d };
        let pixels = Rect {
            w: frame.size(0).width.0,
            h: frame.size(0).height.0,
            ..d
        };
        let (done, rx) = async_channel::bounded(1);
        let (_handle, _selection) = cx
            .update(|cx| {
                gpui_kit::open_window(popup(), cx, move |w, cx| {
                    if !cfg!(feature = "visual-tests") {
                        native::overlay(native::hwnd(w), d);
                    }
                    cx.new(|cx| {
                        let focus = cx.focus_handle();
                        w.focus(&focus, cx);
                        cx.on_release(|s: &mut Selection, app| {
                            app.drop_image(s.scene.frame.clone(), None);
                            if let Some(img) = s.preview.take() {
                                app.drop_image(img, None)
                            }
                        })
                        .detach();
                        let crop = Mark {
                            tool: Tool::Crop,
                            points: vec![(0, 0), (pixels.w, pixels.h)],
                            width: 2,
                            color: 0xff8222,
                            text: String::new(),
                        };
                        Selection {
                            scene: Scene {
                                frame,
                                crop,
                                marks: vec![],
                            },
                            desktop: pixels,
                            file,
                            monitor: m,
                            preview: None,
                            tool: if default == Finish::Pick {
                                Tool::Pick
                            } else {
                                Tool::Crop
                            },
                            drag: None,
                            active: file,
                            extend: false,
                            focus,
                            done,
                            quick,
                            default,
                            color: 0xff512d,
                            width: 4,
                            redo: vec![],
                            hint: String::new(),
                            generation: 0,
                            repainting: false,
                            preview_bounds: None,
                            bottom: false,
                            typing: false,
                        }
                    })
                })
            })
            .await?;
        #[cfg(feature = "visual-tests")]
        {
            _selection.update(cx, |s, _| {
                let r = s.scene.crop.bounds();
                s.monitor = Rect {
                    x: 0,
                    y: 0,
                    w: 1060,
                    h: 700,
                };
                s.desktop.x = 0;
                s.desktop.y = 0;
                s.scene.crop.points = vec![(12, 45), (r.w - 12, r.h - 50)];
                s.scene.marks.push(Mark {
                    tool: Tool::Arrow,
                    points: vec![(270, 215), (159, 155)],
                    ..s.scene.crop.clone()
                });
                s.preview = Some(editor::render(s.scene.flatten()));
            });
            _handle.update(cx, |_, w, _| w.resize(size(px(1060.), px(700.))))?;
            cx.background_executor()
                .timer(std::time::Duration::from_millis(240))
                .await;
            _handle.update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                w.render_to_image()
                    .unwrap()
                    .save("target/editor.png")
                    .unwrap();
            })?;
            _selection.update(cx, |s, cx| {
                let area = s.scene.crop.bounds();
                s.scene.crop.tool = Tool::Rounded;
                s.scene.crop.points = vec![(20, 50), (area.w / 2, area.h - 12)];
                s.scene.marks.push(Mark {
                    tool: Tool::Polygon,
                    points: vec![
                        (area.w / 2 + 40, 68),
                        (area.w - 16, 108),
                        (area.w - 44, area.h - 40),
                        (area.w / 2 + 36, area.h - 8),
                    ],
                    ..s.scene.crop.clone()
                });
                s.tool = Tool::Move;
                if let Some(img) = s.preview.replace(editor::render(s.scene.flatten())) {
                    cx.drop_image(img, None)
                }
            });
            _handle.update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                w.render_to_image()
                    .unwrap()
                    .save("target/combined.png")
                    .unwrap();
            })?;
            _selection.update(cx, |s, cx| {
                s.scene.crop.shift(1, 1);
                s.refresh(cx);
            });
            _handle.update(cx, |_, w, cx| {
                _selection.update(cx, |s, _| s.finish(Finish::Copy, w))
            })?;
        }
        drop(_selection);
        Ok(rx.recv().await.ok())
    })
}
type Cx<'a> = Context<'a, Selection>;
impl Selection {
    fn layout(&self) -> (f32, i32, i32) {
        if !self.file {
            return (1., 0, 0);
        }
        let m = self.monitor;
        let pic = self.desktop;
        let zoom = ((m.w - 32) as f32 / pic.w as f32)
            .min((m.h - 160) as f32 / pic.h as f32)
            .clamp(0.01, 2.);
        (
            zoom,
            (m.w - (pic.w as f32 * zoom) as i32) / 2,
            (m.h - (pic.h as f32 * zoom) as i32 + 110) / 2,
        )
    }
    fn point(&self) -> Pt {
        let d = self.desktop;
        let (x, y) = native::cursor();
        let (z, l, t) = self.layout();
        (
            (((x - d.x - l) as f32 / z).round() as i32).clamp(0, d.w - 1),
            (((y - d.y - t) as f32 / z).round() as i32).clamp(0, d.h - 1),
        )
    }
    fn finish(&mut self, action: Finish, w: &mut Window) {
        if self.file
            && matches!(
                action,
                Finish::Video | Finish::Gif | Finish::Scroll | Finish::Interval
            )
        {
            return;
        }
        if matches!(
            action,
            Finish::Video | Finish::Gif | Finish::Scroll | Finish::Interval
        ) && (self.scene.crop.tool != Tool::Crop || !self.scene.marks.is_empty())
        {
            self.hint = tr!(
                "Live capture requires a rectangle without annotations",
                "Для съёмки в реальном времени нужен прямоугольник без разметки"
            )
            .into();
            w.refresh();
            return;
        }
        let mut r = self.scene.bounds();
        if r.w < 2 || r.h < 2 {
            return;
        }
        r.x += self.desktop.x;
        r.y += self.desktop.y;
        let _ = self.done.try_send(Choice {
            scene: self.scene.clone(),
            rect: r,
            action,
        });
        w.remove_window();
    }
    fn needs_preview(&self) -> bool {
        !self.scene.marks.is_empty() || self.scene.crop.tool != Tool::Crop
    }
    fn refresh(&mut self, cx: &mut Cx) {
        self.generation += 1;
        if (!self.needs_preview() || self.preview_bounds != Some(self.scene.bounds()))
            && let Some(img) = self.preview.take()
        {
            cx.drop_image(img, None);
        }
        cx.notify();
        if self.repainting || !self.needs_preview() {
            return;
        }
        self.repainting = true;
        // Render at most one frame per editor. Intermediate edits coalesce until it finishes.
        cx.spawn(async move |weak, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(32))
                    .await;
                let Ok(Some((generation, scene))) = weak.update(cx, |s, _| {
                    if !s.needs_preview() {
                        s.repainting = false;
                        return None;
                    }
                    Some((s.generation, s.scene.clone()))
                }) else {
                    return;
                };
                let bounds = scene.bounds();
                let image = cx
                    .background_spawn(async move { editor::render(scene.flatten()) })
                    .await;
                let Ok(true) = weak.update(cx, |s, cx| {
                    if s.generation != generation {
                        return true;
                    }
                    if let Some(old) = s.preview.replace(image) {
                        cx.drop_image(old, None)
                    }
                    s.preview_bounds = Some(bounds);
                    s.repainting = false;
                    cx.notify();
                    false
                }) else {
                    return;
                };
            }
        })
        .detach()
    }
    fn undo(&mut self, redo: bool, cx: &mut Cx) {
        self.typing = false;
        if redo {
            if let Some(m) = self.redo.pop() {
                self.scene.marks.push(m)
            }
        } else if let Some(m) = self.scene.marks.pop() {
            self.redo.push(m)
        } else {
            self.active = self.file;
            self.scene.crop.tool = Tool::Crop;
            self.scene.crop.points = vec![(0, 0), (self.desktop.w, self.desktop.h)];
            self.tool = Tool::Crop
        }
        self.refresh(cx)
    }
    fn begin(&mut self, e: &MouseDownEvent, w: &mut Window, cx: &mut Cx) {
        w.focus(&self.focus, cx);
        self.typing = false;
        let p = self.point();
        if let Some(Drag::Draw(m)) = &mut self.drag
            && m.tool == Tool::Polygon
        {
            if e.click_count >= 2 {
                self.close_polygon(w, cx);
            } else {
                *m.points.last_mut().unwrap() = p;
                m.points.push(p);
                cx.notify();
            }
            return;
        }
        self.extend = e.modifiers.control;
        if self.extend && self.tool == Tool::Move {
            self.tool = Tool::Crop
        }
        let r = self.scene.crop.bounds();
        let inside = |r: Rect| p.0 >= r.x && p.1 >= r.y && p.0 <= r.x + r.w && p.1 <= r.y + r.h;
        if self.tool == Tool::Pick {
            let value = self.scene.sample(p);
            self.color = value;
            let color = format!("#{value:06X}");
            cx.write_to_clipboard(ClipboardItem::new_string(color.clone()));
            self.hint = tr_format!("{color} copied", "{color} скопирован");
            if self.default == Finish::Pick {
                self.finish(Finish::Pick, w);
                return;
            }
            cx.notify();
            return;
        }
        if self.tool == Tool::Move && !self.active && self.scene.marks.is_empty() {
            self.tool = Tool::Crop
        }
        if self.tool == Tool::Move {
            if e.click_count == 2 && inside(r) {
                self.finish(self.default, w);
                return;
            }
            for (x, y) in [
                (r.x, r.y),
                (r.x + r.w, r.y),
                (r.x, r.y + r.h),
                (r.x + r.w, r.y + r.h),
            ] {
                if (p.0 - x).abs() <= 10 && (p.1 - y).abs() <= 10 {
                    self.drag = Some(Drag::Resize(
                        (2 * r.x + r.w - x, 2 * r.y + r.h - y),
                        self.scene.crop.clone(),
                    ));
                    return;
                }
            }
            if let Some((i, mark)) = self.scene.marks.iter().enumerate().rev().find(|(_, m)| {
                let b = m.bounds();
                inside(Rect {
                    x: b.x - 8,
                    y: b.y - 8,
                    w: b.w + 16,
                    h: b.h + 16,
                })
            }) {
                self.drag = Some(Drag::Move(p, mark.clone(), Some(i)));
                return;
            }
            if inside(r) {
                self.drag = Some(Drag::Move(p, self.scene.crop.clone(), None));
                return;
            }
            self.tool = Tool::Crop;
        }
        let mut m = Mark {
            tool: self.tool,
            points: vec![p, p],
            color: self.color,
            width: self.width,
            text: String::new(),
        };
        if matches!(m.tool, Tool::Text | Tool::Step) {
            if m.tool == Tool::Step {
                m.text = (1 + self
                    .scene
                    .marks
                    .iter()
                    .filter(|v| v.tool == Tool::Step)
                    .count())
                .to_string()
            } else {
                self.typing = true;
                self.hint = tr!(
                    "Type a label · Enter to finish",
                    "Введите текст · Enter для завершения"
                )
                .into()
            }
            self.scene.marks.push(m);
            self.redo.clear();
            self.refresh(cx);
            return;
        }
        self.drag = Some(Drag::Draw(m));
        cx.notify()
    }
    fn motion(&mut self, cx: &mut Cx) {
        let p = self.point();
        let Some(drag) = &mut self.drag else {
            if self.tool == Tool::Pick {
                self.hint = format!("#{:06X}  ·  {}, {}", self.scene.sample(p), p.0, p.1);
                cx.notify()
            }
            return;
        };
        match drag {
            Drag::Draw(m) => {
                if matches!(m.tool, Tool::Pen | Tool::Lasso) {
                    if m.points.last() != Some(&p) {
                        m.points.push(p)
                    }
                } else {
                    m.points[1] = p
                }
            }
            Drag::Move(start, m, index) => {
                let r = m.bounds();
                let mut next = m.clone();
                next.shift(
                    (p.0 - start.0).clamp(-r.x, self.desktop.w - r.x - r.w),
                    (p.1 - start.1).clamp(-r.y, self.desktop.h - r.y - r.h),
                );
                if let Some(i) = index {
                    self.scene.marks[*i] = next
                } else {
                    self.scene.crop = next
                }
            }
            Drag::Resize(corner, m) => {
                let r = Rect::from_points(*corner, p);
                if r.w > 1 && r.h > 1 {
                    self.scene.crop = m.clone();
                    self.scene.crop.resize(r);
                }
            }
        }
        cx.notify()
    }
    fn close_polygon(&mut self, w: &mut Window, cx: &mut Cx) {
        if let Some(Drag::Draw(mut m)) = self.drag.take() {
            m.points.pop();
            m.points.dedup();
            if m.points.len() >= 3 {
                self.accept_region(m, w, cx);
            }
            self.refresh(cx)
        }
    }
    fn accept_region(&mut self, m: Mark, w: &mut Window, cx: &mut Cx) {
        let r = m.bounds();
        if r.w < 2 || r.h < 2 {
            return;
        }
        if self.active && self.extend {
            self.scene.marks.push(m);
        } else {
            self.scene.marks.retain(|v| !v.tool.selects());
            self.scene.crop = m;
        }
        self.redo.clear();
        self.active = true;
        self.tool = Tool::Move;
        self.hint.clear();
        if self.quick && !self.extend {
            self.finish(self.default, w)
        } else {
            cx.notify()
        }
    }
    fn end(&mut self, w: &mut Window, cx: &mut Cx) {
        if matches!(&self.drag,Some(Drag::Draw(m)) if m.tool==Tool::Polygon) {
            return;
        }

        if self.drag.is_none() {
            return;
        }
        self.motion(cx);
        if let Some(Drag::Draw(mut m)) = self.drag.take() {
            let r = m.bounds();
            if m.tool.selects() {
                self.accept_region(m, w, cx);
            } else {
                if matches!(m.tool, Tool::Lift(None) | Tool::Clone(None)) {
                    if r.w < 2 || r.h < 2 {
                        cx.notify();
                        return;
                    }
                    m.tool = if m.tool == Tool::Clone(None) {
                        Tool::Clone(Some(r))
                    } else {
                        Tool::Lift(Some(r))
                    };
                    self.tool = Tool::Move;
                    self.hint = tr!(
                        "Drag the selection · Ctrl+Z to undo",
                        "Перетащите фрагмент · Ctrl+Z отменяет действие"
                    )
                    .into();
                }
                self.scene.marks.push(m);
                self.redo.clear();
            }
        }
        self.refresh(cx)
    }
    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Cx) {
        let key = e.keystroke.key.as_str();
        let ctrl = e.keystroke.modifiers.control;
        if self.typing {
            if matches!(key, "enter" | "escape") {
                self.typing = false;
                self.hint.clear();
                self.tool = Tool::Move
            } else if let Some(m) = self.scene.marks.last_mut() {
                if key == "backspace" {
                    m.text.pop();
                } else if key == "space" {
                    m.text.push(' ')
                } else if let Some(s) = &e.keystroke.key_char
                    && m.text.len() < 1024
                {
                    m.text.push_str(s)
                }
            }
            self.refresh(cx);
            return;
        }
        if let Some(Drag::Draw(m)) = &mut self.drag
            && m.tool == Tool::Polygon
        {
            match key {
                "enter" => self.close_polygon(w, cx),
                "escape" => self.drag = None,
                "backspace" | "delete" if m.points.len() > 2 => {
                    m.points.remove(m.points.len() - 2);
                }
                _ => {}
            }
            cx.notify();
            return;
        }
        if self.drag.is_some() {
            if key == "escape" {
                w.remove_window()
            }
            return;
        }
        match key {
            "escape" => w.remove_window(),
            "enter" if self.default == Finish::Pick => {
                let rgb = self.scene.sample(self.point());
                cx.write_to_clipboard(ClipboardItem::new_string(format!("#{rgb:06X}")));
                self.finish(Finish::Pick, w)
            }
            "enter" => self.finish(self.default, w),
            "c" if ctrl => self.finish(Finish::Copy, w),
            "s" if ctrl => self.finish(Finish::Save, w),
            "z" if ctrl => self.undo(e.keystroke.modifiers.shift, cx),
            "y" if ctrl => self.undo(true, cx),
            "delete" | "backspace" => self.undo(false, cx),
            "tab" => self.tool = Tool::Crop,
            "o" => self.finish(Finish::Ocr, w),
            "q" => self.finish(Finish::ScanQr, w),
            "p" => self.finish(Finish::Pin, w),
            "s" => self.finish(Finish::Scroll, w),
            "i" => self.finish(Finish::Interval, w),
            "g" => self.finish(Finish::Gif, w),
            "v" => self.finish(Finish::Video, w),
            "h" => self.bottom = !self.bottom,
            "x" if e.keystroke.modifiers.shift => self.tool = Tool::Clone(None),
            "x" => self.tool = Tool::Lift(None),
            "a" => self.tool = Tool::Arrow,
            "b" => self.tool = Tool::Blur,
            "r" => self.tool = Tool::Box,
            "f" => self.tool = Tool::Pen,
            "t" => self.tool = Tool::Text,
            "m" => self.tool = Tool::Move,
            "l" if e.keystroke.modifiers.shift => self.tool = Tool::Polygon,
            "l" => self.tool = Tool::Lasso,
            "u" => self.tool = Tool::Rounded,
            "e" => self.tool = Tool::Oval,
            "left" | "right" | "up" | "down" if self.active => {
                let r = self.scene.crop.bounds();
                let step = if e.keystroke.modifiers.shift { 10 } else { 1 };
                let (dx, dy) = match key {
                    "left" => (-step, 0),
                    "right" => (step, 0),
                    "up" => (0, -step),
                    _ => (0, step),
                };
                self.scene.crop.shift(
                    dx.clamp(-r.x, self.desktop.w - r.x - r.w),
                    dy.clamp(-r.y, self.desktop.h - r.y - r.h),
                );
                self.refresh(cx)
            }
            _ => {}
        }
        cx.notify()
    }
}
fn button(
    cx: &Cx,
    name: &'static str,
    i: I,
    active: bool,
    cb: impl Fn(&mut Selection, &mut Window, &mut Cx) + 'static,
) -> Stateful<Div> {
    div()
        .id(name)
        .aria_label(name)
        .size(px(30.))
        .rounded_md()
        .flex()
        .items_center()
        .justify_center()
        .text_color(rgb(if active { 0x161619 } else { 0xe8ecf1 }))
        .when(active, |b| b.bg(rgb(0xff8a30)))
        .cursor_pointer()
        .hover(|b| b.bg(rgb(0x42454e)).text_color(rgb(0xffffff)))
        .active(|b| b.opacity(0.7))
        .tooltip(move |w, cx| Tooltip::new(name).build(w, cx))
        .on_click(cx.listener(move |s, _, w, cx| {
            s.typing = false;
            s.hint.clear();
            cb(s, w, cx);
            cx.notify()
        }))
        .child(Icon::new(i).size(px(17.)))
}
fn strip() -> Div {
    div()
        .occlude()
        .flex()
        .items_center()
        .gap(px(2.))
        .flex_wrap()
        .justify_center()
        .p_1()
        .rounded_lg()
        .bg(rgb(0x15161a))
        .border_1()
        .border_color(rgb(0x34363e))
}
impl Selection {
    fn bar(&self, cx: &Cx, scale: f32) -> Div {
        use Tool::*;
        let limit = px((self.monitor.w as f32 / scale - 16.).max(60.));
        let mut tools = strip().max_w(limit);
        for (t, name, icon) in [
            (Move, tr!("Move · M", "Перемещение · M"), I::Move),
            (Crop, tr!("Region · Tab", "Выделение · Tab"), I::Crop),
            (Oval, tr!("Ellipse · E", "Эллипс · E"), I::Circle),
            (
                Rounded,
                tr!("Rounded region · U", "Скруглённая область · U"),
                I::Radius,
            ),
            (Lasso, tr!("Lasso · L", "Лассо · L"), I::Lasso),
            (
                Polygon,
                tr!("Polygon · Shift+L", "Многоугольник · Shift+L"),
                I::Pentagon,
            ),
            (
                Box,
                tr!("Rectangle · R", "Рамка · R"),
                I::RectangleHorizontal,
            ),
            (Ring, tr!("Outline ellipse", "Обвести"), I::Circle),
            (Pen, tr!("Pen · F", "Перо · F"), I::Pen),
            (Line, tr!("Line", "Линия"), I::Minus),
            (Arrow, tr!("Arrow · A", "Стрелка · A"), I::ArrowUpRight),
            (Text, tr!("Text · T", "Текст · T"), I::Type),
            (Step, tr!("Step", "Нумерация"), I::Plus),
            (Highlight, tr!("Highlight", "Маркер"), I::Highlighter),
            (Hide, tr!("Redact", "Закрыть данные"), I::EyeOff),
            (Blur, tr!("Blur · B", "Размыть · B"), I::Paintbrush),
            (Pixel, tr!("Pixelate", "Пиксели"), I::Grid2x2),
            (Zoom, tr!("Magnify", "Лупа"), I::ZoomIn),
            (Spot, tr!("Spotlight", "Подсветить"), I::Focus),
            (
                Lift(None),
                tr!("Cut and move · X", "Вырезать и переместить · X"),
                I::Scissors,
            ),
            (
                Clone(None),
                tr!(
                    "Clone and move · Shift+X",
                    "Копировать и переместить · Shift+X"
                ),
                I::Copy,
            ),
            (Cut, tr!("Clear pixels", "Очистить фрагмент"), I::Trash),
            (Pick, tr!("Copy color", "Цвет в буфер"), I::Pipette),
        ] {
            tools = tools.child(button(cx, name, icon, self.tool == t, move |s, _, _| {
                s.tool = t
            }));
        }
        let mut actions = strip().max_w(limit);
        for (i, c) in [0xff512d, 0xffdb46, 0x33d595, 0x569bff, 0xffffff, 0x111016]
            .into_iter()
            .enumerate()
        {
            actions = actions.child(
                div()
                    .id(("color", i))
                    .size(px(17.))
                    .rounded_full()
                    .bg(rgb(c))
                    .cursor_pointer()
                    .aria_label(tr_format!("Color #{c:06X}", "Цвет #{c:06X}"))
                    .tooltip(move |w, cx| Tooltip::new(format!("#{c:06X}")).build(w, cx))
                    .border_2()
                    .border_color(rgb(if self.color == c { 0xbbbdcd } else { 0x34363e }))
                    .hover(|b| b.opacity(0.7))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.color = c;
                        cx.notify()
                    })),
            );
        }
        actions = actions
            .child(button(
                cx,
                tr!("Stroke width", "Толщина"),
                I::Settings,
                false,
                |s, _, _| {
                    s.width = s.width % 8 + 2;
                    s.hint = tr_format!("Stroke width {} px", "Толщина {} px", s.width)
                },
            ))
            .child(button(
                cx,
                tr!("Undo · Ctrl+Z", "Отменить · Ctrl+Z"),
                I::Undo2,
                false,
                |s, _, cx| s.undo(false, cx),
            ))
            .child(button(
                cx,
                tr!("Redo · Ctrl+Y", "Повторить · Ctrl+Y"),
                I::Redo2,
                false,
                |s, _, cx| s.undo(true, cx),
            ));
        for (a, n, i) in [
            (
                Finish::Copy,
                tr!("Copy · Ctrl+C", "В буфер · Ctrl+C"),
                I::Copy,
            ),
            (
                Finish::Ocr,
                tr!("Recognize text · O", "Распознать текст · O"),
                I::ScanText,
            ),
            (
                Finish::ScanQr,
                tr!("Scan QR code · Q", "Прочитать QR · Q"),
                I::QrCode,
            ),
            (
                Finish::Pin,
                tr!("Pin to screen · P", "Закрепить · P"),
                I::Pin,
            ),
            (
                Finish::Gif,
                tr!("Record GIF · G", "Записать GIF · G"),
                I::Image,
            ),
            (
                Finish::Video,
                tr!("Record MP4 · V", "Записать MP4 · V"),
                I::Video,
            ),
            (
                Finish::Scroll,
                tr!(
                    "Scroll down, then pause for 3 seconds · S",
                    "Листайте вниз, затем остановитесь на 3 с · S"
                ),
                I::ArrowDown,
            ),
            (
                Finish::Interval,
                tr!("Timed captures · I", "Серия с интервалом · I"),
                I::Timer,
            ),
            (Finish::Upload, tr!("Upload", "Загрузить"), I::CloudUpload),
            (
                Finish::Save,
                tr!("Save · Ctrl+S", "Сохранить · Ctrl+S"),
                I::Save,
            ),
        ] {
            if self.file
                && matches!(
                    a,
                    Finish::Gif | Finish::Video | Finish::Interval | Finish::Scroll
                )
            {
                continue;
            }
            actions = actions.child(button(cx, n, i, self.default == a, move |s, w, _| {
                s.finish(a, w)
            }))
        }
        actions = actions
            .child(button(
                cx,
                tr!("Move toolbar · H", "Переместить панель · H"),
                I::ChevronDown,
                false,
                |s, _, _| s.bottom = !s.bottom,
            ))
            .child(button(
                cx,
                tr!("Close · Esc", "Закрыть · Esc"),
                I::X,
                false,
                |_, w, _| w.remove_window(),
            ));
        let r = match &self.drag {
            Some(Drag::Draw(m)) => m.bounds(),
            _ => self.scene.bounds(),
        };
        let hint = if self.tool == Polygon {
            tr!(
                "Click vertices · double-click or Enter to close · Backspace to remove a vertex",
                "Нажимайте в вершинах · двойной клик или Enter замыкает · Backspace удаляет точку"
            )
            .into()
        } else if !self.hint.is_empty() {
            self.hint.clone()
        } else if self.default == Finish::Scroll {
            tr!(
                "Enter to start · scroll down · pause for 3 seconds to finish · Esc to cancel",
                "После Enter прокручивайте вниз · пауза 3 с завершает снимок · Esc отменяет"
            )
            .into()
        } else if self.default == Finish::Interval {
            tr!(
                "Enter to start timed captures · Esc to stop",
                "После Enter начнётся серия снимков · Esc останавливает"
            )
            .into()
        } else if self.active || self.drag.is_some() {
            tr_format!(
                "{} × {}   ·   Ctrl + drag to add a region    Enter to finish    H for toolbar",
                "{} × {}   ·   Ctrl + выделение добавит область    Enter — готово    H — панель",
                r.w,
                r.h
            )
        } else {
            tr!(
                "Select a region   ·   Tab for rectangle    H for toolbar    Esc to cancel",
                "Выделите область   ·   Tab — рамка    H — панель    Esc — отмена"
            )
            .into()
        };
        let m = self.monitor;
        let d = self.desktop;
        div()
            .absolute()
            .left(px((m.x - d.x) as f32 / scale))
            .w(px(m.w as f32 / scale))
            .top(px((m.y - d.y) as f32 / scale
                + if self.bottom {
                    m.h as f32 / scale
                        - if m.w as f32 / scale < 770. {
                            208.
                        } else {
                            135.
                        }
                } else {
                    14.
                }))
            .flex()
            .flex_col()
            .items_center()
            .gap_1()
            .child(tools)
            .child(actions)
            .child(
                strip()
                    .px_3()
                    .text_size(px(12.))
                    .text_color(rgb(0xffffff))
                    .max_w(limit)
                    .child(hint),
            )
    }
}
impl Render for Selection {
    fn render(&mut self, w: &mut Window, cx: &mut Cx) -> impl IntoElement {
        let scale = w.scale_factor();
        let d = self.desktop;
        let (zoom, left, top) = self.layout();
        let to_px = move |v: i32| px(v as f32 * zoom / scale);
        let mut layer = div()
            .absolute()
            .left(px(left as f32 / scale))
            .top(px(top as f32 / scale))
            .w(to_px(d.w))
            .h(to_px(d.h))
            .track_focus(&self.focus)
            .bg(rgb(0x121212))
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(MouseButton::Right, |_, w, _| w.remove_window())
            .on_mouse_move(cx.listener(|s, _, _, cx| s.motion(cx)))
            .on_mouse_up(MouseButton::Left, cx.listener(|s, _, w, cx| s.end(w, cx)))
            .child(
                img(self.scene.frame.clone())
                    .absolute()
                    .size_full()
                    .object_fit(ObjectFit::Fill),
            );
        let draft = match &self.drag {
            Some(Drag::Draw(m)) => Some(m),
            _ => None,
        };
        let crop = draft
            .filter(|m| m.tool.selects())
            .unwrap_or(&self.scene.crop);
        let Rect { x, y, w: width, h } = crop.bounds();
        let rect = |a, b, c, e| {
            div()
                .absolute()
                .left(to_px(a))
                .top(to_px(b))
                .w(to_px(c))
                .h(to_px(e))
        };
        let selected = self.scene.bounds();
        let coverage = if draft.is_some_and(|m| m.tool.selects()) {
            crop.bounds()
        } else {
            selected
        };
        let Rect {
            x: sx,
            y: sy,
            w: sw,
            h: sh,
        } = selected;
        if self.active || draft.is_some_and(|m| m.tool.selects()) {
            let Rect { x, y, w: width, h } = coverage;

            for (a, b, c, e) in [
                (0, 0, d.w, y),
                (0, y, x, h),
                (x + width, y, d.w - x - width, h),
                (0, y + h, d.w, d.h - y - h),
            ] {
                layer = layer.child(rect(a, b, c, e).bg(rgba(0x05070a88)));
            }
        }
        if let Some(image) = &self.preview
            && (matches!(&self.drag, None | Some(Drag::Move(_, _, Some(_))))
                || draft.is_some_and(|m| !m.tool.selects()))
        {
            layer = layer.child(
                rect(sx, sy, sw, sh)
                    .bg(rgb(0x27292f))
                    .child(img(image.clone()).size_full().object_fit(ObjectFit::Fill)),
            )
        }
        let moving = match &self.drag {
            Some(Drag::Move(_, prev, Some(i))) => {
                let current = &self.scene.marks[*i];
                if matches!(prev.tool, Tool::Lift(_) | Tool::Clone(_))
                    && let Some(image) = &self.preview
                {
                    let before = prev.bounds();
                    let after = current.bounds();
                    let cutout = rect(after.x, after.y, after.w, after.h)
                        .overflow_hidden()
                        .child(
                            rect(sx - before.x, sy - before.y, sw, sh)
                                .child(img(image.clone()).size_full().object_fit(ObjectFit::Fill)),
                        );
                    if matches!(prev.tool, Tool::Lift(_)) {
                        layer = layer
                            .child(rect(before.x, before.y, before.w, before.h).bg(rgb(0x27292f)))
                    }
                    layer = layer.child(cutout);
                }
                Some(current)
            }
            _ => None,
        };
        let latest = self.scene.marks.last().filter(|m| {
            matches!(m.tool, Tool::Lift(_) | Tool::Clone(_))
                && self.tool == Tool::Move
                && self.drag.is_none()
        });
        for mark in [
            Some(crop),
            draft.filter(|m| !m.tool.selects()),
            moving.or(latest),
        ]
        .into_iter()
        .flatten()
        .chain(self.scene.regions())
        {
            let points = mark.outline();
            let color = mark.color;
            layer = layer.child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, w, _| {
                        let mut line = PathBuilder::stroke(px(2.));
                        for (i, (a, b)) in points.iter().enumerate() {
                            let p = bounds.origin + point(to_px(*a), to_px(*b));
                            if i == 0 {
                                line.move_to(p)
                            } else {
                                line.line_to(p)
                            }
                        }
                        if let Ok(path) = line.build() {
                            w.paint_path(path, rgb(color))
                        }
                    },
                )
                .absolute()
                .size_full(),
            );
        }
        if self.active && self.tool == Tool::Move {
            for (a, b) in [(x, y), (x + width, y), (x, y + h), (x + width, y + h)] {
                layer = layer.child(rect(a - 4, b - 4, 9, 9).rounded_sm().bg(rgb(0xff8a30)));
            }
        }
        if self.drag.is_some() {
            let polygon = draft.is_some_and(|m| m.tool == Tool::Polygon);
            let (a, b) = self.point();
            let bounds = draft.unwrap_or(crop).bounds();
            let x = (a + 16).min(d.w - (155. * scale / zoom) as i32).max(0);
            let y = (b + 16).min(d.h - (40. * scale / zoom) as i32).max(0);
            layer = layer.child(
                strip()
                    .absolute()
                    .left(to_px(x))
                    .top(to_px(y))
                    .text_size(px(12.))
                    .text_color(rgb(0xffffff))
                    .px_2()
                    .child(if polygon {
                        tr!("Enter · Esc", "Enter · Esc").to_owned()
                    } else {
                        format!("{} × {} px", bounds.w, bounds.h)
                    }),
            );
        }
        layer = layer.child(
            div()
                .absolute()
                .size_full()
                .cursor(CursorStyle::Crosshair)
                .on_mouse_down(MouseButton::Left, cx.listener(Self::begin)),
        );
        div()
            .size_full()
            .relative()
            .bg(rgb(0x0c0d10))
            .child(layer)
            .when(self.drag.is_none(), |b| b.child(self.bar(cx, scale)))
    }
}
#[cfg(test)]
mod tests {
    use super::Input;
    #[test]
    fn decode_clipboard_image() {
        let mut buffer = std::io::Cursor::new(Vec::new());
        let img = image::RgbaImage::from_pixel(8, 4, image::Rgba([1, 2, 3, 242]));
        img.write_to(&mut buffer, image::ImageFormat::Png).unwrap();
        assert_eq!(Input::Clipboard(buffer.into_inner()).decode().unwrap(), img);
        assert!(Input::Clipboard(vec![0, 1]).decode().is_err());
    }
}
pub fn center_pin(image: Arc<RenderImage>, cx: &mut App) {
    let d = native::monitor();
    let size = image.size(0);
    let factor = ((d.w as f32 * 0.8) / size.width.0 as f32)
        .min((d.h as f32 * 0.8) / size.height.0 as f32)
        .min(1.0);
    let w = (size.width.0 as f32 * factor).round().max(1.) as i32;
    let h = (size.height.0 as f32 * factor).round().max(1.) as i32;
    let rect = Rect {
        x: d.x + (d.w - w) / 2,
        y: d.y + (d.h - h) / 2,
        w,
        h,
    };
    pin(image, rect, cx)
}
pub fn pin(image: Arc<RenderImage>, rect: Rect, cx: &mut App) {
    gpui_kit::open_window(
        WindowOptions {
            is_movable: true,
            ..popup()
        },
        cx,
        move |w, cx| {
            native::overlay(native::hwnd(w), rect);
            cx.new(|cx| {
                let focus = cx.focus_handle();
                w.focus(&focus, cx);
                cx.on_release(|s: &mut Pin, app| app.drop_image(s.image.clone(), None))
                    .detach();
                Pin { image, focus, rect }
            })
        },
    )
    .detach_and_log_err(cx)
}
struct Pin {
    image: Arc<RenderImage>,
    focus: FocusHandle,
    rect: Rect,
}
impl Render for Pin {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .track_focus(&self.focus)
            .cursor(CursorStyle::OpenHand)
            .on_mouse_down(MouseButton::Left, |_, w, _| w.start_window_move())
            .on_mouse_down(MouseButton::Right, |_, w, _| w.remove_window())
            .on_key_down(|e, w, _| {
                if e.keystroke.key == "escape" {
                    w.remove_window()
                }
            })
            .on_scroll(cx.listener(|s, e: &ScrollEvent, w, _| {
                let (x, y) = native::cursor();
                let r = s.rect;
                let zoom = if e.delta.pixel_delta(px(1.)).y > px(0.) {
                    1.1
                } else {
                    1. / 1.1
                };
                let scale = |v: i32| (v as f32 * zoom) as i32;
                let (width, height) = (scale(r.w), scale(r.h));
                if width > 24 && height > 24 && width < 8192 && height < 8192 {
                    let (left, top) = native::origin(native::hwnd(w));
                    s.rect = Rect {
                        x: x - scale(x - left),
                        y: y - scale(y - top),
                        w: width,
                        h: height,
                    };
                    native::overlay(native::hwnd(w), s.rect)
                }
            }))
            .child(
                img(self.image.clone())
                    .size_full()
                    .object_fit(ObjectFit::Fill),
            )
    }
}
