mod bitmap;
use super::*;
pub(super) use bitmap::rasterize;
use emojis::{Emoji, Group, SkinTone};

const COLS: usize = 8;
const PAGE: usize = COLS * 4;
const TONES: [SkinTone; 6] = [
    SkinTone::Default,
    SkinTone::Light,
    SkinTone::MediumLight,
    SkinTone::Medium,
    SkinTone::MediumDark,
    SkinTone::Dark,
];
const GROUPS: [&str; 9] = ["😀", "👍", "🌿", "🍎", "🚀", "🎯", "💡", "✅", "🏁"];

fn group_name(i: usize) -> &'static str {
    [
        tr!("Faces", "Эмоции"),
        tr!("People", "Люди"),
        tr!("Nature", "Природа"),
        tr!("Food", "Еда"),
        tr!("Travel", "Путешествия"),
        tr!("Activities", "Занятия"),
        tr!("Objects", "Предметы"),
        tr!("Symbols", "Символы"),
        tr!("Flags", "Флаги"),
    ][i]
}

pub(super) struct Picker {
    target: Placement,
    group: usize,
    tone: usize,
    query: String,
    items: Vec<&'static Emoji>,
    index: usize,
}

impl Picker {
    fn new(target: Placement) -> Self {
        let mut picker = Self {
            target,
            group: 0,
            tone: 0,
            query: String::new(),
            items: Vec::new(),
            index: 0,
        };
        picker.filter();
        picker
    }
    fn filter(&mut self) {
        self.index = 0;
        self.items.clear();
        let q = self.query.trim().trim_matches(':').to_lowercase();
        if let Some(exact) = emojis::get(&q) {
            self.items.push(exact);
            return;
        }
        let group = Group::iter().nth(self.group);
        self.items.extend(
            emojis::iter()
                .filter(|e| {
                    if q.is_empty() {
                        Some(e.group()) == group
                    } else {
                        e.name().to_ascii_lowercase().contains(&q)
                            || e.shortcodes().any(|s| s.contains(&q))
                    }
                })
                .map(|e| e.with_skin_tone(TONES[self.tone]).unwrap_or(e)),
        );
    }
    fn category(&mut self, group: usize) {
        self.group = group;
        self.query.clear();
        self.filter()
    }
    fn step(&mut self, by: isize) {
        self.index = self
            .index
            .saturating_add_signed(by)
            .min(self.items.len().saturating_sub(1))
    }
    fn page(&mut self, next: bool) {
        let current = self.index / PAGE;
        let last = self.items.len().saturating_sub(1) / PAGE;
        self.index = PAGE
            * if next {
                (current + 1).min(last)
            } else {
                current.saturating_sub(1)
            };
    }
    fn change_tone(&mut self) {
        let index = self.index;
        self.tone = (self.tone + 1) % TONES.len();
        self.filter();
        self.step(index as isize);
    }
}

impl Selection {
    pub(super) fn pick_emoji(&mut self, target: Placement, cx: &mut Cx) {
        if self.valid_picture_target(target, cx) {
            self.emoji = Some(Picker::new(target));
            self.hint.clear();
            cx.notify();
        }
    }

    fn put_emoji(&mut self, item: &'static Emoji, cx: &mut Cx) {
        let Some(p) = self.emoji.take() else { return };
        self.insert_pixels(p.target, pictures::PixelsSource::Emoji(item.as_str()), cx);
    }

