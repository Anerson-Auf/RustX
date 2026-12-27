use anyhow::{Context, Result, bail, ensure};
use chrono::{DateTime, Local};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{path::Path, sync::Arc};
use uuid::Uuid;

pub const IMAGES: &str = "png jpg jpeg gif webp bmp avif tif tiff";
pub const TEXT: &str = "txt md log csv";
pub const PATTERN: &str = "RustX_%y-%mo-%d_%h-%mi-%s.%ms";
type Extensions = Arc<[String]>;

/// Missing fields inherit independently. An empty list deliberately selects no files.
#[derive(Default, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Rules {
    pub images: Option<Extensions>,
    pub text: Option<Extensions>,
    pub pattern: Option<Arc<str>>,
    pub rename: Option<bool>,
    pub replace: Option<bool>,
}

pub fn extensions(input: &str) -> Result<Extensions> {
    let error = tr!(
        "Use up to 128 extensions like png, jpg or rs",
        "До 128 расширений, например png, jpg или rs"
    );
    ensure!(input.len() <= 8192, error);
    let mut values = vec![];
    for raw in input
        .split(|c: char| c.is_whitespace() || matches!(c, ',' | ';'))
        .filter(|s| !s.is_empty())
    {
        let ext = raw
            .strip_prefix("*.")
            .or_else(|| raw.strip_prefix('.'))
            .unwrap_or(raw);
        ensure!(
            !ext.is_empty()
                && ext.len() <= 32
                && ext
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '+')),
            error
        );
        values.push(ext.to_lowercase());
    }
    values.sort_unstable();
    values.dedup();
    ensure!(values.len() <= 128, error);
    Ok(values.into())
}

