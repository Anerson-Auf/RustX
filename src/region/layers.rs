use super::*;

pub(super) fn next_step(marks: &[Mark]) -> String {
    (1 + marks
        .iter()
        .filter(|m| m.tool == Tool::Step)
        .filter_map(|m| m.text.parse::<usize>().ok())
        .max()
        .unwrap_or(0))
    .to_string()
}

fn corners(r: Rect) -> [Pt; 4] {
    [
        (r.x, r.y),
        (r.x + r.w, r.y),
        (r.x, r.y + r.h),
        (r.x + r.w, r.y + r.h),
    ]
}

pub(super) fn handles(m: &Mark) -> Vec<Pt> {
    match m.tool {
        Tool::Arrow | Tool::Line => m.points.clone(),
        Tool::Text | Tool::Balloon | Tool::Step | Tool::Pointer => vec![],
        Tool::Lift(_) | Tool::Clone(_) => {
            let r = m.bounds();
            let mut grips = corners(r).to_vec();
            grips.extend([
                (r.x + r.w / 2, r.y),
                (r.x + r.w, r.y + r.h / 2),
                (r.x + r.w / 2, r.y + r.h),
                (r.x, r.y + r.h / 2),
            ]);
            grips
        }
        _ => corners(m.bounds()).to_vec(),
    }
}

pub(super) fn hit(m: &Mark, r: Rect, p: Pt, radius: i32) -> bool {
    if m.tool.selects() || m.shaped_patch() {
        return mouse::inside(m, p);
    }
    if m.patch_source().is_some() {
        return (r.x..r.x + r.w).contains(&p.0) && (r.y..r.y + r.h).contains(&p.1);
    }
    let pad = radius + m.width / 2;
    if !(r.x - pad..=r.x + r.w + pad).contains(&p.0)
        || !(r.y - pad..=r.y + r.h + pad).contains(&p.1)
    {
        return false;
    }
    if !matches!(m.tool, Tool::Pen | Tool::Line | Tool::Arrow) {
        return true;
    }
    m.points.windows(2).any(|pair| {
        let (ax, ay) = pair[0];
        let (x, y) = ((p.0 - ax) as f32, (p.1 - ay) as f32);
        let (dx, dy) = ((pair[1].0 - ax) as f32, (pair[1].1 - ay) as f32);
        let t = ((x * dx + y * dy) / (dx * dx + dy * dy).max(1.)).clamp(0., 1.);
        (x - t * dx).hypot(y - t * dy) <= pad as f32
    })
}

pub(super) fn snap(start: Pt, p: Pt, frame: Rect, line: bool) -> Pt {
    let (dx, dy) = (p.0 - start.0, p.1 - start.1);
    let (w, h) = (dx.abs(), dy.abs());
    if line {
        if h as f32 <= w as f32 * 0.414214 {
            return (p.0, start.1);
        }
        if w as f32 <= h as f32 * 0.414214 {
            return (start.0, p.1);
        }
    }
    let sx = if dx < 0 || start.0 == frame.w { -1 } else { 1 };
    let sy = if dy < 0 || start.1 == frame.h { -1 } else { 1 };
    let length = w
        .max(h)
        .min(if sx == 1 { frame.w - start.0 } else { start.0 })
        .min(if sy == 1 { frame.h - start.1 } else { start.1 });
    (start.0 + length * sx, start.1 + length * sy)
}

