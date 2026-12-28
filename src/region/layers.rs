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
        Tool::Text
        | Tool::Balloon
        | Tool::Step
        | Tool::Pointer
        | Tool::Lift(_)
        | Tool::Clone(_) => vec![],
        _ => corners(m.bounds()).to_vec(),
    }
}

pub(super) fn hit(m: &Mark, r: Rect, p: Pt, radius: i32) -> bool {
    if m.tool.selects() || m.shaped_patch() {
        return mouse::inside(m, p);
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

pub(super) fn scaled(m: &Mark, handle: usize, p: Pt, frame: Rect, shift: bool) -> Mark {
    let mut next = m.clone();
    if matches!(m.tool, Tool::Arrow | Tool::Line) {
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

impl Selection {
    pub(super) fn selection_index(&self) -> Option<usize> {
        self.selected
            .filter(|&i| self.tool == Tool::Move && !self.typing && i < self.scene.marks.len())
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
            if let Some(handle) = handles(m)
                .iter()
                .position(|&(x, y)| (p.0 - x).abs() <= radius && (p.1 - y).abs() <= radius)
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
        self.width = m.width;
        if e.click_count >= 2 && matches!(m.tool, Tool::Text | Tool::Balloon) {
            self.edit_label(i)
        } else {
            self.drag = Some(Drag::Move(p, m.clone(), Some(i)))
        }
        true
    }
    fn edit_label(&mut self, i: usize) {
        self.typing = true;
        self.editing_text = Some((i, self.scene.marks[i].text.clone()));
        self.hint = tr!(
            "Edit text · Ctrl+A to replace · Enter to apply · Esc to cancel",
            "Текст · Ctrl+A заменить · Enter применить · Esc отменить"
        )
        .into();
    }
    pub(super) fn end_text(&mut self, cancel: bool, cx: &mut Cx) {
        if !self.typing {
            return;
        }
        self.typing = false;
        self.replace_text = false;
        self.tool = Tool::Move;
        self.hint.clear();
        if let Some((i, old)) = self.editing_text.take() {
            let mark = &mut self.scene.marks[i];
            if cancel || mark.text.is_empty() {
                mark.text = old;
            } else if old != mark.text {
                self.history.record(Change::Replace(
                    i,
                    Mark {
                        text: old,
                        ..mark.clone()
                    },
                ));
            }
            self.selected = Some(i);
        } else if cancel || self.scene.marks.last().is_some_and(|m| m.text.is_empty()) {
            self.history.cancel_add(&mut self.scene.marks);
            self.selected = None;
        } else {
            self.selected = self.scene.marks.len().checked_sub(1);
        }
        self.refresh(cx);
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
                | Tool::Text
                | Tool::Balloon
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
        self.hint.clear();
        self.refresh(cx);
        true
    }
    fn duplicate(&mut self, mut m: Mark) {
        if matches!(m.tool, Tool::Lift(_)) {
            // The original source is already transparent after the lift.
            m.tool = Tool::Clone(Some(m.bounds()))
        }
        if m.tool == Tool::Step {
            m.text = next_step(&self.scene.marks)
        }
        let r = m.bounds();
        let offset = |edge, limit| if edge + 12 <= limit { 12 } else { -12 };
        translate(
            &mut m,
            offset(r.x + r.w, self.desktop.w),
            offset(r.y + r.h, self.desktop.h),
            self.desktop,
        );
        self.selected = Some(self.scene.marks.len());
        self.history.add(&mut self.scene.marks, m);
    }
    pub(super) fn layer_key(&mut self, key: &str, ctrl: bool, shift: bool, cx: &mut Cx) -> bool {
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
                self.edit_label(i)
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
                self.history.moved(&self.scene.marks, i, &before);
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
                    s.layer_key(key, true, false, cx);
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
            picture: None,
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
