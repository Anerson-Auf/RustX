use crate::{effects, media, utilities};
use anyhow::{Context, Result, ensure};
use image::{
    Pixel, Rgba, RgbaImage,
    codecs::ico::{IcoEncoder, IcoFrame},
    imageops,
};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

pub const SIZES: [u32; 6] = [16, 32, 48, 64, 128, 256];
pub const LIMIT: usize = 32;
type Size = (u32, u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Resize,
    Split,
    Icon,
    Mark,
    Convert,
}
impl Kind {
    pub fn from_job(name: &str) -> Option<Self> {
        Some(match name {
            "ImageResizer" => Self::Resize,
            "ImageSplitter" => Self::Split,
            "IconConverter" => Self::Icon,
            "ImageWatermark" => Self::Mark,
            "ImageConverter" => Self::Convert,
            _ => return None,
        })
    }
    pub fn job(self) -> &'static str {
        match self {
            Self::Resize => "ImageResizer",
            Self::Split => "ImageSplitter",
            Self::Icon => "IconConverter",
            Self::Mark => "ImageWatermark",
            Self::Convert => "ImageConverter",
        }
    }
}
#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Fit,
    Fill,
    Stretch,
    Inside,
}
#[derive(Clone)]
pub enum Ink {
    Text(String, Arc<OnceLock<Option<fontdue::Font>>>),
    Logo(Arc<RgbaImage>),
}
#[derive(Clone)]
pub struct Stamp {
    pub ink: Ink,
    pub size: u32,
    pub position: [f32; 2],
    pub margin: u32,
    pub opacity: u32,
    pub degrees: i32,
}
#[derive(Clone)]
pub enum Action {
    Resize(Size, Mode),
    Split(Size),
    Icon([bool; 6]),
    Mark(Stamp),
    Convert,
}
#[derive(Clone)]
pub struct Recipe {
    pub action: Action,
    pub format: &'static str,
    pub quality: u8,
}

fn inside((w, h): Size, (a, b): Size) -> Size {
    let scale = (a as f64 / w as f64).min(b as f64 / h as f64);
    (
        ((w as f64 * scale).round() as u32).clamp(1, a),
        ((h as f64 * scale).round() as u32).clamp(1, b),
    )
}

