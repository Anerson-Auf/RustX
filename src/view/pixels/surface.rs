use super::*;
use image::{Pixel, Rgba, imageops};

pub(super) struct Drag {
    before: Sprite,
    start: Pos,
    last: Pos,
    brush: Stroke,
}
#[derive(Clone, Copy)]
struct Camera {
    zoom: Option<f32>,
    offset: Point<Pixels>,
    w: u32,
    h: u32,
}
impl Camera {
    fn scale(self, b: Bounds<Pixels>) -> f32 {
        self.zoom.unwrap_or_else(|| {
            let fit = ((f32::from(b.size.width) - 32.) / self.w as f32)
                .min((f32::from(b.size.height) - 32.) / self.h as f32);
            if fit >= 1. {
                fit.floor().min(64.)
            } else {
                fit.max(0.05)
            }
        })
    }
    fn origin(self, b: Bounds<Pixels>) -> Point<Pixels> {
        let z = self.scale(b);
        let center = b.center() + self.offset;
        point(
            px((f32::from(center.x) - self.w as f32 * z / 2.).round()),
            px((f32::from(center.y) - self.h as f32 * z / 2.).round()),
        )
    }
    fn pixel(self, b: Bounds<Pixels>, p: Point<Pixels>) -> Pos {
        let d = p - self.origin(b);
        let z = self.scale(b);
        (
            (f32::from(d.x) / z).floor() as i32,
            (f32::from(d.y) / z).floor() as i32,
        )
    }
}
impl Panel {
    fn camera(&self) -> Camera {
        Camera {
            zoom: self.zoom,
            offset: self.offset,
            w: self.doc.w,
            h: self.doc.h,
        }
    }
    pub(super) fn fit(&mut self) {
        self.hover = None;
        self.offset = point(px(0.), px(0.));
        self.zoom = None
    }
    fn constrain(&mut self) {
        let b = self.viewport.get();
        let z = self.camera().scale(b);
        let x = (f32::from(b.size.width) + self.doc.w as f32 * z) * 0.5 - 16.;
        let y = (f32::from(b.size.height) + self.doc.h as f32 * z) * 0.5 - 16.;
        self.offset = point(
            px(f32::from(self.offset.x).clamp(-x.abs(), x.abs())),
            px(f32::from(self.offset.y).clamp(-y.abs(), y.abs())),
        );
    }
    pub(super) fn zoom_at(&mut self, p: Point<Pixels>, up: bool) {
        let b = self.viewport.get();
        let z = self.camera().scale(b);
        let new = if up {
            (z * 1.25).min(96.)
        } else {
            (z * 0.8).max(0.05)
        };
        let delta = p - b.center();
        self.offset = delta - (delta - self.offset) * (new / z);
        self.zoom = Some(new);
        self.constrain()
    }
    pub(super) fn begin(&mut self, e: &MouseDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.end(cx);
        self.ask = None;
        self.playing = None;
        self.note.clear();
        cx.notify();
        w.focus(&self.focus, cx);
        let p = self.camera().pixel(self.viewport.get(), e.position);
        if e.button == MouseButton::Middle || self.tool == Tool::Pan || p != self.doc.clamp(p) {
            self.pan = Some(e.position);
            return;
        }
        let alt = e.button == MouseButton::Right;
        if self.tool == Tool::Pick || e.modifiers.alt {
            let c = self.doc.composite(self.doc.frame, true)[(p.0 as u32, p.1 as u32)];
            if alt {
                self.secondary = c
            } else {
                self.set_color(c, w, cx)
            }
            return;
        }
        if self.tool != Tool::Select && !self.doc.editable() {
            self.locked();
            return;
        }
        let region = self.selection.unwrap_or(self.doc.area());
        if self.tool == Tool::Move && self.selection.is_none() {
            self.note = tr!("Select pixels before moving", "Сначала выделите пиксели").into();
            return;
        }
        let brush = Stroke {
            tool: self.tool,
            color: if alt { self.secondary } else { self.color },
            size: self.radius,
            mirror: self.mirror,
            solid: self.solid,
            region,
        };
        self.drag = Some(Drag {
            before: self.doc.clone(),
            start: p,
            last: p,
            brush,
        });
        self.draw(p, cx);
        if self.tool == Tool::Fill {
            self.end(cx)
        }
    }
    pub(super) fn draw(&mut self, p: Pos, cx: &mut Context<Self>) {
        let Some(d) = &mut self.drag else { return };
        match d.brush.tool {
            Tool::Select => self.selection = Some(Area::between(d.start, p)),
            Tool::Move => {
                self.doc = d.before.clone();
                self.selection = Some(self.doc.translate(
                    d.brush.region,
                    p.0 - d.start.0,
                    p.1 - d.start.1,
                ));
            }
            Tool::Pen | Tool::Erase => self.doc.paint(d.last, p, d.brush),
            _ => {
                self.doc = d.before.clone();
                self.doc.paint(d.start, p, d.brush)
            }
        }
        d.last = p;
        self.invalidate(cx);
    }
    pub(super) fn end(&mut self, cx: &mut Context<Self>) {
        self.pan = None;
        if let Some(d) = self.drag.take()
            && d.brush.tool != Tool::Select
        {
            self.history.push(d.before);
            self.dirty = true;
            cx.notify();
        }
    }
    fn flatten(&mut self) -> Arc<RgbaImage> {
        self.flat
            .get_or_insert_with(|| {
                let mut img = self.doc.composite(self.doc.frame, true);
                let prev = (self.onion && self.doc.frame > 0 && self.playing.is_none())
                    .then(|| self.doc.composite(self.doc.frame - 1, true));
                for (x, y, c) in img.enumerate_pixels_mut() {
                    if c[3] == 255 {
                        continue;
                    }
                    let mut bg = if (x + y) % 2 == 0 {
                        Rgba([41, 44, 51, 255])
                    } else {
                        Rgba([51, 54, 62, 255])
                    };
                    if let Some(prev) = &prev {
                        let mut ghost = prev[(x, y)];
                        ghost[3] /= 3;
                        bg.blend(&ghost)
                    }
                    bg.blend(c);
                    *c = bg;
                }
                Arc::new(img)
            })
            .clone()
    }
    pub(super) fn surface(&mut self, cx: &mut Context<Self>) -> Div {
        let area = self.viewport.clone();
        let cam = self.camera();
        let flat = self.flatten();
        let z = cam.scale(area.get());
        let scale = (z.ceil() as u32)
            .clamp(1, 8)
            .min((1_600_000. / (cam.w * cam.h) as f32).sqrt().max(1.) as u32);
        let small = cam.w * cam.h <= 4096;
        if !small && z < 6. && (self.preview.is_none() || scale != self.scale) {
            if let Some(old) = self.preview.take() {
                cx.drop_image(old, None)
            }
            self.scale = scale;
            self.preview = Some(editor::render(if scale == 1 {
                (*flat).clone()
            } else {
                imageops::resize(
                    &*flat,
                    cam.w * scale,
                    cam.h * scale,
                    imageops::FilterType::Nearest,
                )
            }));
        }
        let img = self.preview.clone();
        let grid = self.grid;
        let selection = self.selection;
        let hover = self.hover;
        let surface = canvas(
            move |b, _, _| {
                area.set(b);
                cam.scale(b)
            },
            move |b, z, w, _| {
                let o = cam.origin(b);
                let pos = |x: u32, y: u32| o + point(px(x as f32 * z), px(y as f32 * z));
                let bounds = Bounds::new(o, size(px(cam.w as f32 * z), px(cam.h as f32 * z)));
                if !small
                    && z < 6.
                    && let Some(img) = img
                {
                    let _ = w.paint_image(b, bounds, Default::default(), img, 0, false);
                } else {
                    let (left, top) = cam.pixel(b, b.origin);
                    let (right, bottom) =
                        cam.pixel(b, b.origin + point(b.size.width, b.size.height));
                    let end = (right + 1).clamp(0, cam.w as i32) as u32;
                    for y in top.max(0) as u32..(bottom + 1).clamp(0, cam.h as i32) as u32 {
                        let mut x = left.max(0) as u32;
                        while x < end {
                            let c = flat[(x, y)];
                            let start = x;
                            x += 1;
                            while x < end && flat[(x, y)] == c {
                                x += 1
                            }
                            w.paint_quad(fill(
                                Bounds::new(
                                    pos(start, y),
                                    size(px((x - start) as f32 * z + 0.1), px(z + 0.1)),
                                ),
                                rgba(u32::from_be_bytes(c.0)),
                            ));
                        }
                    }
                    if grid && z >= 6. {
                        for i in 0..=cam.w {
                            w.paint_quad(fill(
                                Bounds::new(pos(i, 0), size(px(1.), bounds.size.height)),
                                rgba(0x0000003a),
                            ))
                        }
                        for i in 0..=cam.h {
                            w.paint_quad(fill(
                                Bounds::new(pos(0, i), size(bounds.size.width, px(1.))),
                                rgba(0x0000003a),
                            ))
                        }
                    }
                }
                let mut outline = |a: Area, color: u32| {
                    let start = pos(a.x, a.y);
                    let end = pos(a.x + a.w, a.y + a.h);
                    for y in [start.y, end.y - px(1.)] {
                        w.paint_quad(fill(
                            Bounds::new(point(start.x, y), size(end.x - start.x, px(1.))),
                            rgb(color),
                        ))
                    }
                    for x in [start.x, end.x - px(1.)] {
                        w.paint_quad(fill(
                            Bounds::new(point(x, start.y), size(px(1.), end.y - start.y)),
                            rgb(color),
                        ))
                    }
                };
                if let Some(a) = selection {
                    outline(a, ORANGE)
                }
                if let Some(p) = hover
                    && z >= 4.
                {
                    outline(Area::between(p, p), TEXT)
                }
            },
        )
        .size_full();
        let up =
            |p: &mut Panel, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Panel>| p.end(cx);
        let mut view = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_hidden()
            .bg(rgb(0x0c0e12))
            .cursor(if self.tool == Tool::Pan {
                CursorStyle::OpenHand
            } else {
                CursorStyle::Crosshair
            })
            .child(surface)
            .on_scroll(cx.listener(|p, e: &ScrollEvent, _, cx| {
                let d = e.delta.pixel_delta(px(1.)).y;
                if d != px(0.) && p.drag.is_none() {
                    p.zoom_at(e.position, d > px(0.));
                    cx.notify();
                    cx.stop_propagation()
                }
            }))
            .on_mouse_move(cx.listener(|p, e: &MouseMoveEvent, _, cx| {
                if e.pressed_button.is_none() {
                    p.end(cx)
                }
                if let Some(last) = p.pan {
                    p.offset += e.position - last;
                    p.pan = Some(e.position);
                    p.constrain();
                    cx.notify();
                    return;
                }
                let at = p.camera().pixel(p.viewport.get(), e.position);
                let xy = p.doc.clamp(at);
                let hover = (at == xy).then_some(xy);
                if p.hover != hover {
                    p.hover = hover;
                    cx.notify()
                }
                if p.drag.as_ref().is_some_and(|d| d.last != xy) {
                    p.draw(xy, cx)
                }
            }));
        for button in [MouseButton::Left, MouseButton::Right, MouseButton::Middle] {
            view = view
                .on_mouse_down(button, cx.listener(Self::begin))
                .on_mouse_up(button, cx.listener(up))
                .on_mouse_up_out(button, cx.listener(up));
        }
        view
    }
}
