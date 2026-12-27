use crate::{clips, editor};
use anyhow::{Context, Result, ensure};
use gpui_kit::RenderImage;
use image::{DynamicImage, ImageDecoder, ImageReader, RgbaImage};
use std::{
    fs::File,
    io::BufReader,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::Arc,
};

const MAX_TAGS: usize = 512;
pub const MAX_FILES: usize = 1024;
const MAX_TAG_BYTES: usize = 1 << 20;
pub struct Tag {
    pub group: String,
    pub name: String,
    pub value: String,
    search: String,
}
impl Tag {
    pub fn matches(&self, query: &str) -> bool {
        query
            .split_whitespace()
            .all(|word| self.search.contains(word))
    }
}
#[derive(Default)]
pub struct Document {
    pub stamp: Option<crate::batch::Stamp>,
    pub tags: Vec<Tag>,
    pub frame: Option<Arc<RenderImage>>,
    pub video: bool,
    pub clipped: bool,
    pub first_frame: bool,
    pub note: Option<&'static str>,
}

fn text(s: &str, limit: usize) -> String {
    let mut t = String::new();
    for c in s.chars() {
        if t.len() >= limit {
            t.push('…');
            break;
        }
        match c {
            '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => continue,
            c if c.is_control() => t.push(' '),
            _ => t.push(c),
        }
    }
    t.trim().to_owned()
}

fn extension(path: &Path) -> String {
    path.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase()
}
fn picture(path: &Path) -> bool {
    matches!(
        extension(path).as_str(),
        "png" | "jpg" | "jpeg" | "bmp" | "webp" | "gif" | "ico" | "tif" | "tiff"
    )
}
fn stream(path: &Path) -> bool {
    matches!(
        extension(path).as_str(),
        "mp4"
            | "m4v"
            | "mov"
            | "mkv"
            | "avi"
            | "wmv"
            | "webm"
            | "mpeg"
            | "ts"
            | "mp3"
            | "mp2"
            | "flac"
            | "aac"
            | "m4a"
            | "ogg"
            | "opus"
            | "wav"
            | "wma"
    )
}

pub fn browse(mut paths: Vec<PathBuf>, siblings: bool) -> Result<(Vec<PathBuf>, usize)> {
    ensure!(
        (1..=MAX_FILES).contains(&paths.len()),
        tr!("Choose up to 1024 files", "Выберите до 1024 файлов")
    );
    if !siblings || paths.len() != 1 || !picture(&paths[0]) {
        return Ok((paths, 0));
    }
    let current = paths[0].clone();
    if let Some(dir) = current.parent()
        && !dir.as_os_str().to_string_lossy().starts_with(r"\\")
        && let Ok(files) = dir.read_dir()
    {
        for file in files.take(4096).flatten() {
            if paths.len() == MAX_FILES {
                break;
            }
            let path = file.path();
            if picture(&path)
                && !path.as_os_str().eq_ignore_ascii_case(current.as_os_str())
                && let Ok(m) = file.metadata()
                && m.is_file()
                && m.file_attributes() & (0x2 | 0x4 | 0x400 | 0x1000 | 0x40000 | 0x400000) == 0
            {
                paths.push(path);
            }
        }
        paths.sort_by_cached_key(|p| {
            p.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_lowercase()
        });
    }
    let pos = paths.iter().position(|p| p == &current).unwrap_or(0);
    Ok((paths, pos))
}