fn patch_size(r: Rect, handle: usize, p: Pt, frame: Rect, lock: bool) -> Rect {
    let left = matches!(handle, 0 | 2 | 7);
    let top = matches!(handle, 0 | 1 | 4);
    let horizontal = !matches!(handle, 4 | 6);
    let vertical = !matches!(handle, 5 | 7);
    let ax = if left { r.x + r.w } else { r.x };
    let ay = if top { r.y + r.h } else { r.y };
    let max_w = if !horizontal {
        frame.w
    } else if left {
        ax
    } else {
        frame.w - ax
    };
    let max_h = if !vertical {
        frame.h
    } else if top {
        ay
    } else {
        frame.h - ay
    };
    let mut w = if horizontal {
        (if left { ax - p.0 } else { p.0 - ax }).clamp(2, max_w)
    } else {
        r.w
    };
    let mut h = if vertical {
        (if top { ay - p.1 } else { p.1 - ay }).clamp(2, max_h)
    } else {
        r.h
    };
    if lock {
        let sx = w as f64 / r.w as f64;
        let sy = h as f64 / r.h as f64;
        let scale = if !horizontal {
            sy
        } else if !vertical || (sx - 1.).abs() >= (sy - 1.).abs() {
            sx
        } else {
            sy
        };
        let scale = scale
            // Clamp the common factor before rounding either side. A
            // 100 × 10 piece must stop at 20 × 2, not become 2 × 2.
            .max(2. / r.w.min(r.h) as f64)
            .min(max_w as f64 / r.w as f64)
            .min(max_h as f64 / r.h as f64);
        w = (r.w as f64 * scale).round().max(2.) as i32;
        h = (r.h as f64 * scale).round().max(2.) as i32;
    }
    // On a side grip only the opposite edge is pinned. Grow across
    // the perpendicular axis even when a corner touches the frame.
    Rect {
        x: if !horizontal {
            (r.x + (r.w - w) / 2).clamp(0, frame.w - w)
        } else if left {
            ax - w
        } else {
            ax
        },
        y: if !vertical {
            (r.y + (r.h - h) / 2).clamp(0, frame.h - h)
        } else if top {
            ay - h
        } else {
            ay
        },
        w,
        h,
    }
}

pub(super) fn scaled(m: &Mark, handle: usize, p: Pt, frame: Rect, shift: bool) -> Mark {
    let mut next = m.clone();
    if m.patch_source().is_some() {
        next.resize(patch_size(m.bounds(), handle, p, frame, shift));
    } else if matches!(m.tool, Tool::Arrow | Tool::Line) {
        next.points[handle] = if shift {
            snap(m.points[1 - handle], p, frame, true)
        } else {
            p
        };
    } else {
        let anchor = corners(m.bounds())[3 - handle];
        let mut r = Rect::from_points(
            anchor,
            if shift && m.tool != Tool::Picture {
                snap(anchor, p, frame, false)
            } else {
                p
            },
        );
        if let Some(pic) = &m.picture
            && !shift
        {
            let ratio = (r.w as f32 / pic.width() as f32).min(r.h as f32 / pic.height() as f32);
            r.w = (pic.width() as f32 * ratio).round().max(1.) as i32;
            r.h = (pic.height() as f32 * ratio).round().max(1.) as i32;
            if p.0 < anchor.0 {
                r.x = anchor.0 - r.w;
            }
            if p.1 < anchor.1 {
                r.y = anchor.1 - r.h;
            }
        }
        if r.w > 1 && r.h > 1 {
            next.resize(r)
        }
    }
    next
}
pub(super) fn translate(m: &mut Mark, dx: i32, dy: i32, frame: Rect) {
    let r = m.bounds();
    m.shift(
        dx.clamp(-r.x, frame.w - r.x - r.w),
        dy.clamp(-r.y, frame.h - r.y - r.h),
    );
}

fn adjacent(r: Rect, area: Rect, layers: &[Mark]) -> Option<Pt> {
    let (w, h) = (r.w + 8, r.h + 8);
    [(w, 0), (0, h), (-w, 0), (0, -h)]
        .into_iter()
        .find(|&(dx, dy)| {
            let (x, y) = (r.x + dx, r.y + dy);
            x >= area.x
                && y >= area.y
                && x + r.w <= area.x + area.w
                && y + r.h <= area.y + area.h
                && !layers.iter().any(|m| {
                    let Some(source) = m.patch_source() else {
                        return false;
                    };
                    [source, m.bounds()]
                        .iter()
                        .any(|b| x < b.x + b.w && x + r.w > b.x && y < b.y + b.h && y + r.h > b.y)
                })
        })
}

