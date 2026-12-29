use super::{Mark, Pt, Rect, Scene};

pub(super) enum Change {
    Size(usize, Rect),
    Remove(usize),
    Restore(usize, Mark),
    Shift(usize, i32, i32),
    Replace(usize, Mark),
    Order(usize, usize),
    Batch(Vec<Change>),
}

impl Change {
    fn invert(self, marks: &mut Vec<Mark>) -> Self {
        match self {
            Self::Batch(changes) => {
                let mut inverse: Vec<_> = changes.into_iter().map(|c| c.invert(marks)).collect();
                inverse.reverse();
                Self::Batch(inverse)
            }
            Self::Size(i, area) => {
                let old = marks[i].bounds();
                marks[i].points = vec![(area.x, area.y), (area.x + area.w, area.y + area.h)];
                Self::Size(i, old)
            }
            Self::Remove(i) => Self::Restore(i, marks.remove(i)),
            Self::Restore(i, m) => {
                marks.insert(i, m);
                Self::Remove(i)
            }
            Self::Shift(i, dx, dy) => {
                marks[i].shift(dx, dy);
                Self::Shift(i, -dx, -dy)
            }
            Self::Replace(i, m) => Self::Replace(i, std::mem::replace(&mut marks[i], m)),
            Self::Order(from, to) => {
                let mark = marks.remove(from);
                marks.insert(to, mark);
                Self::Order(to, from)
            }
        }
    }

    // Walk the undo log backwards with a lightweight list of layer kinds.
    // The index of a deleted or reordered object can differ at each step.
    fn without_regions(&mut self, regions: &mut Vec<bool>) -> bool {
        let index = |flags: &[bool], i: usize| flags[..i].iter().filter(|v| !**v).count();
        match self {
            Self::Batch(changes) => {
                changes.retain_mut(|c| c.without_regions(regions));
                !changes.is_empty()
            }
            Self::Remove(i) => {
                let region = regions.remove(*i);
                *i = index(regions, *i);
                !region
            }
            Self::Restore(i, m) => {
                let region = m.tool.selects();
                regions.insert(*i, region);
                *i = index(regions, *i);
                !region
            }
            Self::Order(from, to) => {
                let region = regions.remove(*from);
                let old = index(regions, *from);
                regions.insert(*to, region);
                *to = index(regions, *to);
                *from = old;
                !region && *from != *to
            }
            Self::Size(i, _) | Self::Shift(i, ..) | Self::Replace(i, _) => {
                let region = regions[*i];
                *i = index(regions, *i);
                !region
            }
        }
    }
}

enum Step {
    Layer(Change),
    MoveCrop(Pt),
    ResizeCrop(Vec<Pt>),
}