impl Document {
    fn push(&mut self, group: &str, name: &str, value: impl AsRef<str>) {
        if self.tags.len() >= MAX_TAGS {
            self.clipped = true;
            return;
        }
        let group = text(group, 64);
        let name = text(name, 100);
        let value = text(value.as_ref(), 2048);
        if value.is_empty() {
            return;
        }
        let search = format!("{group} {name} {value}").to_lowercase();
        self.tags.push(Tag {
            group,
            name,
            value,
            search,
        })
    }
    pub fn report(&self, query: &str) -> String {
        let mut out = String::new();
        for row in self.tags.iter().filter(|t| t.matches(query)) {
            use std::fmt::Write;
            let _ = writeln!(out, "{}\t{}\t{}", row.group, row.name, row.value);
        }
        out
    }
    pub fn open(path: &Path) -> Result<Self> {
        Self::inspect(path, true)
    }
    pub fn inspect(path: &Path, preview: bool) -> Result<Self> {
        let meta = path
            .metadata()
            .context(tr!("Cannot open this file", "Не удалось открыть файл"))?;
        ensure!(meta.is_file(), tr!("Choose a file", "Выберите файл"));
        let mut doc = Self {
            stamp: Some(crate::batch::Stamp::from(&meta)),
            ..Self::default()
        };
        let file = tr!("File", "Файл");
        doc.push(
            file,
            tr!("Name", "Имя"),
            path.file_name().unwrap_or_default().to_string_lossy(),
        );
        doc.push(file, tr!("Bytes", "Байт"), meta.len().to_string());
        for (k, v) in [
            (tr!("Created", "Создан"), meta.created()),
            (tr!("Modified", "Изменён"), meta.modified()),
        ] {
            if let Ok(t) = v {
                doc.push(
                    file,
                    k,
                    chrono::DateTime::<chrono::Local>::from(t)
                        .format("%Y-%m-%d %H:%M:%S %:z")
                        .to_string(),
                );
            }
        }
        if stream(path) {
            let data = clips::process::metadata(path)?;
            doc.container(&data);
            doc.video = true;
        } else {
            ensure!(
                meta.len() <= 128 << 20,
                tr!(
                    "Use an image up to 128 MiB",
                    "Выберите изображение до 128 МиБ"
                )
            );
            doc.load_image(path, preview)?;
        }
        Ok(doc)
    }
    fn container(&mut self, data: &serde_json::Value) {
        let mut group = |name: &str, d: &serde_json::Value| {
            if let Some(fields) = d.as_object() {
                for (key, value) in fields {
                    if let Some(t) = value.as_str() {
                        self.push(name, key, t)
                    } else if value.is_number() {
                        self.push(name, key, value.to_string())
                    }
                }
            }
            if let Some(tags) = d["tags"].as_object() {
                for (key, value) in tags {
                    if let Some(t) = value.as_str() {
                        self.push(name, key, t)
                    }
                }
            }
        };
        group(tr!("Container", "Контейнер"), &data["format"]);
        if let Some(list) = data["streams"].as_array() {
            for (i, s) in list.iter().enumerate() {
                group(&format!("{} {}", tr!("Track", "Дорожка"), i + 1), s);
            }
        }
    }
    fn load_image(&mut self, path: &Path, preview: bool) -> Result<()> {
        let mut reader = ImageReader::open(path)?.with_guessed_format()?;
        let format = reader
            .format()
            .context(tr!("Unknown image type", "Неизвестный тип изображения"))?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(32768);
        limits.max_image_height = Some(32768);
        limits.max_alloc = Some(128 << 20);
        reader.limits(limits);
        let mut decoder = reader.into_decoder()?;
        let (w, h) = decoder.dimensions();
        let label = tr!("Image", "Изображение");
        self.push(label, tr!("Format", "Формат"), format!("{format:?}"));
        self.push(label, tr!("Pixels", "Размер"), format!("{w} × {h}"));
        self.push(
            label,
            tr!("Color", "Цвет"),
            format!("{:?}", decoder.original_color_type()),
        );
        let orientation = decoder
            .orientation()
            .unwrap_or(image::metadata::Orientation::NoTransforms);
        if let Ok(Some(profile)) = decoder.icc_profile() {
            self.push(label, "ICC", format!("{} B", profile.len()));
        }
        if let Ok(Some(exif)) = decoder.exif_metadata() {
            self.exif(exif);
        }
        if let Ok(Some(xmp)) = decoder.xmp_metadata() {
            self.xmp(&xmp);
        }
        if let Ok(Some(iptc)) = decoder.iptc_metadata() {
            self.iptc(&iptc);
        }
        self.first_frame = matches!(
            format,
            image::ImageFormat::Gif | image::ImageFormat::WebP | image::ImageFormat::Tiff
        );
        if format == image::ImageFormat::Png {
            self.png(path);
        }
        if u64::from(w) * u64::from(h) > 16_000_000 || w.max(h) > 16384 {
            self.note = Some(tr!(
                "Preview limited to 16 MP and 16384 px per side",
                "Просмотр до 16 Мп и 16384 пикселей по стороне"
            ));
            return Ok(());
        }
        if preview {
            let mut img = DynamicImage::from_decoder(decoder)?;
            img.apply_orientation(orientation);
            self.frame = Some(editor::render(img.into_rgba8()));
        }
        Ok(())
    }
    fn exif(&mut self, bytes: Vec<u8>) {
        if bytes.len() > MAX_TAG_BYTES {
            self.clipped = true;
            return;
        }
        let Ok(data) = exif::Reader::new().read_raw(bytes) else {
            self.push(
                "EXIF",
                tr!("Status", "Состояние"),
                tr!("Invalid EXIF data", "Повреждённые данные EXIF"),
            );
            return;
        };
        for field in data.fields() {
            if self.tags.len() >= MAX_TAGS {
                self.clipped = true;
                break;
            }
            let name = field.tag.to_string();
            let group = if name.starts_with("GPS") {
                "GPS"
            } else if field.ifd_num == exif::In::PRIMARY {
                "EXIF"
            } else {
                "EXIF · IFD"
            };
            let v = match &field.value {
                exif::Value::Undefined(data, _) if data.len() > 128 => format!("{} B", data.len()),
                exif::Value::Byte(data) if data.len() > 128 => format!("{} B", data.len()),
                _ => field.display_value().with_unit(&data).to_string(),
            };
            self.push(group, &name, v);
        }
    }
    fn xmp(&mut self, raw: &[u8]) {
        if raw.len() > MAX_TAG_BYTES {
            self.clipped = true;
            return;
        }
        let Ok(s) = std::str::from_utf8(raw) else {
            return;
        };
        let Ok(xml) = roxmltree::Document::parse_with_options(
            s.trim_matches('\0'),
            roxmltree::ParsingOptions {
                nodes_limit: 8192,
                ..Default::default()
            },
        ) else {
            self.push("XMP", "XML", s);
            return;
        };
        for node in xml.descendants().filter(|n| n.is_element()) {
            if self.tags.len() >= MAX_TAGS {
                self.clipped = true;
                break;
            }
            for a in node.attributes().take(64) {
                if !matches!(a.name(), "about" | "lang") {
                    self.push("XMP", a.name(), a.value());
                }
            }
            if let Some(t) = node.text().filter(|t| !t.trim().is_empty()) {
                let prop = node
                    .ancestors()
                    .find(|n| {
                        n.is_element()
                            && !matches!(n.tag_name().name(), "li" | "Bag" | "Seq" | "Alt")
                    })
                    .unwrap_or(node);
                self.push("XMP", prop.tag_name().name(), t);
            }
        }
    }
    fn iptc(&mut self, data: &[u8]) {
        if data.len() > MAX_TAG_BYTES {
            self.clipped = true;
            return;
        }
        let mut i = 0;
        while i + 5 <= data.len() {
            if data[i..i + 2] != [0x1c, 2] {
                i += 1;
                continue;
            }
            let code = data[i + 2];
            let len = u16::from_be_bytes([data[i + 3], data[i + 4]]) as usize;
            i += 5;
            if i + len > data.len() {
                break;
            }
            let name = match code {
                5 => "ObjectName",
                25 => "Keywords",
                55 => "DateCreated",
                80 => "Byline",
                90 => "City",
                95 => "Province",
                101 => "Country",
                105 => "Headline",
                110 => "Credit",
                115 => "Source",
                116 => "Copyright",
                120 => "Caption",
                _ => "",
            };
            if !name.is_empty() {
                self.push("IPTC", name, String::from_utf8_lossy(&data[i..i + len]));
            }
            i += len;
            if self.tags.len() >= MAX_TAGS {
                self.clipped = true;
                break;
            }
        }
    }
    fn png(&mut self, path: &Path) {
        let Ok(f) = File::open(path) else {
            return;
        };
        let mut decoder = png::Decoder::new(BufReader::new(f));
        decoder.set_limits(png::Limits { bytes: 8 << 20 });
        let Ok(reader) = decoder.read_info() else {
            return;
        };
        let info = reader.info();
        self.first_frame = info.animation_control.is_some();
        for row in info.uncompressed_latin1_text.iter().take(128) {
            self.push("PNG", &row.keyword, &row.text);
        }
        for item in info.compressed_latin1_text.iter().take(64) {
            let mut item = item.clone();
            if item.decompress_text_with_limit(65536).is_ok()
                && let Ok(value) = item.get_text()
            {
                self.push("PNG", &item.keyword, value);
            } else {
                self.clipped = true;
            }
        }
        for item in info.utf8_text.iter().take(64) {
            if item.keyword == "XML:com.adobe.xmp" {
                continue;
            }
            let mut item = item.clone();
            if item.decompress_text_with_limit(65536).is_ok()
                && let Ok(value) = item.get_text()
            {
                self.push("PNG", &item.keyword, value);
            } else {
                self.clipped = true;
            }
        }
    }
}