// A free rectangle can always slide up to the frame or the bottom edge
// of an obstacle. Check those rows, not every pixel of a large desktop.
fn open_slot(r: Rect, area: Rect, used: &[Rect], gap: i32) -> Option<Pt> {
    let right = area.x + area.w - r.w;
    let bottom = area.y + area.h - r.h;
    if right < area.x || bottom < area.y {
        return None;
    }
    let mut rows = vec![area.y, r.y.clamp(area.y, bottom)];
    for b in used {
        let y = b.y + b.h + gap;
        if (area.y..=bottom).contains(&y) {
            rows.push(y);
        }
    }
    rows.sort_unstable_by_key(|&y| ((y - r.y).abs(), y));
    rows.dedup();
    for y in rows {
        let mut x = area.x;
        for b in used {
            if x > right || x + r.w + gap <= b.x {
                break;
            }
            if y < b.y + b.h + gap && y + r.h + gap > b.y {
                x = x.max(b.x + b.w + gap);
            }
        }
        if x <= right {
            return Some((x - r.x, y - r.y));
        }
    }
    None
}

fn patch_offset(r: Rect, area: Rect, layers: &[Mark]) -> (Pt, bool) {
    if let Some(delta) = adjacent(r, area, layers) {
        return (delta, false);
    }
    let mut used = vec![r];
    for layer in layers {
        if let Some(source) = layer.patch_source() {
            used.extend([source, layer.bounds()]);
        }
    }
    used.sort_unstable_by_key(|b| (b.x, b.y, b.w, b.h));
    used.dedup();
    for gap in [8, 0] {
        if let Some(delta) = open_slot(r, area, &used, gap) {
            return (delta, false);
        }
    }
    // No full slot remains. Keep the piece in the frame and give it a
    // distinct top-left handle so that stacked copies remain accessible.
    let anchors = Rect {
        w: (area.w - r.w + 1).max(1),
        h: (area.h - r.h + 1).max(1),
        ..area
    };
    for b in &mut used {
        b.w = 1;
        b.h = 1;
    }
    let point = Rect { w: 1, h: 1, ..r };
    let delta = open_slot(point, anchors, &used, 11)
        .or_else(|| open_slot(point, anchors, &used, 0))
        .unwrap_or((area.x - r.x, area.y - r.y));
    (delta, true)
}

