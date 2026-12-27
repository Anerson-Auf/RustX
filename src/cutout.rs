use anyhow::{Context, Result, ensure};
use image::{
    GrayImage, RgbaImage,
    imageops::{FilterType, resize},
};
use serde::{Deserialize, Serialize};
use std::path::Path;
use windows::{
    AI::MachineLearning::*,
    Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
    core::{HSTRING, Interface},
};

#[derive(Default, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum Device {
    #[default]
    Auto,
    Gpu,
    Cpu,
}
impl Device {
    pub fn next(self) -> Self {
        match self {
            Self::Auto => Self::Gpu,
            Self::Gpu => Self::Cpu,
            Self::Cpu => Self::Auto,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => tr!("Auto", "Авто"),
            Self::Gpu => "GPU",
            Self::Cpu => "CPU",
        }
    }
}

#[derive(Default, Clone, Serialize, Deserialize)]
pub struct Options {
    pub device: Device,
    pub model: String,
}
impl Options {
    pub fn import(v: &serde_json::Value) -> Option<Self> {
        let v = v.as_object()?;
        let model = v
            .get("SelectedModelFileName")
            .and_then(|v| v.as_str())
            .filter(|s| {
                s.len() <= 255
                    && crate::file_rules::valid(s)
                    && s.to_ascii_lowercase().ends_with(".onnx")
            })
            .unwrap_or_default()
            .into();
        let selection = v.get("SelectedDevice");
        let device = match (
            selection.and_then(|v| v.as_str()),
            selection.and_then(|v| v.as_u64()),
        ) {
            (Some("CPU"), _) | (_, Some(2)) => Device::Cpu,
            (Some("GPU"), _) | (_, Some(1)) => Device::Gpu,
            _ => Device::Auto,
        };
        Some(Self { model, device })
    }
}

fn composite(mut source: RgbaImage, mask: GrayImage, invert: bool) -> RgbaImage {
    let mask = if mask.dimensions() == source.dimensions() {
        mask
    } else {
        resize(&mask, source.width(), source.height(), FilterType::Triangle)
    };
    for (p, &a) in source.pixels_mut().zip(mask.as_raw()) {
        let alpha = if invert { 255 - a } else { a };
        p[3] = ((p[3] as u16 * alpha as u16 + 127) / 255) as u8;
        if p[3] == 0 {
            p.0 = [0; 4];
        }
    }
    source
}

// Flood from a sample or the edges. Enclosed details of the same color survive.
pub fn flat(
    source: RgbaImage,
    seed: Option<(u32, u32)>,
    tolerance: u8,
    invert: bool,
) -> Result<RgbaImage> {
    let (w, h) = source.dimensions();
    ensure!(
        w > 0 && h > 0 && u64::from(w) * u64::from(h) <= 16_777_216,
        "Invalid image size"
    );
    let corners = [
        source[(0, 0)],
        source[(w - 1, 0)],
        source[(0, h - 1)],
        source[(w - 1, h - 1)],
    ];
    let distance =
        |a: image::Rgba<u8>, b: image::Rgba<u8>| (0..3).map(|i| a[i].abs_diff(b[i])).max().unwrap();
    let key = if let Some((x, y)) = seed {
        *source.get_pixel_checked(x, y).context("Invalid sample")?
    } else {
        *corners
            .iter()
            .min_by_key(|&&a| {
                corners
                    .iter()
                    .map(|&b| u32::from(distance(a, b)))
                    .sum::<u32>()
            })
            .unwrap()
    };
    let mut mask = GrayImage::from_pixel(w, h, image::Luma([255]));
    let mut queue = std::collections::VecDeque::new();
    let mut visit = |x: u32, y: u32, queue: &mut std::collections::VecDeque<u32>| {
        if mask[(x, y)][0] != 255 {
            return;
        }
        let p = source[(x, y)];
        let d = if p[3] == 0 { 0 } else { distance(p, key) };
        let remaining = d.saturating_sub(tolerance);
        if remaining <= 12 {
            mask[(x, y)][0] = remaining * 20;
            if remaining == 0 {
                queue.push_back(y * w + x);
            }
        }
    };
    if let Some((x, y)) = seed {
        visit(x, y, &mut queue);
    } else {
        for x in 0..w {
            visit(x, 0, &mut queue);
            visit(x, h - 1, &mut queue);
        }
        for y in 0..h {
            visit(0, y, &mut queue);
            visit(w - 1, y, &mut queue);
        }
    }
    while let Some(i) = queue.pop_front() {
        let (x, y) = (i % w, i / w);
        if x > 0 {
            visit(x - 1, y, &mut queue);
        }
        if y > 0 {
            visit(x, y - 1, &mut queue);
        }
        if x + 1 < w {
            visit(x + 1, y, &mut queue);
        }
        if y + 1 < h {
            visit(x, y + 1, &mut queue);
        }
    }
    Ok(composite(source, mask, invert))
}

