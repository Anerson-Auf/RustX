use crate::{config::Config, media};
use anyhow::{Context, Result, ensure};
use image::{ImageDecoder, RgbaImage, imageops};
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    Clip(crate::clips::Clip),
    Convert,
    Half,
    Small,
    Rotate,
    Flip,
    Gray,
    Invert,
    Strip,
    JoinV,
    JoinH,
    Diff,
    Palette,
    Digest,
}
pub enum Output {
    File(PathBuf),
    Text(String),
}
impl Operation {
    pub fn multiple(self) -> bool {
        matches!(self, Self::JoinV | Self::JoinH | Self::Diff)
    }
}

pub(crate) fn dimensions(path: &Path) -> Result<(u32, u32)> {
    let (w, h) = image::image_dimensions(path).context(tr!(
        "Could not read image",
        "Не удалось прочитать изображение"
    ))?;
    ensure!(
        w > 0 && h > 0 && w <= 32768 && h <= 32768 && u64::from(w) * u64::from(h) <= 16_000_000,
        tr!(
            "Select an image up to 16 megapixels",
            "Нужно изображение до 16 мегапикселей"
        )
    );
    Ok((w, h))
}
pub fn read(path: &Path) -> Result<RgbaImage> {
    decode(path, false)
}
pub fn read_oriented(path: &Path) -> Result<RgbaImage> {
    decode(path, true)
}
fn decode(path: &Path, orient: bool) -> Result<RgbaImage> {
    let size = dimensions(path)?;
    let mut reader = image::ImageReader::open(path)?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(size.0);
    limits.max_image_height = Some(size.1);
    limits.max_alloc = Some(128 << 20);
    reader.limits(limits);
    let mut decoder = reader.into_decoder()?;
    ensure!(
        decoder.dimensions() == size,
        tr!(
            "File changed while reading",
            "Файл изменился во время чтения"
        )
    );
    let orientation = if orient {
        decoder.orientation().ok()
    } else {
        None
    };
    let mut img = image::DynamicImage::from_decoder(decoder)?;
    if let Some(o) = orientation {
        img.apply_orientation(o);
    }
    let mut frame = img.into_rgba8();
    // Drop invisible RGB before resampling or converting to an opaque format.
    crate::editor::clear_transparent(&mut frame);
    Ok(frame)
}
fn join(paths: &[PathBuf], vertical: bool) -> Result<RgbaImage> {
    ensure!(
        (2..=32).contains(&paths.len()),
        tr!("Select 2 to 32 images", "Выберите от 2 до 32 изображений")
    );
    let (mut width, mut height) = (0, 0);
    for p in paths {
        let (w, h) = dimensions(p)?;
        if vertical {
            width = width.max(w);
            height += h
        } else {
            height = height.max(h);
            width += w
        }
    }
    ensure!(
        u64::from(width) * u64::from(height) <= 24_000_000 && width.max(height) <= 65535,
        tr!("Select fewer images", "Уменьшите число изображений")
    );
    let mut canvas = RgbaImage::new(width, height);
    let (mut x, mut y) = (0, 0);
    for p in paths {
        let img = read(p)?;
        imageops::replace(&mut canvas, &img, x, y);
        if vertical {
            y += i64::from(img.height())
        } else {
            x += i64::from(img.width())
        }
    }
    Ok(canvas)
}
fn palette(img: &RgbaImage) -> String {
    let mut bins = vec![(0u32, [0u32; 3]); 4096];
    for p in img.pixels().step_by((img.len() / 4 / 120_000).max(1)) {
        let [r, g, b, a] = p.0;
        if a < 128 {
            continue;
        }
        let bucket = (r as usize >> 4) * 256 + (g as usize >> 4) * 16 + (b as usize >> 4);
        let (count, sum) = &mut bins[bucket];
        *count += 1;
        for (c, v) in sum.iter_mut().zip([r, g, b]) {
            *c += u32::from(v)
        }
    }
    bins.sort_unstable_by_key(|v| std::cmp::Reverse(v.0));
    bins.into_iter()
        .filter(|v| v.0 > 0)
        .take(6)
        .map(|(n, [r, g, b])| format!("#{:02X}{:02X}{:02X}", r / n, g / n, b / n))
        .collect::<Vec<_>>()
        .join(" ")
}
pub fn digest(path: &Path) -> Result<String> {
    use ring::digest::{Context, SHA256};
    let mut hash = Context::new(&SHA256);
    let mut buf = vec![0; 64 * 1024];
    let mut input = File::open(path)?;
    loop {
        let n = input.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    Ok(hash
        .finish()
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}
pub fn apply(op: Operation, paths: &[PathBuf], cfg: &Config) -> Result<Output> {
    use Operation::*;
    let path = paths
        .first()
        .context(tr!("Choose a file", "Выберите файл"))?;
    if let Clip(clip) = op {
        return clip.render(path, cfg).map(Output::File);
    }
    if op == Digest {
        return digest(path).map(Output::Text);
    }
    if op == Strip {
        use crate::clips::process;
        if process::clean_extension(path).is_some() {
            return process::clean_copy(path, cfg, &process::Control::default()).map(Output::File);
        }
        return media::save_alpha(read_oriented(path)?, cfg).map(Output::File);
    }
    let result = if matches!(op, JoinV | JoinH) {
        join(paths, op == JoinV)?
    } else {
        let mut frame = read(path)?;
        match op {
            Palette => {
                let text = palette(&frame);
                ensure!(
                    !text.is_empty(),
                    tr!("Image is transparent", "Изображение прозрачное")
                );
                return Ok(Output::Text(text));
            }
            Convert => {
                let img = image::DynamicImage::ImageRgba8(frame);
                return media::save(img.into_rgb8(), cfg).map(Output::File);
            }
            Diff => {
                ensure!(
                    paths.len() == 2,
                    tr!(
                        "Select exactly two images",
                        "Выберите ровно два изображения"
                    )
                );
                let other = read(&paths[1])?;
                ensure!(
                    frame.dimensions() == other.dimensions(),
                    tr!(
                        "Image dimensions must match",
                        "Размеры изображений должны совпадать"
                    )
                );
                for (p, q) in frame.pixels_mut().zip(other.pixels()) {
                    let delta =
                        p.0.iter()
                            .zip(q.0)
                            .map(|(a, b)| a.abs_diff(b))
                            .max()
                            .unwrap();
                    p.0 = if delta == 0 {
                        [0; 4]
                    } else {
                        [255, 160u8.saturating_sub(delta), 32, 255]
                    };
                }
            }
            Half => {
                frame = imageops::thumbnail(
                    &frame,
                    (frame.width() / 2).max(1),
                    (frame.height() / 2).max(1),
                )
            }
            Small => {
                let edge = frame.width().max(frame.height());
                if edge > 512 {
                    frame = imageops::thumbnail(
                        &frame,
                        (frame.width() * 512 / edge).max(1),
                        (frame.height() * 512 / edge).max(1),
                    )
                }
            }
            Rotate => frame = imageops::rotate90(&frame),
            Flip => imageops::flip_horizontal_in_place(&mut frame),
            Gray => {
                for p in frame.pixels_mut() {
                    let [r, g, b, _] = p.0;
                    let v =
                        ((u32::from(r) * 54 + u32::from(g) * 183 + u32::from(b) * 19) >> 8) as u8;
                    p.0[..3].fill(v)
                }
            }
            Invert => imageops::invert(&mut frame),
            _ => unreachable!(),
        }
        frame
    };
    media::save_alpha(result, cfg).map(Output::File)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hidden_rgb_does_not_reappear_in_local_exports() {
        let export = |op, hidden| {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("input.png");
            let mut input = RgbaImage::from_pixel(8, 8, image::Rgba([1, 2, 3, 255]));
            input[(2, 2)] = image::Rgba(hidden);
            input.save(&path).unwrap();
            let cfg = Config {
                folder: dir.path().to_owned(),
                ..Default::default()
            };
            let Output::File(out) = apply(op, &[path], &cfg).unwrap() else {
                panic!()
            };
            image::open(out).unwrap().into_rgba8()
        };
        for op in [
            Operation::Convert,
            Operation::Strip,
            Operation::Half,
            Operation::Invert,
        ] {
            let a = export(op, [90, 201, 88, 0]);
            let b = export(op, [0; 4]);
            assert!(
                a == b,
                "a transparent source pixel affected the exported file"
            );
            assert!(a.pixels().all(|p| p[3] != 0 || p.0 == [0; 4]));
        }
    }

    #[test]
    fn joins_and_compares_pixels_in_selection_order() {
        let dir = tempfile::tempdir().unwrap();
        let paths = [dir.path().join("a.png"), dir.path().join("b.png")];
        let mut input = RgbaImage::from_pixel(5, 3, image::Rgba([255, 0, 0, 255]));
        assert_eq!(palette(&input), "#FF0000");
        input.save(&paths[0]).unwrap();
        input[(1, 2)].0 = [0, 255, 0, 255];
        input.save(&paths[1]).unwrap();
        let joined = join(&paths, true).unwrap();
        assert_eq!(joined.dimensions(), (5, 6));
        assert_eq!(joined[(1, 5)], input[(1, 2)]);
        assert_eq!(join(&paths, false).unwrap().dimensions(), (10, 3));
        let cfg = Config {
            folder: dir.path().to_owned(),
            ..Default::default()
        };
        let Output::File(out) = apply(Operation::Diff, &paths, &cfg).unwrap() else {
            panic!()
        };
        let diff = read(&out).unwrap();
        assert_eq!(diff.pixels().filter(|p| p.0[3] != 0).count(), 1);
        assert!(apply(Operation::Diff, &paths[..1], &cfg).is_err());
    }
}