    pub(super) fn emoji_key(&mut self, e: &KeyDownEvent, cx: &mut Cx) {
        let Some(p) = self.emoji.as_mut() else { return };
        let k = &e.keystroke;
        match k.key.as_str() {
            "escape" => self.emoji = None,
            "left" => p.step(-1),
            "right" => p.step(1),
            "up" => p.step(-(COLS as isize)),
            "down" => p.step(COLS as isize),
            "pageup" => p.page(false),
            "pagedown" => p.page(true),
            "home" => p.index = 0,
            "end" => p.index = p.items.len().saturating_sub(1),
            "tab" => p.category(
                (p.group
                    + if k.modifiers.shift {
                        GROUPS.len() - 1
                    } else {
                        1
                    })
                    % GROUPS.len(),
            ),
            "enter" if !e.is_held => {
                if let Some(&item) = p.items.get(p.index) {
                    self.put_emoji(item, cx)
                }
            }
            "backspace" => {
                p.query.pop();
                p.filter()
            }
            "delete" => {
                p.query.clear();
                p.filter()
            }
            "v" if k.modifiers.control => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text())
                    && text.len() <= 96
                    && !text.chars().any(char::is_control)
                {
                    p.query = text;
                    p.filter()
                }
            }
            "space" if !p.query.is_empty() && p.query.len() < 96 => {
                p.query.push(' ');
                p.filter()
            }
            _ if !k.modifiers.control && !k.modifiers.platform && !k.modifiers.alt => {
                if let Some(s) = k
                    .key_char
                    .as_deref()
                    .filter(|s| p.query.len() + s.len() <= 96 && !s.chars().any(char::is_control))
                {
                    p.query.push_str(s);
                    p.filter()
                }
            }
            _ => (),
        }
        cx.notify();
    }

    pub(super) fn emoji_view(&self, p: &Picker, cx: &Cx, scale: f32) -> Div {
        let m = self.monitor;
        let width = (m.w as f32 / scale - 16.).clamp(200., 378.);
        let cell = ((width - 24.) / COLS as f32).floor();
        let index = p.index / PAGE;
        let pages = p.items.len().div_ceil(PAGE).max(1);
        let mut tabs = div().flex().items_center();
        let item = |glyph: &'static str,
                    label: &'static str,
                    id: &'static str,
                    i: usize,
                    side: f32,
                    active: bool| {
            div()
                .id((id, i))
                .aria_label(label)
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_center()
                .size(px(side))
                .rounded_md()
                .font_family("Segoe UI Emoji")
                .text_size(px(side * 0.57))
                .child(glyph)
                .when(active, |b| {
                    b.bg(rgb(0x56391e)).border_1().border_color(rgb(0xff9239))
                })
                .hover(|b| b.bg(rgb(0x383c45)))
                .active(|b| b.opacity(0.7))
                .tooltip(move |w, cx| Tooltip::new(label).build(w, cx))
        };
        for (i, glyph) in GROUPS.into_iter().enumerate() {
            tabs = tabs.child(
                item(
                    glyph,
                    group_name(i),
                    "emoji-group",
                    i,
                    (width - 24.) / 10.,
                    i == p.group && p.query.is_empty(),
                )
                .on_click(cx.listener(move |s, _, _, cx| {
                    if let Some(p) = s.emoji.as_mut() {
                        p.category(i);
                        cx.notify()
                    }
                })),
            );
        }
        let hand = ["👋", "👋🏻", "👋🏼", "👋🏽", "👋🏾", "👋🏿"][p.tone];
        tabs = tabs.child(
            item(
                hand,
                tr!("Change skin tone", "Сменить оттенок кожи"),
                "emoji-tone",
                0,
                (width - 24.) / 10.,
                false,
            )
            .on_click(cx.listener(|s, _, _, cx| {
                if let Some(p) = s.emoji.as_mut() {
                    p.change_tone();
                    cx.notify()
                }
            })),
        );
        let mut grid = div()
            .flex()
            .flex_wrap()
            .min_h(px(cell * 4.))
            .items_start()
            .content_start();
        for (i, &e) in p.items.iter().enumerate().skip(index * PAGE).take(PAGE) {
            grid = grid.child(
                item(e.as_str(), e.name(), "emoji-option", i, cell, i == p.index)
                    .on_click(cx.listener(move |s, _, _, cx| s.put_emoji(e, cx))),
            );
        }
        if p.items.is_empty() {
            grid = grid.child(div().p_3().text_size(px(13.)).child(tr!(
                "No match. Press Delete to clear the search.",
                "Ничего не найдено. Delete очистит поиск."
            )))
        }
        let mut footer = div().flex().items_center().gap_1().child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .child(p.items.get(p.index).map_or("", |e| e.name())),
        );
        for next in [false, true] {
            if next {
                footer = footer.child(format!("{} / {}", index + 1, pages))
            }
            footer = footer.child(button(
                cx,
                if next {
                    tr!("Next · Page Down", "Далее · Page Down")
                } else {
                    tr!("Previous · Page Up", "Назад · Page Up")
                },
                if next {
                    I::ChevronRight
                } else {
                    I::ChevronLeft
                },
                false,
                move |s, _, _| {
                    if let Some(p) = s.emoji.as_mut() {
                        p.page(next)
                    }
                },
            ));
        }
        let header = div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tr!("Emoji", "Эмодзи")),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .rounded_md()
                    .bg(rgb(0x27292f))
                    .px_2()
                    .py_1()
                    .truncate()
                    .when(p.query.is_empty(), |b| {
                        b.text_color(rgb(0xc3c6cd)).child(tr!(
                            "Type a name or paste an emoji",
                            "Имя на английском или Ctrl+V"
                        ))
                    })
                    .when(!p.query.is_empty(), |b| b.child(p.query.clone())),
            )
            .child(button(
                cx,
                tr!("Close · Esc", "Закрыть · Esc"),
                I::X,
                false,
                |s, _, _| s.emoji = None,
            ));
        let panel = div()
            .id("emoji-panel")
            .occlude()
            .flex()
            .flex_col()
            .gap_2()
            .w(px(width))
            .max_h(px((m.h as f32 / scale - 16.).max(60.)))
            .overflow_y_scroll()
            .rounded_lg()
            .bg(rgb(0x15161a))
            .text_color(rgb(0xeceef2))
            .text_size(px(13.))
            .border_1()
            .border_color(rgb(0x42454e))
            .p(px(10.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(header.flex_shrink_0())
            .child(tabs.flex_shrink_0())
            .child(grid.flex_shrink_0())
            .child(footer.flex_shrink_0());
        div()
            .absolute()
            .size_full()
            .occlude()
            .bg(rgba(0x00000055))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, _, _, cx| {
                    s.emoji = None;
                    cx.notify()
                }),
            )
            .child(
                div()
                    .absolute()
                    .left(px((m.x - self.desktop.x) as f32 / scale))
                    .top(px((m.y - self.desktop.y) as f32 / scale))
                    .w(px(m.w as f32 / scale))
                    .h(px(m.h as f32 / scale))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(panel),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{PAGE, Picker, Placement};
    #[test]
    fn search_across_groups_and_keep_tones_and_pages_in_range() {
        let mut p = Picker::new(Placement::Center);
        assert!(p.items.len() > PAGE);
        p.page(true);
        assert_eq!(p.index, PAGE);
        p.step(5000);
        assert_eq!(p.index + 1, p.items.len());
        p.query = ":rocket:".into();
        p.filter();
        assert_eq!(p.items[0].as_str(), "🚀");
        p.query = "👍🏻".into();
        p.filter();
        assert_eq!(p.items.len(), 1);
        assert_eq!(p.items[0].as_str(), "👍🏻");
        p.query = "not-a-name-for-an-emoji".into();
        p.filter();
        p.page(true);
        assert!(p.items.is_empty() && p.index == 0);
        p.category(1);
        p.change_tone();
        assert!(p.items.iter().any(|e| e.as_str() == "👍🏻"));
    }
}
