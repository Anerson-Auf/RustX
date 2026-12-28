use super::*;
use editor::TextBackdrop;
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Cursor {
    anchor: usize,
    head: usize,
    column: Option<i32>,
}

impl Cursor {
    fn at(i: usize) -> Self {
        Self {
            anchor: i,
            head: i,
            column: None,
        }
    }

    fn range(self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }

    fn move_to(&mut self, offset: usize, extend: bool) {
        if !extend {
            self.anchor = offset;
        }
        self.head = offset;
        self.column = None;
    }

    fn adjacent(self, text: &str, right: bool, word: bool) -> usize {
        if word {
            let mut words = text.unicode_word_indices();
            if right {
                words
                    .find(|(i, _)| *i > self.head)
                    .map_or(text.len(), |(i, _)| i)
            } else {
                words.rfind(|(i, _)| *i < self.head).map_or(0, |(i, _)| i)
            }
        } else if right {
            self.head + text[self.head..].graphemes(true).next().map_or(0, str::len)
        } else {
            text[..self.head]
                .grapheme_indices(true)
                .next_back()
                .map_or(0, |(i, _)| i)
        }
    }

    fn navigate(&mut self, scene: &Scene, m: &Mark, key: &str, mods: Modifiers) {
        let s = m.text.as_str();
        let range = self.range();
        let mut column = None;
        let next = match key {
            "left" | "right" if !mods.shift && !range.is_empty() && !mods.control => {
                if key == "left" {
                    range.start
                } else {
                    range.end
                }
            }
            "left" | "right" => self.adjacent(s, key == "right", mods.control),
            "home" if mods.control => 0,
            "end" if mods.control => s.len(),
            "home" => s[..self.head].rfind('\n').map_or(0, |i| i + 1),
            "end" => s[self.head..].find('\n').map_or(s.len(), |i| self.head + i),
            "up" | "down" => {
                let layout = scene.label_layout(m);
                let (x, y) = layout.caret(self.head);
                let x = self.column.unwrap_or(x);
                column = Some(x);
                let dy = if key == "up" {
                    -layout.line_height
                } else {
                    layout.line_height
                };
                layout.nearest((x, y + dy))
            }
            _ => return,
        };
        self.move_to(next, mods.shift);
        self.column = column;
    }
}

pub(super) struct Edit {
    pub index: usize,
    original: Option<Mark>,
    cursor: Cursor,
    dragging: bool,
    undo: Vec<(Mark, Cursor)>,
    redo: Vec<(Mark, Cursor)>,
}

impl Edit {
    fn new(index: usize, original: Option<Mark>, offset: usize) -> Self {
        Self {
            index,
            original,
            cursor: Cursor::at(offset),
            dragging: false,
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }
    pub fn range(&self) -> Range<usize> {
        self.cursor.range()
    }
    pub fn head(&self) -> usize {
        self.cursor.head
    }

    fn record(&mut self, previous: Mark) {
        if self.undo.len() == 32 {
            self.undo.remove(0);
        }
        self.undo.push((previous, self.cursor));
        self.redo.clear();
    }

    fn restore(&mut self, mark: &mut Mark, redo: bool) -> bool {
        let (from, to) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        let Some((old, cursor)) = from.pop() else {
            return false;
        };
        to.push((std::mem::replace(mark, old), self.cursor));
        self.cursor = cursor;
        self.dragging = false;
        true
    }

    fn replace(&mut self, m: &mut Mark, range: Range<usize>, value: &str) -> bool {
        let old = m.clone();
        let Some(offset) = interaction::insert_text(&mut m.text, range, value) else {
            return false;
        };
        self.record(old);
        self.cursor = Cursor::at(offset);
        self.dragging = false;
        true
    }

    fn delete(&mut self, mark: &mut Mark, right: bool, word: bool) -> bool {
        let mut range = self.range();
        if range.is_empty() {
            let to = self.cursor.adjacent(&mark.text, right, word);
            range = self.head().min(to)..self.head().max(to);
        }
        self.replace(mark, range, "")
    }

    fn point(&mut self, scene: &Scene, p: Pt, shift: bool, clicks: usize) -> bool {
        let m = &scene.marks[self.index];
        let layout = scene.label_layout(m);
        let b = layout.bounds;
        if !(b.x - 4..=b.x + b.w + 4).contains(&p.0) || !(b.y - 4..=b.y + b.h + 4).contains(&p.1) {
            return false;
        }
        let offset = layout.nearest(p);
        if clicks >= 2
            && let Some((i, word)) = m
                .text
                .unicode_word_indices()
                .find(|(i, w)| (*i..=*i + w.len()).contains(&offset))
        {
            self.cursor = Cursor::at(i);
            self.cursor.move_to(i + word.len(), true);
            self.dragging = false;
        } else {
            self.cursor.move_to(offset, shift);
            self.dragging = true;
        }
        true
    }
}

impl Selection {
    pub(super) fn text_tool(&self) -> Option<Tool> {
        let current = self
            .typing
            .as_ref()
            .map(|edit| edit.index)
            .or_else(|| self.selection_index());
        let tool = current.map_or(self.tool, |i| self.scene.marks[i].tool);
        matches!(tool, Tool::Text | Tool::Balloon).then_some(tool)
    }