// A box filter for reduction, linear interpolation for enlargement.
// Sampling in premultiplied alpha avoids dark outlines on transparent icons.
fn weights(src: u32, out: u32) -> Vec<Vec<(u32, f32)>> {
    (0..out)
        .map(|p| {
            if src <= out {
                let v =
                    ((p as f64 + 0.5) * src as f64 / out as f64 - 0.5).clamp(0., (src - 1) as f64);
                let low = v as u32;
                let f = v.fract() as f32;
                if f == 0. {
                    vec![(low, 1.)]
                } else {
                    vec![(low, 1. - f), (low + 1, f)]
                }
            } else {
                let a = p * src;
                let b = a + src;
                (a / out..b.div_ceil(out))
                    .map(|k| {
                        (
                            k,
                            ((out * (k + 1)).min(b) - (out * k).max(a)) as f32 / src as f32,
                        )
                    })
                    .collect()
            }
        })
        .collect()
}
fn scale(img: &RgbaImage, (w, h): Size, mode: Mode) -> RgbaImage {
    let (a, b) = img.dimensions();
    let (sw, sh) = if mode == Mode::Fill {
        inside((w, h), (a, b))
    } else {
        (a, b)
    };
    let (dw, dh) = if matches!(mode, Mode::Fit | Mode::Inside) {
        inside((a, b), (w, h))
    } else {
        (w, h)
    };
    let (x0, y0) = ((a - sw) / 2, (b - sh) / 2);
    // Resolve the shrinking axis first for extreme aspect ratio changes.
    if mode == Mode::Stretch && (sw > dw && sh < dh || sw < dw && sh > dh) {
        let compact = scale(img, (sw.min(dw), sh.min(dh)), Mode::Stretch);
        return scale(&compact, (w, h), mode);
    }
    let xs = weights(sw, dw);
    let ys = weights(sh, dh);
    let mut dst = RgbaImage::new(w, h);
    for (y, rows) in ys.iter().enumerate() {
        for (x, cols) in xs.iter().enumerate() {
            let mut sum = [0.; 4];
            for &(j, v) in rows {
                for &(i, u) in cols {
                    let p = img[(x0 + i, y0 + j)];
                    let weight = p[3] as f32 * u * v;
                    sum[3] += weight;
                    for k in 0..3 {
                        sum[k] += p[k] as f32 * weight;
                    }
                }
            }
            if sum[3] >= 0.5 {
                let rgb = |k: usize| (sum[k] / sum[3]).round() as u8;
                dst.put_pixel(
                    x as u32 + (w - dw) / 2,
                    y as u32 + (h - dh) / 2,
                    Rgba([rgb(0), rgb(1), rgb(2), sum[3].round() as u8]),
                );
            }
        }
    }
    dst
}
fn smaller(img: RgbaImage, limit: Size) -> RgbaImage {
    let size = img.dimensions();
    if size.0 <= limit.0 && size.1 <= limit.1 {
        img
    } else {
        scale(&img, inside(size, limit), Mode::Stretch)
    }
}
pub fn logo(path: &Path) -> Result<RgbaImage> {
    Ok(smaller(utilities::read(path)?, (1280, 1280)))
}
#[derive(Clone)]
pub struct Sample {
    pub size: Size,
    pixels: Arc<RgbaImage>,
}
pub struct Layer {
    pub pixels: RgbaImage,
    pub margin: u32,
}
pub struct Preview {
    pub base: RgbaImage,
    pub layer: Option<Layer>,
}
impl Sample {
    pub fn load(path: &Path) -> Result<Self> {
        let img = utilities::read(path)?;
        Ok(Self {
            size: img.dimensions(),
            pixels: Arc::new(smaller(img, (760, 540))),
        })
    }
}
fn checked((w, h): Size) -> Result<Size> {
    ensure!(
        w > 0 && h > 0 && w.max(h) <= 16384 && w * h <= 16_000_000,
        tr!(
            "Use 1–16384 px, up to 16 MP",
            "Укажите от 1 до 16384 пикселей, до 16 Мп"
        )
    );
    Ok((w, h))
}
impl Recipe {
    pub fn count(&self, n: usize) -> Result<usize> {
        ensure!(
            (1..=LIMIT).contains(&n),
            tr!("Choose 1–32 pictures", "Выберите от 1 до 32 изображений")
        );
        let per = if let Action::Split((x, y)) = self.action {
            ensure!(
                (1..=32).contains(&x) && (1..=32).contains(&y),
                tr!("Use 1–32 columns and rows", "От 1 до 32 столбцов и строк")
            );
            (x * y) as usize
        } else {
            1
        };
        ensure!(
            per * n <= 256,
            tr!("Up to 256 outputs per batch", "До 256 файлов за один раз")
        );
        Ok(per * n)
    }
    pub fn dimensions(&self, input: Size) -> Result<Size> {
        self.count(1)?;
        match &self.action {
            Action::Resize(s, mode) => {
                let size = checked(*s)?;
                Ok(if *mode == Mode::Inside {
                    inside(input, size)
                } else {
                    size
                })
            }
            Action::Split((x, y)) => {
                ensure!(
                    *x <= input.0 && *y <= input.1,
                    tr!("Grid is larger than the image", "Сетка больше изображения")
                );
                Ok(input)
            }
            Action::Icon(sizes) => {
                let n = SIZES
                    .into_iter()
                    .zip(sizes)
                    .rev()
                    .find(|p| *p.1)
                    .context(tr!("Choose an icon size", "Выберите размер значка"))?
                    .0;
                Ok((n, n))
            }
            Action::Mark(stamp) => {
                stamp.validate()?;
                Ok(input)
            }
            Action::Convert => Ok(input),
        }
    }
    fn flatten(&self, img: &mut RgbaImage) {
        if matches!(self.format, "jpg" | "bmp") && !matches!(self.action, Action::Icon(_)) {
            for p in img.pixels_mut() {
                if p[3] < 255 {
                    *p = over_solid(Rgba([255; 4]), *p);
                }
            }
        }
    }
    pub fn preview(&self, s: &Sample) -> Result<Preview> {
        let size = self.dimensions(s.size)?;
        let mut frame = match &self.action {
            Action::Resize(_, mode) => scale(&s.pixels, inside(size, (760, 540)), *mode),
            Action::Icon(_) => scale(&s.pixels, size, Mode::Fit),
            _ => s.pixels.as_ref().clone(),
        };
        let mut layer = None;
        match &self.action {
            Action::Mark(mark) => layer = mark.paint(&mut frame, s.size, true)?,
            Action::Split((cols, rows)) => {
                let (w, h) = frame.dimensions();
                for i in 1..*cols {
                    let x = i * w / cols;
                    for y in 0..h {
                        frame[(x, y)] = guide(y);
                    }
                }
                for j in 1..*rows {
                    let y = j * h / rows;
                    for x in 0..w {
                        frame[(x, y)] = guide(x);
                    }
                }
            }
            _ => {}
        }
        self.flatten(&mut frame);
        Ok(Preview { base: frame, layer })
    }
}
// Integer source-over keeps a fully opaque background exactly opaque.
fn over_solid(background: Rgba<u8>, foreground: Rgba<u8>) -> Rgba<u8> {
    let a = u16::from(foreground[3]);
    let channel = |i: usize| {
        ((u16::from(foreground[i]) * a + u16::from(background[i]) * (255 - a) + 127) / 255) as u8
    };
    Rgba([channel(0), channel(1), channel(2), 255])
}
fn guide(i: u32) -> Rgba<u8> {
    if i % 10 < 6 {
        Rgba([255, 142, 54, 255])
    } else {
        Rgba([30, 20, 10, 255])
    }
}

