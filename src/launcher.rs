use crate::{jobs, native::Rect};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const MAX: usize = 32;
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Bar {
    pub items: Vec<String>,
    pub position: Option<(i32, i32)>,
    pub locked: bool,
    pub top: bool,
    pub startup: bool,
}
impl Default for Bar {
    fn default() -> Self {
        Self {
            items: [
                "RectangleRegion",
                "PrintScreen",
                "WindowMenu",
                "ScreenRecorder",
                "ScreenRecorderGIF",
                "None",
                "PinToScreen",
                "OCR",
                "ClipboardUploadWithContentViewer",
            ]
            .map(String::from)
            .to_vec(),
            position: None,
            locked: false,
            top: true,
            startup: false,
        }
    }
}
pub(crate) fn desktop_point(value: &Value) -> Option<(i32, i32)> {
    let (x, y) = if let Some(s) = value.as_str() {
        let (x, y) = s.split_once(',')?;
        (x.trim().parse::<i32>().ok()?, y.trim().parse::<i32>().ok()?)
    } else {
        (
            i32::try_from(value["X"].as_i64()?).ok()?,
            i32::try_from(value["Y"].as_i64()?).ok()?,
        )
    };
    Some((x.clamp(-100000, 100000), y.clamp(-100000, 100000)))
}
impl Bar {
    pub fn import(&mut self, app: &Value, skipped: &mut usize) {
        if let Some(items) = app["ActionsToolbarList"].as_array() {
            let mut list = Vec::new();
            for entry in items {
                let Some(name) = entry.as_str() else {
                    *skipped += 1;
                    continue;
                };
                if list.len() >= MAX {
                    *skipped += 1;
                    continue;
                }
                if name == "None" {
                    list.push(name.to_string())
                } else if let Some(job) = jobs::imported(name) {
                    list.push(job.into())
                } else {
                    *skipped += 1;
                }
            }
            if list.iter().any(|e| e != "None") {
                self.items = list;
            }
        }
        if let Some(v) = app.get("ActionsToolbarPosition") {
            self.position = desktop_point(v).filter(|p| *p != (0, 0));
        }
        if let Some(v) = app["ActionsToolbarStayTopMost"].as_bool() {
            self.top = v;
        }
        if let Some(v) = app["ActionsToolbarLockPosition"].as_bool() {
            self.locked = v;
        }
        if let Some(v) = app["ActionsToolbarRunAtStartup"].as_bool() {
            self.startup = v;
        }
    }
    pub fn shape(&self, available: f32) -> (usize, f32, f32) {
        let cols = ((available - 76.) / 36.).floor().max(1.) as usize;
        let n = self.items.len().clamp(1, MAX);
        (
            cols,
            76. + 36. * n.min(cols) as f32,
            12. + 36. * n.div_ceil(cols) as f32,
        )
    }
}
pub fn popup(work: Rect, at: (i32, i32), size: (i32, i32)) -> Rect {
    let w = size.0.clamp(1, work.w.max(1));
    let h = size.1.clamp(1, work.h.max(1));
    Rect {
        x: at.0.clamp(work.x, work.x.saturating_add(work.w - w)),
        y: at.1.clamp(work.y, work.y.saturating_add(work.h - h)),
        w,
        h,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn imports_actions_in_order_without_running_them() {
        let mut bar = Bar::default();
        let mut skipped = 0;
        bar.import(&serde_json::json!({"ActionsToolbarList":["ActiveMonitor","None","Invalid","PinToScreenFromScreen","InspectWindow","DisableHotkeys"],
            "ActionsToolbarPosition":"-300, 240","ActionsToolbarLockPosition":true,"ActionsToolbarRunAtStartup":true,"ActionsToolbarStayTopMost":false}),&mut skipped);
        assert_eq!(
            bar.items,
            [
                "Monitor",
                "None",
                "PinToScreen",
                "InspectWindow",
                "DisableHotkeys"
            ]
        );
        assert!(bar.locked && bar.startup && !bar.top);
        assert_eq!(bar.position, Some((-300, 240)));
        assert_eq!(skipped, 1);
        assert_eq!(
            desktop_point(&serde_json::json!({"X":620,"Y":230})),
            Some((620, 230))
        );
        assert_eq!(desktop_point(&serde_json::json!("0,0")), Some((0, 0)));
        let mut bar = Bar::default();
        bar.import(&serde_json::json!({"ActionsToolbarPosition":"0,0"}), &mut 0);
        assert_eq!(bar.position, None);
    }
    #[test]
    fn keeps_menu_inside_work_area_and_wraps_long_bars() {
        let r = Rect {
            x: -1280,
            y: -30,
            w: 1280,
            h: 700,
        };
        assert_eq!(
            popup(r, (200, 870), (300, 240)),
            Rect {
                x: -300,
                y: 430,
                w: 300,
                h: 240
            }
        );
        assert_eq!(popup(r, (-5000, -1500), (2300, 1600)), r);
        let b = Bar {
            items: vec!["RectangleRegion".to_string(); 32],
            ..Default::default()
        };
        let (cols, w, h) = b.shape(432.);
        assert!(w <= 432. && cols == 9 && h == 156.);
    }
}
