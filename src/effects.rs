use crate::editor::clear_transparent;
use anyhow::{Result, ensure};
use image::{Pixel, Rgba, RgbaImage, imageops};

mod preset;
mod watermark;
pub(crate) use preset::color;
pub use preset::selected;
use std::sync::{Arc, OnceLock};
pub(crate) use watermark::font;
#[cfg(test)]
mod tests;
pub use preset::load;

type Size = (u32, u32);
pub const LIMIT: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Axis {
    Rows,
    Columns,
}
impl Axis {
    pub fn span(self, (w, h): Size) -> u32 {
        if self == Self::Rows { h } else { w }
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Effect {
    Text(Arc<watermark::Watermark>),
    Gradient(Arc<watermark::Gradient>),
    Cut(Axis, u32, u32),
    Rotate(u8),
    Flip(Axis),
    Scale(f32, f32),
    Resize(u32, u32),
    Round(u32),
    Canvas([u32; 4], [u8; 4]),
    Backdrop([u8; 4], [u8; 4]),
    Gray(f32),
    Sepia(f32),
    Invert,
    Brightness(f32),
    Contrast(f32),
    Opacity(f32, f32),
    Pixelate(u32),
}

#[derive(Clone)]
pub struct Chain {
    font: Arc<OnceLock<Option<fontdue::Font>>>,
    source: Size,
    steps: Vec<(Effect, Size)>,
    used: usize,
}
impl Chain {
    pub fn new(source: Size) -> Self {
        Self {
            font: Default::default(),
            source,
            steps: vec![],
            used: 0,
        }
    }
    pub fn size(&self) -> Size {
        self.steps[..self.used].last().map_or(self.source, |s| s.1)
    }
    pub fn count(&self) -> usize {
        self.used
    }
    pub fn list(&self) -> impl DoubleEndedIterator<Item = &Effect> + '_ {
        self.steps[..self.used].iter().map(|s| &s.0)
    }
    pub fn undo(&mut self) {
        self.used = self.used.saturating_sub(1)
    }
    pub fn redo(&mut self) {
        self.used = (self.used + 1).min(self.steps.len())
    }
    pub fn reset(&mut self) {
        self.used = 0
    }
    pub fn append(&mut self, effects: &[Effect]) -> Result<()> {
        ensure!(
            self.used + effects.len() <= LIMIT,
            tr!(
                "Up to 32 edits per image",
                "Максимум 32 изменения на снимок"
            )
        );
        let mut size = self.size();
        let mut next = Vec::with_capacity(effects.len());
        for effect in effects {
            size = effect.clone().dimensions(size)?;
            next.push((effect.clone(), size));
        }
        self.steps.truncate(self.used);
        self.steps.extend(next);
        self.used = self.steps.len();
        Ok(())
    }
    pub fn apply(&self, mut img: RgbaImage) -> RgbaImage {
        assert_eq!(img.dimensions(), self.source);
        for (effect, size) in &self.steps[..self.used] {
            match effect {
                Effect::Text(wm) => {
                    if let Some(font) = self.font.get_or_init(watermark::font) {
                        wm.draw(&mut img, font)
                    }
                }
                Effect::Gradient(g) => g.fill(&mut img),
                _ => img = effect.clone().apply(img, *size),
            }
        }
        clear_transparent(&mut img);
        img
    }
}

pub const CLEAR: [u8; 4] = [0; 4];
pub const BLUE: [u8; 4] = [40, 65, 102, 255];
pub const INK: [u8; 4] = [20, 21, 31, 255];
pub const FRAME: [Effect; 3] = [
    Effect::Round(16),
    Effect::Canvas([32; 4], CLEAR),
    Effect::Backdrop(BLUE, INK),
];
impl Effect {
    pub fn label(&self) -> &'static str {
        use Effect::*;
        match self {
            Text(_) => tr!("Watermark", "Водяной знак"),
            Gradient(_) => tr!("Gradient", "Градиент"),
            Cut(Axis::Rows, ..) => tr!("Cut rows", "Убрать строки"),
            Cut(Axis::Columns, ..) => tr!("Cut columns", "Убрать столбцы"),
            Rotate(_) => tr!("Rotate", "Поворот"),
            Flip(Axis::Rows) => tr!("Flip vertically", "По вертикали"),
            Flip(Axis::Columns) => tr!("Flip horizontally", "По горизонтали"),
            Scale(..) | Resize(..) => tr!("Resize", "Размер"),
            Round(_) => tr!("Round corners", "Скругление"),
            Canvas(..) => tr!("Padding", "Отступ"),
            Backdrop(..) => tr!("Background", "Фон"),
            Gray(_) => tr!("Grayscale", "Чёрно-белое"),
            Sepia(_) => tr!("Sepia", "Сепия"),
            Invert => tr!("Invert", "Негатив"),
            Brightness(_) => tr!("Brightness", "Яркость"),
            Contrast(_) => tr!("Contrast", "Контраст"),
            Opacity(..) => tr!("Opacity", "Непрозрачность"),
            Pixelate(_) => tr!("Pixelate", "Пикселизация"),
        }
    }
    fn dimensions(self, (w, h): Size) -> Result<Size> {
        use Effect::*;
        let invalid = tr!(
            "Keep at least 2 px on each side",
            "Оставьте минимум 2 пикселя по каждой оси"
        );
        let (width, height) = match self {
            Cut(axis, a, b) => {
                ensure!(
                    a < b && b <= axis.span((w, h)) && b - a <= axis.span((w, h)).saturating_sub(2),
                    invalid
                );
                if axis == Axis::Rows {
                    (w, h - (b - a))
                } else {
                    (w - (b - a), h)
                }
            }
            Rotate(1 | 3) => (h, w),
            Scale(x, y) => {
                ensure!(x >= 0. && y >= 0. && (x > 0. || y > 0.), invalid);
                let sx = if x == 0. { y } else { x };
                let sy = if y == 0. { x } else { y };
                (
                    (w as f32 * sx / 100.).round() as u32,
                    (h as f32 * sy / 100.).round() as u32,
                )
            }
            Resize(a, b) => match (a, b) {
                (0, b) => ((w as f64 * b as f64 / h as f64).round() as u32, b),
                (a, 0) => (a, (h as f64 * a as f64 / w as f64).round() as u32),
                _ => (a, b),
            },
            Canvas([l, t, r, b], _) => (
                w.saturating_add(l).saturating_add(r),
                h.saturating_add(t).saturating_add(b),
            ),
            _ => (w, h),
        };
        ensure!(width >= 2 && height >= 2, invalid);
        ensure!(
            width <= 16384 && height <= 16384 && u64::from(width) * u64::from(height) <= 40_000_000,
            tr!(
                "Image too large · 40 MP, max 16,384 px per side",
                "Слишком большой снимок · 40 Мп, до 16 384 пикселей по каждой оси"
            )
        );
        Ok((width, height))
    }
    fn apply(self, mut img: RgbaImage, (w, h): Size) -> RgbaImage {
        use Effect::*;
        match self {
            Cut(axis, a, b) => {
                // Compact rows in place, including for a vertical strip.
                let stride = img.width() as usize * 4;
                let mut raw = img.into_raw();
                let (a, b) = (a as usize, b as usize);
                match axis {
                    Axis::Rows => raw.copy_within(b * stride.., a * stride),
                    Axis::Columns => {
                        for row in 0..h as usize {
                            let src = row * stride;
                            let dst = row * w as usize * 4;
                            raw.copy_within(src..src + a * 4, dst);
                            raw.copy_within(src + b * 4..src + stride, dst + a * 4);
                        }
                    }
                }
                raw.truncate((w * h * 4) as usize);
                return RgbaImage::from_raw(w, h, raw).unwrap();
            }
            Rotate(1) => return imageops::rotate90(&img),
            Rotate(2) => imageops::rotate180_in_place(&mut img),
            Rotate(3) => return imageops::rotate270(&img),
            Rotate(_) => {}
            Flip(Axis::Rows) => imageops::flip_vertical_in_place(&mut img),
            Flip(Axis::Columns) => imageops::flip_horizontal_in_place(&mut img),
            Resize(..) | Scale(..) => return resize(&img, w, h),
            Round(radius) => {
                let r = radius.min(w.min(h) / 2);
                for y in 0..r {
                    for x in 0..r {
                        let dist = (r as f32 - x as f32 - 0.5).hypot(r as f32 - y as f32 - 0.5);
                        let a = (r as f32 + 0.5 - dist).clamp(0., 1.);
                        if a >= 1. {
                            break;
                        }
                        for (x, y) in [
                            (x, y),
                            (w - x - 1, y),
                            (x, h - y - 1),
                            (w - x - 1, h - y - 1),
                        ] {
                            let p = &mut img[(x, y)];
                            p[3] = (p[3] as f32 * a).round() as u8;
                            if p[3] == 0 {
                                p.0 = CLEAR
                            }
                        }
                    }
                }
            }
            Canvas([l, t, _, _], color) => {
                let mut dst = RgbaImage::from_pixel(w, h, Rgba(color));
                imageops::overlay(&mut dst, &img, l.into(), t.into());
                return dst;
            }
            Backdrop(start, end) => {
                for (x, y, p) in img.enumerate_pixels_mut() {
                    if p[3] == 255 {
                        continue;
                    }
                    let k = (x + y) as f32 / (w + h - 2) as f32;
                    let mut bg = Rgba(std::array::from_fn(|i| mix(start[i], end[i] as f32, k)));
                    bg.blend(p);
                    *p = bg;
                }
            }
            Pixelate(size) => {
                let n = size.clamp(2, 256);
                for y in (0..h).step_by(n as usize) {
                    for x in (0..w).step_by(n as usize) {
                        let mut sum = [0u32; 4];
                        for j in y..(y + n).min(h) {
                            for i in x..(x + n).min(w) {
                                let p = img[(i, j)];
                                for k in 0..3 {
                                    sum[k] += u32::from(p[k]) * u32::from(p[3]);
                                }
                                sum[3] += u32::from(p[3]);
                            }
                        }
                        for j in y..(y + n).min(h) {
                            for i in x..(x + n).min(w) {
                                let p = &mut img[(i, j)];
                                if p[3] > 0 {
                                    for k in 0..3 {
                                        p[k] = (sum[k] / sum[3]) as u8
                                    }
                                }
                            }
                        }
                    }
                }
            }
            _ => {
                for p in img.pixels_mut() {
                    let [r, g, b, a] = p.0;
                    if a == 0 {
                        continue;
                    }
                    let (r, g, b) = (r as f32, g as f32, b as f32);
                    match self {
                        Gray(v) => {
                            let l = r * 0.212671 + g * 0.71516 + b * 0.072169;
                            for c in &mut p.0[..3] {
                                *c = (l * v).round() as u8
                            }
                        }
                        Sepia(v) => {
                            p[0] = ((0.393 * r + 0.769 * g + 0.189 * b) * v).round() as u8;
                            p[1] = ((0.349 * r + 0.686 * g + 0.168 * b) * v).round() as u8;
                            p[2] = ((0.272 * r + 0.534 * g + 0.131 * b) * v).round() as u8;
                        }
                        Invert => {
                            for c in &mut p.0[..3] {
                                *c = 255 - *c
                            }
                        }
                        Brightness(v) => {
                            for c in &mut p.0[..3] {
                                *c = (*c as f32 + 255. * v).round() as u8
                            }
                        }
                        Contrast(v) => {
                            for c in &mut p.0[..3] {
                                *c = (*c as f32 * v).round() as u8
                            }
                        }
                        Opacity(v, offset) => {
                            p[3] = (a as f32 * v + offset * 255.).round() as u8;
                            if p[3] == 0 {
                                p.0 = CLEAR
                            }
                        }
                        _ => unreachable!(),
                    }
                }
            }
        }
        img
    }
}
fn mix(a: u8, b: f32, f: f32) -> u8 {
    (a as f32 * (1. - f) + b * f).round() as u8
}

