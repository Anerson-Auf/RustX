use super::*;
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Key {
    region: Area,
    w: u32,
    h: u32,
    revision: u64,
}
pub(super) enum Drag {
    Move(Pos, Pos),
    Select(Pos),
    Paint(Stroke),
}
fn image_rect(img: Bounds<Pixels>, a: Area, dims: [f32; 2]) -> Bounds<Pixels> {
    let sx = img.size.width / dims[0];
    let sy = img.size.height / dims[1];
    Bounds::new(
        img.origin + point(sx * a.x as f32, sy * a.y as f32),
        size(sx * a.w as f32, sy * a.h as f32),
    )
}
impl Panel {
    fn key_for(&self, dpi: f32) -> Option<Key> {
        let bounds = self.viewport.get();
        if bounds.size.width <= px(1.) || bounds.size.height <= px(1.) {
            return None;
        }
        let image = self.camera.image(bounds, self.doc.size(), dpi);
        let region = image.intersect(&bounds);
        let start = self.at(region.origin, dpi).0;
        let end = self
            .at(
                region.origin + point(region.size.width, region.size.height),
                dpi,
            )
            .0;
        let area = Area::between(start, end);
        let scale = (f32::from(region.size.width) * dpi / area.w as f32)
            .min(1.)
            .min((1_500_000. / (area.w * area.h) as f32).sqrt());
        Some(Key {
            region: area,
            w: ((area.w as f32 * scale).round() as u32).max(1),
            h: ((area.h as f32 * scale).round() as u32).max(1),
            revision: self.revision,
        })
    }
    pub(super) fn ready(&self, dpi: f32) -> bool {
        self.preview
            .as_ref()
            .is_some_and(|(key, _)| Some(*key) == self.key_for(dpi))
    }
    fn request(&mut self, dpi: f32, cx: &mut Context<Self>) {
        if self.rendering || self.ready(dpi) {
            return;
        }
        let Some(key) = self.key_for(dpi) else { return };
        let mut d = self.doc.clone();
        let solo = self.solo;
        if let Some(Drag::Move(a, b)) = &self.drag {
            let _ = d.shift(b.0 - a.0, b.1 - a.1);
        }
        self.rendering = true;
        cx.spawn(async move |weak, cx| {
            let image = cx
                .background_spawn(async move {
                    editor::render(d.preview(key.region, key.w, key.h, solo))
                })
                .await;
            let _ = weak.update(cx, |p, cx| {
                p.rendering = false;
                if (key.revision == p.revision || matches!(p.drag, Some(Drag::Move(..))))
                    && let Some((_, old)) = p.preview.replace((key, image))
                {
                    cx.drop_image(old, None)
                }
                cx.notify()
            });
        })
        .detach()
    }
    pub(super) fn zoom(&mut self, point: Point<Pixels>, up: bool, w: &Window) {
        self.camera.adjust(
            self.viewport.get(),
            self.doc.size(),
            w.scale_factor(),
            point,
            if up { 1.25 } else { 0.8 },
        )
    }
    fn at(&self, p: Point<Pixels>, dpi: f32) -> (Pos, bool) {
        let img = self.camera.image(self.viewport.get(), self.doc.size(), dpi);
        let delta = p - img.origin;
        let x = (f32::from(delta.x) / f32::from(img.size.width) * self.doc.w as f32).floor() as i32;
        let y =
            (f32::from(delta.y) / f32::from(img.size.height) * self.doc.h as f32).floor() as i32;
        let pos = (
            x.clamp(0, self.doc.w as i32 - 1),
            y.clamp(0, self.doc.h as i32 - 1),
        );
        (pos, pos == (x, y))
    }
    pub(super) fn begin(&mut self, e: &MouseDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        w.focus(&self.focus, cx);
        self.note.clear();
        self.ask = None;
        cx.notify();
        let (p, inside) = self.at(e.position, w.scale_factor());
        if !inside || e.button == MouseButton::Middle || self.tool == Tool::Pan {
            self.camera.grab = Some(e.position);
            return;
        }
        if self.tool == Tool::Pick || e.modifiers.alt {
            self.set_color(self.doc.sample(p.0 as u32, p.1 as u32), w, cx);
            return;
        }
        self.drag = Some(match self.tool {
            Tool::Move => Drag::Move(p, p),
            Tool::Select => {
                self.selection = Some(Area::between(p, p));
                Drag::Select(p)
            }
            tool => Drag::Paint(Stroke {
                tool,
                points: vec![p],
                color: self.color,
                radius: self.radius,
                flow: self.flow,
                soft: self.soft,
                selection: self.selection,
            }),
        });
    }
    pub(super) fn motion(&mut self, p: Pos, cx: &mut Context<Self>) {
        match &mut self.drag {
            Some(Drag::Select(a)) => self.selection = Some(Area::between(*a, p)),
            Some(Drag::Move(_, b)) => {
                if *b != p {
                    *b = p;
                    self.revision += 1
                }
            }
            Some(Drag::Paint(s)) => {
                if s.points.last() != Some(&p) && s.points.len() < 16384 {
                    s.points.push(p)
                }
            }
            None => {}
        }
        cx.notify()
    }
    pub(super) fn finish(&mut self, cx: &mut Context<Self>) {
        self.camera.grab = None;
        match self.drag.take() {
            Some(Drag::Move(a, b)) => {
                self.changed(cx);
                if a != b {
                    match self.edit(A::Move(b.0 - a.0, b.1 - a.1)) {
                        Ok(d) => self.commit(d, cx),
                        Err(e) => self.note = e.to_string(),
                    }
                }
            }
            Some(Drag::Paint(s)) => self.run(cx, move |mut d| {
                d.paint(&s)?;
                Ok(Change::Edit(d))
            }),
            _ => {}
        }
    }
    pub(super) fn surface(&mut self, w: &Window, cx: &mut Context<Self>) -> Div {
        self.request(w.scale_factor(), cx);
        let viewport = self.viewport.clone();
        let dims = self.doc.size();
        let cam = self.camera;
        let view = self.preview.clone();
        let sel = self.selection;
        let path = match &self.drag {
            Some(Drag::Paint(s)) => Some((s.points.clone(), s.radius, s.color, s.tool)),
            _ => None,
        };
        let weak = cx.weak_entity();
        let panel = canvas(
            move |b, w, _| {
                if b != viewport.replace(b) {
                    w.on_next_frame(move |_, cx| {
                        let _ = weak.update(cx, |_, cx| cx.notify());
                    })
                }
                cam.image(b, dims, w.scale_factor())
            },
            move |b, img, w, _| {
                if let Some((key, data)) = view {
                    let _ = w.paint_image(
                        b,
                        image_rect(img, key.region, dims),
                        Default::default(),
                        data,
                        0,
                        false,
                    );
                }
                if let Some(a) = sel {
                    let box_ = image_rect(img, a, dims);
                    let o = box_.origin;
                    let s = box_.size;
                    for y in [o.y, o.y + s.height - px(1.)] {
                        w.paint_quad(fill(
                            Bounds::new(point(o.x, y), size(s.width, px(1.))),
                            rgb(ORANGE),
                        ))
                    }
                    for x in [o.x, o.x + s.width - px(1.)] {
                        w.paint_quad(fill(
                            Bounds::new(point(x, o.y), size(px(1.), s.height)),
                            rgb(ORANGE),
                        ))
                    }
                }
                if let Some((pts, r, c, tool)) = path {
                    let scale = img.size.width / dims[0];
                    let width = (scale * (2 * r) as f32).max(px(1.));
                    let mut path = PathBuilder::stroke(width);
                    let color = match tool {
                        Tool::Hide | Tool::Erase => 0xff696985,
                        Tool::Reveal => 0x70dace99,
                        _ => u32::from_be_bytes(c.0),
                    };
                    for (i, (x, y)) in pts.into_iter().enumerate() {
                        let pos =
                            img.origin + point(scale * (x as f32 + 0.5), scale * (y as f32 + 0.5));
                        if i == 0 {
                            path.move_to(pos);
                            path.line_to(pos + point(px(0.5), px(0.)))
                        } else {
                            path.line_to(pos)
                        }
                    }
                    if let Ok(line) = path.build() {
                        w.paint_path(line, rgba(color))
                    }
                }
            },
        )
        .size_full();
        let up =
            |p: &mut Panel, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Panel>| p.finish(cx);
        let mut view = div()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .h_full()
            .bg(rgb(0x0b0c0f))
            .overflow_hidden()
            .cursor(if self.camera.grab.is_some() {
                CursorStyle::ClosedHand
            } else if self.tool == Tool::Pan {
                CursorStyle::OpenHand
            } else {
                CursorStyle::Crosshair
            })
            .child(panel)
            .on_scroll(cx.listener(|p, e: &ScrollEvent, w, cx| {
                let dy = e.delta.pixel_delta(px(1.)).y;
                if dy != px(0.) && p.drag.is_none() {
                    p.zoom(e.position, dy > px(0.), w);
                    cx.stop_propagation();
                    cx.notify()
                }
            }))
            .on_mouse_move(cx.listener(|p, e: &MouseMoveEvent, w, cx| {
                if e.pressed_button.is_none() {
                    p.finish(cx)
                }
                if let Some(last) = p.camera.grab {
                    let delta = e.position - last;
                    p.camera.offset[0] += f32::from(delta.x);
                    p.camera.offset[1] += f32::from(delta.y);
                    let b = p.viewport.get();
                    let dims = p.doc.size();
                    p.camera
                        .clamp(b, dims, p.camera.scale(b, dims, w.scale_factor()));
                    p.camera.grab = Some(e.position);
                    cx.notify();
                    return;
                }
                let (at, inside) = p.at(e.position, w.scale_factor());
                let hover = inside.then_some(at);
                if p.hover != hover {
                    p.hover = hover;
                    cx.notify()
                }
                if p.drag.is_some() {
                    p.motion(at, cx)
                }
            }));
        for button in [MouseButton::Left, MouseButton::Middle] {
            view = view
                .on_mouse_down(button, cx.listener(Self::begin))
                .on_mouse_up(button, cx.listener(up))
                .on_mouse_up_out(button, cx.listener(up))
        }
        view
    }
}