impl Stamp {
    fn validate(&self) -> Result<()> {
        match &self.ink {
            Ink::Text(text, _) => {
                ensure!(
                    !text.trim().is_empty()
                        && text.chars().count() <= 96
                        && !text.chars().any(char::is_control),
                    tr!("Enter 1–96 characters", "Введите от 1 до 96 символов")
                );
                ensure!(
                    (4..=256).contains(&self.size),
                    tr!("Font size 4–256 px", "Размер шрифта от 4 до 256 пикселей")
                );
            }
            Ink::Logo(_) => ensure!(
                (1..=100).contains(&self.size),
                tr!("Logo width 1–100%", "Ширина логотипа от 1 до 100%")
            ),
        }
        ensure!(
            self.margin <= 4096
                && (1..=100).contains(&self.opacity)
                && (-180..=180).contains(&self.degrees)
                && self.position.iter().all(|n| (0.0..=1.0).contains(n)),
            tr!(
                "Margin 0–4096 px · Opacity 1–100% · Rotation ±180°",
                "Отступ 0–4096 · Непрозрачность 1–100% · Угол ±180°"
            )
        );
        Ok(())
    }
    // Keep an independent texture while dragging. Full resolution export blends in place.
    fn paint(&self, img: &mut RgbaImage, original: Size, separate: bool) -> Result<Option<Layer>> {
        let (w, h) = img.dimensions();
        let ratio = (w as f32 / original.0 as f32).min(h as f32 / original.1 as f32);
        let margin = (self.margin as f32 * ratio).round() as u32;
        let (aw, ah) = (w.saturating_sub(2 * margin), h.saturating_sub(2 * margin));
        ensure!(
            aw > 0 && ah > 0,
            tr!("Reduce the margin", "Уменьшите отступ")
        );
        let (sn, cs) = (self.degrees as f32).to_radians().sin_cos();
        let (pixels, desired) = match &self.ink {
            Ink::Logo(logo) => (logo.clone(), w as f32 * self.size as f32 / 100.),
            Ink::Text(text, cache) => {
                let font = cache
                    .get_or_init(effects::font)
                    .as_ref()
                    .context(tr!("Font unavailable", "Шрифт недоступен"))?;
                let mask = lettering(text, self.size as f32, font)?;
                let width = mask.width() as f32 * ratio;
                (Arc::new(mask), width)
            }
        };
        let (pw, ph) = (pixels.width() as f32, pixels.height() as f32);
        let (rw, rh) = (pw * cs.abs() + ph * sn.abs(), ph * cs.abs() + pw * sn.abs());
        let k = (desired / pw).min(aw as f32 / rw).min(ah as f32 / rh);
        let (dw, dh) = (
            (rw * k).round().max(1.) as u32,
            (rh * k).round().max(1.) as u32,
        );
        let pixels = if k < 0.95 {
            Arc::new(scale(
                &pixels,
                (
                    (pw * k).round().max(1.) as u32,
                    (ph * k).round().max(1.) as u32,
                ),
                Mode::Stretch,
            ))
        } else {
            pixels
        };
        let mut layer = separate.then(|| Layer {
            pixels: RgbaImage::new(dw, dh),
            margin,
        });
        let (left, top) = (
            margin + ((aw - dw) as f32 * self.position[0]).round() as u32,
            margin + ((ah - dh) as f32 * self.position[1]).round() as u32,
        );
        for j in 0..dh {
            for i in 0..dw {
                let dx = (i as f32 + 0.5 - dw as f32 / 2.) / k;
                let dy = (j as f32 + 0.5 - dh as f32 / 2.) / k;
                let (x, y) = (cs * dx + sn * dy + pw / 2., cs * dy - sn * dx + ph / 2.);
                if x >= 0. && y >= 0. && x < pw && y < ph {
                    let mut p = pixels[(
                        ((x / pw * pixels.width() as f32) as u32).min(pixels.width() - 1),
                        ((y / ph * pixels.height() as f32) as u32).min(pixels.height() - 1),
                    )];
                    p[3] = ((p[3] as u32 * self.opacity + 50) / 100) as u8;
                    if let Some(selected) = &mut layer {
                        selected.pixels[(i, j)] = p;
                        continue;
                    }
                    let dest = &mut img[(left + i, top + j)];
                    if dest[3] == 255 {
                        *dest = over_solid(*dest, p)
                    } else {
                        dest.blend(&p)
                    }
                }
            }
        }
        Ok(layer)
    }
}
fn lettering(text: &str, size: f32, font: &fontdue::Font) -> Result<RgbaImage> {
    let line = font
        .horizontal_line_metrics(size)
        .context(tr!("Font unavailable", "Шрифт недоступен"))?;
    let width = text
        .chars()
        .map(|ch| font.metrics(ch, size).advance_width.ceil() as u32)
        .sum::<u32>()
        + 6;
    let height = (line.ascent - line.descent).ceil() as u32 + 5;
    ensure!(
        width * height <= 3_000_000,
        tr!(
            "Reduce the text or its size",
            "Сократите текст или уменьшите шрифт"
        )
    );
    let mut mask = RgbaImage::new(width, height);
    let mut pen = 2;
    for ch in text.chars() {
        let (m, alpha) = font.rasterize(ch, size);
        let top = line.ascent.ceil() as i32 + 1 - m.ymin - m.height as i32;
        for (i, &a) in alpha.iter().enumerate() {
            if a == 0 {
                continue;
            }
            let x = pen + m.xmin + (i % m.width) as i32;
            let y = top + (i / m.width) as i32;
            for (d, c) in [(2, 0), (0, 255)] {
                if let Some(p) = mask.get_pixel_mut_checked((x + d) as u32, (y + d) as u32) {
                    p.blend(&Rgba([c, c, c, a]));
                }
            }
        }
        pen += m.advance_width.ceil() as i32;
    }
    Ok(mask)
}

