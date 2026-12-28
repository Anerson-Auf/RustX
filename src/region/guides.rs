use super::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Guides {
    pub toolbar_position: Option<Pt>,
    pub use_position: Option<bool>,
    pub compact: Option<bool>,
    pub custom_size: Option<bool>,
    pub button_size: Option<i32>,
    pub use_layout: Option<bool>,
    pub tool_keys: Option<bool>,
    pub buttons: [Option<mouse::Click>; 4],
    pub wheel_zoom: Option<bool>,
    pub magnifier: Option<bool>,
    pub info: Option<bool>,
    pub custom_info: Option<bool>,
    pub square: Option<bool>,
    pub center: Option<bool>,
    pub crosshair: Option<bool>,
    pub size: Option<i32>,
    pub cells: Option<i32>,
    pub dim: Option<i32>,
    pub dim_all: Option<bool>,
    pub multi: Option<bool>,
    pub monitor_only: Option<bool>,
}
impl Guides {
    pub fn from_sharex(v: &Value) -> Self {
        let number = |k: &str, lo: i64, hi: i64| v[k].as_i64().map(|n| n.clamp(lo, hi) as i32);
        Self {
            toolbar_position: crate::launcher::desktop_point(&v["ToolbarPosition"]),
            use_position: None,
            compact: v["CompactToolbar"].as_bool(),
            custom_size: v["UseCustomToolbarButtonSize"].as_bool(),
            button_size: number("ToolbarButtonSize", 16, 96),
            use_layout: None,
            tool_keys: None,
            buttons: ["Right", "Middle", "X1", "X2"]
                .map(|name| mouse::Click::parse(&v[format!("RegionCaptureAction{name}Click")])),
            wheel_zoom: match &v["MagnifierScrollAction"] {
                Value::String(s) if s.eq_ignore_ascii_case("Resize") || s == "0" => Some(false),
                Value::String(s) if s.eq_ignore_ascii_case("Zoom") || s == "1" => Some(true),
                n => n.as_u64().filter(|n| *n <= 1).map(|n| n == 1),
            },
            magnifier: v["ShowMagnifier"].as_bool(),
            info: v["ShowInfo"].as_bool(),
            custom_info: v["UseCustomInfoText"].as_bool(),
            square: v["UseSquareMagnifier"].as_bool(),
            center: v["ShowCenterCrosshair"].as_bool(),
            crosshair: v["ShowScreenCrosshair"].as_bool(),
            size: number("MagnifierSize", 50, 500),
            cells: number("MagnifierPixelCount", 3, 35).map(|n| n | 1),
            dim: number("BackgroundDimStrength", 0, 100),
            dim_all: v["DimAllExceptSelection"].as_bool(),
            multi: v["MultiRegionMode"].as_bool(),
            monitor_only: v["ActiveMonitorMode"].as_bool(),
        }
    }
    pub fn apply(self, to: &mut Self) {
        for (src, dst) in self.buttons.into_iter().zip(&mut to.buttons) {
            if src.is_some() {
                *dst = src;
            }
        }
        macro_rules! assign { ($($field:ident),*)=>{$(if self.$field.is_some(){to.$field=self.$field;})*}; }
        assign!(
            toolbar_position,
            use_position,
            compact,
            custom_size,
            button_size,
            use_layout,
            tool_keys,
            wheel_zoom,
            magnifier,
            info,
            custom_info,
            square,
            center,
            crosshair,
            size,
            cells,
            dim,
            dim_all,
            multi,
            monitor_only
        );
    }
    pub fn side(self) -> i32 {
        self.size.unwrap_or(150).clamp(50, 500)
    }
    pub fn count(self) -> i32 {
        self.cells.unwrap_or(15).clamp(3, 35) | 1
    }
    pub fn dim_percent(self) -> i32 {
        self.dim.unwrap_or(40).clamp(0, 100)
    }
    pub fn lens(self) -> bool {
        self.magnifier.unwrap_or(true)
    }
    pub fn lines(self) -> bool {
        self.crosshair.unwrap_or(false)
    }
    pub fn multiple(self) -> bool {
        self.multi.unwrap_or(false)
    }
    fn grid(self, side: i32) -> i32 {
        let limit = (side / 3).max(3);
        self.count()
            .min(if limit % 2 == 0 { limit - 1 } else { limit })
    }
}