fn dimensions(shape: &[i64], input: bool) -> Result<(u32, u32, bool)> {
    let err = tr!(
        "Unsupported model shape",
        "Неподдерживаемые размерности модели"
    );
    let channels = if input { 3 } else { 1 };
    let (w, h, last) = match *shape {
        [1 | -1, c, h, w] if c == channels => (w, h, false),
        [1 | -1, h, w, c] if c == channels => (w, h, true),
        [h, w] | [1, h, w] if !input => (w, h, false),
        _ => anyhow::bail!(err),
    };
    let checked = |n| if input && n == -1 { 1024 } else { n };
    let (w, h) = (checked(w), checked(h));
    ensure!((1..=2048).contains(&w) && (1..=2048).contains(&h), err);
    Ok((w as u32, h as u32, last))
}

fn predict(source: &RgbaImage, path: &Path, device: Device) -> Result<GrayImage> {
    let model = LearningModel::LoadFromFilePath(&HSTRING::from(path.as_os_str()))?;
    let inputs = model.InputFeatures()?;
    ensure!(inputs.Size()? == 1, "Expected a single image input");
    let feature = inputs.GetAt(0)?;
    let shape = feature
        .cast::<TensorFeatureDescriptor>()?
        .Shape()?
        .into_iter()
        .collect::<Vec<_>>();
    let (w, h, last) = dimensions(&shape, true)?;
    let output = model.OutputFeatures()?.GetAt(0)?.Name()?;
    let kind = match device {
        Device::Cpu => LearningModelDeviceKind::Cpu,
        Device::Gpu => LearningModelDeviceKind::DirectX,
        Device::Auto => LearningModelDeviceKind::Default,
    };
    let session =
        LearningModelSession::CreateFromModelOnDevice(&model, &LearningModelDevice::Create(kind)?)?;
    let binding = LearningModelBinding::CreateFromSession(&session)?;
    {
        let image = resize(source, w, h, FilterType::Triangle);
        let count = (w * h) as usize;
        let mut data = vec![0f32; count * 3];
        for (i, p) in image.pixels().enumerate() {
            for c in 0..3 {
                let v = (p[c] as f32 / 255. - [0.485, 0.456, 0.406][c]) / [0.229, 0.224, 0.225][c];
                data[if last { 3 * i + c } else { i + c * count }] = v;
            }
        }
        let (w, h) = (i64::from(w), i64::from(h));
        let shape = if last { [1, h, w, 3] } else { [1, 3, h, w] };
        let tensor = TensorFloat::CreateFromShapeArrayAndDataArray(&shape, &data)?;
        binding.Bind(&feature.Name()?, &tensor)?;
    }
    let result = session.Evaluate(&binding, &HSTRING::new())?;
    ensure!(result.Succeeded()?, "WinML error {}", result.ErrorStatus()?);
    let tensor = result.Outputs()?.Lookup(&output)?.cast::<TensorFloat>()?;
    let shape = tensor.Shape()?.into_iter().collect::<Vec<_>>();
    let (w, h, _) = dimensions(&shape, false)?;
    let data = tensor.GetAsVectorView()?;
    let mut values = vec![0.; (w * h) as usize];
    ensure!(
        data.Size()? == w * h && data.GetMany(0, &mut values)? == w * h,
        "Incomplete mask"
    );
    let range = |pixels: &[f32]| {
        pixels
            .iter()
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), &v| {
                (lo.min(v), hi.max(v))
            })
    };
    ensure!(values.iter().all(|v| v.is_finite()), "Invalid mask");
    let (mut lo, mut hi) = range(&values);
    if lo < 0. || hi > 1. {
        for v in &mut values {
            *v = 1. / (1. + (-*v).exp());
        }
        (lo, hi) = range(&values);
    }
    ensure!(
        hi - lo > 1e-6,
        tr!("No foreground detected", "Объект не найден")
    );
    let bytes = values
        .into_iter()
        .map(|v| ((v - lo) * 255. / (hi - lo)).round() as u8)
        .collect();
    GrayImage::from_raw(w, h, bytes).context("Invalid mask size")
}

