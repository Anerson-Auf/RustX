use super::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;

const IDS: &[(&str, Tool)] = &[
    ("RegionRectangle", Tool::Crop),
    ("RegionEllipse", Tool::Oval),
    ("RegionFreehand", Tool::Lasso),
    ("Select", Tool::Move),
    ("Rectangle", Tool::Box),
    ("Ellipse", Tool::Ring),
    ("Line", Tool::Line),
    ("Arrow", Tool::Arrow),
    ("Freehand", Tool::Pen),
    ("Text", Tool::Text),
    ("SpeechBalloon", Tool::Balloon),
    ("Step", Tool::Step),
    ("Clone", Tool::Clone(None)),
    ("Cursor", Tool::Pointer),
    ("Image", Tool::Picture),
    ("Emoji", Tool::Emoji),
    ("Highlight", Tool::Highlight),
    ("SmartEraser", Tool::Erase),
    ("Blur", Tool::Blur),
    ("Pixelate", Tool::Pixel),
    ("Magnify", Tool::Zoom),
    ("Spotlight", Tool::Spot),
];

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum Key {
    Letter(u8, bool),
    Pad(u8),
    Tab,
}

impl Key {
    fn parse(value: &str) -> Option<Self> {
        if value.len() > 32 {
            return None;
        }
        let v = value.trim().to_ascii_lowercase();
        if v == "tab" {
            return Some(Self::Tab);
        }
        if let Some(n) = v.strip_prefix("numpad") {
            return n.parse::<u8>().ok().filter(|n| *n < 10).map(Self::Pad);
        }
        let letter = v.strip_prefix("shift+").unwrap_or(&v).trim();
        if let [b'a'..=b'z'] = letter.as_bytes() {
            return Some(Self::Letter(letter.as_bytes()[0], v.starts_with("shift+")));
        }
        None
    }
    fn event(k: &Keystroke) -> Option<Self> {
        let mods = k.modifiers;
        if mods.control || mods.alt || mods.platform {
            return None;
        }
        match k.key.as_bytes() {
            b"tab" if !mods.shift => Some(Self::Tab),
            [c @ b'a'..=b'z'] => Some(Self::Letter(*c, mods.shift)),
            [c @ b'0'..=b'9'] if !mods.shift => {
                use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_NUMPAD0};
                let digit = *c - b'0';
                // GPUI reports both digit rows as the same key on Windows.
                (unsafe { GetKeyState(i32::from(VK_NUMPAD0) + i32::from(digit)) } < 0)
                    .then_some(Self::Pad(digit))
            }
            _ => None,
        }
    }
    fn label(self) -> String {
        match self {
            Self::Tab => "Tab".into(),
            Self::Pad(n) => format!("NumPad{n}"),
            Self::Letter(c, shift) => format!(
                "{}{}",
                if shift { "Shift+" } else { "" },
                c.to_ascii_uppercase() as char
            ),
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Item {
    tool: Tool,
    visible: bool,
    separator: Option<(u8, bool)>,
    keys: [Option<Key>; 2],
}

#[derive(Default, Serialize, Deserialize)]
pub struct ToolLayout(Vec<Item>);

impl ToolLayout {
    pub fn import(options: &Value, skipped: &mut usize) -> Option<Arc<Self>> {
        let items = options.get("ToolbarItems")?;
        let Some(items) = items.as_array() else {
            *skipped += 1;
            return None;
        };
        let mut layout = Self::default();
        for entry in items.iter().take(64) {
            let id = entry["Id"].as_str().unwrap_or_default().trim();
            let Some(&(_, tool)) = IDS.iter().find(|(name, _)| name.eq_ignore_ascii_case(id))
            else {
                *skipped += 1;
                continue;
            };
            if layout.item(tool).is_some() {
                *skipped += 1;
                continue;
            }
            let separator = (entry["BeginGroup"] == true).then(|| {
                (
                    entry["SpacerWidth"].as_u64().unwrap_or_default().min(24) as u8,
                    entry["HideSpacerLine"] != true,
                )
            });
            let mut keys = [None; 2];
            for (i, field) in ["Hotkey", "SecondaryHotkey"].into_iter().enumerate() {
                let Some(raw) = entry[field]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                else {
                    continue;
                };
                let Some(key) = Key::parse(raw) else {
                    *skipped += 1;
                    continue;
                };
                if keys.contains(&Some(key)) || layout.binding(key).is_some() {
                    *skipped += 1;
                    continue;
                }
                keys[i] = Some(key);
            }
            layout.0.push(Item {
                tool,
                separator,
                keys,
                visible: entry["IsVisible"] != false,
            });
        }
        *skipped += items.len().saturating_sub(64);
        if !items.is_empty() && layout.0.is_empty() {
            return None;
        }
        Some(Arc::new(layout))
    }
    fn item(&self, t: Tool) -> Option<&Item> {
        self.0.iter().find(|i| i.tool == t)
    }
    fn binding(&self, key: Key) -> Option<Tool> {
        self.0
            .iter()
            .find(|i| i.keys.contains(&Some(key)))
            .map(|i| i.tool)
    }
    pub fn has_keys(&self) -> bool {
        self.0.iter().any(|i| i.keys.iter().any(Option::is_some))
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    fn order(&self, tool: Tool) -> usize {
        self.0
            .iter()
            .position(|i| i.tool == tool)
            .unwrap_or(usize::MAX)
    }
}

impl Guides {
    pub(super) fn saved_screen(&self, desktop: Rect) -> Option<Rect> {
        let p = self
            .toolbar_position
            .filter(|p| *p != (0, 0) && self.use_position != Some(false))?;
        let screen = native::monitor_at(p);
        valid_screen(p, screen, desktop).then_some(screen)
    }

    pub fn tool_size(self) -> i32 {
        self.button_size.unwrap_or(32).clamp(16, 96)
    }
}

fn valid_screen((x, y): Pt, m: Rect, d: Rect) -> bool {
    m.x >= d.x
        && m.y >= d.y
        && m.x + m.w <= d.x + d.w
        && m.y + m.h <= d.y + d.h
        && (m.x..m.x + m.w).contains(&x)
        && (m.y..m.y + m.h).contains(&y)
}

// Keep the anchor in physical desktop pixels until the overlay's DPI is known.
// Near a side edge, wrap the strips before moving the anchor.
pub(super) fn floating_bounds(
    (x, y): Pt,
    screen: Rect,
    desktop: Rect,
    scale: f32,
) -> (Point<Pixels>, Pixels, Pixels) {
    let width = screen.w as f32 / scale;
    let height = screen.h as f32 / scale;
    let pad = 8.;
    let min_half = (width / 2.).min(280.);
    let center = ((x - screen.x) as f32 / scale).clamp(min_half, width - min_half);
    let top = ((y - screen.y) as f32 / scale).clamp(0., (height - 220.).max(0.));
    let at = point(
        px((screen.x - desktop.x) as f32 / scale + center),
        px((screen.y - desktop.y) as f32 / scale + top),
    );
    (
        at,
        px((center.min(width - center) * 2. - pad * 2.).max(60.)),
        px((height - top - pad).max(60.)),
    )
}

impl Selection {
    pub(super) fn imported_tools(&self) -> Option<&ToolLayout> {
        self.tool_layout.as_deref().filter(|layout| {
            !self.file && !layout.is_empty() && self.guides.use_layout != Some(false)
        })
    }
    fn bindings(&self) -> Option<&ToolLayout> {
        self.imported_tools()
            .filter(|_| self.guides.tool_keys == Some(true))
    }
    pub(super) fn toolbar_key(&mut self, e: &KeyDownEvent, cx: &mut Cx) -> bool {
        let k = &e.keystroke;
        if self.file || k.modifiers.alt || k.modifiers.control || k.modifiers.platform {
            return false;
        }
        if k.key == "f5" && !k.modifiers.shift {
            if !e.is_held {
                self.all_tools = !self.all_tools;
                self.hint = if self.all_tools {
                    tr!(
                        "All tools · F5 to restore",
                        "Все инструменты · F5 для возврата"
                    )
                    .into()
                } else {
                    String::new()
                };
                cx.notify()
            }
            return true;
        }
        if k.key == "f6"
            && !k.modifiers.shift
            && self.imported_tools().is_some_and(ToolLayout::has_keys)
        {
            if !e.is_held {
                let use_keys = self.guides.tool_keys != Some(true);
                self.guides.tool_keys = Some(use_keys);
                self.hint = if use_keys {
                    tr!(
                        "ShareX tool keys · F6 to switch",
                        "Клавиши ShareX · F6 для смены"
                    )
                } else {
                    tr!(
                        "RustX tool keys · F6 to switch",
                        "Клавиши RustX · F6 для смены"
                    )
                }
                .into();
                cx.notify()
            }
            return true;
        }
        let Some(tool) = self.bindings().and_then(|l| l.binding(Key::event(k)?)) else {
            return false;
        };
        self.select_tool(tool);
        cx.notify();
        true
    }
    pub(super) fn select_tool(&mut self, tool: Tool) {
        if self.drag.is_some() {
            return;
        }
        self.selected = None;
        self.hint.clear();
        if self.patching() && tool.selects() {
            self.patch_shape = tool;
            return;
        }
        if !self.patching() {
            self.patch_shape = Tool::Crop;
        }
        self.tool = tool;
        if tool == Tool::Move {
            self.hint = tr!(
                "Click an object · Alt+click to select underneath",
                "Выберите объект · Alt+клик для выбора под ним"
            )
            .into();
        }
    }
    pub(super) fn move_label(&self) -> &'static str {
        if self
            .bindings()
            .is_some_and(|l| l.binding(Key::Letter(b'h', false)).is_some())
        {
            tr!(
                "Move toolbar · Ctrl+H to hide",
                "Перенести панель · Ctrl+H для скрытия"
            )
        } else {
            tr!(
                "Move toolbar · H   Hide · Ctrl+H",
                "Перенести панель · H   Скрыть · Ctrl+H"
            )
        }
    }

    pub(super) fn action_label(&self, name: &'static str) -> SharedString {
        if let Some(layout) = self.bindings()
            && let Some((title, shortcut)) = name.split_once(" · ")
            && Key::parse(shortcut).is_some_and(|key| layout.binding(key).is_some())
        {
            return title.into();
        }
        name.into()
    }
    fn tool_label(&self, tool: Tool, name: &'static str) -> SharedString {
        if let Some(item) = self.bindings().and_then(|layout| layout.item(tool))
            && item.keys.iter().any(Option::is_some)
        {
            let mut title = name.split(" · ").next().unwrap_or(name).to_owned();
            for key in item.keys.iter().flatten() {
                title.push_str(" · ");
                title.push_str(&key.label());
            }
            return title.into();
        }
        self.action_label(name)
    }
}

impl ToolLayout {
    fn catalog() -> [(Tool, &'static str, I); 30] {
        use Tool::*;
        [
            (Move, tr!("Move · M", "Перемещение · M"), I::Move),
            (
                Pan,
                tr!("Pan · J · 0 to reset zoom", "Сдвиг · J · 0 для сброса"),
                I::Hand,
            ),
            (Crop, tr!("Region · Tab", "Выделение · Tab"), I::Crop),
            (Oval, tr!("Ellipse · E", "Эллипс · E"), I::Circle),
            (
                Rounded,
                tr!("Rounded region · U", "Скруглённая область · U"),
                I::Radius,
            ),
            (Lasso, tr!("Lasso · L", "Лассо · L"), I::Lasso),
            (
                Polygon,
                tr!("Polygon · Shift+L", "Многоугольник · Shift+L"),
                I::Pentagon,
            ),
            (
                Box,
                tr!("Rectangle · R", "Рамка · R"),
                I::RectangleHorizontal,
            ),
            (Ring, tr!("Outline ellipse", "Обвести"), I::Circle),
            (Pen, tr!("Pen · F", "Перо · F"), I::Pen),
            (Line, tr!("Line", "Линия"), I::Minus),
            (Arrow, tr!("Arrow · A", "Стрелка · A"), I::ArrowUpRight),
            (Text, tr!("Text · T", "Текст · T"), I::Type),
            (
                Balloon,
                tr!("Speech balloon · Shift+T", "Выноска · Shift+T"),
                I::MessageSquare,
            ),
            (
                Pointer,
                tr!("Cursor · K", "Указатель · K"),
                I::MousePointer2,
            ),
            (Step, tr!("Step · N", "Нумерация · N"), I::Plus),
            (
                Picture,
                tr!("Place image · Shift+I", "Разместить изображение · Shift+I"),
                I::ImagePlus,
            ),
            (Highlight, tr!("Highlight", "Маркер"), I::Highlighter),
            (
                Emoji,
                tr!("Emoji · Shift+E", "Эмодзи · Shift+E"),
                I::Sticker,
            ),
            (Hide, tr!("Redact", "Закрыть данные"), I::EyeOff),
            (Blur, tr!("Blur · B", "Размыть · B"), I::Paintbrush),
            (Pixel, tr!("Pixelate", "Пиксели"), I::Grid2x2),
            (Zoom, tr!("Magnify", "Лупа"), I::ZoomIn),
            (Spot, tr!("Spotlight", "Подсветить"), I::Focus),
            (
                Lift(None),
                tr!(
                    "Cut and resize a piece · X",
                    "Вырезать и растянуть фрагмент · X"
                ),
                I::Scissors,
            ),
            (
                Clone(None),
                tr!(
                    "Copy and resize a piece · Shift+X",
                    "Скопировать и растянуть фрагмент · Shift+X"
                ),
                I::Copy,
            ),
            (Cut, tr!("Clear pixels", "Очистить фрагмент"), I::Trash),
            (
                Erase,
                tr!("Smart eraser · W", "Умный ластик · W"),
                I::Eraser,
            ),
            (Pick, tr!("Copy color", "Цвет в буфер"), I::Pipette),
            (Ruler, tr!("Ruler · D", "Линейка · D"), I::Ruler),
        ]
    }

    pub fn editable(&self) -> Self {
        let mut catalog = Self::catalog();
        catalog.sort_by_key(|(tool, ..)| self.order(*tool));
        Self(
            catalog
                .into_iter()
                .map(|(tool, ..)| {
                    self.item(tool).cloned().unwrap_or(Item {
                        tool,
                        visible: true,
                        separator: None,
                        keys: [None; 2],
                    })
                })
                .collect(),
        )
    }

    pub fn buttons(&self) -> impl Iterator<Item = (&'static str, I, bool, bool)> + '_ {
        let catalog = Self::catalog();
        self.0.iter().filter_map(move |item| {
            let (_, name, icon) = catalog.iter().find(|(t, ..)| *t == item.tool)?;
            Some((
                name.split(" · ").next().unwrap_or(name),
                *icon,
                item.visible,
                item.separator.is_some(),
            ))
        })
    }

    pub fn shortcuts(&self, index: usize) -> String {
        self.0[index]
            .keys
            .iter()
            .flatten()
            .map(|k| k.label())
            .collect::<Vec<_>>()
            .join(" / ")
    }

    pub fn swap(&mut self, from: usize, to: usize) {
        self.0.swap(from, to);
    }

    pub fn toggle_visible(&mut self, index: usize) {
        let item = &mut self.0[index];
        item.visible = !item.visible;
    }

    pub fn toggle_group(&mut self, index: usize) {
        let item = &mut self.0[index];
        item.separator = item.separator.is_none().then_some((4, true));
    }
}

impl Selection {
    pub(super) fn patch_commands(&self, mut row: Div, cx: &Cx) -> Div {
        for (tool, name, caption, icon) in [
            (
                Tool::Clone(None),
                tr!(
                    "Copy and resize a piece · Shift+X",
                    "Скопировать и растянуть фрагмент · Shift+X"
                ),
                tr!("Copy area", "Копировать"),
                I::Copy,
            ),
            (
                Tool::Lift(None),
                tr!(
                    "Cut and resize a piece · X",
                    "Вырезать и растянуть фрагмент · X"
                ),
                tr!("Cut area", "Вырезать"),
                I::Scissors,
            ),
        ] {
            row = row.child(
                sized_button(
                    cx,
                    self.tool_label(tool, name),
                    icon,
                    self.tool == tool,
                    30.,
                    move |s, _, _| s.select_tool(tool),
                )
                .w_auto()
                .gap_1()
                .px_2()
                .text_size(px(12.))
                .child(caption),
            );
        }
        row.child(div().mx_1().h(px(18.)).w(px(1.)).bg(rgb(0x626674)))
    }

    pub(super) fn patch_hint(&self) -> String {
        if !self.active {
            return tr!(
                "Select the screenshot first, then draw the piece inside it",
                "Сначала выделите область снимка, затем фрагмент внутри неё"
            )
            .into();
        }
        match self.patch_shape {
            Tool::Polygon => tr!(
                "Click vertices · Enter to close · Backspace to remove a vertex",
                "Наметьте вершины · Enter замыкает · Backspace удаляет точку"
            ),
            Tool::Lasso => tr!(
                "Trace an outline, release, then drag the piece",
                "Обведите фрагмент, отпустите кнопку и перетащите его"
            ),
            _ => tr!(
                "Choose a shape, draw it, then drag the piece",
                "Выберите форму, обведите фрагмент и перетащите его"
            ),
        }
        .into()
    }

    fn patch_strip(&self, cx: &Cx, limit: Pixels, size: f32) -> Div {
        use Tool::*;
        let mut strip = self.patch_commands(strip().max_w(limit), cx);
        for (t, name, icon) in [
            (
                Crop,
                tr!("Rectangle · Tab", "Прямоугольник · Tab"),
                I::RectangleHorizontal,
            ),
            (Oval, tr!("Ellipse · E", "Эллипс · E"), I::Circle),
            (
                Rounded,
                tr!("Rounded rectangle · U", "Скруглённая рамка · U"),
                I::Radius,
            ),
            (Lasso, tr!("Lasso · L", "Лассо · L"), I::Lasso),
            (
                Polygon,
                tr!("Polygon · Shift+L", "Многоугольник · Shift+L"),
                I::Pentagon,
            ),
        ] {
            strip = strip.child(sized_button(
                cx,
                self.tool_label(t, name),
                icon,
                self.tool == t || self.patch_shape == t,
                size,
                move |s, _, _| s.select_tool(t),
            ));
        }
        strip.child(sized_button(
            cx,
            tr!("Exit patch mode · Esc", "Выйти из режима фрагмента · Esc").into(),
            I::X,
            false,
            size,
            |s, _, _| {
                s.drag = None;
                s.select_tool(Move);
            },
        ))
    }

    pub(super) fn tool_strip(&self, cx: &Cx, scale: f32, limit: Pixels) -> Div {
        let mut catalog = ToolLayout::catalog();
        let layout = self.imported_tools();
        if let Some(layout) = layout {
            catalog.sort_by_key(|(tool, ..)| layout.order(*tool));
        }
        let size = if !self.file && self.guides.custom_size == Some(true) {
            (self.guides.tool_size() as f32 / scale).clamp(16., 96.)
        } else {
            30.
        };
        if self.patching() {
            return self.patch_strip(cx, limit, size);
        }
        let compact = !self.file && self.guides.compact == Some(true) && !self.all_tools;
        let mut tools = strip().max_w(limit);
        let mut remaining = f32::from(limit) - 12. - size - 2.;
        let mut count = 0;
        let mut more = false;
        for (t, name, icon) in catalog {
            if layout.is_none() && matches!(t, Tool::Clone(_) | Tool::Lift(_)) {
                continue;
            }
            let item = layout.and_then(|l| l.item(t));
            if !self.all_tools && item.is_some_and(|i| !i.visible) {
                more = true;
                continue;
            }
            let separator = item.and_then(|i| i.separator).filter(|_| count > 0);
            let space = separator.map_or(0., |(gap, _)| 6. + gap as f32);
            let required = size + 2. + space;
            if compact && (count >= 10 || (count > 0 && remaining < required)) {
                more = true;
                break;
            }
            if let Some((gap, line)) = separator {
                tools = tools.child(
                    div()
                        .flex_shrink_0()
                        .w(px(1.))
                        .mx(px(1.5 + gap as f32 / 2.))
                        .h(px(size * 0.68))
                        .when(line, |b| b.bg(rgb(0x626674))),
                );
            }
            remaining -= required;
            count += 1;
            let name = self.tool_label(t, name);
            tools = tools.child(sized_button(
                cx,
                name,
                icon,
                self.tool == t,
                size,
                move |s, _, _| s.select_tool(t),
            ));
        }
        if more || self.all_tools {
            let title = if self.all_tools {
                tr!("Restore toolbar · F5", "Вернуть панель · F5")
            } else {
                tr!("Show all tools · F5", "Все инструменты · F5")
            };
            tools = tools.child(sized_button(
                cx,
                title.into(),
                I::Ellipsis,
                self.all_tools,
                size,
                |s, _, _| s.all_tools = !s.all_tools,
            ));
        }
        tools
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn saved_anchor_handles_left_monitor_dpi_missing_monitors_and_explicit_reset() {
        use super::{Guides, Rect, floating_bounds, valid_screen};
        let screen = Rect {
            x: -1920,
            y: -240,
            w: 1920,
            h: 1080,
        };
        let desktop = Rect {
            w: 3840,
            h: 1320,
            ..screen
        };
        let mut g = Guides::from_sharex(&json!({"ToolbarPosition":"-960, -120"}));
        let p = g.toolbar_position.unwrap();
        assert!(valid_screen(p, screen, desktop));
        assert!(!valid_screen((0, 0), screen, desktop));
        assert!(!valid_screen(
            p,
            screen,
            Rect {
                x: 0,
                w: 1920,
                ..desktop
            }
        ));
        let (origin, w, h) = floating_bounds(p, screen, desktop, 1.5);
        assert_eq!((f32::from(origin.x), f32::from(origin.y)), (640., 80.));
        assert!(f32::from(w) <= 1280. && f32::from(h) <= 640.);
        let (origin, w, h) = floating_bounds((-1, 839), screen, desktop, 1.5);
        assert!(f32::from(origin.x + w / 2.) <= 1280. && f32::from(origin.y + h) <= 720.);
        Guides::from_sharex(&json!({"ToolbarPosition":"invalid"})).apply(&mut g);
        assert_eq!(g.toolbar_position, Some(p));
        Guides::from_sharex(&json!({"ToolbarPosition":{"X":0,"Y":0}})).apply(&mut g);
        assert_eq!(g.toolbar_position, Some((0, 0)));
        assert!(g.saved_screen(desktop).is_none());
    }
    use super::{Arc, Key, Keystroke, Tool, ToolLayout, Value};
    use crate::{
        config::{Binding, Config},
        workflow::Workflow,
    };
    use serde_json::json;
    #[test]
    fn editing_preserves_keys_and_hidden_tools_in_the_full_list() {
        let layout = ToolLayout::import(
            &json!({"ToolbarItems":[{"Id":"Blur","Hotkey":"Z"},{"Id":"Select","IsVisible":false}]}),
            &mut 0,
        )
        .unwrap();
        let mut copy = layout.editable();
        copy.toggle_visible(1);
        copy.toggle_group(0);
        copy.swap(0, 1);
        let reopened = copy.editable();
        assert_eq!(reopened.buttons().count(), 30);
        assert_eq!(reopened.shortcuts(1), "Z");
        assert!(reopened.buttons().next().unwrap().2);
        assert!(reopened.buttons().nth(1).unwrap().3);
        assert_eq!(layout.shortcuts(0), "Z");
        assert!(!layout.item(Tool::Move).unwrap().visible);
    }

    #[test]
    fn imports_distinct_region_and_drawing_tools_and_hidden_keys() {
        let mut skipped = 0;
        let layout=ToolLayout::import(&json!({"ToolbarItems":[
            {"Id":"regionellipse","BeginGroup":true,"SpacerWidth":999,"HideSpacerLine":true,"Hotkey":"Shift+E"},
            {"Id":"Ellipse","IsVisible":false,"Hotkey":"E","SecondaryHotkey":"NumPad2"},
            {"Id":"Select","Hotkey":"V"},{"Id":"RegionFreehand"},{"Id":"Freehand"},
            {"Id":"Clone","Hotkey":"Ctrl+S"},{"Id":"Select"},{"Id":"Unknown"},
            {"Id":"Line","Hotkey":"E","SecondaryHotkey":"Tab"},
            {"Id":"Image","Hotkey":"Shift+I","SecondaryHotkey":"NumPad4"},
            {"Id":"Emoji","Hotkey":"J","SecondaryHotkey":"NumPad6"}
        ]}),&mut skipped).unwrap();
        assert_eq!(skipped, 4);
        assert!(layout.item(Tool::Oval).unwrap().separator == Some((24, false)));
        assert!(!layout.item(Tool::Ring).unwrap().visible);
        assert!(layout.order(Tool::Lasso) < layout.order(Tool::Pen));
        assert!(layout.order(Tool::Move) < layout.order(Tool::Box));
        for (key, t) in [
            ("Shift+E", Tool::Oval),
            ("E", Tool::Ring),
            ("NumPad2", Tool::Ring),
            ("Tab", Tool::Line),
            ("V", Tool::Move),
            ("Shift+I", Tool::Picture),
            ("NumPad4", Tool::Picture),
            ("J", Tool::Emoji),
            ("NumPad6", Tool::Emoji),
        ] {
            assert!(layout.binding(Key::parse(key).unwrap()) == Some(t));
        }
        for key in [
            "ctrl-s",
            "ctrl-shift-s",
            "ctrl-v",
            "alt-a",
            "escape",
            "enter",
            "f6",
        ] {
            assert!(Key::event(&Keystroke::parse(key).unwrap()).is_none());
        }
        let stored = serde_json::to_string(&layout).unwrap();
        let restored: ToolLayout = serde_json::from_str(&stored).unwrap();
        assert!(restored.binding(Key::Pad(2)) == Some(Tool::Ring));
        assert_eq!(restored.order(Tool::Oval), 0);
    }
    #[test]
    fn shortcut_overrides_inherit_omitted_fields_and_can_reset_layout() {
        let mut config = Config::default();
        let global = json!({"CaptureSettings":{"RegionCaptureOptions":{
            "ToolbarItems":[{"Id":"Blur","Hotkey":"B"}],"CompactToolbar":true,
            "UseCustomToolbarButtonSize":true,"ToolbarButtonSize":500
        }}});
        Workflow::import(&global, true, &mut 0).apply(&mut config);
        let mut task = json!({"UseDefaultCaptureSettings":false,"CaptureSettings":{"RegionCaptureOptions":{
            "ToolbarItems":[{"Id":"Spotlight","Hotkey":"S"}],"ToolbarButtonSize":0
        }}});
        let snapshot = |task: &Value| {
            config.snapshot(Some(&Binding {
                job: "RectangleRegion".into(),
                keys: String::new(),
                profile: None,
                workflow: Workflow::import(task, false, &mut 0),
            }))
        };
        let local = snapshot(&task);
        assert_eq!(local.guides.compact, Some(true));
        assert_eq!(local.guides.custom_size, Some(true));
        assert_eq!(local.guides.tool_size(), 16);
        assert_eq!(config.guides.tool_size(), 96);
        assert!(
            local
                .tool_layout
                .as_ref()
                .unwrap()
                .item(Tool::Spot)
                .is_some()
        );
        task["CaptureSettings"]["RegionCaptureOptions"]["ToolbarItems"] = json!([]);
        assert!(snapshot(&task).tool_layout.as_ref().unwrap().is_empty());
        task["UseDefaultCaptureSettings"] = json!(true);
        let inherited = snapshot(&task);
        assert!(Arc::ptr_eq(
            inherited.tool_layout.as_ref().unwrap(),
            config.tool_layout.as_ref().unwrap()
        ));
        assert!(
            inherited
                .tool_layout
                .as_ref()
                .unwrap()
                .item(Tool::Blur)
                .is_some()
        );
    }
    #[test]
    fn bounds_toolbar_input_and_rejects_invalid_shortcuts() {
        let mut skipped = 0;
        let layout = ToolLayout::import(
            &json!({"ToolbarItems":vec![json!({"Id":"Arrow"});100]}),
            &mut skipped,
        )
        .unwrap();
        assert_eq!(layout.0.len(), 1);
        assert_eq!(skipped, 99);
        assert!(
            ToolLayout::import(&json!({"ToolbarItems":[{"Id":"Unknown"}]}), &mut skipped).is_none()
        );
        for key in [
            "Ctrl+C",
            "Control+V",
            "Alt+Tab",
            "1",
            "NumPad10",
            "Esc",
            "Shift+Delete",
            " ",
        ] {
            assert!(Key::parse(key).is_none());
        }
    }
}