fn local_area(screen: Rect, area: Rect) -> Option<Rect> {
    let x = area.x.max(screen.x);
    let y = area.y.max(screen.y);
    let w = (area.x + area.w).min(screen.x + screen.w) - x;
    let h = (area.y + area.h).min(screen.y + screen.h) - y;
    (w >= 2 && h >= 2).then_some(Rect {
        x: x - screen.x,
        y: y - screen.y,
        w,
        h,
    })
}
fn place(pointer: i32, begin: i32, span: i32, length: i32, gap: i32) -> i32 {
    let max = begin + (span - length).max(0);
    if pointer + gap <= max {
        pointer + gap
    } else {
        (pointer - gap - length).clamp(begin, max)
    }
}

fn nudge(p: Pt, frame: Rect, key: &str, fast: bool) -> Option<Pt> {
    let step = if fast { 10 } else { 1 };
    let (dx, dy) = match key {
        "left" => (-step, 0),
        "right" => (step, 0),
        "up" => (0, -step),
        "down" => (0, step),
        _ => return None,
    };
    Some((
        (p.0 + dx).clamp(frame.x, frame.x + frame.w - 1),
        (p.1 + dy).clamp(frame.y, frame.y + frame.h - 1),
    ))
}

// Paint uniform runs once. Only cells on the circular edge need a per-scanline clip.
fn tiles(
    side: i32,
    count: i32,
    square: bool,
    cells: &[u32],
    mut paint: impl FnMut(i32, i32, i32, i32, u32),
) {
    let coord = |i: i32| (i * side + count / 2) / count;
    let inset = |y: i32| {
        if square {
            return 0;
        }
        let radius = side as f32 / 2.;
        let dy = y as f32 + 0.5 - radius;
        (radius - (radius * radius - dy * dy).max(0.).sqrt()).round() as i32
    };
    for row in 0..count {
        let top = coord(row);
        let bottom = coord(row + 1);
        let safe = inset(top).max(inset(bottom - 1));
        let colors = &cells[(row * count) as usize..((row + 1) * count) as usize];
        let mut col = 0;
        while col < count {
            let color = colors[col as usize];
            let left = coord(col);
            col += 1;
            while col < count && colors[col as usize] == color {
                col += 1
            }
            let right = coord(col);
            if left >= safe && right <= side - safe {
                paint(left, top, right - left, bottom - top, color);
            } else {
                let mut start = top;
                let mut clip = inset(top);
                for y in top + 1..=bottom {
                    let next = if y == bottom { -1 } else { inset(y) };
                    if clip != next {
                        let x = left.max(clip);
                        let end = right.min(side - clip);
                        if end > x {
                            paint(x, start, end - x, y - start, color)
                        }
                        start = y;
                        clip = next;
                    }
                }
            }
        }
    }
}

