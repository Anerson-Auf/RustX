use super::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Click {
    None,
    CancelCapture,
    RemoveShapeCancelCapture,
    RemoveShape,
    SwapToolType,
    CaptureFullscreen,
    CaptureActiveMonitor,
    CaptureLastRegion,
    CaptureSelection,
}

impl Click {
    // ShareX serializes either the enum name or the zero-based ordinal.
    pub const ALL: [Self; 9] = [
        Self::None,
        Self::CancelCapture,
        Self::RemoveShapeCancelCapture,
        Self::RemoveShape,
        Self::SwapToolType,
        Self::CaptureFullscreen,
        Self::CaptureActiveMonitor,
        Self::CaptureLastRegion,
        Self::CaptureSelection,
    ];
    pub(super) fn parse(value: &Value) -> Option<Self> {
        if let Some(i) = value.as_u64() {
            return Self::ALL.get(usize::try_from(i).ok()?).copied();
        }
        let name = value.as_str()?.trim();
        if let Ok(i) = name.parse::<usize>() {
            return Self::ALL.get(i).copied();
        }
        Self::ALL
            .into_iter()
            .find(|action| name.eq_ignore_ascii_case(&format!("{action:?}")))
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::None => tr!("Disabled", "Отключено"),
            Self::CancelCapture => tr!("Cancel", "Отмена"),
            Self::RemoveShapeCancelCapture => tr!("Remove or cancel", "Удалить или отменить"),
            Self::RemoveShape => tr!("Remove shape", "Удалить фигуру"),
            Self::SwapToolType => tr!("Switch tools", "Сменить инструмент"),
            Self::CaptureFullscreen => tr!("Full screen", "Весь экран"),
            Self::CaptureActiveMonitor => tr!("Current monitor", "Текущий монитор"),
            Self::CaptureLastRegion => tr!("Last region", "Прошлая область"),
            Self::CaptureSelection => tr!("Capture selection", "Снять выделение"),
        }
    }
}

pub const BUTTONS: [MouseButton; 4] = [
    MouseButton::Right,
    MouseButton::Middle,
    MouseButton::Navigate(NavigationDirection::Back),
    MouseButton::Navigate(NavigationDirection::Forward),
];

impl Guides {
    pub fn click(&self, index: usize) -> Option<Click> {
        self.buttons[index]
    }
    pub(super) fn lens_zoom(self, ctrl: bool, shift: bool) -> Option<bool> {
        match self.wheel_zoom {
            _ if shift => ctrl.then_some(true),
            Some(zoom) => Some(zoom ^ ctrl),
            None => ctrl.then_some(false),
        }
    }
}

fn last_area(screen: Rect, saved: Rect) -> Option<Rect> {
    let x = saved.x.checked_sub(screen.x)?;
    let y = saved.y.checked_sub(screen.y)?;
    (x >= 0
        && y >= 0
        && saved.w >= 2
        && saved.h >= 2
        && x.checked_add(saved.w)? <= screen.w
        && y.checked_add(saved.h)? <= screen.h)
        .then_some(Rect { x, y, ..saved })
}

pub(super) fn inside(mark: &Mark, (x, y): Pt) -> bool {
    let b = mark.bounds();
    if !(b.x..b.x + b.w).contains(&x) || !(b.y..b.y + b.h).contains(&y) {
        return false;
    }
    if mark.tool == Tool::Crop {
        return true;
    }
    // Use the export outline and even-odd rule, including for self-crossing lassos.
    mark.outline().windows(2).fold(false, |odd, edge| {
        let [(ax, ay), (bx, by)] = [edge[0], edge[1]];
        odd ^ ((ay > y) != (by > y)
            && ((x - ax) as f64) < (bx - ax) as f64 * (y - ay) as f64 / (by - ay) as f64)
    })
}