pub fn name(pattern: &str, source: &Path, index: usize) -> Result<String> {
    let invalid = tr!(
        "Use a filename without a path",
        "Укажите имя файла без пути"
    );
    ensure!(pattern.len() <= 640, invalid);
    let stem = source.file_stem().context(invalid)?.to_string_lossy();
    let result = pattern
        .replace("$index", &format!("{:02}", index + 1))
        .replace("$filename", &stem);
    ensure!(crate::file_rules::valid(&result), invalid);
    Ok(result)
}
fn output(folder: &Path, stem: &str, suffix: &str, ext: &str) -> Result<PathBuf> {
    let mut path = folder.join(format!("{stem}{suffix}.{ext}"));
    if path.try_exists()? {
        path = folder.join(format!(
            "{stem}{suffix}-{}.{ext}",
            uuid::Uuid::new_v4().simple()
        ));
    }
    Ok(path)
}
fn icon(img: &RgbaImage, path: &Path, sizes: &[bool; 6]) -> Result<()> {
    let mut temp = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
    let mut entries = vec![];
    for (n, active) in SIZES.into_iter().zip(sizes) {
        if *active {
            let frame = scale(img, (n, n), Mode::Fit);
            entries.push(IcoFrame::as_png(
                &frame,
                n,
                n,
                image::ExtendedColorType::Rgba8,
            )?);
        }
    }
    IcoEncoder::new(temp.as_file_mut()).encode_images(&entries)?;
    temp.persist_noclobber(path)?;
    Ok(())
}
pub struct Batch {
    pub files: Vec<PathBuf>,
    pub pattern: String,
    pub recipe: Recipe,
    pub folder: PathBuf,
    pub cancel: Arc<AtomicBool>,
}
impl Batch {
    fn check(&self) -> Result<()> {
        ensure!(
            !self.cancel.load(Ordering::Relaxed),
            tr!("Cancelled", "Отменено")
        );
        Ok(())
    }
    pub fn export(&self, mut saved: impl FnMut(PathBuf)) -> Result<()> {
        self.recipe.count(self.files.len())?;
        self.check()?;
        // Preflight names and headers before publishing any part of the batch.
        let mut stems = Vec::with_capacity(self.files.len());
        for (index, path) in self.files.iter().enumerate() {
            self.check()?;
            stems.push(name(&self.pattern, path, index)?);
            self.recipe.dimensions(utilities::dimensions(path)?)?;
        }
        std::fs::create_dir_all(&self.folder)?;
        for (path, stem) in self.files.iter().zip(stems) {
            self.check()?;
            let mut img = utilities::read(path)?;
            let input = img.dimensions();
            let size = self.recipe.dimensions(input)?;
            let save = |mut pixels: RgbaImage, suffix: &str| -> Result<PathBuf> {
                self.check()?;
                self.recipe.flatten(&mut pixels);
                let out = output(&self.folder, &stem, suffix, self.recipe.format)?;
                media::save_as(pixels, out, self.recipe.quality)
            };
            match &self.recipe.action {
                Action::Resize(_, mode) => saved(save(scale(&img, size, *mode), "")?),
                Action::Icon(sizes) => {
                    let out = output(&self.folder, &stem, "", "ico")?;
                    icon(&img, &out, sizes)?;
                    saved(out)
                }
                Action::Mark(mark) => {
                    mark.paint(&mut img, input, false)?;
                    saved(save(img, "")?)
                }
                Action::Split((cols, rows)) => {
                    for j in 0..*rows {
                        for i in 0..*cols {
                            self.check()?;
                            let (x, y) = (i * input.0 / cols, j * input.1 / rows);
                            let w = (i + 1) * input.0 / cols - x;
                            let h = (j + 1) * input.1 / rows - y;
                            let tile = imageops::crop_imm(&img, x, y, w, h).to_image();
                            saved(save(tile, &format!("_r{:02}_c{:02}", j + 1, i + 1))?);
                        }
                    }
                }
                Action::Convert => saved(save(img, "")?),
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn batch(dir: &Path, action: Action) -> Batch {
        let file = dir.join("a.png");
        RgbaImage::from_fn(11, 7, |x, y| Rgba([x as u8, y as u8, 255, 255]))
            .save(&file)
            .unwrap();
        Batch {
            files: vec![file],
            pattern: "$filename".into(),
            folder: dir.join("out"),
            recipe: Recipe {
                action,
                format: "png",
                quality: 90,
            },
            cancel: Default::default(),
        }
    }
    #[test]
    fn invalid_second_source_does_not_leave_partial_output() {
        let dir = tempfile::tempdir().unwrap();
        let mut b = batch(dir.path(), Action::Split((3, 2)));
        let tiny = dir.path().join("tiny.png");
        RgbaImage::new(1, 1).save(&tiny).unwrap();
        b.files.push(tiny);
        assert!(b.export(|_| panic!("Unexpected output")).is_err());
        assert!(!b.folder.exists());
    }
    #[test]
    fn names_stay_inside_the_destination() {
        let src = Path::new("source/$index.png");
        assert_eq!(name("$index-$filename", src, 4).unwrap(), "05-$index");
        for bad in [
            "",
            "../output",
            "COM1",
            "D:\\temp",
            "text:stream",
            "..",
            "trailing.",
        ] {
            assert!(name(bad, src, 1).is_err());
        }
    }
    #[test]
    fn tiles_cover_uneven_input_in_order() {
        let dir = tempfile::tempdir().unwrap();
        let b = batch(dir.path(), Action::Split((3, 2)));
        let mut paths = vec![];
        b.export(|p| paths.push(p)).unwrap();
        assert_eq!(paths.len(), 6);
        let mut img = RgbaImage::new(11, 7);
        for (i, p) in paths.iter().enumerate() {
            let tile = utilities::read(p).unwrap();
            assert!(p.ends_with(format!("a_r0{}_c0{}.png", i / 3 + 1, i % 3 + 1)));
            imageops::replace(
                &mut img,
                &tile,
                (i % 3 * 11 / 3) as i64,
                (i / 3 * 7 / 2) as i64,
            );
        }
        assert_eq!(img, utilities::read(&b.files[0]).unwrap());
        assert!(b.recipe.dimensions((2, 2)).is_err());
    }
    #[test]
    fn cancellation_keeps_only_completed_files_and_never_replaces() {
        let dir = tempfile::tempdir().unwrap();
        let b = batch(dir.path(), Action::Split((3, 2)));
        let mut paths = vec![];
        for _ in 0..2 {
            b.cancel.store(false, Ordering::Relaxed);
            assert!(
                b.export(|p| {
                    paths.push(p);
                    b.cancel.store(true, Ordering::Relaxed)
                })
                .is_err()
            );
        }
        assert_eq!(paths.len(), 2);
        assert_ne!(paths[0], paths[1]);
        assert_eq!(std::fs::read_dir(&b.folder).unwrap().count(), 2);
    }
    #[test]
    fn ico_round_trips_every_selected_png_and_uses_padding() {
        let dir = tempfile::tempdir().unwrap();
        let b = batch(
            dir.path(),
            Action::Icon([true, false, true, true, false, true]),
        );
        b.export(|p| {
            let data = std::fs::read(&p).unwrap();
            assert_eq!(data[..6], [0, 0, 1, 0, 4, 0]);
            for (i, n) in [16, 48, 64, 256].into_iter().enumerate() {
                let id = 6 + i * 16;
                assert_eq!(data[id], n as u8);
                let read =
                    |k: usize| u32::from_le_bytes(data[k..k + 4].try_into().unwrap()) as usize;
                let start = read(id + 12);
                let frame = image::load_from_memory(&data[start..start + read(id + 8)])
                    .unwrap()
                    .into_rgba8();
                assert_eq!(frame.dimensions(), (n, n));
                assert_eq!(frame[(0, 0)][3], 0);
                assert_eq!(frame[(n / 2, n / 2)][3], 255);
            }
            assert_eq!(utilities::read(&p).unwrap().width(), 256);
        })
        .unwrap();
    }
    #[test]
    fn watermark_preview_agrees_with_export_and_does_not_change_source() {
        let dir = tempfile::tempdir().unwrap();
        let mut stamp = Stamp {
            ink: Ink::Logo(Arc::new(RgbaImage::from_pixel(
                2,
                1,
                Rgba([255, 0, 0, 255]),
            ))),
            size: 38,
            margin: 1,
            opacity: 50,
            degrees: 90,
            position: [1., 1.],
        };
        let mut b = batch(dir.path(), Action::Mark(stamp.clone()));
        let s = Sample::load(&b.files[0]).unwrap();
        let Preview {
            base: mut preview,
            layer,
        } = b.recipe.preview(&s).unwrap();
        let tile = layer.unwrap();
        assert_eq!(tile.margin, 1);
        assert_eq!(preview, *s.pixels);
        assert_eq!(tile.pixels.dimensions(), (2, 4));
        stamp.paint(&mut preview, s.size, false).unwrap();
        assert_eq!(preview[(0, 0)], s.pixels[(0, 0)]);
        assert!(preview[(9, 5)][0] > 110);
        b.export(|p| assert_eq!(utilities::read(&p).unwrap(), preview))
            .unwrap();
        assert_eq!(utilities::read(&b.files[0]).unwrap(), *s.pixels);
        stamp.position = [0.35, 0.65];
        b.recipe.action = Action::Mark(stamp.clone());
        b.export(|p| {
            let moved = utilities::read(&p).unwrap();
            assert!(moved[(3, 2)][0] > 110);
            assert_eq!(moved[(9, 5)], s.pixels[(9, 5)]);
        })
        .unwrap();
        stamp.margin = 4;
        b.recipe.action = Action::Mark(stamp);
        assert!(b.recipe.preview(&s).is_err());
    }
    #[test]
    fn opaque_exports_encode_every_alpha_value() {
        let dir = tempfile::tempdir().unwrap();
        let mut b = batch(dir.path(), Action::Convert);
        let ramp = RgbaImage::from_fn(256, 2, |x, _| Rgba([0, 0, 0, x as u8]));
        ramp.save(&b.files[0]).unwrap();
        for ext in ["jpg", "bmp"] {
            b.recipe.format = ext;
            let mut pixels = ramp.clone();
            b.recipe.flatten(&mut pixels);
            for (x, _, p) in pixels.enumerate_pixels() {
                let v = 255 - x as u8;
                assert_eq!(*p, Rgba([v, v, v, 255]));
            }
            b.export(|p| {
                let output = utilities::read(&p).unwrap();
                assert_eq!(output.dimensions(), (256, 2));
                assert!(output.pixels().all(|p| p[3] == 255));
                assert!(output[(0, 0)][0] > 250 && output[(255, 0)][0] < 5);
            })
            .unwrap();
        }
    }
    #[test]
    fn resize_modes_and_alpha_filter() {
        let src = RgbaImage::from_fn(4, 2, |x, _| {
            if x == 0 {
                Rgba([0, 255, 0, 0])
            } else {
                Rgba([220, 40, 120, 255])
            }
        });
        let small = scale(&src, (2, 1), Mode::Fit);
        assert_eq!(small[(0, 0)], Rgba([220, 40, 120, 128]));
        let crop = scale(&src, (2, 2), Mode::Fill);
        assert_eq!(crop[(0, 0)], src[(1, 0)]);
        assert_eq!(scale(&src, (4, 4), Mode::Fit)[(1, 0)][3], 0);
        assert_eq!(scale(&src, (4, 4), Mode::Stretch)[(1, 0)][3], 255);
        let mut recipe = Recipe {
            action: Action::Resize((400, 400), Mode::Inside),
            format: "jpg",
            quality: 90,
        };
        assert_eq!(recipe.dimensions((4, 2)).unwrap(), (400, 200));
        let mut jpeg = small.clone();
        recipe.flatten(&mut jpeg);
        assert_eq!(jpeg[(0, 0)][3], 255);
        recipe.action = Action::Resize((u32::MAX, 1), Mode::Stretch);
        assert!(recipe.dimensions((4, 2)).is_err());
        recipe.action = Action::Split((32, 32));
        assert!(recipe.count(1).is_err());
        recipe.action = Action::Icon([false; 6]);
        assert!(recipe.dimensions((4, 2)).is_err());
    }
}