impl Selection {
    pub(super) fn selection_index(&self) -> Option<usize> {
        self.selected.filter(|&i| {
            self.tool == Tool::Move && self.typing.is_none() && i < self.scene.marks.len()
        })
    }
    pub(super) fn select_object(
        &mut self,
        p: Pt,
        radius: i32,
        e: &MouseDownEvent,
        cx: &mut Cx,
    ) -> bool {
        let selected = self.selection_index();
        if let Some(i) = selected
            && !e.modifiers.alt
        {
            let m = &self.scene.marks[i];
            let radius = if m.patch_source().is_some() {
                let r = m.bounds();
                radius.min(r.w.min(r.h) / 4)
            } else {
                radius
            };
            if let Some((handle, _)) = handles(m)
                .iter()
                .enumerate()
                .filter(|&(_, &(x, y))| (p.0 - x).abs() <= radius && (p.1 - y).abs() <= radius)
                .min_by_key(|&(_, &(x, y))| (x - p.0).abs() + (y - p.1).abs())
            {
                self.drag = Some(Drag::Scale(i, handle, m.clone()));
                return true;
            }
        }
        let count = self.scene.marks.len();
        let top = if e.modifiers.alt {
            selected.unwrap_or(count)
        } else {
            count
        };
        let index = (0..top).rev().chain((top..count).rev()).find(|&i| {
            let m = &self.scene.marks[i];
            hit(m, self.scene.object_bounds(m), p, radius)
        });
        self.selected = index;
        self.hint.clear();
        cx.notify();
        let Some(i) = index else { return false };
        let m = &self.scene.marks[i];
        self.color = m.color;
        let label = matches!(m.tool, Tool::Text | Tool::Balloon);
        if label {
            self.text_style = m.style;
        } else {
            self.width = m.width;
        }
        if e.click_count >= 2 && label {
            self.start_text(i, false, Some(p));
        } else {
            self.drag = Some(Drag::Move(p, m.clone(), Some(i)))
        }
        true
    }
    pub(super) fn restyle(&mut self, cx: &mut Cx) {
        let Some(i) = self.selection_index() else {
            return;
        };
        let m = &mut self.scene.marks[i];
        let mut next = m.clone();
        if matches!(
            m.tool,
            Tool::Box
                | Tool::Ring
                | Tool::Pen
                | Tool::Line
                | Tool::Arrow
                | Tool::Step
                | Tool::Text
                | Tool::Balloon
                | Tool::Highlight
        ) {
            next.color = self.color;
        }
        if matches!(
            m.tool,
            Tool::Box
                | Tool::Ring
                | Tool::Pen
                | Tool::Line
                | Tool::Arrow
                | Tool::Pointer
                | Tool::Pixel
                | Tool::Blur
                | Tool::Rounded
        ) {
            next.width = self.width;
        }
        if m.color != next.color || m.width != next.width {
            self.history
                .record(Change::Replace(i, std::mem::replace(m, next)));
            self.refresh(cx);
        }
    }
    fn clipboard_sequence() -> u32 {
        unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() }
    }
    pub(super) fn paste_layer(&mut self, cx: &mut Cx) -> bool {
        let Some((seq, m)) = &self.layer_clipboard else {
            return false;
        };
        if *seq != Self::clipboard_sequence() {
            self.layer_clipboard = None;
            return false;
        }
        self.duplicate(m.clone());
        self.tool = Tool::Move;
        self.refresh(cx);
        true
    }
    fn duplicate(&mut self, mut m: Mark) {
        if !m.can_duplicate_patch(&self.scene.marks) {
            self.hint = tr!(
                "Copy a smaller area · shared pieces are limited to 48 MiB",
                "Скопируйте меньшую область · лимит исходных фрагментов 48 МиБ"
            )
            .into();
            return;
        }
        self.hint.clear();
        if let Tool::Lift(src) = m.tool
            && m.has_lift(&self.scene.marks)
        {
            m.tool = Tool::Clone(src);
        }
        if m.tool == Tool::Step {
            m.text = next_step(&self.scene.marks)
        }
        let r = m.bounds();
        let bounds = self.scene.bounds();
        let offset = |edge, limit| if edge + 12 <= limit { 12 } else { -12 };
        let (dx, dy) = if m.patch_source().is_some() {
            let (delta, overlap) = patch_offset(r, bounds, &self.scene.marks);
            if overlap {
                self.hint = tr!(
                    "Overlap · Alt+click cycles layers · Arrow keys move 1 px",
                    "Слои перекрыты · Alt+клик меняет слой · Стрелки сдвигают на 1 пкс"
                )
                .into();
            }
            delta
        } else {
            (
                offset(r.x + r.w, bounds.x + bounds.w),
                offset(r.y + r.h, bounds.y + bounds.h),
            )
        };
        translate(&mut m, dx, dy, self.desktop);
        self.selected = Some(self.scene.marks.len());
        if matches!(m.tool, Tool::Text | Tool::Balloon) {
            self.color = m.color;
            self.text_style = m.style;
        }
        self.history.add(&mut self.scene.marks, m);
    }
    pub(super) fn layer_key(
        &mut self,
        key: &str,
        ctrl: bool,
        shift: bool,
        repeat: bool,
        cx: &mut Cx,
    ) -> bool {
        let Some(i) = self.selection_index() else {
            return false;
        };
        let last = self.scene.marks.len() - 1;
        match key {
            "escape" => {
                self.selected = None;
                self.hint.clear();
            }
            "delete" | "backspace" => {
                self.history.delete(&mut self.scene.marks, i);
                self.selected = None;
            }
            "d" if ctrl => self.duplicate(self.scene.marks[i].clone()),
            "c" | "x" if ctrl && !shift => {
                self.layer_clipboard =
                    Some((Self::clipboard_sequence(), self.scene.marks[i].clone()));
                if key == "x" {
                    self.history.delete(&mut self.scene.marks, i);
                    self.selected = None;
                }
                self.hint = tr!(
                    "Ctrl+V to paste this layer · Ctrl+Shift+C to copy the image",
                    "Ctrl+V вставит слой · Ctrl+Shift+C скопирует снимок"
                )
                .into();
                cx.notify();
                if key == "x" {
                    self.refresh(cx);
                }
                return true;
            }
            "f2" if matches!(self.scene.marks[i].tool, Tool::Text | Tool::Balloon) => {
                self.start_text(i, false, None)
            }
            "home" | "end" | "pageup" | "pagedown" | "up" | "down"
                if ctrl || !matches!(key, "up" | "down") =>
            {
                let to = match key {
                    "end" => 0,
                    "home" => last,
                    "pageup" | "up" => (i + 1).min(last),
                    _ => i.saturating_sub(1),
                };
                self.history.reorder(&mut self.scene.marks, i, to);
                self.selected = Some(to);
            }
            "left" | "right" | "up" | "down" => {
                let step = if shift { 10 } else { 1 };
                let (dx, dy) = match key {
                    "left" => (-step, 0),
                    "right" => (step, 0),
                    "up" => (0, -step),
                    _ => (0, step),
                };
                let before = self.scene.marks[i].clone();
                translate(&mut self.scene.marks[i], dx, dy, self.desktop);
                self.history.moved(&self.scene.marks, i, &before, repeat);
            }
            _ => return false,
        }
        self.refresh(cx);
        true
    }
    pub(super) fn layer_bar(&self, i: usize, cx: &Cx) -> Div {
        let n = i + 1;
        let count = self.scene.marks.len();
        let mut bar = strip().text_size(px(12.)).text_color(rgb(0xffffff)).child(
            div()
                .px_2()
                .child(tr_format!("Layer {n} / {count}", "Слой {n} / {count}")),
        );
        let mark = &self.scene.marks[i];
        if let Some(source) = mark.patch_source() {
            let r = mark.bounds();
            let cut = matches!(mark.tool, Tool::Lift(_));
            if cut || !mark.has_lift(&self.scene.marks) {
                bar = bar.child(button(
                    cx,
                    if cut {
                        tr!("Restore original pixels", "Вернуть исходные пиксели")
                    } else {
                        tr!("Cut original pixels", "Вырезать исходные пиксели")
                    },
                    I::Scissors,
                    cut,
                    move |s, _, cx| {
                        let mark = &mut s.scene.marks[i];
                        s.history.record(Change::Replace(i, mark.clone()));
                        mark.tool = if cut {
                            Tool::Clone(Some(source))
                        } else {
                            Tool::Lift(Some(source))
                        };
                        s.refresh(cx);
                    },
                ));
            }
            bar = bar.child(
                div()
                    .px_1()
                    .text_color(rgb(0x9bdbff))
                    .child(format!("{} × {} px", r.w, r.h)),
            );
            if (source.w, source.h) != (r.w, r.h) {
                bar = bar.child(button(
                    cx,
                    tr!("Original size", "Исходный размер"),
                    I::RefreshCw,
                    false,
                    move |s, _, cx| {
                        let mark = &mut s.scene.marks[i];
                        s.history.record(Change::Replace(i, mark.clone()));
                        mark.resize(Rect {
                            x: r.x.min(s.desktop.w - source.w),
                            y: r.y.min(s.desktop.h - source.h),
                            ..source
                        });
                        s.refresh(cx);
                    },
                ));
            }
        }
        if self.scene.marks[i].tool == Tool::Picture {
            bar = bar
                .child(button(
                    cx,
                    tr!(
                        "Replace image · Ctrl+Shift+O",
                        "Заменить изображение · Ctrl+Shift+O"
                    ),
                    I::RefreshCw,
                    false,
                    |s, _, cx| s.replace_picture(cx),
                ))
                .child(button(
                    cx,
                    tr!(
                        "Replace with emoji · Ctrl+Shift+E",
                        "Заменить на эмодзи · Ctrl+Shift+E"
                    ),
                    I::Sticker,
                    false,
                    move |s, _, cx| s.pick_emoji(Placement::Replace(i), cx),
                ));
        }
        for (key, name, icon, visible) in [
            (
                "f2",
                tr!("Edit text · F2", "Изменить текст · F2"),
                I::Type,
                matches!(self.scene.marks[i].tool, Tool::Balloon | Tool::Text),
            ),
            (
                "d",
                tr!("Duplicate · Ctrl+D", "Дублировать · Ctrl+D"),
                I::CopyPlus,
                true,
            ),
            (
                "end",
                tr!("Send to back · End", "На задний план · End"),
                I::SendToBack,
                i > 0,
            ),
            (
                "down",
                tr!("Move down · Ctrl+↓", "На слой ниже · Ctrl+↓"),
                I::ChevronDown,
                i > 0,
            ),
            (
                "up",
                tr!("Move up · Ctrl+↑", "На слой выше · Ctrl+↑"),
                I::ChevronUp,
                n < count,
            ),
            (
                "home",
                tr!("Bring to front · Home", "На передний план · Home"),
                I::BringToFront,
                n < count,
            ),
            (
                "delete",
                tr!("Delete layer · Del", "Удалить слой · Del"),
                I::Trash,
                true,
            ),
            (
                "escape",
                tr!("Deselect · Esc", "Снять выделение · Esc"),
                I::X,
                true,
            ),
        ] {
            if visible {
                bar = bar.child(button(cx, name, icon, false, move |s, _, cx| {
                    s.layer_key(key, true, false, false, cx);
                }));
            }
        }
        bar
    }
}
#[cfg(test)]
mod tests {
    use super::{Mark, Rect, Tool, handles, hit, next_step, scaled, snap, translate};
    use crate::region::{Change, History};
    use std::sync::Arc;
    fn mark(tool: Tool) -> Mark {
        Mark {
            tool,
            points: vec![(10, 10), (80, 70)],
            patch: None,
            picture: None,
            style: Default::default(),
            width: 4,
            color: 0xffe491,
            text: String::new(),
        }
    }
    const FRAME: Rect = Rect {
        x: 0,
        y: 0,
        w: 100,
        h: 80,
    };