fn read_list(v: &Value, skipped: &mut usize) -> Option<Extensions> {
    if v.is_null() {
        return None;
    }
    let mut list = String::new();
    if let Some(items) = v.as_array() {
        for item in items {
            if let Some(s) = item.as_str().map(str::trim).filter(|s| {
                !s.is_empty()
                    && s.len() <= 34
                    && !s.contains([',', ';'])
                    && !s.contains(char::is_whitespace)
            }) {
                if list.len() + s.len() > 8191 {
                    *skipped += 1;
                    break;
                }
                list.push_str(s);
                list.push(' ');
            } else {
                *skipped += 1
            }
        }
        if let Ok(parsed) = extensions(&list) {
            return Some(parsed);
        }
    }
    *skipped += 1;
    None
}
impl Rules {
    pub fn import(task: &Value, global: bool, skipped: &mut usize) -> Self {
        let mut out = Self::default();
        if global || task["UseDefaultAdvancedSettings"] == false {
            let advanced = &task["AdvancedSettings"];
            out.images = read_list(&advanced["ImageExtensions"], skipped);
            out.text = read_list(&advanced["TextExtensions"], skipped);
        }
        if global || task["UseDefaultUploadSettings"] == false {
            let u = &task["UploadSettings"];
            out.rename = u["FileUploadUseNamePattern"].as_bool();
            out.replace = u["FileUploadReplaceProblematicCharacters"].as_bool();
            if let Some(s) = u["NameFormatPattern"].as_str() {
                out.pattern = Some(if expand(s, Some((1920, 1080))).is_ok() {
                    s.into()
                } else {
                    *skipped += 1;
                    // Do not fall back to sending a local name when the task requested masking.
                    "%ra{16}".into()
                });
            }
        }
        out
    }
    pub fn overlay(&self, base: &mut Self) {
        if self.images.is_some() {
            base.images.clone_from(&self.images)
        }
        if self.text.is_some() {
            base.text.clone_from(&self.text)
        }
        if self.pattern.is_some() {
            base.pattern.clone_from(&self.pattern)
        }
        base.rename = self.rename.or(base.rename);
        base.replace = self.replace.or(base.replace);
    }
    pub fn kind(&self, path: &Path) -> &'static str {
        let Some(ext) = path.extension().and_then(|s| s.to_str()) else {
            return "file";
        };
        let ext = ext.to_lowercase();
        let includes = |list: &Option<Extensions>, builtin: &str| match list {
            Some(items) => items.binary_search(&ext).is_ok(),
            None => builtin.split_ascii_whitespace().any(|e| e == ext),
        };
        if includes(&self.images, IMAGES) {
            "img"
        } else if includes(&self.text, TEXT) {
            "text"
        } else {
            "file"
        }
    }
    pub fn stem(&self, dimensions: Option<(u32, u32)>) -> String {
        expand(self.pattern.as_deref().unwrap_or(PATTERN), dimensions)
            .unwrap_or_else(|_| Uuid::new_v4().simple().to_string())
    }
    pub fn remote(&self, path: &Path) -> Option<String> {
        if self.rename.unwrap_or(false) {
            let mut stem = self.stem(None);
            if let Some(ext) = path.extension().filter(|e| !e.is_empty()) {
                stem.push('.');
                stem.push_str(&ext.to_string_lossy());
            }
            Some(self.sanitize(stem))
        } else {
            self.clean_name(path)
        }
    }
    pub fn clean_name(&self, path: &Path) -> Option<String> {
        let source = path.file_name()?.to_string_lossy();
        let name = self.sanitize(source.to_string());
        (name != source).then_some(name)
    }
    pub fn sanitize(&self, mut name: String) -> String {
        name.retain(|c| !bidi(c) && !c.is_control());
        if self.replace.unwrap_or(false) {
            name = name.replace(
                [
                    ' ', '#', '%', '&', '+', '=', ',', ';', '@', '[', ']', '$', '!', '\'', '(', ')',
                ],
                "_",
            )
        }
        if name.trim_matches([' ', '.']).is_empty() {
            return Uuid::new_v4().simple().to_string();
        }
        name
    }
}
fn bidi(c: char) -> bool {
    matches!(c,'\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
}
pub(crate) fn valid(stem: &str) -> bool {
    let first = stem
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_uppercase();
    !first.is_empty()
        && !matches!(
            first.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        )
        && !first
            .strip_prefix("COM")
            .or_else(|| first.strip_prefix("LPT"))
            .is_some_and(|s| {
                matches!(
                    s,
                    "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            })
        && !stem.ends_with(['.', ' '])
        && stem.encode_utf16().count() <= 160
        && !stem
            .chars()
            .any(|c| bidi(c) || c.is_control() || r#"<>:"/\|?*"#.contains(c))
}
pub fn expand(pattern: &str, dimensions: Option<(u32, u32)>) -> Result<String> {
    render(pattern, dimensions, Local::now())
}
fn render(pattern: &str, dimensions: Option<(u32, u32)>, now: DateTime<Local>) -> Result<String> {
    let err = tr!(
        "Check the filename pattern and tokens",
        "Проверьте шаблон имени и переменные"
    );
    ensure!(pattern.len() <= 512, err);
    let mut out = String::new();
    let mut rest = pattern;
    while let Some((literal, token)) = rest.split_once('%') {
        out.push_str(literal);
        if let Some(t) = token.strip_prefix('%') {
            out.push('%');
            rest = t;
            continue;
        }
        let end = if token.starts_with("widthx%height") {
            5
        } else {
            token
                .find(|c: char| !c.is_ascii_alphabetic())
                .unwrap_or(token.len())
        };
        let key = &token[..end];
        rest = &token[end..];
        let format = match key {
            "y" => "%Y",
            "yy" => "%y",
            "mo" => "%m",
            "d" => "%d",
            "h" if pattern.contains("%pm") => "%I",
            "h" => "%H",
            "mi" => "%M",
            "s" => "%S",
            "ms" => "%3f",
            "pm" => "%p",
            "unix" => "%s",
            "wy" => "%-V",
            "guid" | "GUID" => {
                let id = Uuid::new_v4().to_string();
                if key == "guid" {
                    out.push_str(&id)
                } else {
                    out.push_str(&id.to_uppercase())
                }
                continue;
            }
            "width" | "height" => {
                if let Some((w, h)) = dimensions {
                    out.push_str(&if key == "width" { w } else { h }.to_string())
                }
                continue;
            }
            "ra" | "rn" | "rx" | "rX" => {
                let n = if let Some(t) = rest.strip_prefix('{') {
                    let (n, next) = t.split_once('}').context(err)?;
                    rest = next;
                    n.parse::<usize>()
                        .ok()
                        .filter(|v| (1..=64).contains(v))
                        .context(err)?
                } else {
                    1
                };
                let alphabet: &[u8] = match key {
                    "rn" => b"0123456789",
                    "rx" => b"0123456789abcdef",
                    "rX" => b"0123456789ABCDEF",
                    _ => b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789",
                };
                let mut bytes = [0u8; 64];
                let mut left = n;
                let rng = SystemRandom::new();
                while left > 0 {
                    rng.fill(&mut bytes).map_err(|_| anyhow::anyhow!(err))?;
                    for byte in bytes {
                        let k = usize::from(byte);
                        if k < 256 - 256 % alphabet.len() {
                            out.push(alphabet[k % alphabet.len()] as char);
                            left -= 1;
                            if left == 0 {
                                break;
                            }
                        }
                    }
                }
                continue;
            }
            _ => bail!(err),
        };
        out.push_str(&now.format(format).to_string());
    }
    out.push_str(rest);
    ensure!(
        valid(&out),
        tr!(
            "Use a short Windows filename without folders",
            "Введите короткое имя файла без пути"
        )
    );
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeZone, Timelike};
    use serde_json::json;

    #[test]
    fn extensions_are_case_insensitive_and_image_wins() {
        let rules = Rules {
            images: Some(extensions(".Svg, *.ico; SVG").unwrap()),
            text: Some(extensions("rs svg résumé").unwrap()),
            ..Default::default()
        };
        for (file, kind) in [
            ("logo.SVG", "img"),
            ("icon.Ico", "img"),
            ("code.RS", "text"),
            ("b.Résumé", "text"),
            ("img.png", "file"),
            ("a.svg.zip", "file"),
            ("LICENSE", "file"),
        ] {
            assert_eq!(rules.kind(Path::new(file)), kind)
        }
        assert_eq!(rules.images.as_ref().unwrap().len(), 2);
        assert!(extensions("s*x").is_err());
        assert!(extensions("dot.exe").is_err());
        assert!(
            extensions(
                &(0..129)
                    .map(|n| n.to_string())
                    .collect::<Vec<_>>()
                    .join(" ")
            )
            .is_err()
        );
    }

    #[test]
    fn sharex_date_random_dimensions_and_literal_percent() {
        let date = Local
            .with_ymd_and_hms(2026, 4, 17, 15, 4, 5)
            .unwrap()
            .with_nanosecond(112_000_000)
            .unwrap();
        assert_eq!(
            render(PATTERN, None, date).unwrap(),
            "RustX_2026-04-17_15-04-05.112"
        );
        assert_eq!(
            render("%yy-%mo-%d_%h%pm_%widthx%height-%%", Some((301, 200)), date).unwrap(),
            "26-04-17_03PM_301x200-%"
        );
        let name = expand("%ra{12}_%rn{8}_%rX{8}_%rx{6}_%guid", None).unwrap();
        assert!(
            regex::Regex::new(r"^[A-Za-z0-9]{12}_[0-9]{8}_[A-F0-9]{8}_[a-f0-9]{6}_[a-f0-9-]{36}$")
                .unwrap()
                .is_match(&name)
        );
    }
    #[test]
    fn rejects_paths_devices_and_untrusted_fields() {
        for s in [
            "",
            ".",
            "..",
            "CON",
            "Lpt1.txt",
            "aux .log",
            "a\0b",
            r"..\temp",
            "folder/file",
            "a:b",
            "x?",
            "a\u{202e}jpg",
            "x.",
            "%t",
            "%un",
            "%rf{secrets}",
            "%ra{999999}",
            "%rn{0}",
            "%rx{16",
            "%",
            "%ra{64}%ra{64}%ra{64}",
        ] {
            assert!(expand(s, None).is_err(), "{s:?}");
        }
        let mut skipped = 0;
        let rules = Rules::import(
            &json!({"UploadSettings":{"NameFormatPattern":"%rf{private}","FileUploadUseNamePattern":true}}),
            true,
            &mut skipped,
        );
        let name = rules.remote(Path::new("private.PNG")).unwrap();
        assert_eq!(skipped, 1);
        assert!(name.ends_with(".PNG") && !name.contains("private") && name.len() == 20);
    }
    #[test]
    fn local_collision_keeps_both_images_and_works_with_transparency() {
        let d = tempfile::tempdir().unwrap();
        let cfg = crate::config::Config {
            folder: d.path().into(),
            files: Rules {
                pattern: Some("Shot_%widthx%height".into()),
                ..Default::default()
            },
            ..Default::default()
        };
        let first = crate::media::save(image::RgbImage::new(10, 12), &cfg).unwrap();
        let original = std::fs::read(&first).unwrap();
        let second = crate::media::save_alpha(image::RgbaImage::new(10, 12), &cfg).unwrap();
        assert_eq!(first, d.path().join("Shot_10x12.png"));
        assert_ne!(first, second);
        assert_eq!(std::fs::read(&first).unwrap(), original);
        assert_eq!(image::open(second).unwrap().into_rgba8()[(0, 0)][3], 0);
    }
}
