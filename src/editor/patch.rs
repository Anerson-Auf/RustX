use super::*;
use std::collections::HashMap;

// Duplicated layers share immutable source geometry, never a desktop image.
pub struct Patch {
    contour: Vec<Pt>,
}

impl Scene {
    // Copies always read from inside the current crop. When reframing would
    // hide pixels in a visible piece, the overlay must let the user review it.
    pub(crate) fn clips_patch_source(&self) -> bool {
        if self.marks.is_empty() {
            return false;
        }
        let area = self.bounds();
        self.marks.iter().any(|mark| {
            let Some(src) = mark.patch_source() else {
                return false;
            };
            if src.x >= area.x
                && src.y >= area.y
                && src.x + src.w <= area.x + area.w
                && src.y + src.h <= area.y + area.h
            {
                return false;
            }
            let dst = mark.bounds();
            src != dst
                && dst.x < area.x + area.w
                && dst.y < area.y + area.h
                && dst.x + dst.w > area.x
                && dst.y + dst.h > area.y
        })
    }
}

impl Mark {
    pub fn has_lift(&self, marks: &[Mark]) -> bool {
        marks.iter().any(|other| {
            matches!(other.tool, Tool::Lift(_))
                && other
                    .patch
                    .as_ref()
                    .zip(self.patch.as_ref())
                    .is_some_and(|(a, b)| Arc::ptr_eq(a, b))
        })
    }

    pub fn can_duplicate_patch(&self, marks: &[Mark]) -> bool {
        if self.patch.is_none() {
            return true;
        }
        // A shared source is rasterized once per composite, regardless of
        // how many resized copies reference it. Charge only on the second use.
        let mut uses = HashMap::new();
        let mut bytes = 0u64;
        for mark in marks.iter().chain(std::iter::once(self)) {
            if let Some(patch) = &mark.patch
                && let Some(src) = mark.patch_source()
            {
                let count = uses.entry(Arc::as_ptr(patch)).or_insert(0usize);
                *count += 1;
                if *count == 2 {
                    bytes += src.w as u64 * src.h as u64 * 4;
                }
            }
        }
        bytes <= 48 * 1024 * 1024
    }

    pub fn patch_source(&self) -> Option<Rect> {
        match self.tool {
            Tool::Lift(r) | Tool::Clone(r) => r,
            _ => None,
        }
    }

    pub fn shaped_patch(&self) -> bool {
        self.patch.as_ref().is_some_and(|p| !p.contour.is_empty())
    }

    pub(super) fn patch_outline(&self) -> Option<Vec<Pt>> {
        let shape = &self.patch.as_ref()?.contour;
        if shape.is_empty() {
            return None;
        }
        let src = self.patch_source()?;
        let dst = self.bounds();
        let scale = |v: i32, a: i32, b: i32| {
            ((i64::from(v) * i64::from(b) + i64::from(a / 2)) / i64::from(a)) as i32
        };
        Some(
            shape
                .iter()
                .map(|&(x, y)| {
                    (
                        dst.x + scale(x, src.w, dst.w),
                        dst.y + scale(y, src.h, dst.h),
                    )
                })
                .collect(),
        )
    }

    pub fn into_patch(mut self, copy: bool) -> Option<Self> {
        let r = self.bounds();
        if r.w < 2 || r.h < 2 {
            return None;
        }
        if self.tool != Tool::Crop {
            if !self.tool.selects() {
                return None;
            }
            if matches!(self.tool, Tool::Lasso | Tool::Polygon) {
                self.points.dedup();
                let [(x, y), (a, b), rest @ ..] = self.points.as_slice() else {
                    return None;
                };
                // A zero signed area can still describe a self-crossing lasso.
                // Only discard contours if all their points lie on one line.
                if rest.iter().all(|(u, v)| {
                    i64::from(u - x) * i64::from(b - y) == i64::from(v - y) * i64::from(a - x)
                }) {
                    return None;
                }
                if self.points.first() != self.points.last() {
                    self.points.push(self.points[0]);
                }
            } else {
                self.points = self.outline();
            }
        }
        let mut contour = Vec::new();
        if self.tool != Tool::Crop {
            contour = std::mem::take(&mut self.points);
            for (x, y) in &mut contour {
                *x -= r.x;
                *y -= r.y;
            }
        }
        self.patch = Some(Arc::new(Patch { contour }));
        self.points = vec![(r.x, r.y), (r.x + r.w, r.y + r.h)];
        self.tool = if copy {
            Tool::Clone(Some(r))
        } else {
            Tool::Lift(Some(r))
        };
        Some(self)
    }

