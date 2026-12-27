use super::*;

pub(super) fn zoom_at(
    (z, l, t): (f32, i32, i32),
    (x, y): Pt,
    factor: f32,
    size: Rect,
) -> (f32, i32, i32) {
    let next = (z * factor).clamp(0.01, 8.);
    let place = |pointer: i32, offset: i32, length: i32| {
        let start = pointer as f32 - (pointer - offset) as f32 * next / z;
        (start.round() as i32).max(1 - (length as f32 * next).ceil() as i32)
    };
    (next, place(x, l, size.w), place(y, t, size.h))
}

pub(super) fn measured(a: Pt, b: Pt) -> String {
    let dx = (b.0 - a.0) as f64;
    let dy = (b.1 - a.1) as f64;
    format!(
        "{} × {} px  ·  {:.1} px  ·  {:.1}°",
        dx.abs() as i32,
        dy.abs() as i32,
        dx.hypot(dy),
        dy.atan2(dx).to_degrees()
    )
}

pub(super) fn fit((width, height): (u32, u32), center: Pt, bounds: Rect, scale: f32) -> Rect {
    let factor = scale
        .min(bounds.w as f32 / width as f32)
        .min(bounds.h as f32 / height as f32);
    let place = |len: u32, at: i32, base: i32, max: i32| {
        let length = ((len as f32 * factor).round() as i32).clamp(1, max);
        ((at - length / 2).clamp(base, base + max - length), length)
    };
    let (x, w) = place(width, center.0, bounds.x, bounds.w);
    let (y, h) = place(height, center.1, bounds.y, bounds.h);
    Rect { x, y, w, h }
}

fn set_area(mark: &mut Mark, r: Rect) {
    mark.points = vec![(r.x, r.y), (r.x + r.w, r.y + r.h)];
}

pub(super) fn insert_text(label: &mut String, text: &str) {
    let mut lines = label.lines().count().max(1) + usize::from(label.ends_with('\n'));
    for ch in text.chars() {
        if label.len() + ch.len_utf8() > 1024 {
            break;
        }
        match ch {
            '\n' if lines < 16 => {
                lines += 1;
                label.push(ch)
            }
            '\n' => break,
            '\t' => label.push(' '),
            _ if !ch.is_control() => label.push(ch),
            _ => {}
        }
    }
}

impl Selection {
    fn pan_to(&mut self, z: f32, l: i32, t: i32) {
        let size = self.desktop;
        let view = if self.file { self.monitor } else { size };
        let axis = |v: i32, len: i32, limit: i32| {
            let span = ((len as f32 * z).round() as i32).max(1);
            let edge = 48.min(span).min(limit);
            v.clamp(edge - span, limit - edge)
        };
        self.viewport = Some((z, axis(l, size.w, view.w), axis(t, size.h, view.h)));
    }

    pub(super) fn pan(&mut self, start: Pt, origin: Pt) {
        let p = native::cursor();
        self.pan_to(
            self.layout().0,
            origin.0 + p.0 - start.0,
            origin.1 + p.1 - start.1,
        )
    }

    pub(super) fn wheel(&mut self, e: &ScrollEvent, cx: &mut Cx) {
        if self.drag.is_some() || self.loading || self.asking {
            return;
        }
        let delta = e.delta.pixel_delta(px(1.)).y;
        if delta == px(0.) {
            return;
        }
        if self.show_guides()
            && self.guides.lens()
            && let Some(zoom) = self
                .guides
                .lens_zoom(e.modifiers.control, e.modifiers.shift)
        {
            let direction = if delta > px(0.) { 1 } else { -1 };
            if zoom {
                self.guides.cells = Some((self.guides.count() - 2 * direction).clamp(3, 35));
            } else {
                self.guides.size = Some((self.guides.side() + 10 * direction).clamp(50, 500));
            }
            cx.notify();
            return;
        }
        let factor = if delta > px(0.) { 1.15 } else { 1. / 1.15 };
        if e.modifiers.shift && !self.typing {
            let p = self.point();
            let limit = self.scene.bounds();
            let Some((index, pic)) =
                self.scene
                    .marks
                    .iter_mut()
                    .enumerate()
                    .rev()
                    .find(|(_, m)| {
                        let b = m.bounds();
                        m.picture.is_some()
                            && (b.x..b.x + b.w).contains(&p.0)
                            && (b.y..b.y + b.h).contains(&p.1)
                    })
            else {
                return;
            };
            let before = pic.bounds();
            let dims = pic.picture.as_ref().unwrap().dimensions();
            let scale = before.w.max(before.h) as f32 / dims.0.max(dims.1) as f32;
            let minimum = 8. / dims.0.max(dims.1) as f32;
            let next = fit(
                dims,
                (before.x + before.w / 2, before.y + before.h / 2),
                limit,
                (scale * factor).max(minimum),
            );
            if before != next {
                self.history.record(Change::Size(index, before));
                set_area(pic, next);
                self.hint = format!("{} × {} px", next.w, next.h);
                self.refresh(cx);
            }
            return;
        }
        let d = self.desktop;
        let (x, y) = native::cursor();
        let (z, l, t) = zoom_at(self.layout(), (x - d.x, y - d.y), factor, d);
        self.pan_to(z, l, t);
        self.hint = tr_format!(
            "{:.0}% · J to pan · 0 to reset",
            "{:.0}% · J для сдвига · 0 для сброса",
            z * 100.
        );
        cx.notify()
    }

