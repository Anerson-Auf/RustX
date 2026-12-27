use super::{
    CLEAR, mix,
    preset::{color, numbers},
};
use anyhow::{Context, Result, ensure};
use image::{Pixel, Rgba, RgbaImage};
use serde::{Deserialize, Serialize};
use serde_json::Value;

type Paint = [u8; 4];
pub(super) fn font() -> Option<fontdue::Font> {
    let dir = std::path::PathBuf::from(std::env::var_os("WINDIR")?).join("Fonts");
    ["arial.ttf", "segoeui.ttf"].into_iter().find_map(|name| {
        fontdue::Font::from_bytes(
            std::fs::read(dir.join(name)).ok()?,
            fontdue::FontSettings::default(),
        )
        .ok()
    })
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Gradient {
    horizontal: bool,
    stops: Vec<(f32, Paint)>,
}
impl Gradient {
    pub fn read(v: &Value) -> Result<Self> {
        let invalid = tr!("Unsupported gradient", "Градиент не поддерживается");
        let horizontal = match v["Type"].as_str().unwrap_or("Vertical") {
            "Vertical" => false,
            "Horizontal" => true,
            _ => anyhow::bail!(invalid),
        };
        let colors = v["Colors"].as_array().context(invalid)?;
        ensure!((2..=16).contains(&colors.len()), invalid);
        let mut stops = vec![];
        let mut last = 0.;
        for item in colors {
            let at = item["Location"].as_f64().context(invalid)? as f32;
            ensure!((last..=100.).contains(&at), invalid);
            stops.push((at / 100., color(&item["Color"]).context(invalid)?));
            last = at;
        }
        Ok(Self { horizontal, stops })
    }
    fn sample(&self, x: f32, y: f32) -> Paint {
        let t = if self.horizontal { x } else { y };
        let mut prev = self.stops[0];
        for &(pos, c) in &self.stops[1..] {
            if t < pos && pos > prev.0 {
                let k = ((t - prev.0) / (pos - prev.0)).clamp(0., 1.);
                return std::array::from_fn(|i| mix(prev.1[i], c[i] as f32, k));
            }
            prev = (pos, c)
        }
        prev.1
    }
    pub fn fill(&self, img: &mut RgbaImage) {
        let (w, h) = img.dimensions();
        for (x, y, p) in img.enumerate_pixels_mut() {
            if p[3] == 255 {
                continue;
            }
            let mut bg = Rgba(self.sample(x as f32 / (w - 1) as f32, y as f32 / (h - 1) as f32));
            bg.blend(p);
            *p = bg;
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Watermark {
    text: String,
    size: f32,
    placement: i32,
    offset: [i32; 2],
    shadow: [i32; 2],
    padding: [u32; 4],
    hide: bool,
    radius: u32,
    border: u32,
    stroke: Paint,
    ink: Paint,
    shade: Paint,
    background: Paint,
    gradient: Option<Gradient>,
}
impl Watermark {
    pub fn read(v: &Value) -> Result<Self> {
        let invalid = tr!(
            "Unsupported watermark options",
            "Параметры водяного знака не поддерживаются"
        );
        let text = v["Text"].as_str().unwrap_or("Text watermark");
        ensure!(
            text.chars().count() <= 512 && text.lines().count() <= 16 && !text.contains('%'),
            tr!(
                "Only static text watermarks are supported",
                "Поддерживается только статический текст водяного знака"
            )
        );
        let placement = [
            "TopLeft",
            "TopCenter",
            "TopRight",
            "MiddleLeft",
            "MiddleCenter",
            "MiddleRight",
            "BottomLeft",
            "BottomCenter",
            "BottomRight",
        ]
        .iter()
        .position(|&p| v["Placement"].as_str().unwrap_or("BottomRight") == p)
        .context(invalid)? as i32;
        let paint = |key: &str, fallback| {
            if v[key].is_null() {
                Ok(fallback)
            } else {
                color(&v[key]).context(invalid)
            }
        };
        let offset = |key: &str, default: &str| -> Result<[i32; 2]> {
            let raw = v[key].as_str().unwrap_or(default);
            let (x, y) = raw.split_once(',').context(invalid)?;
            let coord = |s: &str| {
                s.trim()
                    .parse::<i32>()
                    .ok()
                    .filter(|x| (-16384..=16384).contains(x))
                    .context(invalid)
            };
            Ok([coord(x)?, coord(y)?])
        };
        let padding: [u32; 4] =
            numbers(v["Padding"].as_str().unwrap_or("5,5,5,5")).context(invalid)?;
        ensure!(padding.iter().all(|&n| n <= 1024), invalid);
        let size = v["TextFont"]
            .as_str()
            .and_then(|s| {
                s.split(',')
                    .find_map(|p| p.trim().strip_suffix("pt")?.parse::<f32>().ok())
            })
            .unwrap_or(11.25)
            * 4.
            / 3.;
        ensure!((2.0..=160.).contains(&size), invalid);
        let dark = [0, 0, 0, 255];
        Ok(Self {
            text: text.into(),
            size,
            placement,
            offset: offset("Offset", "5,5")?,
            shadow: offset("TextShadowOffset", "-1,-1")?,
            padding,
            hide: v["AutoHide"] == true,
            radius: v["CornerRadius"].as_u64().unwrap_or(4).min(2048) as u32,
            border: if v["DrawBorder"] == false {
                0
            } else {
                v["BorderSize"].as_u64().unwrap_or(1).min(128) as u32
            },
            stroke: paint("BorderColor", dark)?,
            ink: paint("TextColor", [235, 235, 235, 255])?,
            shade: if v["DrawTextShadow"] == false {
                CLEAR
            } else {
                paint("TextShadowColor", dark)?
            },
            background: if v["DrawBackground"] == false {
                CLEAR
            } else {
                paint("BackgroundColor", [42, 47, 56, 255])?
            },
            gradient: if v["DrawBackground"] != false && v["UseGradient"] == true {
                Some(Gradient::read(&v["Gradient"])?)
            } else {
                None
            },
        })
    }
    pub fn draw(&self, img: &mut RgbaImage, font: &fontdue::Font) {
        if self.text.is_empty() {
            return;
        }
        let [l, t, r, b] = self.padding.map(|x| x as i32);
        let line = (self.size * 1.18).ceil() as i32;
        let tw = self
            .text
            .lines()
            .map(|s| {
                s.chars()
                    .map(|c| font.metrics(c, self.size).advance_width.round() as i32)
                    .sum::<i32>()
            })
            .max()
            .unwrap_or(0);
        let (w, h) = (tw + l + r, line * self.text.lines().count() as i32 + t + b);
        let (width, height) = (img.width() as i32, img.height() as i32);
        let align = |space: i32, off: i32, dir: i32| match dir {
            0 => off,
            2 => space - off,
            _ => space / 2 + off,
        };
        let x = align(width - w, self.offset[0], self.placement % 3);
        let y = align(height - h, self.offset[1], self.placement / 3);
        if self.hide && (x < 0 || y < 0 || x + w > width || y + h > height) {
            return;
        }
        let radius = (self.radius as i32).min(w / 2).min(h / 2);
        for j in 0.max(y)..height.min(y + h) {
            for i in 0.max(x)..width.min(x + w) {
                let u = i - x;
                let v = j - y;
                let edge_x = u.min(w - 1 - u);
                let edge_y = v.min(h - 1 - v);
                let edge = if edge_x < radius && edge_y < radius {
                    radius
                        - ((radius - edge_x) as f32)
                            .hypot((radius - edge_y) as f32)
                            .round() as i32
                } else {
                    edge_x.min(edge_y)
                };
                if edge < 0 {
                    continue;
                }
                let ink = if edge < self.border as i32 {
                    self.stroke
                } else if let Some(g) = &self.gradient {
                    g.sample(
                        u as f32 / (w - 1).max(1) as f32,
                        v as f32 / (h - 1).max(1) as f32,
                    )
                } else {
                    self.background
                };
                img[(i as u32, j as u32)].blend(&Rgba(ink));
            }
        }
        for (n, text) in self.text.lines().enumerate() {
            let mut pen = x + l;
            let baseline = y + t + n as i32 * line + self.size.round() as i32;
            for c in text.chars() {
                let (m, mask) = font.rasterize(c, self.size);
                for ([dx, dy], paint) in [(self.shadow, self.shade), ([0, 0], self.ink)] {
                    if paint[3] == 0 {
                        continue;
                    }
                    for (i, a) in mask.iter().enumerate() {
                        let xx = pen + dx + m.xmin + (i % m.width) as i32;
                        let yy = baseline + dy - m.ymin - m.height as i32 + (i / m.width) as i32;
                        if let Some(p) = img.get_pixel_mut_checked(xx as u32, yy as u32) {
                            let mut ink = paint;
                            ink[3] = (u16::from(*a) * u16::from(ink[3]) / 255) as u8;
                            p.blend(&Rgba(ink));
                        }
                    }
                }
                pen += m.advance_width.round() as i32;
            }
        }
    }
}