    #[test]
    fn resizing_single_pixel_masks_covers_the_dragged_area_and_survives_undo() {
        for (tool, pixel) in [(Tool::Hide, [16, 17, 20, 255]), (Tool::Cut, [0; 4])] {
            for end in [(25, 30), (40, 15), (25, 15)] {
                let mut scene = crate::region::tests::selection();
                let mut mask = mark(tool);
                mask.points = vec![(25, 15), end];
                scene.marks.push(mask.clone());
                let before = scene.flatten();
                scene.marks[0] = scaled(&mask, 3, (50, 40), FRAME, false);
                let mut history = History::default();
                history.record(Change::Replace(0, mask));
                let after = scene.flatten();
                for (x, y, p) in after.enumerate_pixels() {
                    if (5..30).contains(&x) && (5..30).contains(&y) {
                        assert_eq!(p.0, pixel, "at ({x}, {y})");
                    } else {
                        assert_eq!(*p, before[(x, y)]);
                    }
                }
                history.apply_scene(&mut scene, false);
                assert_eq!(scene.flatten(), before);
                history.apply_scene(&mut scene, true);
                assert_eq!(scene.flatten(), after);
            }
        }
    }

    #[test]
    fn hit_checks_strokes_instead_of_empty_space_between_them() {
        let mut m = mark(Tool::Arrow);
        assert!(hit(&m, m.bounds(), (45, 40), 4));
        assert!(!hit(&m, m.bounds(), (69, 12), 4));
        m.tool = Tool::Pen;
        m.points = vec![(1, 1), (1, 1), (10, 1), (10, 20)];
        assert!(hit(&m, m.bounds(), (11, 14), 1));
        assert!(!hit(&m, m.bounds(), (2, 17), 1));
    }