    pub(super) fn draw_patch(&self, img: &mut RgbaImage, origin: Rect, src: Rect) {
        let dst = self.bounds();
        let (dx, dy) = (dst.x - src.x, dst.y - src.y);
        if dx == 0 && dy == 0 {
            return;
        }
        let x = src.x.max(origin.x);
        let y = src.y.max(origin.y);
        let width = (src.x + src.w).min(origin.x + origin.w) - x;
        let height = (src.y + src.h).min(origin.y + origin.h) - y;
        if width <= 0 || height <= 0 {
            return;
        }
        let area = Rect {
            x: x + dx,
            y: y + dy,
            w: width,
            h: height,
        };
        let mask = if self.shaped_patch() {
            let Some(path) = self.path(area) else { return };
            let Some(mut mask) = tiny_skia::Mask::new(width as u32, height as u32) else {
                return;
            };
            mask.fill_path(&path, FillRule::EvenOdd, true, Transform::identity());
            Some(mask)
        } else {
            None
        };
        let lift = matches!(self.tool, Tool::Lift(_));
        // Read from the leading edge, like memmove. Overlap needs no second
        // RGBA buffer, only one byte of coverage per clipped source pixel.
        for j in 0..height {
            let v = if dy > 0 { height - 1 - j } else { j };
            let sy = y + v - origin.y;
            let ty = sy + dy;
            let row = mask
                .as_ref()
                .map(|mask| &mask.data()[(v * width) as usize..]);
            for i in 0..width {
                let u = if dx > 0 { width - 1 - i } else { i };
                let a = row.map_or(255, |row| u16::from(row[u as usize]));
                if a == 0 {
                    continue;
                }
                let sx = x + u - origin.x;
                let tx = sx + dx;
                let src = &mut img[(sx as u32, sy as u32)];
                let mut piece = *src;
                piece.0[3] = ((u16::from(src.0[3]) * a + 127) / 255) as u8;
                if lift {
                    src.0[3] -= piece.0[3];
                    if src.0[3] == 0 {
                        src.0 = [0; 4];
                    }
                }
                if (row.is_none() || piece.0[3] != 0)
                    && (0..origin.w).contains(&tx)
                    && (0..origin.h).contains(&ty)
                {
                    let dst = &mut img[(tx as u32, ty as u32)];
                    if row.is_none() || piece.0[3] == 255 || dst.0[3] == 0 {
                        *dst = piece;
                    } else {
                        dst.blend(&piece);
                    }
                }
            }
        }
    }
}

// Hold one clipped source per group only between its first and last draw.
// Refresh from the current composite each pass so later redactions still apply.
#[derive(Default)]
struct Source {
    uses: usize,
    pixels: Option<RgbaImage>,
}
pub(super) struct Sources(HashMap<*const Patch, Source>);
impl Sources {
    pub(super) fn new(marks: &[Mark]) -> Self {
        let mut sources = Self(HashMap::new());
        for patch in marks.iter().filter_map(|m| m.patch.as_ref()) {
            sources.0.entry(Arc::as_ptr(patch)).or_default().uses += 1;
        }
        sources
    }