    pub(super) fn paste(&mut self, cx: &mut Cx) {
        if self.loading || self.drag.is_some() {
            return;
        }
        let Some(input) = Input::clipboard(cx) else {
            self.hint = tr!("Copy an image first", "Сначала скопируйте изображение").into();
            cx.notify();
            return;
        };
        self.layer_clipboard = None;
        let used = self.history.picture_bytes(self.scene.marks.iter());
        let budget = (32usize << 20).saturating_sub(used);
        if budget < 4096 {
            self.hint = tr!(
                "Image layer limit reached",
                "Достигнут лимит слоёв с изображениями"
            )
            .into();
            cx.notify();
            return;
        }
        self.loading = true;
        self.hint = tr!("Inserting image…", "Вставляю изображение…").into();
        cx.notify();
        let bounds = self.scene.bounds();
        let generation = self.generation;
        let decode = cx.background_spawn(async move {
            let mut image = input.decode()?;
            editor::clear_transparent(&mut image);
            let scale = (budget as f32 / image.len() as f32).sqrt().min(1.);
            if scale < 1. {
                let w = ((image.width() as f32 * scale) as u32).max(1);
                let h = ((image.height() as f32 * scale) as u32).max(1);
                image = image::imageops::thumbnail(&image, w, h);
            }
            anyhow::ensure!(
                image.len() <= budget,
                tr!(
                    "Image layer limit reached",
                    "Достигнут лимит слоёв с изображениями"
                )
            );
            Ok::<_, anyhow::Error>(image)
        });
        cx.spawn(async move |weak, cx| {
            let decoded = decode.await;
            let _ = weak.update(cx, |s, cx| {
                s.loading = false;
                if generation != s.generation || s.drag.is_some() {
                    s.hint = tr!(
                        "Selection changed. Paste again",
                        "Выделение изменилось. Вставьте ещё раз"
                    )
                    .into();
                    cx.notify();
                    return;
                }
                let Ok(pic) = decoded else {
                    s.hint = tr!(
                        "Cannot read this image. Try a smaller PNG",
                        "Не удалось прочитать изображение. Попробуйте PNG поменьше"
                    )
                    .into();
                    cx.notify();
                    return;
                };
                let dest = fit(
                    pic.dimensions(),
                    (bounds.x + bounds.w / 2, bounds.y + bounds.h / 2),
                    bounds,
                    1.,
                );
                let mut m = Mark {
                    tool: Tool::Picture,
                    picture: Some(Arc::new(pic)),
                    ..s.scene.crop.clone()
                };
                set_area(&mut m, dest);
                s.history.add(&mut s.scene.marks, m);
                s.selected = Some(s.scene.marks.len() - 1);
                s.tool = Tool::Move;
                s.hint = tr!(
                    "Drag to move · Shift+wheel over the image to resize",
                    "Перетащите для перемещения · Shift+колесо над картинкой меняет размер"
                )
                .into();
                s.refresh(cx)
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::{Rect, fit, insert_text, measured, zoom_at};
    #[test]
    fn cursor_anchor_and_bounds() {
        let frame = Rect {
            x: 0,
            y: 0,
            w: 800,
            h: 600,
        };
        let viewport = zoom_at((1., 20, 30), (120, 80), 2., frame);
        assert_eq!(viewport, (2., -80, -20));
        assert_eq!(zoom_at(viewport, (120, 80), 0.5, frame), (1., 20, 30));
        assert_eq!(
            fit((2000, 1000), (0, 600), frame, 1.),
            Rect {
                x: 0,
                y: 200,
                w: 800,
                h: 400
            }
        );
        assert_eq!(measured((1, 1), (4, 5)), "3 × 4 px  ·  5.0 px  ·  53.1°");
    }
    #[test]
    fn paste_limits_are_unicode_safe() {
        let mut text = String::new();
        insert_text(&mut text, "Захват\r\n✅\0");
        assert_eq!(text, "Захват\n✅");
        insert_text(&mut text, &"😀".repeat(1500));
        assert!(text.len() <= 1024);
    }
}