    #[test]
    fn snap_keeps_the_anchor_and_respects_the_edge() {
        assert_eq!(snap((10, 20), (90, 32), FRAME, true), (90, 20));
        assert_eq!(snap((10, 20), (16, 72), FRAME, true), (10, 72));
        assert_eq!(snap((25, 15), (60, 42), FRAME, true), (60, 50));
        assert_eq!(snap((90, 51), (95, 1), FRAME, false), (100, 41));
        assert_eq!(snap((100, 80), (100, 50), FRAME, false), (70, 50));
        let m = mark(Tool::Arrow);
        assert_eq!(handles(&m), m.points);
        let n = scaled(&m, 0, (78, 10), FRAME, true);
        assert_eq!(n.points, [(80, 10), (80, 70)]);
        let mut shape = scaled(&mark(Tool::Box), 0, (40, 20), FRAME, true);
        assert_eq!(shape.points, [(30, 20), (80, 70)]);
        translate(&mut shape, 31, -100, FRAME);
        assert_eq!(shape.points, [(50, 0), (100, 50)]);
    }

    #[test]
    fn patch_side_grips_stretch_one_dimension_and_shift_preserves_ratio() {
        let mut m = mark(Tool::Oval);
        m.points = vec![(20, 20), (60, 40)];
        let m = m.into_patch(true).unwrap();
        assert_eq!(&handles(&m)[4..], &[(40, 20), (60, 30), (40, 40), (20, 30)]);
        for (i, p, expected) in [
            (4, (88, 12), (20, 12, 40, 28)),
            (5, (72, 74), (20, 20, 52, 20)),
            (6, (18, 52), (20, 20, 40, 32)),
            (7, (12, 65), (12, 20, 48, 20)),
            (0, (5, 8), (5, 8, 55, 32)),
            (3, (90, 34), (20, 20, 70, 14)),
        ] {
            let resized = scaled(&m, i, p, FRAME, false);
            let r = resized.bounds();
            assert_eq!((r.x, r.y, r.w, r.h), expected);
            assert_eq!(resized.patch_source(), Some(m.bounds()));
            let restored = scaled(&resized, i, handles(&m)[i], FRAME, false);
            assert_eq!(restored.outline(), m.outline());
        }
        let size = scaled(&m, 3, (80, 44), FRAME, true).bounds();
        assert_eq!((size.w, size.h), (60, 30));
        let size = scaled(&m, 6, (58, 66), FRAME, true).bounds();
        // The bottom grip follows the cursor while the top stays fixed.
        // The left edge reaches the frame before the requested height does.
        assert_eq!((size.x, size.y, size.w, size.h), (0, 20, 92, 46));
        let limit = scaled(&m, 6, (58, 80), FRAME, true).bounds();
        assert_eq!((limit.x, limit.y, limit.w, limit.h), (0, 20, 100, 50));
        assert_eq!(scaled(&m, 7, (80, 20), FRAME, false).bounds().w, 2);
    }