    pub(super) fn style_label(&mut self, cx: &mut Cx) {
        let current = self
            .typing
            .as_ref()
            .map(|edit| edit.index)
            .or_else(|| self.selection_index());
        if let Some(i) = current {
            let m = &mut self.scene.marks[i];
            if m.style == self.text_style && m.color == self.color {
                return;
            }
            if let Some(edit) = &mut self.typing {
                edit.record(m.clone());
            } else {
                self.history.record(Change::Replace(i, m.clone()));
            }
            m.style = self.text_style;
            m.color = self.color;
            self.refresh(cx);
        } else {
            cx.notify();
        }
    }

    pub(super) fn adjust_text(&mut self, delta: i8, cx: &mut Cx) {
        if delta == 0 {
            self.text_style.backdrop = match self.text_style.backdrop {
                TextBackdrop::Plain => TextBackdrop::Panel,
                TextBackdrop::Panel => TextBackdrop::Outline,
                TextBackdrop::Outline => TextBackdrop::Plain,
            };
        } else {
            self.text_style.size = self
                .text_style
                .size
                .saturating_add_signed(delta)
                .clamp(10, 96);
        }
        self.style_label(cx);
    }

    pub(super) fn text_controls(&self, cx: &Cx, tool: Tool) -> Div {
        let control = |name: &'static str, caption: &'static str, delta: i8| {
            div()
                .id(name)
                .aria_label(name)
                .tooltip(move |w, cx| Tooltip::new(name).build(w, cx))
                .flex()
                .items_center()
                .justify_center()
                .rounded_md()
                .h(px(28.))
                .min_w(px(26.))
                .px_1()
                .when(delta == 0, |x| x.text_size(px(12.)).bg(rgb(0x2d303a)))
                .cursor_pointer()
                .hover(|b| b.bg(rgb(0x42454e)))
                .active(|b| b.opacity(0.7))
                .on_click(cx.listener(move |s, _, _, cx| s.adjust_text(delta, cx)))
                .child(caption)
        };
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(px(2.))
            .text_color(rgb(0xe8ecf1))
            .child(control(tr!("Smaller text", "Уменьшить шрифт"), "−", -2))
            .child(
                div()
                    .text_size(px(12.))
                    .child(format!("{} px", self.text_style.size)),
            )
            .child(control(tr!("Larger text", "Увеличить шрифт"), "+", 2))
            .when(tool == Tool::Text, |row| {
                row.child(control(
                    tr!(
                        "Cycle plain text, contrast background and outline",
                        "Без фона, контрастный фон или обводка"
                    ),
                    match self.text_style.backdrop {
                        TextBackdrop::Plain => tr!("Plain", "Без фона"),
                        TextBackdrop::Panel => tr!("Fill", "Фон"),
                        TextBackdrop::Outline => tr!("Outline", "Обводка"),
                    },
                    0,
                ))
            })
    }

    pub(super) fn start_text(&mut self, i: usize, new: bool, at: Option<Pt>) {
        let m = &self.scene.marks[i];
        self.text_style = m.style;
        self.color = m.color;
        let offset = at.map_or(m.text.len(), |p| self.scene.label_layout(m).nearest(p));
        self.typing = Some(Edit::new(i, (!new).then(|| m.clone()), offset));
        self.hint = tr!(
            "Drag to select · Shift+Enter for a new line · Enter to apply · Esc to cancel",
            "Тяните для выделения · Shift+Enter — перенос · Enter — готово · Esc — отмена"
        )
        .into();
    }