    pub(super) fn draw(&mut self, img: &mut RgbaImage, area: Rect, mark: &Mark) -> bool {
        let Some(src) = mark.patch_source() else {
            return false;
        };
        let dst = mark.bounds();
        let mut single = Source {
            uses: 1,
            pixels: None,
        };
        let source = mark
            .patch
            .as_ref()
            .and_then(|p| self.0.get_mut(&Arc::as_ptr(p)))
            .unwrap_or(&mut single);
        source.uses -= 1;
        // Keep the in-place overlap-safe path for native-size moves.
        if source.uses == 0 && source.pixels.is_none() && (src.w, src.h) == (dst.w, dst.h) {
            return false;
        }
        let x = src.x.max(area.x);
        let y = src.y.max(area.y);
        let w = (src.x + src.w).min(area.x + area.w) - x;
        let h = (src.y + src.h).min(area.y + area.h) - y;
        if w <= 0 || h <= 0 {
            return true;
        }
        let (sx, sy) = ((x - area.x) as u32, (y - area.y) as u32);
        let cut = matches!(mark.tool, Tool::Lift(_)) && src != dst;
        let first = source.pixels.is_none();
        let mask = if (first || cut) && mark.shaped_patch() {
            let mut original = mark.clone();
            original.points = vec![(src.x, src.y), (src.x + src.w, src.y + src.h)];
            let Some(path) = original.path(Rect { x, y, w, h }) else {
                return true;
            };
            let Some(mut mask) = tiny_skia::Mask::new(w as u32, h as u32) else {
                return true;
            };
            mask.fill_path(&path, FillRule::EvenOdd, true, Transform::identity());
            Some(mask)
        } else {
            None
        };
        let pixels = source.pixels.get_or_insert_with(|| {
            image::imageops::crop_imm(&*img, sx, sy, w as u32, h as u32).to_image()
        });
        if mask.is_some() || cut {
            for (u, v, pixel) in pixels.enumerate_pixels_mut() {
                let a = mask
                    .as_ref()
                    .map_or(255, |m| u16::from(m.data()[(v * w as u32 + u) as usize]));
                let coverage = |alpha: u8| ((u16::from(alpha) * a + 127) / 255) as u8;
                if first {
                    pixel[3] = coverage(pixel[3]);
                }
                if cut {
                    let original = &mut img[(sx + u, sy + v)];
                    let taken = coverage(original[3]);
                    original[3] -= taken;
                    if original[3] == 0 {
                        original.0 = [0; 4];
                    }
                }
            }
        }
        if src != dst || !first {
            let map = |offset: i32, from: i32, to: i32| {
                ((i64::from(offset) * i64::from(to) + i64::from(from / 2)) / i64::from(from)) as i32
            };
            let left = map(x - src.x, src.w, dst.w);
            let top = map(y - src.y, src.h, dst.h);
            let target = Rect {
                x: dst.x - area.x + left,
                y: dst.y - area.y + top,
                w: map(x - src.x + w, src.w, dst.w) - left,
                h: map(y - src.y + h, src.h, dst.h) - top,
            };
            if !mark.shaped_patch() && (src.w, src.h) == (dst.w, dst.h) {
                image::imageops::replace(img, &*pixels, i64::from(target.x), i64::from(target.y));
            } else if target.w > 0 && target.h > 0 {
                annotations::paste(img, target, pixels);
            }
        }
        if source.uses == 0 {
            source.pixels = None;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene() -> Scene {
        Scene {
            frame: render(RgbaImage::from_fn(160, 110, |x, y| {
                image::Rgba([x as u8, y as u8, 93, 255])
            })),
            crop: Mark {
                patch: None,
                picture: None,
                style: Default::default(),
                tool: Tool::Crop,
                points: vec![(0, 0), (160, 110)],
                width: 2,
                text: String::new(),
                color: 0,
            },
            marks: vec![],
            effects: None,
            font: Default::default(),
        }
    }

    #[test]
    fn resized_lift_copies_share_the_original_and_never_resample_one_another() {
        for shape in [
            Tool::Crop,
            Tool::Oval,
            Tool::Rounded,
            Tool::Polygon,
            Tool::Lasso,
        ] {
            let mut s = scene();
            let raw = s.flatten();
            let points = if matches!(shape, Tool::Polygon | Tool::Lasso) {
                vec![(10, 10), (30, 10), (20, 30)]
            } else {
                vec![(10, 10), (30, 30)]
            };
            let mut first = Mark {
                tool: shape,
                points,
                ..s.crop.clone()
            }
            .into_patch(false)
            .unwrap();
            let src = first.patch_source().unwrap();
            first.resize(Rect {
                x: 15,
                y: 12,
                w: 32,
                h: 22,
            });
            let mut second = first.clone();
            second.tool = Tool::Clone(Some(src));
            second.resize(Rect {
                x: 55,
                y: 45,
                w: 40,
                h: 50,
            });
            let mut third = second.clone();
            third.resize(Rect {
                x: 105,
                y: 17,
                ..src
            });
            s.marks = vec![first, second, third];
            let output = s.flatten();
            assert_eq!(output[(115, 24)], raw[(20, 17)]);
            assert_eq!(output[(20, 11)].0, [0; 4]);
            assert!((19..=21).contains(&output[(75, 64)].0[0]));
            assert!(s.marks[1].has_lift(&s.marks));
            s.marks[0].tool = Tool::Clone(Some(src));
            assert!(!s.marks[1].has_lift(&s.marks));
            assert_eq!(s.flatten()[(20, 11)], raw[(20, 11)]);
            s.marks[0].tool = Tool::Lift(Some(src));
            if shape != Tool::Crop {
                assert_eq!(output[(56, 92)], raw[(56, 92)]);
            }
            s.marks[0].resize(Rect {
                x: 80,
                y: 8,
                w: 9,
                h: 23,
            });
            s.marks[1].resize(Rect {
                x: 80,
                y: 48,
                w: 17,
                h: 28,
            });
            let changed = s.flatten();
            assert_eq!(changed[(115, 24)], raw[(20, 17)]);
            let (r, preview) = s.preview();
            let tile =
                image::imageops::crop_imm(&changed, r.x as u32, r.y as u32, r.w as u32, r.h as u32)
                    .to_image();
            assert!(render(tile).as_bytes(0) == preview.as_bytes(0));
            s.marks.push(Mark {
                tool: Tool::Hide,
                points: vec![(15, 12), (25, 23)],
                ..s.crop.clone()
            });
            assert_eq!(s.flatten()[(115, 24)].0, [16, 17, 20, 255]);
        }
    }

    #[test]
    fn reframing_warns_only_for_visible_copies_and_never_samples_excluded_pixels() {
        let mut s = scene();
        let mut copy = Mark {
            points: vec![(10, 10), (40, 40)],
            ..s.crop.clone()
        }
        .into_patch(true)
        .unwrap();
        copy.shift(70, 30);
        s.marks.push(copy);
        assert!(!s.clips_patch_source());
        assert_eq!(s.flatten()[(90, 50)].0, [20, 20, 93, 255]);
        for left in [25, 50] {
            s.crop.points = vec![(left, 10), (145, 90)];
            assert!(s.clips_patch_source());
            assert_eq!(s.flatten()[((90 - left) as u32, 40)].0, [90, 50, 93, 255]);
        }
        s.crop.points = vec![(50, 10), (75, 90)];
        assert!(!s.clips_patch_source());
        s.crop.points = vec![(0, 0), (160, 110)];
        assert_eq!(s.flatten()[(90, 50)].0, [20, 20, 93, 255]);
    }

    #[test]
    fn scaled_copies_clip_to_the_selected_pixels_and_preserve_transparency() {
        let mut s = scene();
        s.crop.points = vec![(20, 10), (150, 100)];
        s.frame = render(RgbaImage::from_fn(160, 110, |x, _| {
            image::Rgba(if x < 20 {
                [255, 0, 0, 255]
            } else if x < 40 {
                [0, 0, 255, 128]
            } else {
                [0; 4]
            })
        }));
        let mut piece = Mark {
            tool: Tool::Crop,
            points: vec![(10, 20), (40, 40)],
            ..s.crop.clone()
        }
        .into_patch(true)
        .unwrap();
        piece.resize(Rect {
            x: 60,
            y: 40,
            w: 60,
            h: 35,
        });
        let mut other = piece.clone();
        other.resize(Rect {
            x: 100,
            y: 12,
            w: 30,
            h: 24,
        });
        s.marks = vec![piece, other];
        let image = s.flatten();
        // The left third lies outside the crop; stretching does not pull it in.
        assert_eq!(image[(59, 45)].0, [0; 4]);
        assert_eq!(image[(70, 45)].0, [0, 0, 255, 128]);
        assert_eq!(image[(89, 12)].0, [0; 4]);
        assert_eq!(image[(97, 12)].0, [0, 0, 255, 128]);
        assert!(!image.pixels().any(|p| p[0] == 255));
    }

    #[test]
    fn repeated_copies_charge_each_shared_source_only_once() {
        let make_patch = || {
            Mark {
                points: vec![(0, 0), (3840, 2160)],
                ..scene().crop
            }
            .into_patch(true)
            .unwrap()
        };
        let first = make_patch();
        let mut layers = vec![first.clone(); 100];
        assert!(first.can_duplicate_patch(&layers));
        let other = make_patch();
        layers.push(other.clone());
        assert!(!other.can_duplicate_patch(&layers));
        assert!(first.can_duplicate_patch(&layers));
        assert!(
            layers
                .iter()
                .all(|m| m.picture.is_none() && m.points.len() == 2)
        );
    }

    #[test]
    fn shaped_move_and_clone_match_preview_without_touching_corners() {
        for tool in [Tool::Oval, Tool::Rounded, Tool::Polygon, Tool::Lasso] {
            for copy in [false, true] {
                let mut s = scene();
                let original = s.flatten();
                let points = if matches!(tool, Tool::Polygon | Tool::Lasso) {
                    vec![(10, 10), (50, 10), (30, 50)]
                } else {
                    vec![(10, 10), (50, 50)]
                };
                let mut m = Mark {
                    tool,
                    points,
                    ..s.crop.clone()
                }
                .into_patch(copy)
                .unwrap();
                m.shift(64, 14);
                s.marks.push(m);
                let output = s.flatten();
                assert_eq!(
                    output[(30, 23)].0,
                    if copy { original[(30, 23)].0 } else { [0; 4] }
                );
                assert_eq!(output[(94, 37)], original[(30, 23)]);
                for p in [(11, 49), (75, 63)] {
                    assert_eq!(output[p], original[p]);
                }
                let (r, preview) = s.preview();
                let expected = render(
                    image::imageops::crop_imm(
                        &output, r.x as u32, r.y as u32, r.w as u32, r.h as u32,
                    )
                    .to_image(),
                );
                assert!(expected.as_bytes(0).unwrap() == preview.as_bytes(0).unwrap());
            }
        }
    }

    #[test]
    fn overlapping_moves_preserve_original_pixels_in_every_direction() {
        for (dx, dy) in [(7, 0), (-7, 0), (0, 9), (0, -9), (6, -9), (-6, 9)] {
            let mut s = scene();
            let mut m = Mark {
                tool: Tool::Polygon,
                points: vec![(20, 20), (60, 20), (60, 60), (20, 60)],
                ..s.crop.clone()
            }
            .into_patch(false)
            .unwrap();
            m.shift(dx, dy);
            s.marks.push(m);
            let output = s.flatten();
            for y in 20..60 {
                for x in 20..60 {
                    assert_eq!(
                        output[((x + dx) as u32, (y + dy) as u32)].0,
                        [x as u8, y as u8, 93, 255]
                    );
                }
            }
        }
    }

    #[test]
    fn clipped_source_never_reads_beyond_the_crop() {
        let mut s = scene();
        s.crop.points = vec![(20, 20), (120, 80)];
        let mut m = Mark {
            tool: Tool::Lasso,
            points: vec![(10, 10), (50, 10), (50, 50), (10, 50)],
            ..s.crop.clone()
        }
        .into_patch(true)
        .unwrap();
        m.shift(80, 40);
        s.marks.push(m);
        let out = s.flatten();
        assert_eq!(out[(79, 42)].0, [99, 62, 93, 255]);
        assert_eq!(out[(82, 39)].0, [102, 59, 93, 255]);
        assert_eq!(out[(82, 42)].0, [22, 22, 93, 255]);
    }

    #[test]
    fn crossing_lassos_are_valid_but_straight_lines_are_not() {
        let mut m = scene().crop;
        m.tool = Tool::Lasso;
        m.points = vec![(1, 1), (1, 1), (5, 5), (10, 10)];
        assert!(m.clone().into_patch(false).is_none());
        m.points = vec![(1, 1), (10, 10), (10, 1), (1, 10)];
        assert!(m.into_patch(false).is_some());
    }

    #[test]
    fn clone_keeps_alpha_and_respects_later_redactions() {
        let mut s = scene();
        s.frame = render(RgbaImage::from_fn(160, 110, |x, _| {
            image::Rgba([100, 120, 130, if x < 60 { 128 } else { 0 }])
        }));
        let mut m = Mark {
            tool: Tool::Oval,
            points: vec![(10, 10), (50, 50)],
            ..s.crop.clone()
        }
        .into_patch(true)
        .unwrap();
        m.shift(60, 0);
        s.marks.push(m);
        let output = s.flatten();
        assert_eq!(output[(90, 30)].0, [100, 120, 130, 128]);
        assert_eq!(output[(70, 10)].0, [0; 4]);
        assert!(output.pixels().any(|p| (1..128).contains(&p.0[3])));
        s.marks.push(Mark {
            tool: Tool::Hide,
            points: vec![(20, 20), (40, 40)],
            ..s.crop.clone()
        });
        assert_eq!(s.flatten()[(90, 30)].0, [16, 17, 20, 255]);
    }
}