    #[test]
    fn locked_side_grips_can_grow_along_a_frame_edge_and_shrink_to_scale() {
        let r = Rect {
            x: 10,
            y: 60,
            w: 40,
            h: 20,
        };
        assert_eq!(
            super::patch_size(r, 5, (90, 70), FRAME, true),
            Rect {
                x: 10,
                y: 40,
                w: 80,
                h: 40
            }
        );
        let tall = Rect {
            x: 80,
            y: 0,
            w: 20,
            h: 40,
        };
        assert_eq!(
            super::patch_size(tall, 6, (90, 80), FRAME, true),
            Rect {
                x: 60,
                y: 0,
                w: 40,
                h: 80
            }
        );
        let thin = Rect {
            x: 0,
            y: 70,
            w: 100,
            h: 10,
        };
        for handle in [3, 5] {
            let size = super::patch_size(thin, handle, (1, 70), FRAME, true);
            assert_eq!((size.w, size.h), (20, 2));
            assert!(size.y + size.h <= FRAME.h);
        }
    }

    #[test]
    fn repeated_paste_uses_free_corners_then_distinct_handles_inside_the_frame() {
        let area = Rect {
            x: 12,
            y: 18,
            w: 76,
            h: 76,
        };
        let mut layer = mark(Tool::Crop);
        layer.points = vec![(40, 46), (60, 66)];
        let original = layer.into_patch(true).unwrap();
        let mut stack = vec![original.clone()];
        for n in 1..=12 {
            let ((dx, dy), overlaps) = super::patch_offset(original.bounds(), area, &stack);
            let mut next = original.clone();
            next.shift(dx, dy);
            let r = next.bounds();
            assert!((12..=68).contains(&r.x) && (18..=74).contains(&r.y));
            assert_eq!(overlaps, n >= 9);
            for existing in &stack {
                let adjacent = existing.bounds();
                assert_ne!(adjacent, r);
                if !overlaps {
                    assert!((adjacent.x - r.x).abs() >= r.w || (adjacent.y - r.y).abs() >= r.h);
                }
            }
            stack.push(next);
        }
        let exact = Rect {
            x: 40,
            y: 46,
            w: 40,
            h: 20,
        };
        assert_eq!(
            super::patch_offset(original.bounds(), exact, &stack[..1]),
            ((20, 0), false)
        );
        assert_eq!(
            super::patch_offset(original.bounds(), original.bounds(), &stack[..1]),
            ((0, 0), true)
        );
    }

