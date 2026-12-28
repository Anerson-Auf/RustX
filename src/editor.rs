mod annotations;
mod label;
pub use label::{TextBackdrop, TextStyle};
mod patch;
use crate::native::Rect;
use gpui_kit::RenderImage;
use image::{Frame, Pixel, RgbaImage};
use std::sync::Arc;
use tiny_skia::{FillRule, Paint, PathBuilder, PixmapMut, Stroke, Transform};
pub type Pt = (i32, i32);
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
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
    Balloon,
    Pointer,
    Erase,
    Picture,
    Emoji,
    Pan,
    Ruler,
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
    pub style: TextStyle,
    pub picture: Option<Arc<RgbaImage>>,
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
        if self.shaped_patch() {
            return points;
        }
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
            Tool::Line | Tool::Pen | Tool::Ruler => {}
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
        font: &std::sync::OnceLock<Option<fontdue::Font>>,
    ) {
        let (w, h) = img.dimensions();
        let mut r = self.bounds();
        r.x -= origin.x;
        r.y -= origin.y;
        let x = r.x.clamp(0, w as i32) as u32;
        let y = r.y.clamp(0, h as i32) as u32;
        let width = ((r.x + r.w).clamp(0, w as i32) as u32).saturating_sub(x);
        let height = ((r.y + r.h).clamp(0, h as i32) as u32).saturating_sub(y);
        let fill = matches!(self.tool, Tool::Highlight | Tool::Step);
        match self.tool {
            Tool::Erase => {
                annotations::erase(img, x, y, width, height);
                return;
            }
            Tool::Pointer => {
                annotations::cursor(img, (r.x, r.y), self.width);
                return;
            }
            Tool::Picture => {
                if let Some(pic) = &self.picture {
                    annotations::paste(img, r, pic);
                }
                return;
            }
            Tool::Balloon => {
                if !self.text.is_empty()
                    && let Some(font) = font.get_or_init(load_font)
                {
                    let [_, red, green, blue] = self.color.to_be_bytes();
                    annotations::balloon(
                        img,
                        (r.x, r.y),
                        &self.text,
                        [red, green, blue],
                        self.style.size,
                        font,
                    );
                }
                return;
            }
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
                if self.shaped_patch() {
                    self.draw_patch(img, origin, src);
                    return;
                }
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
            Tool::Cut | Tool::Hide => {
                let pixel = if self.tool == Tool::Hide {
                    image::Rgba([16, 17, 20, 255])
                } else {
                    image::Rgba([0; 4])
                };
                for row in y..y + height {
                    for col in x..x + width {
                        img.put_pixel(col, row, pixel);
                    }
                }
                return;
            }
            _ => {}
        }
        let [_, red, green, blue] = self.color.to_be_bytes();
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
                draw_text(img, (r.x, r.y), &self.text, col, step, self.style, font)
            }
        }
    }
}
fn load_font() -> Option<fontdue::Font> {
    let path = std::path::PathBuf::from(std::env::var_os("WINDIR")?).join("Fonts/segoeuib.ttf");
    fontdue::Font::from_bytes(std::fs::read(path).ok()?, fontdue::FontSettings::default()).ok()
}
const STEP_FONT: u8 = 17;

fn step_origin((x, y): Pt, digits: &str) -> Pt {
    (x - digits.len() as i32 * 5, y + 6 - i32::from(STEP_FONT))
}