pub fn rgba(frame: &RenderImage) -> Result<RgbaImage> {
    let s = frame.size(0);
    let mut data = frame.as_bytes(0).context("Empty frame")?.to_owned();
    for p in data.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
    }
    RgbaImage::from_raw(s.width.0 as u32, s.height.0 as u32, data).context("Invalid frame")
}
pub fn encode(frame: &RenderImage) -> Result<gpui_kit::Image> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    rgba(frame)?.write_to(&mut buffer, image::ImageFormat::Png)?;
    Ok(gpui_kit::Image::from_bytes(
        gpui_kit::ImageFormat::Png,
        buffer.into_inner(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageEncoder, Rgba};
    use std::fs;
    #[test]
    fn png_text_does_not_survive_export_or_clipboard_encoding() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("аватар.png");
        {
            let mut out = png::Encoder::new(File::create(&file).unwrap(), 2, 1);
            out.set_color(png::ColorType::Rgba);
            out.set_depth(png::BitDepth::Eight);
            out.add_text_chunk("Author".into(), "Example".into())
                .unwrap();
            out.add_itxt_chunk("Location".into(), "Тестовая точка".into())
                .unwrap();
            out.add_ztxt_chunk("Comment".into(), "Private".into())
                .unwrap();
            out.write_header()
                .unwrap()
                .write_image_data(&[40, 50, 60, 255, 90, 10, 20, 0])
                .unwrap();
        }
        let source = fs::read(&file).unwrap();
        let info = Document::inspect(&file, false).unwrap();
        assert!(info.frame.is_none() && !info.video);
        assert!(info.report("author").contains("Example"));
        let doc = Document::open(&file).unwrap();
        assert_eq!(doc.report("png author"), "PNG\tAuthor\tExample\n");
        assert!(doc.report("точка").contains("Location"));
        assert!(doc.report("comment").contains("Private"));
        let frame = doc.frame.unwrap();
        let pixels = rgba(&frame).unwrap();
        assert_eq!(*pixels.get_pixel(0, 0), Rgba([40, 50, 60, 255]));
        assert_eq!(*pixels.get_pixel(1, 0), Rgba([0, 0, 0, 0]));
        let result = encode(&frame).unwrap();
        let clip = dir.path().join("clipboard.png");
        fs::write(&clip, result.bytes).unwrap();
        let cfg = crate::config::Config {
            folder: dir.path().into(),
            ..Default::default()
        };
        let saved = crate::media::save_alpha(pixels.clone(), &cfg).unwrap();
        for path in [clip, saved] {
            let copy = Document::open(&path).unwrap();
            assert!(copy.tags.iter().all(|row| row.group != "PNG"));
            assert_eq!(rgba(&copy.frame.unwrap()).unwrap(), pixels);
        }
        assert_eq!(fs::read(&file).unwrap(), source);
    }
    #[test]
    fn exif_orientation_applies_exactly_once() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("orientation.jpg");
        let mut writer = image::codecs::jpeg::JpegEncoder::new(File::create(&file).unwrap());
        writer
            .set_exif_metadata(vec![
                73, 73, 42, 0, 8, 0, 0, 0, 1, 0, 18, 1, 3, 0, 1, 0, 0, 0, 6, 0, 0, 0, 0, 0, 0, 0,
            ])
            .unwrap();
        writer
            .encode(&[64; 18], 2, 3, image::ExtendedColorType::Rgb8)
            .unwrap();
        drop(writer);
        let doc = Document::open(&file).unwrap();
        assert!(doc.report("exif").contains("Orientation"));
        let frame = doc.frame.unwrap();
        assert_eq!(rgba(&frame).unwrap().dimensions(), (3, 2));
        assert_eq!(
            crate::utilities::read_oriented(&file).unwrap().dimensions(),
            (3, 2)
        );
        let copy = dir.path().join("clean.png");
        fs::write(&copy, encode(&frame).unwrap().bytes).unwrap();
        let doc = Document::open(&copy).unwrap();
        assert!(doc.report("exif").is_empty());
        assert_eq!(rgba(&doc.frame.unwrap()).unwrap().dimensions(), (3, 2));
    }
    #[test]
    fn folder_order_and_explicit_selection() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["C.jpg", "a.png", "b.GIF", "demo.mp4", "notes.txt"] {
            File::create(dir.path().join(name)).unwrap();
        }
        let selected = dir.path().join("b.GIF");
        let (files, i) = browse(vec![selected.clone()], true).unwrap();
        assert_eq!(i, 1);
        assert_eq!(files.len(), 3);
        assert_eq!(files[i], selected);
        assert_eq!(browse(vec![selected], false).unwrap().0.len(), 1);
        let pair = vec![files[2].clone(), files[0].clone()];
        assert_eq!(browse(pair.clone(), true).unwrap(), (pair, 0));
        assert!(browse(vec![], true).is_err());
        assert!(browse(vec![PathBuf::new(); MAX_FILES + 1], true).is_err());
    }
    #[test]
    fn extracts_embedded_fields_and_bounds_output() {
        let mut doc = Document::default();
        doc.xmp(br#"<root xmlns:dc="example" data="A&amp;B"><dc:title><Alt><li>Example</li></Alt></dc:title></root>"#);
        doc.iptc(b"header\x1c\x02\x5a\x00\x05Paris");
        assert!(doc.report("example").contains("title"));
        assert!(doc.report("xmp data").contains("A&B"));
        assert!(doc.report("city").contains("Paris"));
        doc.iptc(b"\x1c\x02\x5a\xff\xff");
        doc.push("Test", "Control", "a\r\nb\u{202e}\0");
        assert_eq!(doc.report("control"), "Test\tControl\ta  b\n");
        for _ in 0..MAX_TAGS {
            doc.push("Test", "Key", "Value");
        }
        assert!(doc.clipped);
        assert_eq!(doc.tags.len(), MAX_TAGS);
    }
}
