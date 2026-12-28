use super::*;
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextBackdrop {
    #[default]
    Plain,
    Panel,
    Outline,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextStyle {
    pub size: u8,
    pub backdrop: TextBackdrop,
}
impl Default for TextStyle {
    fn default() -> Self {
        Self {
            size: 26,
            backdrop: TextBackdrop::Plain,
        }
    }
}
impl TextStyle {
    pub(super) fn padding(self) -> i32 {
        match self.backdrop {
            TextBackdrop::Plain => 0,
            TextBackdrop::Panel => 5,
            TextBackdrop::Outline => {
                if self.size < 32 {
                    1
                } else {
                    2
                }
            }
        }
    }
}

pub(super) fn contrast([r, g, b]: [u8; 3]) -> [u8; 3] {
    if 299 * u32::from(r) + 587 * u32::from(g) + 114 * u32::from(b) > 128000 {
        [14, 15, 18]
    } else {
        [255; 3]
    }
}

pub(super) fn advance(text: &str, size: u8, font: Option<&fontdue::Font>) -> i32 {
    text.chars()
        .map(|c| {
            font.map_or(i32::from(size) * 3 / 5, |f| {
                f.metrics(c, f32::from(size)).advance_width.round() as i32
            })
        })
        .sum()
}

// These coordinates use the same integer glyph advances as the exported image.
// Carets and selection highlights are painted only by GPUI.
pub(crate) struct Layout<'a> {
    text: &'a str,
    font: Option<&'a fontdue::Font>,
    size: u8,
    pub origin: Pt,
    pub line_height: i32,
    pub bounds: Rect,
}

impl Scene {
    pub(crate) fn label_layout<'a>(&'a self, m: &'a Mark) -> Layout<'a> {
        let r = m.bounds();
        let area = self.bounds();
        let balloon = m.tool == Tool::Balloon;
        let font = self.font.get().and_then(Option::as_ref);
        let mut bounds = annotations::label_bounds(
            (r.x - area.x, r.y - area.y),
            &m.text,
            m.style.size,
            font,
            balloon.then_some((area.w as u32, area.h as u32)),
        );
        bounds.x += area.x;
        bounds.y += area.y;
        let origin = if balloon {
            (bounds.x + 12, bounds.y + 6)
        } else {
            (bounds.x, bounds.y)
        };
        let pad = if balloon { 0 } else { m.style.padding() };
        bounds.x -= pad;
        bounds.y -= pad;
        bounds.w += 2 * pad;
        bounds.h += 2 * pad;
        Layout {
            text: &m.text,
            font,
            size: m.style.size,
            origin,
            line_height: i32::from(m.style.size) + 6,
            bounds,
        }
    }
}

impl Layout<'_> {
    fn width(&self, text: &str) -> i32 {
        advance(text, self.size, self.font)
    }
    pub fn caret(&self, offset: usize) -> Pt {
        let prefix = &self.text[..offset];
        let line = prefix.rsplit_once('\n').map_or(prefix, |(_, tail)| tail);
        (
            self.origin.0 + self.width(line),
            self.origin.1 + self.line_height * prefix.matches('\n').count() as i32,
        )
    }
    pub fn nearest(&self, (x, y): Pt) -> usize {
        let row = (y - self.origin.1).div_euclid(self.line_height);
        if row < 0 {
            return 0;
        }
        let mut start = 0;
        for (i, line) in self.text.split('\n').enumerate() {
            if i as i32 == row {
                let mut left = self.origin.0;
                for (offset, cluster) in line.grapheme_indices(true) {
                    let width = self.width(cluster);
                    if x < left + (width + 1) / 2 {
                        return start + offset;
                    }
                    left += width;
                }
                return start + line.len();
            }
            start += line.len() + 1;
        }
        self.text.len()
    }
    pub fn selection(&self, range: Range<usize>) -> Vec<Rect> {
        let mut out = Vec::new();
        if range.is_empty() {
            return out;
        }
        let mut start = 0;
        for (i, line) in self.text.split('\n').enumerate() {
            let end = start + line.len();
            if range.start <= end && range.end > start {
                let l = range.start.max(start);
                let r = range.end.min(end);
                let newline = if range.end > end { 5 } else { 0 };
                out.push(Rect {
                    x: self.origin.0 + self.width(&self.text[start..l]),
                    y: self.origin.1 + i as i32 * self.line_height,
                    w: (self.width(&self.text[l..r]) + newline).max(1),
                    h: self.line_height,
                });
            }
            start = end + 1;
        }
        out
    }
}