fn draw_text(
    image: &mut RgbaImage,
    (x, y): Pt,
    text: &str,
    color: [u8; 3],
    step: bool,
    style: TextStyle,
    font: &fontdue::Font,
) {
    let size = f32::from(if step { STEP_FONT } else { style.size });
    let (start, y) = if step {
        step_origin((x, y), text)
    } else {
        (x, y)
    };
    let pad = style.padding();
    let contrast = label::contrast(color);
    if !step && style.backdrop == TextBackdrop::Panel {
        let r = annotations::label_bounds((x, y), text, style.size, Some(font), None);
        let pixel = image::Rgba([contrast[0], contrast[1], contrast[2], 232]);
        for row in (r.y - pad).max(0)..(r.y + r.h + pad).min(image.height() as i32) {
            for col in (r.x - pad).max(0)..(r.x + r.w + pad).min(image.width() as i32) {
                image[(col as u32, row as u32)].blend(&pixel);
            }
        }
    }
    // Outline first so adjacent glyphs never cover the preceding letter.
    let outline = !step && style.backdrop == TextBackdrop::Outline;
    for pass in (0..=u8::from(outline)).rev() {
        let (mut x, mut y) = (start, y);
        for c in text.chars() {
            if c == '\n' {
                x = start;
                y += size as i32 + 6;
                continue;
            }
            let (m, alpha) = font.rasterize(c, size);
            for (i, a) in alpha.iter().enumerate() {
                let px = x + m.xmin + (i % m.width) as i32;
                let py = y + size as i32 - m.ymin - m.height as i32 + (i / m.width) as i32;
                if *a == 0 {
                    continue;
                }
                if pass == 1 {
                    for dy in [-pad, 0, pad] {
                        for dx in [-pad, 0, pad] {
                            if let Some(p) =
                                image.get_pixel_mut_checked((px + dx) as u32, (py + dy) as u32)
                            {
                                p.blend(&image::Rgba([contrast[0], contrast[1], contrast[2], *a]));
                            }
                        }
                    }
                } else if let Some(p) = image.get_pixel_mut_checked(px as u32, py as u32) {
                    p.blend(&image::Rgba([color[0], color[1], color[2], *a]));
                }
            }
            x += m.advance_width.round() as i32;
        }
    }
}
pub fn clear_transparent(img: &mut RgbaImage) {
    for p in img.pixels_mut() {
        if p.0[3] == 0 {
            p.0 = [0; 4];
        }
    }
}
pub fn render(mut img: RgbaImage) -> Arc<RenderImage> {
    for p in img.pixels_mut() {
        if p.0[3] == 0 {
            p.0 = [0; 4];
        } else {
            p.0.swap(0, 2)
        }
    }
    Arc::new(RenderImage::new([Frame::new(img)]))
}
#[derive(Clone)]
pub struct Scene {
    pub effects: Option<crate::effects::Chain>,
    pub font: Arc<std::sync::OnceLock<Option<fontdue::Font>>>,
    pub frame: Arc<RenderImage>,
    pub crop: Mark,
    pub marks: Vec<Mark>,
}
impl Scene {
    pub fn object_bounds(&self, m: &Mark) -> Rect {
        let mut r = m.bounds();
        match m.tool {
            Tool::Balloon | Tool::Text => {
                let mut label = self.label_layout(m).bounds;
                let bottom = r.y.max(label.y + label.h);
                label.y = label.y.min(r.y);
                label.h = bottom - label.y;
                return label;
            }
            Tool::Pointer => {
                let scale = 0.75 + m.width as f32 / 8.;
                r.w = (19. * scale).ceil() as i32;
                r.h = (27. * scale).ceil() as i32;
            }
            Tool::Step => {
                r.x -= 16;
                r.y -= 16;
                r.w = 32;
                r.h = 32;
            }
            _ => {}
        }
        r
    }
    pub fn plain(&self) -> bool {
        self.crop.tool == Tool::Crop && self.marks.is_empty() && self.effects.is_none()
    }
    pub fn sample(&self, p: Pt, preview: Option<&RenderImage>) -> Option<u32> {
        self.sampler(preview)(p)
    }
    // Resolve the composited patch once per magnifier frame, not once per pixel.
    pub fn sampler<'a>(
        &'a self,
        preview: Option<&'a RenderImage>,
    ) -> impl Fn(Pt) -> Option<u32> + 'a {
        let plain = self.plain();
        let area = self.bounds();
        let patch = preview.and_then(|image| {
            let size = image.size(0);
            let r = if (size.width.0, size.height.0) == (area.w, area.h) {
                area
            } else {
                self.preview_rect()
            };
            if (size.width.0, size.height.0) != (r.w, r.h) {
                return None;
            }
            Some((image, r))
        });
        move |(x, y)| {
            let (image, x, y) = if plain {
                (self.frame.as_ref(), x, y)
            } else {
                let (image, r) = patch?;
                if !(area.x..area.x + area.w).contains(&x)
                    || !(area.y..area.y + area.h).contains(&y)
                {
                    return None;
                }
                if (r.x..r.x + r.w).contains(&x) && (r.y..r.y + r.h).contains(&y) {
                    (image, x - r.x, y - r.y)
                } else {
                    (self.frame.as_ref(), x, y)
                }
            };
            let s = image.size(0);
            if !(0..s.width.0).contains(&x) || !(0..s.height.0).contains(&y) {
                return None;
            }
            let i = (y * s.width.0 + x) as usize * 4;
            let p = &image.as_bytes(0)?[i..i + 4];
            (p[3] != 0).then(|| u32::from_be_bytes([0, p[2], p[1], p[0]]))
        }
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
    pub fn preview_rect(&self) -> Rect {
        let area = self.bounds();
        if self.shaped() {
            return area;
        }
        let (mut x, mut y, mut right, mut bottom) =
            (area.x + area.w, area.y + area.h, area.x, area.y);
        let mut include = |bounds: Rect, pad: i32| {
            x = x.min(bounds.x - pad);
            y = y.min(bounds.y - pad);
            right = right.max(bounds.x + bounds.w + pad);
            bottom = bottom.max(bounds.y + bounds.h + pad);
        };
        for mark in &self.marks {
            let pad = match mark.tool {
                Tool::Spot => return area,
                Tool::Step => {
                    // Numbered steps use a 16 px disc and center the digits
                    // separately from the stroke and text style.
                    let origin = mark.bounds();
                    include(origin, 18);
                    let digits = annotations::label_bounds(
                        step_origin((origin.x, origin.y), &mark.text),
                        &mark.text,
                        STEP_FONT,
                        self.font.get_or_init(load_font).as_ref(),
                        None,
                    );
                    include(digits, i32::from(STEP_FONT));
                    continue;
                }
                Tool::Text | Tool::Balloon => {
                    let origin = mark.bounds();
                    let balloon = mark.tool == Tool::Balloon;
                    // Position the balloon in the original crop first. A tile
                    // containing both the label and its pointer preserves the
                    // same side and edge clamping when it is rendered.
                    let mut label = annotations::label_bounds(
                        (origin.x - area.x, origin.y - area.y),
                        &mark.text,
                        mark.style.size,
                        self.font.get_or_init(load_font).as_ref(),
                        balloon.then_some((area.w as u32, area.h as u32)),
                    );
                    label.x += area.x;
                    label.y += area.y;
                    if balloon {
                        include(origin, 2);
                    }
                    // Leave one em for overhanging glyphs and combining marks.
                    include(label, i32::from(mark.style.size) + mark.style.padding());
                    continue;
                }
                Tool::Lift(Some(source)) | Tool::Clone(Some(source)) => {
                    include(source, 1);
                    1
                }
                Tool::Pointer => 56,
                Tool::Arrow => 26,
                Tool::Erase => 2,
                _ => mark.width + 2,
            };
            include(mark.bounds(), pad)
        }
        let x = x.max(area.x);
        let y = y.max(area.y);
        let w = right.min(area.x + area.w) - x;
        let h = bottom.min(area.y + area.h) - y;
        if w <= 0 || h <= 0 {
            Rect {
                x: area.x,
                y: area.y,
                w: 1,
                h: 1,
            }
        } else {
            Rect { x, y, w, h }
        }
    }
    pub fn preview(&self) -> (Rect, Arc<RenderImage>) {
        let area = self.preview_rect();
        (area, render(self.flatten_area(area)))
    }
    pub fn flatten(&self) -> RgbaImage {
        let pixels = self.flatten_area(self.bounds());
        match &self.effects {
            Some(chain) => chain.apply(pixels),
            None => pixels,
        }
    }
    fn flatten_area(&self, r: Rect) -> RgbaImage {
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
        // Exclude hidden source pixels before any patch or filter can sample them.
        let mask = self.shaped().then(|| {
            let mut mask = tiny_skia::Mask::new(r.w as u32, r.h as u32).unwrap();
            for region in std::iter::once(&self.crop).chain(self.regions()) {
                if let Some(path) = region.path(r) {
                    mask.fill_path(&path, FillRule::EvenOdd, true, Transform::identity());
                }
            }
            for (p, &a) in img.pixels_mut().zip(mask.data()) {
                if a == 0 {
                    p.0 = [0; 4];
                }
            }
            mask
        });
        let font = &self.font;
        if let Some(first) = self.marks.iter().position(|m| {
            matches!(
                m.tool,
                Tool::Lift(_)
                    | Tool::Clone(_)
                    | Tool::Pixel
                    | Tool::Zoom
                    | Tool::Blur
                    | Tool::Erase
            )
        }) {
            for hide in self.marks[first + 1..]
                .iter()
                .filter(|m| m.tool == Tool::Hide)
            {
                hide.draw(&mut img, r, font);
            }
        }
        for mark in self.marks.iter().filter(|m| !m.tool.selects()) {
            mark.draw(&mut img, r, font)
        }
        if let Some(mask) = mask {
            for (p, &a) in img.pixels_mut().zip(mask.data()) {
                p.0[3] = p.0[3].min(a);
            }
        }
        clear_transparent(&mut img);
        img
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn scene(tool: Tool) -> Scene {
        Scene {
            effects: None,
            font: Default::default(),
            frame: render(RgbaImage::from_pixel(
                100,
                80,
                image::Rgba([233, 54, 10, 255]),
            )),
            crop: Mark {
                picture: None,
                style: Default::default(),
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
    fn bounded_preview_matches_composited_frame_and_picker() {
        let mut s = scene(Tool::Crop);
        s.frame = render(RgbaImage::from_fn(720, 460, |x, y| {
            image::Rgba([x as u8, y as u8, 66, 255])
        }));
        s.crop.points = vec![(20, 20), (700, 430)];
        for tool in [
            Tool::Hide,
            Tool::Pixel,
            Tool::Arrow,
            Tool::Erase,
            Tool::Blur,
            Tool::Zoom,
            Tool::Highlight,
            Tool::Pointer,
            Tool::Cut,
            Tool::Lift(Some(Rect {
                x: 82,
                y: 96,
                w: 40,
                h: 30,
            })),
            Tool::Clone(Some(Rect {
                x: 82,
                y: 96,
                w: 40,
                h: 30,
            })),
        ] {
            s.marks = vec![Mark {
                tool,
                points: vec![(200, 210), (240, 240)],
                color: 0xfd7e30,
                ..s.crop.clone()
            }];
            let area = s.preview_rect();
            assert!(area.w * area.h < 50_000);
            let tile = s.flatten_area(area);
            let mut expected = s.clone();
            expected.marks.clear();
            let mut frame = expected.flatten();
            image::imageops::replace(
                &mut frame,
                &tile,
                (area.x - 20) as i64,
                (area.y - 20) as i64,
            );
            assert!(frame == s.flatten());
            let (_, preview) = s.preview();
            assert_eq!(s.sample((50, 50), Some(&preview)), Some(0x323242));
            let pixel = frame[(199, 199)].0;
            assert_eq!(
                s.sample((219, 219), Some(&preview)),
                (pixel[3] != 0).then(|| u32::from_be_bytes([0, pixel[0], pixel[1], pixel[2]]))
            );
            assert_eq!(s.sample((210, 215), None), None);
        }
        s.crop.tool = Tool::Oval;
        assert_eq!(s.preview_rect(), s.bounds());
    }
    #[test]
    fn label_preview_matches_the_full_export_with_clipping_and_overhangs() {
        let mut s = scene(Tool::Crop);
        s.frame = render(RgbaImage::from_fn(720, 460, |x, y| {
            image::Rgba([x as u8, y as u8, 66, 255])
        }));
        s.crop.points = vec![(20, 20), (700, 430)];
        let original = s.flatten();
        for (tool, text, backdrop) in [
            (Tool::Text, "jÁg\nЙу", TextBackdrop::Plain),
            (Tool::Text, "jÁg\nЙу", TextBackdrop::Panel),
            (Tool::Text, "jÁg\nЙу", TextBackdrop::Outline),
            (Tool::Step, "123", TextBackdrop::Plain),
            (Tool::Balloon, "jÁg\nЙу", TextBackdrop::Plain),
        ] {
            for point in [(210, 105), (21, 21), (644, 390), (350, 260)] {
                s.marks = vec![Mark {
                    tool,
                    points: vec![point; 2],
                    text: text.into(),
                    style: TextStyle { size: 36, backdrop },
                    color: 0xffffff,
                    ..s.crop.clone()
                }];
                let (area, tile) = s.preview();
                assert!(area.w * area.h < 50_000);
                let mut expected = original.clone();
                let mut pixels = RgbaImage::from_raw(
                    area.w as u32,
                    area.h as u32,
                    tile.as_bytes(0).unwrap().to_vec(),
                )
                .unwrap();
                for pixel in pixels.pixels_mut() {
                    pixel.0.swap(0, 2);
                }
                image::imageops::replace(
                    &mut expected,
                    &pixels,
                    i64::from(area.x - 20),
                    i64::from(area.y - 20),
                );
                assert!(
                    expected == s.flatten(),
                    "preview mismatch for {tool:?} at {point:?}"
                );
                assert_eq!(s.sample((50, 350), Some(&tile)), Some(0x325e42));
            }
        }
    }

    #[test]
    fn small_annotation_does_not_allocate_another_4k_frame() {
        let mut s = scene(Tool::Crop);
        s.crop.points = vec![(0, 0), (3840, 2160)];
        s.marks.push(Mark {
            tool: Tool::Hide,
            points: vec![(240, 300), (440, 360)],
            width: 4,
            ..s.crop.clone()
        });
        let area = s.preview_rect();
        assert_eq!((area.w, area.h), (212, 72));
        assert_eq!(area.w * area.h * 4, 61056);
        for (tool, text) in [(Tool::Step, "3"), (Tool::Balloon, "Save")] {
            s.marks[0].tool = tool;
            s.marks[0].text = text.into();
            s.marks[0].points = vec![(1920, 1080); 2];
            let tile = s.preview_rect();
            assert!(tile.w * tile.h * 4 < 128 * 1024);
        }
    }
    #[test]
    fn eraser_continues_rows_and_respects_later_masks() {
        let mut s = scene(Tool::Crop);
        let mut image = RgbaImage::from_fn(100, 80, |_, y| image::Rgba([y as u8, 60, 55, 255]));
        image[(24, 24)] = image::Rgba([255, 0, 0, 255]);
        s.frame = render(image);
        s.marks.push(Mark {
            tool: Tool::Erase,
            points: vec![(20, 20), (30, 30)],
            ..s.crop.clone()
        });
        assert_eq!(s.flatten()[(14, 14)].0, [24, 60, 55, 255]);
        let mut s = scene(Tool::Crop);
        s.marks.push(Mark {
            tool: Tool::Erase,
            points: vec![(10, 10), (79, 70)],
            ..s.crop.clone()
        });
        s.marks.push(Mark {
            tool: Tool::Hide,
            points: vec![(79, 10), (80, 70)],
            ..s.crop.clone()
        });
        assert!(s.flatten().pixels().all(|p| p.0 == [16, 17, 20, 255]));
    }
    #[test]
    fn pointer_and_balloon_stay_inside_shaped_crop() {
        for tool in [Tool::Pointer, Tool::Balloon] {
            let mut s = scene(Tool::Oval);
            let before = s.flatten();
            s.marks.push(Mark {
                tool,
                points: vec![(32, 25); 2],
                text: "A\nB".into(),
                ..s.crop.clone()
            });
            let result = s.flatten();
            assert_ne!(result, before);
            assert_eq!(result[(0, 0)].0, [0; 4]);
        }
    }
    #[test]
    fn label_backdrops_and_font_size_do_not_depend_on_line_width() {
        let mut s = scene(Tool::Crop);
        s.marks.push(Mark {
            tool: Tool::Text,
            points: vec![(20, 18); 2],
            text: "Aa".into(),
            color: 0xffffff,
            ..s.crop.clone()
        });
        let plain = s.flatten();
        let bounds = s.object_bounds(&s.marks[0]);
        s.marks[0].width = 10;
        assert_eq!(s.flatten(), plain);
        s.marks[0].style.backdrop = TextBackdrop::Panel;
        let panel = s.flatten();
        assert_ne!(panel[(6, 4)], plain[(6, 4)]);
        s.marks[0].style.backdrop = TextBackdrop::Outline;
        let outline = s.flatten();
        assert_ne!(outline, plain);
        assert_ne!(outline, panel);
        s.marks[0].style = TextStyle {
            size: 36,
            ..Default::default()
        };
        assert!(s.object_bounds(&s.marks[0]).h > bounds.h);
    }

    #[test]
    fn labels_and_numbered_steps_draw_on_cleared_pixels() {
        let mut s = scene(Tool::Crop);
        s.marks.push(Mark {
            tool: Tool::Cut,
            ..s.crop.clone()
        });
        for (tool, text, p) in [(Tool::Text, "OK", (12, 12)), (Tool::Step, "1", (62, 48))] {
            s.marks.push(Mark {
                tool,
                text: text.into(),
                points: vec![p, p],
                color: 0xff3300,
                ..s.crop.clone()
            });
        }
        let img = s.flatten();
        assert!(
            img.enumerate_pixels()
                .any(|(x, _, p)| x < 35 && p[0] > 0 && p[3] > 0)
        );
        assert!(
            img.enumerate_pixels()
                .any(|(x, _, p)| x > 40 && p[1] > 150 && p[3] == 255)
        );
        assert!(img.pixels().all(|p| p[3] != 0 || p.0 == [0; 4]));
    }

    #[test]
    fn magnifier_never_reads_raw_data_inside_masks_or_unrendered_edits() {
        let mut s = scene(Tool::Crop);
        s.marks.push(Mark {
            tool: Tool::Hide,
            points: vec![(25, 30), (40, 45)],
            ..s.crop.clone()
        });
        let (_, preview) = s.preview();
        {
            let pending = s.sampler(None);
            let ready = s.sampler(Some(&preview));
            for y in 30..45 {
                for x in 25..40 {
                    assert_eq!(pending((x, y)), None);
                    assert_eq!(ready((x, y)), Some(0x101114));
                }
            }
            assert_eq!(ready((15, 18)), Some(0xe9360a));
            assert_eq!(ready((0, 0)), None);
        }
        s.crop.tool = Tool::Oval;
        let (_, image) = s.preview();
        let sample = s.sampler(Some(&image));
        assert_eq!(sample((10, 10)), None);
        assert_eq!(sample((26, 31)), Some(0x101114));
    }

    #[test]
    fn picker_does_not_copy_color_behind_redaction() {
        let mut s = scene(Tool::Crop);
        s.marks.push(Mark {
            tool: Tool::Hide,
            points: vec![(25, 30), (40, 45)],
            ..s.crop.clone()
        });
        assert_eq!(s.sample((26, 31), None), None);
        let preview = render(s.flatten());
        assert_eq!(s.sample((26, 31), Some(&preview)), Some(0x101114));
        assert_eq!(s.sample((2, 2), Some(&preview)), None);
    }

    #[test]
    fn transparent_pixels_are_zero_before_copy_and_filtering() {
        let mut s = scene(Tool::Crop);
        let mut input = RgbaImage::from_pixel(100, 80, image::Rgba([36, 52, 94, 255]));
        input[(20, 20)] = image::Rgba([90, 201, 88, 0]);
        s.frame = render(input.clone());
        assert_eq!(s.flatten()[(10, 10)].0, [0; 4]);
        s.marks.push(Mark {
            tool: Tool::Blur,
            points: vec![(16, 16), (26, 26)],
            ..s.crop.clone()
        });
        let filtered = s.flatten();
        input[(20, 20)] = image::Rgba([0; 4]);
        s.frame = render(input);
        assert_eq!(s.flatten(), filtered);
    }

    #[test]
    fn shaped_selection_never_samples_excluded_corners() {
        for shape in [Tool::Oval, Tool::Lasso] {
            let mut s = scene(shape);
            if shape == Tool::Lasso {
                s.crop.points = vec![(45, 10), (80, 40), (45, 70), (10, 40)];
            }
            let patch = Rect {
                x: 10,
                y: 10,
                w: 4,
                h: 4,
            };
            for tool in [Tool::Clone(Some(patch)), Tool::Lift(Some(patch))] {
                s.marks = vec![Mark {
                    tool,
                    points: vec![(40, 35), (44, 39)],
                    ..s.crop.clone()
                }];
                let mut input = RgbaImage::from_pixel(100, 80, image::Rgba([55, 46, 37, 255]));
                s.frame = render(input.clone());
                let expected = s.flatten();
                input[(11, 11)] = image::Rgba([233, 22, 111, 255]);
                s.frame = render(input);
                assert_eq!(s.flatten(), expected);
            }
        }
    }

    #[test]
    fn redact_also_protects_pixels_sampled_by_earlier_edits() {
        let mut s = scene(Tool::Crop);
        let hide = Mark {
            tool: Tool::Hide,
            points: vec![(20, 20), (30, 30)],
            ..s.crop.clone()
        };
        for tool in [
            Tool::Clone(Some(hide.bounds())),
            Tool::Lift(Some(hide.bounds())),
            Tool::Zoom,
            Tool::Pixel,
            Tool::Blur,
        ] {
            let points = if matches!(tool, Tool::Clone(_) | Tool::Lift(_)) {
                vec![(45, 20), (55, 30)]
            } else {
                vec![(10, 10), (50, 50)]
            };
            s.marks = vec![
                Mark {
                    tool,
                    points,
                    ..s.crop.clone()
                },
                hide.clone(),
            ];
            let mut input = RgbaImage::from_pixel(100, 80, image::Rgba([45, 67, 87, 255]));
            s.frame = render(input.clone());
            let expected = s.flatten();
            for y in 20..30 {
                for x in 20..30 {
                    input[(x, y)] = image::Rgba([255, 0, 100, 255]);
                }
            }
            s.frame = render(input);
            let actual = s.flatten();
            assert_eq!(actual[(10, 10)].0, [16, 17, 20, 255]);
            assert_eq!(actual, expected);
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
        assert_eq!(
            s.sample((30, 30), Some(&render(s.flatten()))),
            Some(0xe9360a)
        );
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