// Bilinear interpolation in premultiplied alpha. Only allocate the output,
// even when a preset changes the aspect ratio from a tall strip to a wide one.
fn resize(src: &RgbaImage, w: u32, h: u32) -> RgbaImage {
    let sample = |x: u32, len: u32, original: u32| {
        let p = ((x as f64 + 0.5) * original as f64 / len as f64 - 0.5).max(0.);
        let i = p as u32;
        (i, (i + 1).min(original - 1), p.fract() as f32)
    };
    let xs: Vec<_> = (0..w).map(|x| sample(x, w, src.width())).collect();
    RgbaImage::from_fn(w, h, |x, y| {
        let (l, r, u) = xs[x as usize];
        let (t, b, v) = sample(y, h, src.height());
        let mut sum = [0f32; 4];
        for (i, j, k) in [
            (l, t, (1. - u) * (1. - v)),
            (r, t, u * (1. - v)),
            (l, b, (1. - u) * v),
            (r, b, u * v),
        ] {
            let p = src[(i, j)];
            let weight = k * p[3] as f32;
            sum[3] += weight;
            for c in 0..3 {
                sum[c] += weight * p[c] as f32;
            }
        }
        let mut out = Rgba(CLEAR);
        out[3] = sum[3].round() as u8;
        if out[3] > 0 {
            for i in 0..3 {
                out[i] = (sum[i] / sum[3]).round() as u8;
            }
        }
        out
    })
}
