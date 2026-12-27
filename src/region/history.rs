use super::{Mark, Rect, Tool};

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

#[derive(Default)]
pub(super) struct History {
    undo: Vec<Change>,
    redo: Vec<Change>,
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
        self.undo
            .retain_mut(|change| change.without_regions(&mut flags));
        self.undo.reverse();
        self.redo.clear();
    }
    pub(super) fn record(&mut self, change: Change) {
        self.redo.clear();
        if self.undo.len() >= 256 {
            self.undo.remove(0);
        }
        self.undo.push(change);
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
    pub(super) fn moved(&mut self, marks: &[Mark], index: usize, before: &Mark) {
        let from = before.bounds();
        let to = marks[index].bounds();
        if from == to {
            return;
        }
        self.redo.clear();
        if matches!(self.undo.last(),Some(Change::Remove(i)) if *i==index)
            && matches!(before.tool,Tool::Lift(Some(r))|Tool::Clone(Some(r)) if r==from)
        {
            return;
        }
        self.record(Change::Shift(index, from.x - to.x, from.y - to.y));
    }
    pub(super) fn apply(&mut self, marks: &mut Vec<Mark>, redo: bool) {
        let (source, dest) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        if let Some(change) = source.pop() {
            dest.push(change.invert(marks));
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