    #[test]
    fn duplicates_fill_open_space_inside_the_crop() {
        let mut m = mark(Tool::Crop);
        m.points = vec![(4, 10), (24, 30)];
        let first = m.into_patch(true).unwrap();
        let mut second = first.clone();
        second.shift(28, 0);
        let mut third = second.clone();
        third.shift(28, 0);
        let layers = [first, second, third];
        assert_eq!(
            super::adjacent(layers[0].bounds(), FRAME, &layers),
            Some((0, 28))
        );
        assert_eq!(
            super::adjacent(layers[2].bounds(), FRAME, &layers),
            Some((0, 28))
        );
    }

    #[test]
    fn deleted_and_duplicated_pictures_share_the_same_budget() {
        let mut h = History::default();
        let mut marks = vec![];
        let mut m = mark(Tool::Picture);
        m.picture = Some(Arc::new(image::RgbaImage::new(32, 16)));
        let resized = scaled(&m, 3, (90, 60), FRAME, false);
        assert_eq!(resized.points, [(10, 10), (90, 50)]);
        let free = scaled(&m, 3, (90, 60), FRAME, true);
        assert_eq!(free.points, [(10, 10), (90, 60)]);
        h.add(&mut marks, m);
        h.add(&mut marks, resized);
        assert_eq!(h.picture_bytes(marks.iter()), 2048);
        h.delete(&mut marks, 1);
        h.delete(&mut marks, 0);
        assert_eq!(h.picture_bytes(marks.iter()), 2048);
        for _ in 0..4 {
            h.apply(&mut marks, false)
        }
        assert_eq!(h.picture_bytes(marks.iter()), 0);
    }

    #[test]
    fn reorder_delete_and_edit_survive_removing_regions() {
        let mut h = History::default();
        let mut v = vec![];
        for tool in [Tool::Oval, Tool::Text, Tool::Lasso, Tool::Hide, Tool::Step] {
            h.add(&mut v, mark(tool))
        }
        h.reorder(&mut v, 4, 0);
        h.reorder(&mut v, 1, 4);
        h.delete(&mut v, 2);
        h.delete(&mut v, 0);
        h.record(Change::Replace(0, v[0].clone()));
        v[0].text = "Edited".into();
        h.reorder(&mut v, 0, 2);
        h.clear_regions(&mut v);
        assert!(v[0].tool == Tool::Hide);
        assert_eq!(v[1].text, "Edited");
        for _ in 0..7 {
            h.apply(&mut v, false);
        }
        assert!(v.is_empty());
        for _ in 0..7 {
            h.apply(&mut v, true);
        }
        assert_eq!(v.len(), 2);
        assert!(v[0].tool == Tool::Hide);
        assert_eq!(v[1].text, "Edited");
    }

    #[test]
    fn clear_keeps_regions_and_undo_restores_the_original_order() {
        let mut h = History::default();
        let mut v = vec![];
        for tool in [
            Tool::Line,
            Tool::Oval,
            Tool::Highlight,
            Tool::Polygon,
            Tool::Hide,
        ] {
            h.add(&mut v, mark(tool))
        }
        h.clear_annotations(&mut v);
        assert!(v.iter().all(|m| m.tool.selects()));
        h.apply(&mut v, false);
        assert!(v[1].tool == Tool::Oval && v[4].tool == Tool::Hide);
        h.apply(&mut v, true);
        h.clear_regions(&mut v);
        assert!(v.is_empty());
        h.apply(&mut v, false);
        assert!(v[0].tool == Tool::Line && v[1].tool == Tool::Highlight && v[2].tool == Tool::Hide);
        for _ in 0..3 {
            h.apply(&mut v, false)
        }
        assert!(v.is_empty());
    }
    #[test]
    fn step_numbers_are_unique_across_gaps_and_reorders() {
        let mut a = mark(Tool::Step);
        a.text = "3".into();
        let mut b = mark(Tool::Step);
        b.text = "1".into();
        assert_eq!(next_step(&[a, b]), "4");
    }
}