pub fn model(source: RgbaImage, path: &Path, device: Device, invert: bool) -> Result<RgbaImage> {
    ensure!(
        path.extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("onnx"))
            && path.is_file()
            && path.metadata()?.len() <= 512 << 20,
        tr!(
            "Choose an ONNX file up to 512 MiB",
            "Выберите файл ONNX до 512 МиБ"
        )
    );
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { RoUninitialize() }
        }
    }
    unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
    let _apartment = Apartment;
    let mask = predict(&source, path, device).context(tr!(
        "WinML could not run this model. Try CPU or a different model",
        "WinML не запустил модель. Попробуйте CPU или другую модель"
    ))?;
    Ok(composite(source, mask, invert))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;
    #[test]
    fn edges_preserve_islands_and_source_alpha() {
        let mut img = RgbaImage::from_pixel(5, 5, Rgba([255; 4]));
        for y in 1..4 {
            for x in 1..4 {
                img[(x, y)] = Rgba([1, 2, 3, 123]);
            }
        }
        img[(2, 2)] = Rgba([255; 4]);
        let result = flat(img.clone(), None, 8, false).unwrap();
        assert_eq!(result[(2, 2)], img[(2, 2)]);
        assert_eq!(result[(1, 1)], img[(1, 1)]);
        assert_eq!(result[(0, 1)].0, [0; 4]);
        let result = flat(img.clone(), Some((2, 2)), 8, false).unwrap();
        assert_eq!(result[(2, 2)].0, [0; 4]);
        assert_eq!(result[(0, 0)], img[(0, 0)]);
        let result = flat(img.clone(), None, 8, true).unwrap();
        assert_eq!(result[(1, 1)].0, [0; 4]);
        assert_eq!(result[(0, 0)], img[(0, 0)]);
    }
    #[test]
    fn accepts_planar_and_interleaved_rgb() {
        assert_eq!(
            dimensions(&[1, 3, -1, -1], true).unwrap(),
            (1024, 1024, false)
        );
        assert_eq!(
            dimensions(&[1, 320, 640, 3], true).unwrap(),
            (640, 320, true)
        );
        assert_eq!(
            dimensions(&[1, 128, 64, 1], false).unwrap(),
            (64, 128, true)
        );
        assert!(dimensions(&[1, 1, 4096, 4096], false).is_err());
        assert!(dimensions(&[1, 2, 32, 32], true).is_err());
    }
    #[test]
    fn winml_cpu_runs_a_two_by_two_mask() {
        if std::env::var_os("RUSTX_TEST_WINML").is_none() {
            return;
        }
        // Minimal ONNX graph: ReduceMean on the channel axis, opset 11.
        fn field(tag: u8, value: &[u8]) -> Vec<u8> {
            assert!(value.len() < 128);
            [vec![tag * 8 + 2, value.len() as u8], value.to_vec()].concat()
        }
        fn feature(name: &[u8], channels: u8) -> Vec<u8> {
            let shape = [1, channels, 2, 2]
                .into_iter()
                .flat_map(|n| field(1, &[8, n]))
                .collect::<Vec<_>>();
            let tensor = [vec![8, 1], field(2, &shape)].concat();
            [field(1, name), field(2, &field(1, &tensor))].concat()
        }
        let axes = [field(1, b"axes"), vec![64, 1, 160, 1, 7]].concat();
        let node = [
            field(1, b"x"),
            field(2, b"y"),
            field(4, b"ReduceMean"),
            field(5, &axes),
        ]
        .concat();
        let graph = [
            field(1, &node),
            field(2, b"mask"),
            field(11, &feature(b"x", 3)),
            field(12, &feature(b"y", 1)),
        ]
        .concat();
        let bytes = [vec![8, 7], field(7, &graph), field(8, &[16, 11])].concat();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mask.onnx");
        std::fs::write(&path, bytes).unwrap();
        let mut img = RgbaImage::from_pixel(2, 2, Rgba([0, 0, 0, 255]));
        img[(1, 1)] = Rgba([255; 4]);
        let result = model(img, &path, Device::Cpu, false).unwrap();
        assert_eq!(result[(0, 0)].0, [0; 4]);
        assert_eq!(result[(1, 1)].0, [255; 4]);
    }
}