impl Selection {
    pub(super) fn set_area(&mut self, area: Rect, active: bool, cx: &mut Cx) {
        self.history.clear_regions(&mut self.scene.marks);
        self.scene.crop.tool = Tool::Crop;
        self.scene.crop.points = vec![(area.x, area.y), (area.x + area.w, area.y + area.h)];
        self.scene.crop.color = 0xff8222;
        self.selected = None;
        self.hovered = None;
        self.ctrl_anchor = None;
        self.active = active;
        self.cleared = !active;
        self.extend = false;
        self.tool = if active { Tool::Move } else { Tool::Crop };
        self.hint.clear();
        self.refresh(cx);
    }
    pub(super) fn capture_display(&mut self, monitor: bool, w: &mut Window, cx: &mut Cx) {
        let area = if monitor {
            native::monitor()
        } else {
            self.desktop
        };
        let Some(r) = local_area(self.desktop, area) else {
            return;
        };
        self.set_area(r, true, cx);
        self.viewport = None;
        self.complete_area(w, cx)
    }
    pub(super) fn complete_area(&mut self, w: &mut Window, cx: &mut Cx) {
        if self.default.live() {
            self.hint = tr!(
                "Enter to start · Esc to cancel",
                "Enter для запуска · Esc для отмены"
            )
            .into();
            cx.notify();
        } else if self.auto_panel {
            self.open_panel(false, cx)
        } else {
            self.finish(self.default, w)
        }
    }
    pub(super) fn move_pointer(&mut self, key: &str, mods: Modifiers, cx: &mut Cx) -> bool {
        if self.file
            || mods.control
            || mods.alt
            || mods.platform
            || !matches!(self.tool, Tool::Crop | Tool::Pick | Tool::Ruler)
            || !matches!(self.drag, None | Some(Drag::Draw(_)))
        {
            return false;
        }
        let Some(p) = nudge(native::cursor(), self.desktop, key, mods.shift) else {
            return false;
        };
        if !cfg!(feature = "visual-tests") {
            native::position_cursor(p);
        }
        self.motion(mods, cx);
        true
    }
    pub(super) fn show_guides(&self) -> bool {
        self.typing.is_none()
            && !self.asking
            && !self.loading
            && (self.tool == Tool::Pick
                || (!self.file && (self.tool.selects() || self.tool == Tool::Ruler)))
            && !matches!(self.drag, Some(Drag::Pan(..)))
            && (self.guides.lens() || self.guides.lines() || self.guides.info.unwrap_or(true))
    }
    pub(super) fn guide_view(&self, scale: f32) -> Div {
        let g = self.guides;
        let mut overlay = div().absolute().size_full();
        let d = self.desktop;
        let view = if self.file { self.monitor } else { d };
        let (mx, my) = self.pointer;
        let (z, l, t) = self.layout();
        let (x, y) = (mx - d.x, my - d.y);
        if x < 0 || y < 0 || x >= view.w || y >= view.h {
            return overlay;
        }
        let p = (
            ((x - l) as f32 / z).floor() as i32,
            ((y - t) as f32 / z).floor() as i32,
        );
        if !(0..d.w).contains(&p.0) || !(0..d.h).contains(&p.1) {
            return overlay;
        }
        let monitor = if self.file || cfg!(feature = "visual-tests") {
            self.monitor
        } else {
            native::monitor()
        };
        let Some(bounds) = local_area(view, monitor) else {
            return overlay;
        };
        let dip = move |n: i32| px(n as f32 / scale);
        if g.lines() {
            for (a, b, w, h) in [(bounds.x, y, bounds.w, 1), (x, bounds.y, 1, bounds.h)] {
                overlay = overlay.child(
                    div()
                        .absolute()
                        .left(dip(a))
                        .top(dip(b))
                        .w(dip(w))
                        .h(dip(h))
                        .bg(rgba(0xff912add)),
                );
            }
        }
        let info = g.info.unwrap_or(true);
        if !info && !g.lens() {
            return overlay;
        }
        let measure = match &self.drag {
            Some(Drag::Draw(m)) if m.tool == Tool::Ruler => {
                Some(interaction::measured(m.points[0], m.points[1]))
            }
            Some(Drag::Draw(m)) if m.tool == Tool::Polygon => {
                Some(tr!("Enter · Esc", "Enter · Esc").to_owned())
            }
            Some(Drag::Draw(m)) if m.tool.selects() => {
                let r = m.bounds();
                Some(format!("{} × {} px", r.w, r.h))
            }
            _ => None,
        };
        let sample = self.scene.sampler(if self.repainting {
            None
        } else {
            self.preview.as_deref()
        });
        let center = sample(p);
        let (a, b) = if self.file { p } else { (p.0 + d.x, p.1 + d.y) };
        let custom = (info && g.custom_info.unwrap_or(false)).then(|| {
            let format = self
                .pixel_template
                .as_deref()
                .filter(|s| !s.is_empty() && s.len() <= 256)
                .unwrap_or(pixel_info::DEFAULT);
            pixel_info::render(format, (a, b), center)
        });
        let rows = custom
            .as_ref()
            .map_or(2, |text| text.lines().count().clamp(1, 6));
        let info_height = if info {
            ((18. * rows as f32 + 18.) * scale).ceil() as i32
        } else {
            0
        } + if measure.is_some() {
            (28. * scale).ceil() as i32
        } else {
            0
        };
        let side = if g.lens() {
            g.side()
                .min(bounds.w - 8)
                .min(bounds.h - info_height - 8)
                .max(0)
        } else {
            0
        };
        let custom_width = custom.as_ref().map_or(0, |text| {
            let columns = text
                .lines()
                .take(rows)
                .map(|s| s.chars().count())
                .max()
                .unwrap_or(0)
                .min(42);
            ((columns as f32 * 8. + 20.) * scale).ceil() as i32
        });
        let width = side
            .max(custom_width)
            .max(if measure.is_some() && self.tool == Tool::Ruler {
                (300. * scale).ceil() as i32
            } else if info || measure.is_some() {
                (146. * scale).ceil() as i32
            } else {
                0
            })
            .min(bounds.w);
        let gap = (21. * scale).ceil() as i32;
        let left = place(x, bounds.x, bounds.w, width, gap);
        let top = place(y, bounds.y, bounds.h, side + info_height, gap);
        let mut lens = div()
            .absolute()
            .left(dip(left))
            .top(dip(top))
            .w(dip(width))
            .flex()
            .flex_col()
            .items_center()
            .gap_1();
        if side >= 12 {
            let count = g.grid(side);
            let half = count / 2;
            let square = g.square.unwrap_or(false);
            let mut cells = Vec::with_capacity((count * count) as usize);
            for row in -half..=half {
                for col in -half..=half {
                    let color = sample((p.0 + col, p.1 + row)).unwrap_or(if (row + col) & 1 == 0 {
                        0x303139
                    } else {
                        0x23242b
                    });
                    cells.push(color);
                }
            }
            let image = canvas(
                |_, _, _| (),
                move |bounds, _, w, _| {
                    let coord = |i: i32| (i * side + count / 2) / count;
                    let area = |x: i32, y: i32, width: i32, height: i32| {
                        Bounds::new(
                            bounds.origin + point(dip(x), dip(y)),
                            size(dip(width), dip(height)),
                        )
                    };
                    let radius = if square { px(0.) } else { dip(side) / 2. };
                    w.paint_quad(quad(
                        bounds,
                        radius,
                        rgb(0x17181c),
                        px(0.),
                        transparent_black(),
                        Default::default(),
                    ));
                    tiles(side, count, square, &cells, |x, y, width, height, color| {
                        w.paint_quad(fill(area(x, y, width, height), rgb(color)));
                    });
                    if side / count >= 6 {
                        for i in 1..count {
                            let at = coord(i);
                            let inset = if square {
                                0
                            } else {
                                let r = side as f32 / 2.;
                                let dy = at as f32 - r;
                                (r - (r * r - dy * dy).max(0.).sqrt()).ceil() as i32
                            };
                            let len = side - 2 * inset;
                            w.paint_quad(fill(area(at, inset, 1, len), rgba(0x86879060)));
                            w.paint_quad(fill(area(inset, at, len, 1), rgba(0x86879060)));
                        }
                    }
                    if g.center.unwrap_or(true) {
                        let pos = coord(half);
                        let end = coord(half + 1);
                        for (a, b, c, h) in [
                            (0, pos, pos, end - pos),
                            (end, pos, side - end, end - pos),
                            (pos, 0, end - pos, pos),
                            (pos, end, end - pos, side - end),
                        ] {
                            w.paint_quad(fill(area(a, b, c, h), rgba(0xff8a3030)));
                        }
                        for (pad, color) in [(1, 0x15161a), (0, 0xff963a)] {
                            let width = end - pos + 2 * pad;
                            w.paint_quad(quad(
                                area(pos - pad, pos - pad, width, width),
                                px(0.),
                                transparent_black(),
                                dip(1),
                                rgb(color),
                                Default::default(),
                            ));
                        }
                    }
                    w.paint_quad(quad(
                        bounds,
                        radius,
                        transparent_black(),
                        dip(2),
                        rgb(0xf4f5f7),
                        Default::default(),
                    ));
                },
            )
            .size(dip(side));
            lens = lens.child(image);
        }
        if let Some(text) = custom {
            lens = lens.child(
                div()
                    .rounded_md()
                    .bg(rgb(0x15161a))
                    .text_color(rgb(0xffffff))
                    .text_size(px(12.))
                    .line_height(px(18.))
                    .px_2()
                    .py_1()
                    .max_w_full()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .items_center()
                    .children(
                        text.lines()
                            .take(rows)
                            .map(|line| div().max_w_full().truncate().child(line.to_owned())),
                    ),
            );
        } else if info {
            let color = center.map_or_else(|| "—".into(), |c| format!("#{c:06X}"));
            lens = lens.child(
                div()
                    .rounded_md()
                    .bg(rgb(0x15161a))
                    .text_color(rgb(0xffffff))
                    .text_size(px(12.))
                    .px_2()
                    .py_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(format!("X {a}   Y {b}"))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .items_center()
                            .child(
                                div()
                                    .size(px(11.))
                                    .rounded_sm()
                                    .bg(rgb(center.unwrap_or(0x303139)))
                                    .border_1()
                                    .border_color(rgb(0x838690)),
                            )
                            .child(color),
                    ),
            );
        }
        if let Some(label) = measure {
            lens = lens.child(
                div()
                    .rounded_md()
                    .bg(rgb(0x15161a))
                    .text_color(rgb(0xffaa62))
                    .text_size(px(12.))
                    .px_2()
                    .py_1()
                    .child(label),
            );
        }
        overlay.child(lens)
    }
}