    pub(super) fn end_text(&mut self, cancel: bool, cx: &mut Cx) {
        let Some(edit) = self.typing.take() else {
            return;
        };
        let i = edit.index;
        let m = &mut self.scene.marks[i];
        self.tool = Tool::Move;
        self.hint.clear();
        self.selected = Some(i);
        if let Some(old) = edit.original {
            if cancel || m.text.is_empty() {
                *m = old;
                self.text_style = m.style;
                self.color = m.color;
            } else if m.text != old.text || m.style != old.style || m.color != old.color {
                self.history.record(Change::Replace(i, old));
            }
        } else if cancel || m.text.is_empty() {
            self.history.cancel_add(&mut self.scene.marks);
            self.selected = None;
        }
        self.refresh(cx);
    }

    pub(super) fn text_down(&mut self, p: Pt, e: &MouseDownEvent, cx: &mut Cx) -> bool {
        if let Some(edit) = &mut self.typing
            && edit.point(&self.scene, p, e.modifiers.shift, e.click_count)
        {
            cx.notify();
            return true;
        }
        false
    }

    pub(super) fn text_drag(&mut self, p: Pt, release: bool, cx: &mut Cx) -> bool {
        if let Some(edit) = &mut self.typing
            && edit.dragging
        {
            let offset = self
                .scene
                .label_layout(&self.scene.marks[edit.index])
                .nearest(p);
            edit.dragging = !release;
            if offset != edit.head() {
                edit.cursor.move_to(offset, true);
                cx.notify();
            }
            return true;
        }
        false
    }

    pub(super) fn undo_text(&mut self, redo: bool, cx: &mut Cx) {
        if let Some(edit) = &mut self.typing {
            let m = &mut self.scene.marks[edit.index];
            if edit.restore(m, redo) {
                self.text_style = m.style;
                self.color = m.color;
                self.refresh(cx);
            }
        }
    }

