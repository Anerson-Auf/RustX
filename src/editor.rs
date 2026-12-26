use crate::native::Rect;
use gpui_kit::RenderImage;
use image::{Frame, RgbaImage};
use std::sync::Arc;
use tiny_skia::{FillRule, Paint, PathBuilder, PixmapMut, Stroke, Transform};
pub type Pt = (i32, i32);
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Crop,
    Oval,
    Lasso,
    Polygon,
    Rounded,
    Move,
    Box,
    Ring,
    Pen,
    Line,
    Arrow,
    Highlight,
    Hide,
    Pixel,
    Blur,
    Zoom,
    Spot,
    Step,
    Text,
    Pick,
    Cut,
    Lift(Option<Rect>),
    Clone(Option<Rect>),
}
impl Tool {
    pub fn selects(self) -> bool {
        matches!(
            self,
            Self::Crop | Self::Oval | Self::Lasso | Self::Rounded | Self::Polygon
        )
    }
}
#[derive(Clone)]
pub struct Mark {
    pub tool: Tool,
    pub points: Vec<Pt>,
    pub color: u32,
    pub text: String,
    pub width: i32,
}
impl Mark {
    pub fn bounds(&self) -> Rect {
        let (mut x, mut y) = self.points[0];
        let (mut right, mut bottom) = (x, y);
        for &(a, b) in &self.points {
            x = x.min(a);
            y = y.min(b);
            right = right.max(a);
            bottom = bottom.max(b);
        }
        Rect {
            x,
            y,
            w: (right - x).max(1),
            h: (bottom - y).max(1),
        }
    }
    pub fn shift(&mut self, dx: i32, dy: i32) {
        for p in &mut self.points {
            p.0 += dx;
            p.1 += dy
        }
    }
    pub fn resize(&mut self, r: Rect) {
        let old = self.bounds();
        for (x, y) in &mut self.points {
            *x = r.x + (*x - old.x) * r.w / old.w;
            *y = r.y + (*y - old.y) * r.h / old.h;
        }
    }
    pub fn outline(&self) -> Vec<Pt> {
        let mut points = self.points.clone();
        let r = self.bounds();
        match self.tool {
            Tool::Lasso | Tool::Polygon => points.push(points[0]),
            Tool::Rounded => {
                let radius = (self.width * 6).min(r.w / 2).min(r.h / 2);
                points.clear();
                for (i, (x, y)) in [
                    (r.x + r.w - radius, r.y + r.h - radius),
                    (r.x + radius, r.y + r.h - radius),
                    (r.x + radius, r.y + radius),
                    (r.x + r.w - radius, r.y + radius),
                ]
                .into_iter()
                .enumerate()
                {
                    for j in 0..=12 {
                        let angle = std::f32::consts::FRAC_PI_2 * (i as f32 + j as f32 / 12.);
                        points.push((
                            x + (angle.cos() * radius as f32).round() as i32,
                            y + (angle.sin() * radius as f32).round() as i32,
                        ))
                    }
                }
                points.push(points[0])
            }
            Tool::Line | Tool::Pen => {}
            Tool::Arrow => {
                let (x, y) = points[0];
                let (a, b) = *points.last().unwrap();
                let theta = ((y - b) as f32).atan2((x - a) as f32);
                for t in [theta - 0.48, theta + 0.48] {
                    points.push((a + (t.cos() * 18.) as i32, b + (t.sin() * 18.) as i32));
                    points.push((a, b));
                }
            }
            Tool::Oval | Tool::Ring => {
                points = (0..=96)
                    .map(|i| {
                        let t = std::f32::consts::TAU * i as f32 / 96.;
                        (
                            r.x + ((1. + t.cos()) * r.w as f32 / 2.) as i32,
                            r.y + ((1. + t.sin()) * r.h as f32 / 2.) as i32,
                        )
                    })
                    .collect()
            }
            _ => {
                points = vec![
                    (r.x, r.y),
                    (r.x + r.w, r.y),
                    (r.x + r.w, r.y + r.h),
                    (r.x, r.y + r.h),
                    (r.x, r.y),
                ]
            }
        }
        points
    }
    fn path(&self, origin: Rect) -> Option<tiny_skia::Path> {
        let mut path = PathBuilder::new();
        for (i, (x, y)) in self.outline().into_iter().enumerate() {
            let (a, b) = ((x - origin.x) as f32, (y - origin.y) as f32);
            if i == 0 {
                path.move_to(a, b)
            } else {
                path.line_to(a, b)
            }
        }
        path.finish()
    }
    fn draw(
        &self,
        img: &mut RgbaImage,
        origin: Rect,
        font: &std::cell::OnceCell<Option<fontdue::Font>>,
    ) {
        let (w, h) = img.dimensions();
        let mut r = self.bounds();
        r.x -= origin.x;
        r.y -= origin.y;
        let x = r.x.clamp(0, w as i32) as u32;
        let y = r.y.clamp(0, h as i32) as u32;
        let width = ((r.x + r.w).clamp(0, w as i32) as u32).saturating_sub(x);
        let height = ((r.y + r.h).clamp(0, h as i32) as u32).saturating_sub(y);
        let fill = matches!(self.tool, Tool::Highlight | Tool::Hide | Tool::Step);
        match self.tool {
            Tool::Pixel | Tool::Blur | Tool::Zoom => {
                if width == 0 || height == 0 {
                    return;
                }
                use image::imageops::{self, FilterType};
                let mut patch = imageops::crop_imm(img, x, y, width, height).to_image();
                match self.tool {
                    Tool::Pixel => {
                        let block = (self.width * 4) as u32;
                        let small = imageops::resize(
                            &patch,
                            (width / block).max(1),
                            (height / block).max(1),
                            FilterType::Triangle,
                        );
                        patch = imageops::resize(&small, width, height, FilterType::Nearest);
                    }
                    Tool::Blur => patch = imageops::fast_blur(&patch, self.width as f32 * 2.),
                    _ => {
                        let middle = imageops::crop_imm(
                            &patch,
                            width / 4,
                            height / 4,
                            (width / 2).max(1),
                            (height / 2).max(1),
                        )
                        .to_image();
                        patch = imageops::resize(&middle, width, height, FilterType::Triangle);
                    }
                }
                imageops::replace(img, &patch, x as i64, y as i64);
                return;
            }
            Tool::Spot => {
                for (a, b, p) in img.enumerate_pixels_mut() {
                    if a < x || b < y || a >= x + width || b >= y + height {
                        for c in &mut p.0[..3] {
                            *c /= 3
                        }
                    }
                }
                return;
            }
            Tool::Lift(source) | Tool::Clone(source) => {
                let Some(src) = source else { return };
                // Sample the composited layer before clearing, including earlier redactions.
                let dx = r.x - (src.x - origin.x);
                let dy = r.y - (src.y - origin.y);
                if (dx, dy) == (0, 0) {
                    return;
                }
                let sx = (src.x - origin.x).clamp(0, w as i32);
                let sy = (src.y - origin.y).clamp(0, h as i32);
                let end_x = (src.x + src.w - origin.x).min(w as i32);
                let end_y = (src.y + src.h - origin.y).min(h as i32);
                if end_x <= sx || end_y <= sy {
                    return;
                }
                let patch = image::imageops::crop_imm(
                    img,
                    sx as u32,
                    sy as u32,
                    (end_x - sx) as u32,
                    (end_y - sy) as u32,
                )
                .to_image();
                if matches!(self.tool, Tool::Lift(_)) {
                    for row in sy..end_y {
                        let i = (row as usize * w as usize + sx as usize) * 4;
                        let raw: &mut [u8] = img.as_mut();
                        raw[i..i + (end_x - sx) as usize * 4].fill(0);
                    }
                }
                image::imageops::replace(img, &patch, (sx + dx) as i64, (sy + dy) as i64);
                return;
            }
            Tool::Cut => {
                for row in y..y + height {
                    for col in x..x + width {
                        img.put_pixel(col, row, image::Rgba([0; 4]));
                    }
                }
                return;
            }
            _ => {}
        }
        let color = if self.tool == Tool::Hide {
            0x101114
        } else {
            self.color
        };
        let [_, red, green, blue] = color.to_be_bytes();
        let mut paint = Paint::default();
        paint.set_color_rgba8(
            red,
            green,
            blue,
            if self.tool == Tool::Highlight {
                110
            } else {
                255
            },
        );
        if self.tool != Tool::Text {
            let path = if self.tool == Tool::Step {
                PathBuilder::from_circle(r.x as f32, r.y as f32, 16.)
            } else {
                self.path(origin)
            };
            if let Some(path) = path {
                let mut pix = PixmapMut::from_bytes(img.as_mut(), w, h).unwrap();
                if fill {
                    pix.fill_path(
                        &path,
                        &paint,
                        FillRule::EvenOdd,
                        Transform::identity(),
                        None,
                    )
                } else {
                    let stroke = Stroke {
                        width: self.width as f32,
                        line_cap: tiny_skia::LineCap::Round,
                        line_join: tiny_skia::LineJoin::Round,
                        ..Default::default()
                    };
                    pix.stroke_path(&path, &paint, &stroke, Transform::identity(), None)
                }
            }
        }
        if !self.text.is_empty() {
            let step = self.tool == Tool::Step;
            let col = if step {
                [255, 255, 255]
            } else {
                [red, green, blue]
            };
            if let Some(font) = font.get_or_init(load_font) {
                draw_text(img, (r.x, r.y), &self.text, col, step, self.width, font)
            }
        }
    }
}
fn load_font() -> Option<fontdue::Font> {
    let path = std::path::PathBuf::from(std::env::var_os("WINDIR")?).join("Fonts/segoeuib.ttf");
    fontdue::Font::from_bytes(std::fs::read(path).ok()?, fontdue::FontSettings::default()).ok()
}
fn draw_text(
    image: &mut RgbaImage,
    (mut x, y): Pt,
    text: &str,
    color: [u8; 3],
    step: bool,
    weight: i32,
    font: &fontdue::Font,
) {
    let size = if step { 17. } else { 14. + 3. * weight as f32 };
    if step {
        x -= (text.len() as i32) * 5
    }
    for c in text.chars() {
        let (m, alpha) = font.rasterize(c, size);
        for (i, a) in alpha.iter().enumerate() {
            let px = x + m.xmin + (i % m.width) as i32;
            let py = y + if step { 6 } else { size as i32 } - m.ymin - m.height as i32
                + (i / m.width) as i32;
            if let Some(p) = image.get_pixel_mut_checked(px as u32, py as u32) {
                for (ch, v) in p.0.iter_mut().zip(color) {
                    *ch = ((*ch as u32 * (255 - *a as u32) + v as u32 * (*a as u32)) / 255) as u8
                }
            }
        }
        x += m.advance_width.round() as i32;
    }
}
pub fn render(mut img: RgbaImage) -> Arc<RenderImage> {
    for p in img.pixels_mut() {
        p.0.swap(0, 2)
    }
    Arc::new(RenderImage::new([Frame::new(img)]))
}
#[derive(Clone)]
pub struct Scene {
    pub frame: Arc<RenderImage>,
    pub crop: Mark,
    pub marks: Vec<Mark>,
}
impl Scene {
    pub fn sample(&self, (x, y): Pt) -> u32 {
        let s = self.frame.size(0);
        let i = (y.clamp(0, s.height.0 - 1) * s.width.0 + x.clamp(0, s.width.0 - 1)) as usize * 4;
        let p = &self.frame.as_bytes(0).unwrap()[i..i + 4];
        u32::from_be_bytes([0, p[2], p[1], p[0]])
    }
    pub fn regions(&self) -> impl Iterator<Item = &Mark> {
        self.marks.iter().filter(|m| m.tool.selects())
    }
    pub fn bounds(&self) -> Rect {
        self.regions().fold(self.crop.bounds(), |a, mark| {
            let b = mark.bounds();
            let x = a.x.min(b.x);
            let y = a.y.min(b.y);
            Rect {
                x,
                y,
                w: (a.x + a.w).max(b.x + b.w) - x,
                h: (a.y + a.h).max(b.y + b.h) - y,
            }
        })
    }
    pub fn shaped(&self) -> bool {
        self.crop.tool != Tool::Crop || self.regions().next().is_some()
    }
    pub fn flatten(&self) -> RgbaImage {
        let r = self.bounds();
        let w = self.frame.size(0).width.0 as usize;
        let bytes = self.frame.as_bytes(0).unwrap();
        let mut img = RgbaImage::new(r.w as u32, r.h as u32);
        for (y, row) in img.chunks_exact_mut(4 * r.w as usize).enumerate() {
            let start = ((r.y as usize + y) * w + r.x as usize) * 4;
            row.copy_from_slice(&bytes[start..start + row.len()]);
            for p in row.as_chunks_mut::<4>().0 {
                p.swap(0, 2)
            }
        }
        let font = std::cell::OnceCell::new();
        for mark in self.marks.iter().filter(|m| !m.tool.selects()) {
            mark.draw(&mut img, r, &font)
        }
        if self.shaped() {
            // Compositing each shape into one mask keeps overlaps opaque.
            let mut mask = tiny_skia::Mask::new(r.w as u32, r.h as u32).unwrap();
            for region in std::iter::once(&self.crop).chain(self.regions()) {
                if let Some(path) = region.path(r) {
                    mask.fill_path(&path, FillRule::EvenOdd, true, Transform::identity());
                }
            }
            for (p, a) in img.pixels_mut().zip(mask.data()) {
                p.0[3] = p.0[3].min(*a);
                if p.0[3] == 0 {
                    p.0 = [0; 4]
                }
            }
        }
        img
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn scene(tool: Tool) -> Scene {
        Scene {
            frame: render(RgbaImage::from_pixel(
                100,
                80,
                image::Rgba([233, 54, 10, 255]),
            )),
            crop: Mark {
                tool,
                points: vec![(10, 10), (80, 70)],
                color: 0,
                text: String::new(),
                width: 3,
            },
            marks: vec![],
        }
    }
    #[test]
    fn union_has_empty_gaps_and_keeps_intersections() {
        let mut s = scene(Tool::Rounded);
        s.crop.points = vec![(0, 0), (35, 40)];
        s.marks.push(Mark {
            tool: Tool::Polygon,
            points: vec![(60, 10), (95, 10), (60, 50)],
            ..s.crop.clone()
        });
        let image = s.flatten();
        assert_eq!(image.dimensions(), (95, 50));
        for pt in [(0, 0), (45, 20), (90, 45)] {
            assert_eq!(image[pt].0, [0; 4])
        }
        assert_eq!(image[(62, 14)].0, [233, 54, 10, 255]);
        s.marks[0].shift(-40, 0);
        assert_eq!(s.flatten()[(24, 18)].0, [233, 54, 10, 255]);
    }
    #[test]
    fn ellipse_removes_outside_data() {
        let s = scene(Tool::Oval);
        assert_eq!(s.sample((30, 30)), 0xe9360a);
        let img = s.flatten();
        assert_eq!(img.dimensions(), (70, 60));
        assert_eq!(img[(0, 0)].0, [0; 4]);
        assert_eq!(img[(30, 30)].0, [233, 54, 10, 255]);
    }
    #[test]
    fn lift_preserves_redaction_even_with_overlap_and_crop() {
        let mut s = scene(Tool::Crop);
        let mut piece = Mark {
            tool: Tool::Hide,
            points: vec![(5, 20), (35, 40)],
            ..s.crop.clone()
        };
        s.marks.push(piece.clone());
        piece.tool = Tool::Lift(Some(piece.bounds()));
        piece.shift(15, 4);
        s.marks.push(piece);
        let img = s.flatten();
        assert_eq!(img[(0, 10)].0, [0; 4]);
        assert_eq!(img[(18, 16)].0, [16, 17, 20, 255]);
        assert_eq!(img[(39, 33)].0, [16, 17, 20, 255]);
        assert_eq!(img[(40, 33)].0, [233, 54, 10, 255]);
        let mut piece = s.marks.pop().unwrap();
        assert_eq!(s.flatten()[(0, 10)].0, [16, 17, 20, 255]);
        let Tool::Lift(source) = piece.tool else {
            panic!()
        };
        piece.tool = Tool::Clone(source);
        s.marks.push(piece);
        let clone = s.flatten();
        assert_eq!(clone[(0, 10)].0, [16, 17, 20, 255]);
        assert_eq!(clone[(39, 33)].0, [16, 17, 20, 255]);
    }
    #[test]
    fn lasso_and_redaction() {
        let mut s = scene(Tool::Lasso);
        s.crop.points.push((10, 70));
        s.marks.push(Mark {
            tool: Tool::Hide,
            points: vec![(11, 50), (20, 69)],
            ..s.crop.clone()
        });
        let img = s.flatten();
        assert_eq!(img[(65, 1)].0, [0; 4]);
        assert_eq!(img[(5, 45)].0, [16, 17, 20, 255]);
    }
}