#[cfg(test)]
mod tests {
    use super::{Click, Guides, Rect, local_area, nudge, place};
    use crate::{
        config::{Binding, Config},
        workflow::Workflow,
    };
    use serde_json::json;
    #[test]
    fn options_merge_per_shortcut_and_bound_untrusted_sizes() {
        let mut cfg = Config::default();
        let global = json!({"CaptureSettings":{"RegionCaptureOptions":{
            "ShowMagnifier":false,"ShowInfo":false,"UseSquareMagnifier":true,
            "UseCustomInfoText":true,"CustomInfoText":"$hex",
            "MagnifierSize":100000,"MagnifierPixelCount":22,"ShowScreenCrosshair":true,
            "ActiveMonitorMode":true,"DimAllExceptSelection":true,"BackgroundDimStrength":-5,
            "RegionCaptureActionRightClick":"RemoveShapeCancelCapture", "RegionCaptureActionMiddleClick":4,
            "RegionCaptureActionX1Click":5,"RegionCaptureActionX2Click":"6","MagnifierScrollAction":"Zoom"
        }}});
        Workflow::import(&global, true, &mut 0).apply(&mut cfg);
        let mut task = json!({"UseDefaultCaptureSettings":false,"CaptureSettings":{"RegionCaptureOptions":{
            "ShowMagnifier":true,"ShowCenterCrosshair":false,"MultiRegionMode":true,"MagnifierPixelCount":100,
            "MagnifierSize":48,"BackgroundDimStrength":77,
            "CustomInfoText":"$r255",
            "RegionCaptureActionMiddleClick":"None","RegionCaptureActionX1Click":"CaptureLastRegion",
            "RegionCaptureActionX2Click":"FutureAction","MagnifierScrollAction":0
        }}});
        let key = Binding {
            keys: String::new(),
            profile: None,
            job: "RectangleRegion".into(),
            workflow: Workflow::import(&task, false, &mut 0),
        };
        let g = cfg.snapshot(Some(&key)).guides;
        assert_eq!(
            cfg.snapshot(Some(&key)).pixel_template.as_deref(),
            Some("$r255")
        );
        assert_eq!(cfg.pixel_template.as_deref(), Some("$hex"));
        assert_eq!(g.custom_info, Some(true));
        assert_eq!(
            cfg.guides.buttons,
            [
                Click::RemoveShapeCancelCapture,
                Click::SwapToolType,
                Click::CaptureFullscreen,
                Click::CaptureActiveMonitor
            ]
            .map(Some)
        );
        assert_eq!(
            g.buttons,
            [
                Click::RemoveShapeCancelCapture,
                Click::None,
                Click::CaptureLastRegion,
                Click::CaptureActiveMonitor
            ]
            .map(Some)
        );
        assert_eq!(
            (cfg.guides.wheel_zoom, g.wheel_zoom),
            (Some(true), Some(false))
        );
        assert!(g.multiple() && g.lines() && g.lens());
        assert_eq!(
            (g.info, g.center, g.square),
            (Some(false), Some(false), Some(true))
        );
        assert_eq!(
            (g.side(), g.count(), g.grid(g.side()), g.dim_percent()),
            (50, 35, 15, 77)
        );
        assert_eq!(g.monitor_only, Some(true));
        assert_eq!(g.dim_all, Some(true));
        assert!(!cfg.guides.lens());
        assert_eq!(
            (
                cfg.guides.side(),
                cfg.guides.count(),
                cfg.guides.dim_percent()
            ),
            (500, 23, 0)
        );
        task["UseDefaultCaptureSettings"] = json!(true);
        let mut inherited = cfg.clone();
        Workflow::import(&task, false, &mut 0).apply(&mut inherited);
        assert_eq!(inherited.guides, cfg.guides);
        let old: Config = serde_json::from_str("{}").unwrap();
        assert_eq!(old.guides, Guides::default());
        let revived: Config = serde_json::from_slice(&serde_json::to_vec(&cfg).unwrap()).unwrap();
        assert_eq!(revived.guides, cfg.guides);
    }
    #[test]
    fn circular_grid_has_no_overdraw_or_square_corners() {
        for n in [3, 15, 35] {
            let side = 151;
            let cells = (0..n * n).map(|i| (i % 7) as u32).collect::<Vec<_>>();
            let mut used = vec![false; (side * side) as usize];
            super::tiles(side, n, false, &cells, |x, y, w, h, _| {
                for a in x..x + w {
                    for b in y..y + h {
                        let index = (a + b * side) as usize;
                        assert!(!used[index]);
                        used[index] = true;
                    }
                }
            });
            for y in 0..side {
                for x in 0..side {
                    let dist = (x - 75).pow(2) + (y - 75).pow(2);
                    assert_eq!(used[(x + y * side) as usize], dist <= 75 * 75 + 75);
                }
            }
            let mut draws = 0;
            super::tiles(
                side,
                n,
                true,
                &vec![0; (n * n) as usize],
                |_, _, _, _, _| draws += 1,
            );
            assert_eq!(draws, n);
        }
    }
    #[test]
    fn signed_virtual_desktop_coordinates_and_cursor_step() {
        let d = Rect {
            x: -1920,
            y: -256,
            w: 4480,
            h: 1696,
        };
        assert_eq!(local_area(d, d), Some(Rect { x: 0, y: 0, ..d }));
        assert_eq!(
            local_area(
                d,
                Rect {
                    x: 0,
                    y: 0,
                    w: 2560,
                    h: 1440
                }
            ),
            Some(Rect {
                x: 1920,
                y: 256,
                w: 2560,
                h: 1440
            })
        );
        assert_eq!(
            local_area(
                d,
                Rect {
                    x: 2600,
                    y: 0,
                    w: 900,
                    h: 900
                }
            ),
            None
        );
        assert_eq!(nudge((-1919, 0), d, "left", true), Some((-1920, 0)));
        assert_eq!(nudge((-1919, 0), d, "right", false), Some((-1918, 0)));
        assert_eq!(nudge((-1919, 0), d, "down", true), Some((-1919, 10)));
        assert_eq!(nudge((0, 0), d, "space", true), None);
    }
    #[test]
    fn magnifier_stays_on_its_monitor_and_preserves_a_center_cell() {
        for n in 3..=35 {
            let g = Guides {
                cells: Some(n),
                ..Default::default()
            };
            for side in [50, 100, 150, 500] {
                assert!(g.grid(side) % 2 == 1 && g.grid(side) * 3 <= side);
                for x in [1920, 1960, 2500, 3150, 3199] {
                    let a = place(x, 1920, 1280, side, 21);
                    assert!(a >= 1920 && a + side <= 3200 && !(a..a + side).contains(&x));
                }
            }
        }
    }
}
