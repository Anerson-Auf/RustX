use super::{Choice, Finish, Input, Mark, Pt, Rect, Scene, Tool};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

const MAX_CONTOURS: usize = 256;
const MAX_POINTS: usize = 65_536;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Remembered {
    #[serde(flatten)]
    pub rect: Rect,
    #[serde(default)]
    review: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    contours: Option<Arc<[Contour]>>,
}

// Keep geometry relative to the union, independent of the monitor origin.
// Never serialize a Mark, which can also contain pixels or text.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Contour {
    tool: Tool,
    width: i32,
    points: Vec<Pt>,
}

impl Choice {
    pub fn remember_capture(&self, last: &mut Option<Remembered>) {
        if !self.action.live() && !matches!(self.action, Finish::Pick | Finish::Measure) {
            *last = Some(self.remembered());
        }
    }

    pub fn finish_review(&mut self, location: Option<Rect>, last: &mut Option<Remembered>) {
        let Some(origin) = location else { return };
        // The editor window can be on a different monitor than the captured frame.
        let bounds = self.scene.bounds();
        self.rect = Rect {
            x: origin.x + bounds.x,
            y: origin.y + bounds.y,
            ..bounds
        };
        self.remember_capture(last);
    }

    pub fn remembered(&self) -> Remembered {
        Remembered {
            rect: self.rect,
            review: !self.scene.plain(),
            contours: self.scene.shaped().then(|| contours(&self.scene)),
        }
    }
}

fn contours(scene: &Scene) -> Arc<[Contour]> {
    let origin = scene.bounds();
    let mut left = MAX_POINTS;
    let mut list = Vec::new();
    for m in std::iter::once(&scene.crop).chain(scene.regions()) {
        if list.len() == MAX_CONTOURS || m.points.len() > left {
            // An empty set blocks reuse. Never substitute a larger rectangle.
            return Arc::from([]);
        }
        left -= m.points.len();
        list.push(Contour {
            tool: m.tool,
            width: m.width,
            points: m
                .points
                .iter()
                .map(|&(x, y)| (x - origin.x, y - origin.y))
                .collect(),
        });
    }
    list.into()
}

impl Remembered {
    pub(crate) fn live(rect: Rect) -> Self {
        Self {
            rect,
            review: false,
            contours: None,
        }
    }

    pub fn imported(rect: Rect) -> Self {
        Self {
            review: true,
            ..Self::live(rect)
        }
    }

    pub fn shaped(&self) -> bool {
        self.contours.is_some()
    }

    pub(super) fn needs_review(&self) -> bool {
        self.review || self.shaped()
    }

    pub fn review_input(&self, cursor: bool, delay_ms: u32) -> Option<Input> {
        self.needs_review().then(|| Input::Review {
            saved: self.clone(),
            cursor,
            delay_ms,
        })
    }

    pub(super) fn layout(&self, origin: Pt) -> anyhow::Result<Option<Layout>> {
        let Some(list) = self.contours.as_deref() else {
            return Ok(None);
        };
        let invalid = || {
            anyhow::anyhow!(tr!(
                "Cannot restore this outline. Select the region again.",
                "Не удалось восстановить контур. Выделите область заново."
            ))
        };
        let Rect { w, h, .. } = self.rect;
        if list.is_empty()
            || list.len() > MAX_CONTOURS
            || !(2..=16384).contains(&w)
            || !(2..=16384).contains(&h)
            || origin.0.checked_add(w).is_none()
            || origin.1.checked_add(h).is_none()
        {
            return Err(invalid());
        }
        let mut left = MAX_POINTS;
        let mut marks = Vec::with_capacity(list.len());
        let mut bounds = (w, h, 0, 0);
        for c in list {
            let count = c.points.len();
            let valid = match c.tool {
                Tool::Crop | Tool::Oval | Tool::Rounded => count == 2,
                Tool::Polygon | Tool::Lasso => count >= 3,
                _ => false,
            };
            if !valid || count > left || !(1..=64).contains(&c.width) {
                return Err(invalid());
            }
            left -= count;
            let mut points = Vec::with_capacity(count);
            for &(x, y) in &c.points {
                if !(0..=w).contains(&x) || !(0..=h).contains(&y) {
                    return Err(invalid());
                }
                bounds = (
                    bounds.0.min(x),
                    bounds.1.min(y),
                    bounds.2.max(x),
                    bounds.3.max(y),
                );
                points.push((x + origin.0, y + origin.1));
            }
            let mark = Mark {
                tool: c.tool,
                points,
                width: c.width,
                color: 0xff8222,
                text: String::new(),
                patch: None,
                picture: None,
                style: Default::default(),
            };
            let b = mark.bounds();
            if b.w < 2 || b.h < 2 {
                return Err(invalid());
            }
            marks.push(mark);
        }
        if bounds != (0, 0, w, h) {
            return Err(invalid());
        }
        Ok(Some(Layout(marks)))
    }
}

pub(super) struct Layout(Vec<Mark>);

