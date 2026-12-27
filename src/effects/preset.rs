use super::{Axis, CLEAR, Effect, LIMIT};
use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;
use std::{fs::File, io::Read, path::Path};

const MAX_JSON: u64 = 2 << 20;
pub fn load(path: &Path) -> Result<Vec<Effect>> {
    let f = File::open(path)?;
    if path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
    {
        return read(f);
    }
    ensure!(
        f.metadata()?.len() <= 64 << 20,
        tr!("Preset exceeds 64 MB", "Пресет больше 64 МБ")
    );
    let mut zip = zip::ZipArchive::new(f)?;
    ensure!(
        zip.len() <= 256,
        tr!("Too many preset files", "Слишком много файлов пресета")
    );
    let mut config = None;
    for i in 0..zip.len() {
        let file = zip.by_index(i)?;
        if file
            .name()
            .unwrap_or_default()
            .eq_ignore_ascii_case("Config.json")
        {
            ensure!(
                config.is_none(),
                tr!("Duplicate Config.json", "Несколько файлов Config.json")
            );
            config = Some(read(file)?);
        }
    }
    config.context(tr!("Missing Config.json", "В архиве нет Config.json"))
}
fn read(r: impl Read) -> Result<Vec<Effect>> {
    let mut data = Vec::new();
    r.take(MAX_JSON + 1).read_to_end(&mut data)?;
    ensure!(
        data.len() as u64 <= MAX_JSON,
        tr!("Preset JSON exceeds 2 MB", "JSON пресета больше 2 МБ")
    );
    let doc: Value = serde_json::from_slice(data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&data))?;
    parse(&doc)
}

pub(super) fn numbers<const N: usize>(s: &str) -> Option<[u32; N]> {
    s.split(',')
        .map(|n| n.trim().parse().ok())
        .collect::<Option<Vec<_>>>()?
        .try_into()
        .ok()
}
pub(crate) fn color(v: &Value) -> Option<[u8; 4]> {
    let s = v.as_str()?.trim();
    match s.to_ascii_lowercase().as_str() {
        "transparent" => Some(CLEAR),
        "black" => Some([0, 0, 0, 255]),
        "white" => Some([255; 4]),
        "red" => Some([255, 0, 0, 255]),
        "green" => Some([0, 128, 0, 255]),
        "blue" => Some([0, 0, 255, 255]),
        _ if s.starts_with('#') && s.len() == 9 => {
            let [a, r, g, b] = u32::from_str_radix(&s[1..], 16).ok()?.to_be_bytes();
            Some(if a == 0 { CLEAR } else { [r, g, b, a] })
        }
        _ if s.starts_with('#') && s.len() == 7 => {
            let [_, r, g, b] = u32::from_str_radix(&s[1..], 16).ok()?.to_be_bytes();
            Some([r, g, b, 255])
        }
        _ => {
            let [a, r, g, b] = numbers(s).or_else(|| numbers(s).map(|[r, g, b]| [255, r, g, b]))?;
            if a == 0 {
                return Some(CLEAR);
            }
            Some([
                r.try_into().ok()?,
                g.try_into().ok()?,
                b.try_into().ok()?,
                a.try_into().ok()?,
            ])
        }
    }
}