impl Selection {
    pub(super) fn remember_tool(&mut self) {
        match self.tool {
            t if t.selects() => self.selection_tool = t,
            Tool::Move
            | Tool::Pick
            | Tool::Ruler
            | Tool::Pan
            | Tool::Picture
            | Tool::Emoji
            | Tool::Clone(_)
            | Tool::Lift(_) => (),
            t => self.annotation_tool = t,
        }
    }
    pub(super) fn remove_shape(&mut self, p: Pt, cx: &mut Cx) -> bool {
        let radius = (4. / self.layout().0).round().max(1.) as i32;
        let marks = &self.scene.marks;
        let annotation = marks.iter().rposition(|m| {
            !m.tool.selects() && layers::hit(m, self.scene.object_bounds(m), p, radius)
        });
        let region = || marks.iter().rposition(|m| m.tool.selects() && inside(m, p));
        if let Some(i) = annotation.or_else(region) {
            self.history.delete(&mut self.scene.marks, i);
            self.hint = tr!("Removed · Ctrl+Z to undo", "Удалено · Ctrl+Z для отмены").into();
        } else if self.active && inside(&self.scene.crop, p) {
            let Some(next) = self.history.promote_region(&mut self.scene.marks) else {
                self.set_area(
                    Rect {
                        x: 0,
                        y: 0,
                        ..self.desktop
                    },
                    false,
                    cx,
                );
                return true;
            };
            self.scene.crop = next;
            self.hint.clear();
        } else {
            return false;
        }
        self.selected = None;
        self.clear_pending = false;
        self.refresh(cx);
        true
    }
    fn cancel_capture(&mut self, button: MouseButton, w: &mut Window, cx: &mut Cx) {
        if button == MouseButton::Right
            && (self.file || self.active || !self.scene.marks.is_empty())
        {
            self.selected = None;
            self.clear_pending = false;
            self.hint = tr!(
                "Esc to close without saving",
                "Esc — закрыть без сохранения"
            )
            .into();
            cx.notify();
        } else {
            w.remove_window();
        }
    }
    pub(super) fn mouse_action(&mut self, button: MouseButton, w: &mut Window, cx: &mut Cx) {
        if self.emoji.is_some() {
            if button == MouseButton::Right {
                self.emoji = None;
                cx.notify();
            }
            return;
        }
        if self.asking {
            if button == MouseButton::Right {
                self.asking = false;
                cx.notify();
            }
            return;
        }
        let mapped = !self.file && !matches!(self.default, Finish::Measure | Finish::Pick);
        let action = BUTTONS
            .iter()
            .position(|b| *b == button)
            .filter(|_| mapped)
            .and_then(|i| self.guides.click(i));
        if button == MouseButton::Right && action != Some(Click::None) {
            if self.loading {
                return self.cancel_picture(cx);
            }
            if self.drag.is_some() {
                return self.cancel_drag(cx);
            }
            if self.typing.is_some() {
                return self.end_text(false, cx);
            }
            if self.patching() {
                self.select_tool(Tool::Move);
                cx.notify();
                return;
            }
        }
        let Some(action) = action else {
            match button {
                MouseButton::Right => self.cancel_capture(button, w, cx),
                MouseButton::Middle => self.start_pan(cx),
                _ => (),
            }
            return;
        };
        if action == Click::CancelCapture {
            self.cancel_capture(button, w, cx);
            return;
        }
        if self.drag.is_some() || self.loading || action == Click::None {
            return;
        }
        self.end_text(false, cx);
        self.clear_pending = false;
        self.hint.clear();
        match action {
            Click::None | Click::CancelCapture => (),
            Click::RemoveShape | Click::RemoveShapeCancelCapture => {
                if !self.remove_shape(self.point(), cx) && action == Click::RemoveShapeCancelCapture
                {
                    self.cancel_capture(button, w, cx)
                }
            }
            Click::SwapToolType => {
                self.remember_tool();
                self.tool = if self.tool.selects() || self.tool == Tool::Move {
                    self.annotation_tool
                } else {
                    self.selection_tool
                };
                self.selected = None;
                self.hovered = None;
                cx.notify()
            }
            Click::CaptureFullscreen | Click::CaptureActiveMonitor => {
                self.capture_display(action == Click::CaptureActiveMonitor, w, cx)
            }
            Click::CaptureLastRegion => {
                let Some((saved, area)) = self
                    .last
                    .as_ref()
                    .and_then(|r| last_area(self.desktop, r.rect).map(|area| (r, area)))
                else {
                    self.hint = tr!(
                        "No previous region on this screen",
                        "На этом экране нет прошлой области"
                    )
                    .into();
                    cx.notify();
                    return;
                };
                let review = saved.needs_review();
                let layout = match saved.layout((area.x, area.y)) {
                    Ok(layout) => layout,
                    Err(error) => {
                        self.hint = error.to_string();
                        cx.notify();
                        return;
                    }
                };
                self.set_area(area, true, cx);
                if let Some(layout) = layout {
                    layout.apply(&mut self.scene);
                    self.refresh(cx);
                }
                self.viewport = None;
                if review {
                    self.hint = tr!(
                        "Check the region and reapply masks · Enter to continue",
                        "Проверьте область и восстановите маски · Enter для продолжения"
                    )
                    .into();
                } else {
                    self.complete_area(w, cx)
                }
            }
            Click::CaptureSelection => {
                if !self.active && self.highlight().is_none() {
                    self.hint = tr!("Select a region first", "Сначала выделите область").into();
                    cx.notify();
                    return;
                }
                self.commit_highlight();
                self.complete_area(w, cx)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Click, Guides, Mark, Rect, Tool, Value, inside, last_area};
    use serde_json::json;

    #[test]
    fn click_ordinals_and_profile_names_match() {
        for (i, key) in [
            "None",
            "CancelCapture",
            "RemoveShapeCancelCapture",
            "RemoveShape",
            "SwapToolType",
            "CaptureFullscreen",
            "CaptureActiveMonitor",
            "CaptureLastRegion",
            "CaptureSelection",
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(Click::parse(&json!(key)), Some(Click::ALL[i]));
            assert_eq!(Click::parse(&json!(i)), Some(Click::ALL[i]));
        }
        for value in [
            json!(-1),
            json!(9),
            json!(true),
            json!(""),
            json!({}),
            Value::Null,
        ] {
            assert_eq!(Click::parse(&value), None);
        }
    }

    #[test]
    fn wheel_preserves_picture_and_canvas_shortcuts() {
        let mut g = Guides::default();
        assert_eq!(g.lens_zoom(false, false), None);
        assert_eq!(g.lens_zoom(true, false), Some(false));
        for zoom in [true, false] {
            g.wheel_zoom = Some(zoom);
            assert_eq!(g.lens_zoom(false, false), Some(zoom));
            assert_eq!(g.lens_zoom(true, false), Some(!zoom));
            assert_eq!(g.lens_zoom(false, true), None);
            assert_eq!(g.lens_zoom(true, true), Some(true));
        }
    }

    #[test]
    fn last_region_is_never_clipped_or_expanded() {
        let desktop = Rect {
            x: -1400,
            y: -250,
            w: 1400,
            h: 1200,
        };
        let saved = Rect {
            x: -50,
            y: 0,
            w: 50,
            h: 100,
        };
        assert_eq!(
            last_area(desktop, saved),
            Some(Rect {
                x: 1350,
                y: 250,
                ..saved
            })
        );
        for rect in [
            Rect { x: 0, ..saved },
            Rect {
                w: i32::MAX,
                ..saved
            },
            Rect {
                x: i32::MAX,
                ..saved
            },
            Rect { w: -1, ..saved },
            Rect { y: -251, ..saved },
        ] {
            assert!(last_area(desktop, rect).is_none());
        }
    }

    #[test]
    fn remove_shape_ignores_transparent_corners() {
        let mut mark = Mark {
            patch: None,
            picture: None,
            style: Default::default(),
            tool: Tool::Oval,
            points: vec![(0, 0), (80, 80)],
            width: 2,
            text: String::new(),
            color: 0,
        };
        for shape in [Tool::Oval, Tool::Rounded] {
            mark.tool = shape;
            assert!(inside(&mark, (40, 40)));
            assert!(!inside(&mark, (0, 0)));
        }
        mark.tool = Tool::Polygon;
        mark.points = vec![(0, 0), (80, 0), (40, 80)];
        assert!(inside(&mark, (40, 40)));
        assert!(!inside(&mark, (10, 60)));
    }
}