    pub(super) fn text_key(&mut self, e: &KeyDownEvent, cx: &mut Cx) {
        let k = &e.keystroke;
        let key = k.key.as_str();
        let mods = k.modifiers;
        if key == "escape" || (key == "enter" && !mods.shift) {
            self.end_text(key == "escape", cx);
            return;
        }
        let Some(edit) = &mut self.typing else {
            return;
        };
        let i = edit.index;
        let selected = edit.range();
        let m = &self.scene.marks[i];
        match key {
            "a" if mods.control => {
                edit.cursor = Cursor::at(0);
                edit.cursor.move_to(m.text.len(), true);
                cx.notify();
                return;
            }
            "left" | "right" | "up" | "down" | "home" | "end" => {
                edit.cursor.navigate(&self.scene, m, key, mods);
                cx.notify();
                return;
            }
            "c" | "x" if mods.control => {
                if selected.is_empty() {
                    return;
                }
                cx.write_to_clipboard(ClipboardItem::new_string(
                    m.text[selected.clone()].to_owned(),
                ));
                if key == "c" {
                    return;
                }
            }
            _ => {}
        }
        let mark = &mut self.scene.marks[i];
        let changed = match key {
            "x" if mods.control => edit.replace(mark, selected, ""),
            "v" if mods.control => cx
                .read_from_clipboard()
                .and_then(|item| item.text())
                .is_some_and(|s| !s.is_empty() && edit.replace(mark, selected, &s)),
            "backspace" | "delete" => edit.delete(mark, key == "delete", mods.control),
            "enter" => edit.replace(mark, selected, "\n"),
            "space" => edit.replace(mark, selected, " "),
            _ if !mods.control && !mods.platform => k
                .key_char
                .as_ref()
                .is_some_and(|s| !s.is_empty() && edit.replace(mark, selected, s)),
            _ => false,
        };
        if changed {
            self.refresh(cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Cursor, Edit, Mark, Modifiers, Scene, Tool, interaction};

    fn scene(tool: Tool, text: &str) -> Scene {
        let mut scene = crate::region::tests::selection();
        scene.crop.points = vec![(0, 0), (100, 80)];
        scene.marks.push(Mark {
            tool,
            text: text.into(),
            points: vec![(14, 12); 2],
            ..scene.crop.clone()
        });
        scene
    }

    #[test]
    fn middle_edits_preserve_unicode_clusters_and_restore_the_selection() {
        let mut s = scene(Tool::Text, "Аe\u{301}👩‍💻🇷🇺Я");
        let m = &mut s.marks[0];
        let before = m.text.clone();
        let mut edit = Edit::new(0, None, "А".len());
        assert!(edit.delete(m, true, false));
        assert_eq!(m.text, "А👩‍💻🇷🇺Я");
        let after = edit.cursor.adjacent(&m.text, true, false);
        edit.cursor.move_to(after, false);
        assert!(edit.delete(m, false, false));
        assert_eq!(m.text, "А🇷🇺Я");
        let after = edit.cursor.adjacent(&m.text, true, false);
        edit.cursor.move_to(after, true);
        assert_eq!(&m.text[edit.range()], "🇷🇺");
        assert!(edit.replace(m, edit.range(), "БВ"));
        assert_eq!(m.text, "АБВЯ");
        assert!(edit.restore(m, false));
        assert_eq!(&m.text[edit.range()], "🇷🇺");
        assert!(edit.restore(m, true));
        assert_eq!(m.text, "АБВЯ");
        for _ in 0..3 {
            assert!(edit.restore(m, false));
        }
        assert_eq!(m.text, before);
        assert!(edit.replace(m, edit.range(), "!"));
        assert!(!edit.restore(m, true));
    }

    #[test]
    fn home_end_vertical_navigation_and_shift_track_visual_lines() {
        let s = scene(Tool::Text, "abc\nx\nabc\n");
        let m = &s.marks[0];
        let mut cursor = Cursor::at(2);
        let mut mods = Modifiers::default();
        cursor.navigate(&s, m, "down", mods);
        assert_eq!(cursor.head, 5);
        cursor.navigate(&s, m, "down", mods);
        assert_eq!(cursor.head, 8);
        cursor.navigate(&s, m, "home", mods);
        assert_eq!(cursor.head, 6);
        mods.shift = true;
        cursor.navigate(&s, m, "end", mods);
        assert_eq!(&m.text[cursor.range()], "abc");
        mods.control = true;
        cursor.navigate(&s, m, "end", mods);
        assert_eq!(&m.text[cursor.range()], "abc\n");
        cursor.navigate(&s, m, "home", mods);
        assert_eq!(&m.text[cursor.range()], "abc\nx\n");
        let layout = s.label_layout(m);
        assert_eq!(layout.bounds.h, layout.line_height * 4);
        assert_eq!(layout.selection(cursor.range()).len(), 2);
        for i in 0..=m.text.len() {
            assert_eq!(layout.nearest(layout.caret(i)), i);
        }
    }

    #[test]
    fn pointer_and_word_selection_use_the_balloon_text_origin() {
        let s = scene(Tool::Balloon, "One два");
        let m = &s.marks[0];
        let layout = s.label_layout(m);
        let mut e = Edit::new(0, None, 0);
        assert!(!e.point(&s, (-100, -100), false, 1));
        assert!(e.point(&s, layout.caret(1), false, 2));
        assert_eq!(&m.text[e.range()], "One");
        e.cursor.navigate(
            &s,
            m,
            "right",
            Modifiers {
                control: true,
                ..Default::default()
            },
        );
        assert_eq!(e.head(), 4);
        assert!(e.point(&s, layout.caret(m.text.len()), true, 1));
        assert_eq!(&m.text[e.range()], "два");
    }

    #[test]
    fn paste_budget_keeps_the_suffix_and_never_inserts_half_a_cluster() {
        let mut label = "x".repeat(1024);
        assert_eq!(interaction::insert_text(&mut label, 0..3, "🇷🇺"), None);
        assert_eq!(label.len(), 1024);
        assert_eq!(interaction::insert_text(&mut label, 1..6, "💡xy"), Some(6));
        assert!(label.starts_with("x💡xx") && label.ends_with('x'));
        let mut lines = "\n".repeat(15);
        lines.push_str("tail");
        assert_eq!(interaction::insert_text(&mut lines, 0..0, "a\nb"), Some(1));
        assert!(lines.starts_with("a\n") && lines.ends_with("tail"));
        assert_eq!(lines.matches('\n').count(), 15);
    }
}