impl Layout {
    pub(super) fn apply(self, scene: &mut Scene) {
        let mut marks = self.0.into_iter();
        scene.crop = marks.next().expect("validated selection");
        scene.marks.extend(marks);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::region::{layers, tests::selection};

    fn sample() -> Choice {
        let mut scene = selection();
        scene.crop.tool = Tool::Rounded;
        scene.marks.push(Mark {
            tool: Tool::Polygon,
            points: vec![(74, 8), (98, 15), (88, 72), (80, 38)],
            ..scene.crop.clone()
        });
        Choice {
            rect: Rect {
                x: -895,
                y: -16,
                w: 78,
                h: 64,
            },
            scene,
            action: Finish::Copy,
        }
    }

    fn roundtrip(value: &Remembered) -> Remembered {
        serde_json::from_slice(&serde_json::to_vec(value).unwrap()).unwrap()
    }

    #[test]
    fn reviewed_capture_remembers_the_edited_area_and_requires_fresh_masks() {
        let mut choice = sample();
        choice.scene = selection();
        let origin = Rect {
            x: -800,
            y: 10,
            w: 100,
            h: 80,
        };
        let mut last = Some(Remembered::live(origin));
        choice.scene.marks.push(Mark {
            tool: Tool::Hide,
            points: vec![(22, 15), (42, 28)],
            ..choice.scene.crop.clone()
        });
        choice.finish_review(Some(origin), &mut last);
        assert_eq!((choice.rect.x, choice.rect.y), (-780, 20));
        assert_eq!((choice.rect.w, choice.rect.h), (50, 50));
        let saved = roundtrip(last.as_ref().unwrap());
        assert_eq!(saved.rect, choice.rect);
        assert!(saved.review_input(false, 0).is_some());

        choice.scene.marks.clear();
        choice.finish_review(None, &mut last);
        assert_eq!(last, Some(saved));
        choice.finish_review(Some(origin), &mut last);
        assert!(last.unwrap().review_input(false, 0).is_none());
    }

    #[test]
    fn repeat_preserves_alpha_and_holes_across_monitor_origins() {
        for tool in [
            Tool::Crop,
            Tool::Rounded,
            Tool::Oval,
            Tool::Polygon,
            Tool::Lasso,
        ] {
            let mut choice = sample();
            choice.scene.crop.tool = tool;
            if matches!(tool, Tool::Polygon | Tool::Lasso) {
                choice.scene.crop.points = vec![(20, 10), (70, 10), (34, 31), (70, 60), (20, 60)];
            }
            let expected = choice.scene.flatten();
            let saved = roundtrip(&choice.remembered());
            assert!(saved.needs_review());
            assert_eq!(saved.rect, choice.rect);
            for origin in [(0, 0), (20, 8)] {
                let mut next = selection();
                saved.layout(origin).unwrap().unwrap().apply(&mut next);
                assert_eq!(next.crop.tool, tool);
                assert_eq!(next.regions().count(), 1);
                assert_eq!(
                    next.bounds(),
                    Rect {
                        x: origin.0,
                        y: origin.1,
                        ..saved.rect
                    }
                );
                let result = next.flatten();
                assert_eq!(result[(52, 20)].0, [0; 4]);
                assert_eq!(result, expected);
            }
        }
    }

    #[test]
    fn repeat_never_keeps_text_pictures_or_redactions() {
        let mut choice = sample();
        let geometry = choice.remembered();
        let picture = Arc::new(image::RgbaImage::new(4, 4));
        for tool in [
            Tool::Picture,
            Tool::Text,
            Tool::Hide,
            Tool::Pixel,
            Tool::Lift(None),
        ] {
            choice.scene.marks.push(Mark {
                tool,
                text: "personal".into(),
                picture: Some(picture.clone()),
                ..choice.scene.crop.clone()
            });
        }
        let saved = choice.remembered();
        drop(choice);
        assert_eq!(Arc::strong_count(&picture), 1);
        assert_eq!(roundtrip(&saved), geometry);
        let mut next = selection();
        saved.layout((0, 0)).unwrap().unwrap().apply(&mut next);
        assert!(
            next.marks
                .iter()
                .all(|m| m.tool.selects() && m.picture.is_none() && m.text.is_empty())
        );
    }

    #[test]
    fn malformed_or_oversized_shapes_never_fall_back_to_a_rectangle() {
        let mut choice = sample();
        let mut value = serde_json::to_value(choice.remembered()).unwrap();
        value["review"] = false.into();
        let invalid = |v| {
            let saved: Remembered = serde_json::from_value(v).unwrap();
            assert!(saved.review_input(false, 0).is_some());
            assert!(saved.layout((0, 0)).is_err());
        };
        for (field, bad) in [
            ("tool", serde_json::json!("Hide")),
            ("width", 0.into()),
            ("width", i32::MAX.into()),
            ("points", serde_json::json!([])),
            ("points", serde_json::json!([[0, 0], [79, 2]])),
            ("points", serde_json::json!([[-1, 0], [30, 22]])),
            ("points", serde_json::json!([[7, 2], [30, 22]])),
        ] {
            let mut v = value.clone();
            v["contours"][0][field] = bad;
            invalid(v);
        }
        choice.scene.crop.points = vec![(2, 2); MAX_POINTS + 1];
        assert!(choice.remembered().layout((0, 0)).is_err());
        choice = sample();
        choice
            .scene
            .marks
            .resize(MAX_CONTOURS, choice.scene.crop.clone());
        assert!(choice.remembered().layout((0, 0)).is_err());
    }

    #[test]
    fn transparent_corners_do_not_steal_drag_from_an_underlying_region() {
        let mut mark = selection().crop;
        for tool in [Tool::Rounded, Tool::Oval] {
            mark.tool = tool;
            assert!(!layers::hit(&mark, mark.bounds(), (20, 10), 8));
            assert!(layers::hit(&mark, mark.bounds(), (40, 40), 8));
        }
    }
}