pub fn selected(settings: &Value) -> Result<Vec<Effect>> {
    let index = settings["SelectedImageEffectPreset"].as_u64().unwrap_or(0);
    let presets = &settings["ImageEffectPresets"];
    let preset = presets
        .get(index as usize)
        .context(tr!("No selected preset", "Пресет не выбран"))?;
    parse(preset)
}
fn parse(v: &Value) -> Result<Vec<Effect>> {
    use Effect::*;
    let invalid = tr!("Invalid effect settings", "Некорректные параметры эффекта");
    let effects = v["Effects"].as_array().context(tr!(
        "Choose a ShareX effect preset",
        "Выберите пресет эффектов ShareX"
    ))?;
    let mut out = vec![];
    for e in effects {
        if e["Enabled"] == false {
            continue;
        }
        ensure!(e["Enabled"].is_null() || e["Enabled"] == true, invalid);
        let ty = e["$type"]
            .as_str()
            .context(invalid)?
            .split(',')
            .next()
            .unwrap();
        let name = ty.strip_prefix("ShareX.ImageEffectsLib.").unwrap_or(ty);
        ensure!(
            name.len() <= 80 && name.chars().all(|c| c.is_ascii_alphanumeric()),
            invalid
        );
        let num = |key: &str, default: f32| -> Result<f32> {
            if e[key].is_null() {
                return Ok(default);
            }
            let n = e[key].as_f64().context(invalid)?;
            ensure!(n.abs() <= 100_000., invalid);
            Ok(n as f32)
        };
        let int = |key: &str, default: u32| -> Result<u32> {
            if e[key].is_null() {
                return Ok(default);
            }
            u32::try_from(e[key].as_u64().context(invalid)?).context(invalid)
        };
        let fill = |default| {
            if e["Color"].is_null() {
                Ok(default)
            } else {
                color(&e["Color"]).context(invalid)
            }
        };
        let flag = |key: &str, default: bool| {
            if e[key].is_null() {
                Ok(default)
            } else {
                e[key].as_bool().context(invalid)
            }
        };
        let value = |default| num("Value", default);
        let op = match name {
            "DrawText" => Text(super::watermark::Watermark::read(e)?.into()),
            "DrawBackground" if flag("UseGradient", false)? => {
                Gradient(super::watermark::Gradient::read(&e["Gradient"])?.into())
            }
            "Inverse" => Invert,
            "Grayscale" => Gray(value(1.)?),
            "Sepia" => Sepia(value(1.)?),
            "Alpha" => Opacity(value(1.)?, num("Addition", 0.)?),
            "Brightness" => Brightness(value(0.)?),
            "Contrast" => Contrast(value(1.)?),
            "RoundedCorners" => Round(int("CornerRadius", 20)?),
            "Pixelate" if int("BorderSize", 0)? == 0 => {
                let n = int("Size", 10)?;
                ensure!((2..=256).contains(&n), invalid);
                Pixelate(n)
            }
            "Flip" => match (flag("Horizontally", false)?, flag("Vertically", false)?) {
                (true, true) => Rotate(2),
                (true, false) => Flip(Axis::Columns),
                (false, true) => Flip(Axis::Rows),
                _ => continue,
            },
            "Rotate" if flag("Upsize", true)? => {
                let angle = num("Angle", 0.)?;
                ensure!(
                    angle % 90. == 0.,
                    tr!("Rotate supports quarter turns", "Поворот только кратно 90°")
                );
                Rotate((angle as i32 / 90).rem_euclid(4) as u8)
            }
            "Scale" => Scale(num("WidthPercentage", 100.)?, num("HeightPercentage", 0.)?),
            "Resize" if e["Mode"].is_null() || e["Mode"] == "ResizeAll" || e["Mode"] == 0 => {
                Resize(int("Width", 250)?, int("Height", 0)?)
            }
            "Canvas"
                if e["MarginMode"].is_null()
                    || e["MarginMode"] == "AbsoluteSize"
                    || e["MarginMode"] == 0 =>
            {
                let margin = if e["Margin"].is_null() {
                    [0; 4]
                } else {
                    numbers(e["Margin"].as_str().context(invalid)?).context(invalid)?
                };
                Canvas(margin, fill(CLEAR)?)
            }
            "DrawBackground" if !flag("UseGradient", false)? => {
                let c = fill([0, 0, 0, 255])?;
                Backdrop(c, c)
            }
            _ => bail!(tr_format!(
                "Unsupported effect · {name}",
                "Эффект не поддерживается · {name}"
            )),
        };
        ensure!(
            out.len() < LIMIT,
            tr!("Preset exceeds 32 edits", "В пресете больше 32 эффектов")
        );
        out.push(op)
    }
    ensure!(
        !out.is_empty(),
        tr!("No active effects", "Нет активных эффектов")
    );
    Ok(out)
}