#[derive(Default)]
pub(super) struct History {
    undo: Vec<Step>,
    redo: Vec<Step>,
}
impl History {
    pub(super) fn clear_regions(&mut self, marks: &mut Vec<Mark>) {
        self.forget_regions(marks);
        marks.retain(|m| !m.tool.selects());
    }
    pub(super) fn promote_region(&mut self, marks: &mut Vec<Mark>) -> Option<Mark> {
        if !marks.iter().any(|m| m.tool.selects()) {
            return None;
        }
        self.forget_regions(marks);
        // Keep all annotations at the indices used by the filtered undo log.
        let mut regions: Vec<_> = marks.extract_if(.., |m| m.tool.selects()).collect();
        let primary = regions.pop();
        marks.extend(regions);
        primary
    }
    fn forget_regions(&mut self, marks: &[Mark]) {
        let mut flags: Vec<bool> = marks.iter().map(|m| m.tool.selects()).collect();
        self.undo.reverse();
        self.undo.retain_mut(|step| match step {
            Step::Layer(change) => change.without_regions(&mut flags),
            Step::MoveCrop(_) | Step::ResizeCrop(_) => false,
        });
        self.undo.reverse();
        self.redo.clear();
    }
    pub(super) fn record(&mut self, change: Change) {
        self.push(Step::Layer(change));
    }
    fn push(&mut self, step: Step) {
        self.redo.clear();
        if self.undo.len() >= 256 {
            self.undo.remove(0);
        }
        self.undo.push(step);
    }
    pub(super) fn moved_crop(&mut self, dx: i32, dy: i32, repeat: bool) {
        if (dx, dy) == (0, 0) {
            return;
        }
        if repeat
            && self.redo.is_empty()
            && let Some(Step::MoveCrop((x, y))) = self.undo.last_mut()
            && (x.signum(), y.signum()) == (-dx.signum(), -dy.signum())
        {
            *x -= dx;
            *y -= dy;
            return;
        }
        self.push(Step::MoveCrop((-dx, -dy)));
    }
    pub(super) fn resized_crop(&mut self, before: Vec<Pt>, after: &Mark) {
        if before == after.points {
            return;
        }
        // Integer scaling loses vertices. Retain the exact previous outline,
        // never the frame or a rasterized mask. Bound repeated lasso resizes.
        let mut points = before.len();
        for i in (0..self.undo.len()).rev() {
            if let Step::ResizeCrop(old) = &self.undo[i] {
                points += old.len();
                if points > 262_144 {
                    self.undo.drain(..=i);
                    break;
                }
            }
        }
        self.push(Step::ResizeCrop(before));
    }
    pub(super) fn add(&mut self, marks: &mut Vec<Mark>, mark: Mark) {
        self.record(Change::Remove(marks.len()));
        marks.push(mark);
    }
    pub(super) fn delete(&mut self, marks: &mut Vec<Mark>, index: usize) {
        self.record(Change::Restore(index, marks.remove(index)));
    }
    pub(super) fn clear_annotations(&mut self, marks: &mut Vec<Mark>) {
        let changes: Vec<_> = marks
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, m)| !m.tool.selects())
            .map(|(i, _)| Change::Remove(i))
            .collect();
        if !changes.is_empty() {
            self.record(Change::Batch(changes).invert(marks));
        }
    }
    pub(super) fn reorder(&mut self, marks: &mut Vec<Mark>, from: usize, to: usize) {
        if from != to {
            let undo = Change::Order(from, to).invert(marks);
            self.record(undo);
        }
    }
    pub(super) fn moved(&mut self, marks: &[Mark], index: usize, before: &Mark, repeat: bool) {
        let from = before.bounds();
        let to = marks[index].bounds();
        if from == to {
            return;
        }
        let (dx, dy) = (from.x - to.x, from.y - to.y);
        if repeat
            && self.redo.is_empty()
            && let Some(Step::Layer(Change::Shift(i, x, y))) = self.undo.last_mut()
            && *i == index
            && (x.signum(), y.signum()) == (dx.signum(), dy.signum())
        {
            *x += dx;
            *y += dy;
            return;
        }
        self.redo.clear();
        if matches!(self.undo.last(),Some(Step::Layer(Change::Remove(i))) if *i==index)
            && before.patch_source().is_some_and(|r| r == from || repeat)
        {
            return;
        }
        self.record(Change::Shift(index, dx, dy));
    }
    pub(super) fn apply(&mut self, marks: &mut Vec<Mark>, redo: bool) {
        self.apply_inner(marks, None, redo);
    }
    pub(super) fn apply_scene(&mut self, scene: &mut Scene, redo: bool) {
        self.apply_inner(&mut scene.marks, Some(&mut scene.crop), redo);
    }
    fn apply_inner(&mut self, marks: &mut Vec<Mark>, crop: Option<&mut Mark>, redo: bool) {
        let (source, dest) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        if let Some(step) = source.pop() {
            dest.push(match (step, crop) {
                (Step::Layer(change), _) => Step::Layer(change.invert(marks)),
                (Step::MoveCrop((dx, dy)), Some(crop)) => {
                    crop.shift(dx, dy);
                    Step::MoveCrop((-dx, -dy))
                }
                (Step::ResizeCrop(points), Some(crop)) => {
                    Step::ResizeCrop(std::mem::replace(&mut crop.points, points))
                }
                (step, None) => {
                    source.push(step);
                    return;
                }
            });
        }
    }
    pub(super) fn cancel_add(&mut self, marks: &mut Vec<Mark>) {
        self.apply(marks, false);
        self.redo.clear();
    }
    pub(super) fn picture_bytes<'a>(&'a self, marks: impl Iterator<Item = &'a Mark>) -> usize {
        let mut seen = std::collections::HashSet::new();
        // A fresh paste clears redo. Deleted pictures in undo remain recoverable.
        marks
            .chain(
                self.undo
                    .iter()
                    .filter_map(|step| match step {
                        Step::Layer(change) => Some(change),
                        _ => None,
                    })
                    .flat_map(|change| match change {
                        Change::Batch(changes) => changes.as_slice(),
                        other => std::slice::from_ref(other),
                    })
                    .filter_map(|change| match change {
                        Change::Restore(_, m) | Change::Replace(_, m) => Some(m),
                        _ => None,
                    }),
            )
            .filter_map(|m| m.picture.as_ref())
            .filter(|img| seen.insert(std::sync::Arc::as_ptr(img)))
            .map(|img| img.len())
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::region::{Tool, tests::selection};

    #[test]
    fn primary_resize_and_move_restore_exact_masks_between_layer_edits() {
        let mut scene = selection();
        let mut history = History::default();
        scene.crop.tool = Tool::Lasso;
        scene.crop.points = vec![(20, 10), (40, 13), (65, 11), (31, 28), (55, 37), (20, 41)];
        scene.marks.push(Mark {
            tool: Tool::Oval,
            points: vec![(76, 31), (94, 60)],
            ..scene.crop.clone()
        });
        let original = scene.flatten();
        let vertices = scene.crop.points.clone();
        scene.crop.resize(Rect {
            x: 14,
            y: 10,
            w: 19,
            h: 13,
        });
        history.resized_crop(vertices.clone(), &scene.crop);
        let resized = scene.flatten();
        let layer = Mark {
            tool: Tool::Hide,
            points: vec![(17, 13), (22, 18)],
            ..scene.crop.clone()
        };
        history.add(&mut scene.marks, layer);
        let annotated = scene.flatten();
        scene.crop.shift(7, 3);
        history.moved_crop(7, 3, false);
        let moved = scene.flatten();
        assert_ne!(original, resized);
        assert_ne!(annotated, moved);
        for expected in [&annotated, &resized, &original] {
            history.apply_scene(&mut scene, false);
            assert_eq!(&scene.flatten(), expected);
        }
        assert_eq!(scene.crop.points, vertices);
        for expected in [&resized, &annotated, &moved] {
            history.apply_scene(&mut scene, true);
            assert_eq!(&scene.flatten(), expected);
        }
    }

    #[test]
    fn held_arrow_undo_restores_the_entire_layer_move() {
        let mut scene = selection();
        let mut history = History::default();
        let mask = Mark {
            tool: Tool::Hide,
            points: vec![(25, 15), (30, 20)],
            ..scene.crop.clone()
        };
        history.add(&mut scene.marks, mask);
        let original = scene.flatten();
        for (dx, held) in [(1, false), (1, true), (10, true), (1, false)] {
            let before = scene.marks[0].clone();
            scene.marks[0].shift(dx, 0);
            history.moved(&scene.marks, 0, &before, held);
        }
        history.apply_scene(&mut scene, false);
        assert_eq!(scene.marks[0].bounds().x, 37);
        history.apply_scene(&mut scene, false);
        assert_eq!(scene.marks[0].bounds().x, 25);
        assert_eq!(scene.flatten(), original);
        history.apply_scene(&mut scene, true);
        assert_eq!(scene.marks[0].bounds().x, 37);
        history.apply_scene(&mut scene, true);
        assert_eq!(scene.marks[0].bounds().x, 38);
    }

    #[test]
    fn held_arrow_places_a_patch_in_one_undo_step() {
        let mut scene = selection();
        let mut history = History::default();
        let patch = scene.crop.clone().into_patch(false).unwrap();
        history.add(&mut scene.marks, patch);
        for held in [false, true, true] {
            let before = scene.marks[0].clone();
            scene.marks[0].shift(1, 0);
            history.moved(&scene.marks, 0, &before, held);
        }
        history.apply_scene(&mut scene, false);
        assert!(scene.marks.is_empty());
        history.apply_scene(&mut scene, true);
        assert_eq!(scene.marks[0].bounds().x, 23);
    }

    #[test]
    fn key_repeat_and_clamped_moves_do_not_pollute_history() {
        let mut scene = selection();
        let mut history = History::default();
        let original = scene.crop.bounds();
        for (dx, held) in [(1, false), (1, true), (1, true), (10, false)] {
            scene.crop.shift(dx, 0);
            history.moved_crop(dx, 0, held);
        }
        assert_eq!(history.undo.len(), 2);
        history.apply_scene(&mut scene, false);
        assert_eq!(scene.crop.bounds().x, original.x + 3);
        history.apply_scene(&mut scene, false);
        assert_eq!(scene.crop.bounds(), original);
        history.moved_crop(0, 0, false);
        history.resized_crop(scene.crop.points.clone(), &scene.crop);
        history.apply_scene(&mut scene, true);
        assert_eq!(scene.crop.bounds().x, original.x + 3);
        scene.crop.shift(0, 1);
        history.moved_crop(0, 1, false);
        assert!(history.redo.is_empty());
    }

    #[test]
    fn replacing_or_promoting_crop_forgets_only_region_steps() {
        for promote in [true, false] {
            let mut scene = selection();
            let mut history = History::default();
            let extra = Mark {
                tool: Tool::Oval,
                ..scene.crop.clone()
            };
            history.add(&mut scene.marks, extra);
            history.moved_crop(2, 1, false);
            let layer = Mark {
                tool: Tool::Hide,
                ..scene.crop.clone()
            };
            history.add(&mut scene.marks, layer);
            history.resized_crop(vec![(0, 0), (5, 5)], &scene.crop);
            if promote {
                scene.crop = history.promote_region(&mut scene.marks).unwrap();
            } else {
                history.clear_regions(&mut scene.marks);
                scene.crop.points = vec![(1, 1), (82, 64)];
            }
            let fixed = scene.crop.points.clone();
            assert_eq!(history.undo.len(), 1);
            history.apply_scene(&mut scene, false);
            assert!(scene.marks.is_empty());
            history.apply_scene(&mut scene, true);
            assert_eq!(scene.marks[0].tool, Tool::Hide);
            assert_eq!(scene.crop.points, fixed);
        }
    }
}
