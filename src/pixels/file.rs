use super::*;
use anyhow::Context;
use image::{AnimationDecoder, ImageDecoder, ImageFormat, codecs::gif::GifDecoder};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    fs::File,
    io::{BufReader, Cursor, Read, Write},
    path::Path,
};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Project {
    version: u32,
    width: u32,
    height: u32,
    frames: Vec<u32>,
    layers: Vec<Track>,
    images: Vec<Offset>,
    #[serde(default)]
    active_frame: usize,
    #[serde(default)]
    palette: Vec<String>,
    #[serde(default)]
    tags: Vec<Value>,
    #[serde(default)]
    slices: Vec<Value>,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Offset {
    x: u32,
    y: u32,
}
fn opaque() -> u8 {
    255
}
fn yes() -> bool {
    true
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Track {
    name: String,
    #[serde(default = "yes")]
    visible: bool,
    #[serde(default)]
    locked: bool,
    #[serde(default)]
    reference: bool,
    #[serde(default = "opaque")]
    opacity: u8,
    #[serde(default)]
    active: bool,
    #[serde(default)]
    group: bool,
    blend: Option<String>,
    tile_width: Option<u32>,
    cels: Option<Vec<Option<Part>>>,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Part {
    image: usize,
    #[serde(default = "opaque")]
    opacity: u8,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    Project,
    Png,
    Gif,
    Sheet,
}
impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Project => "sxpixel",
            Self::Gif => "gif",
            _ => "png",
        }
    }
}
fn entry(zip: &mut ZipArchive<File>, name: &str, max: u64) -> Result<Vec<u8>> {
    let f = zip.by_name(name)?;
    ensure!(f.size() <= max, "Oversized {name}");
    let mut data = Vec::new();
    f.take(max + 1).read_to_end(&mut data)?;
    ensure!(data.len() as u64 <= max, "Oversized {name}");
    Ok(data)
}
fn limits(w: u32, h: u32) -> image::Limits {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(w);
    limits.max_image_height = Some(h);
    limits.max_alloc = Some(32 << 20);
    limits
}
impl Sprite {
    pub fn open(path: &Path) -> Result<Self> {
        let f = File::open(path)?;
        ensure!(
            f.metadata()?.len() <= 64 << 20,
            tr!("Select a file up to 64 MiB", "Выберите файл до 64 МиБ")
        );
        let ext = path
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase();
        if ext == "sxpixel" {
            return Self::project(f);
        }
        if ext == "gif" {
            let mut decoder = GifDecoder::new(BufReader::new(f))?;
            let (w, h) = decoder.dimensions();
            let mut doc = Self::new(w, h)?;
            decoder.set_limits(limits(w, h))?;
            doc.times.clear();
            doc.layers[0].cels.clear();
            for frame in decoder.into_frames() {
                limit(w, h, doc.times.len() + 1, 1)?;
                let frame = frame?;
                let (n, d) = frame.delay().numer_denom_ms();
                doc.times.push((n / d).max(10));
                doc.layers[0].cels.push(Cel::new(frame.into_buffer()));
            }
            ensure!(!doc.times.is_empty(), "Empty GIF");
            return Ok(doc);
        }
        let (w, h) = crate::utilities::dimensions(path)?;
        limit(w, h, 1, 1)?;
        let img = crate::utilities::read_oriented(path)?;
        let mut s = Self::new(img.width(), img.height())?;
        s.layers[0].cels[0] = Cel::new(img);
        Ok(s)
    }
    fn project(f: File) -> Result<Self> {
        let mut zip = ZipArchive::new(f)?;
        ensure!(zip.len() <= 32769, "Oversized archive");
        let p: Project = serde_json::from_slice(&entry(&mut zip, "sprite.json", 4 << 20)?)?;
        ensure!(p.version == 1, "Unknown .sxpixel version");
        limit(p.width, p.height, p.frames.len(), p.layers.len())?;
        ensure!(
            p.active_frame < p.frames.len() && p.frames.iter().all(|n| (1..=655350).contains(n)),
            "Invalid timeline"
        );
        let mut doc = Self::new(p.width, p.height)?;
        doc.frame = p.active_frame;
        doc.times = p.frames;
        doc.tags = Arc::new(p.tags);
        doc.slices = Arc::new(p.slices);
        ensure!(p.palette.len() <= 4096, "Palette too large");
        if !p.palette.is_empty() {
            doc.palette = p
                .palette
                .iter()
                .map(|s| parse(s).context("Invalid palette"))
                .collect::<Result<_>>()?;
        }
        let blank = doc.layers[0].cels[0].clone();
        doc.layers.clear();
        let mut seen = std::collections::HashSet::new();
        for track in p.layers {
            ensure!(
                !track.group
                    && track.tile_width.is_none()
                    && track.blend.as_deref().is_none_or(|v| v == "Normal"),
                tr!(
                    "Only ungrouped pixel layers with Normal blending are supported",
                    "Нужны пиксельные слои без групп с обычным смешиванием"
                )
            );
            let parts = track.cels.context("Missing cels")?;
            ensure!(
                parts.len() == doc.times.len() && track.name.len() <= 4096,
                "Invalid layer"
            );
            if track.active {
                doc.layer = doc.layers.len()
            }
            let mut cels = Vec::new();
            for part in parts {
                let Some(part) = part else {
                    cels.push(blank.clone());
                    continue;
                };
                let i = part.image;
                ensure!(
                    seen.insert(i),
                    tr!(
                        "Unlink shared cels in ShareX before opening",
                        "Сначала разъедините связанные кадры в ShareX"
                    )
                );
                let offset = p.images.get(i).context("Unknown cel")?;
                let bytes = entry(&mut zip, &format!("cels/{i}.png"), 8 << 20)?;
                let mut reader =
                    image::ImageReader::with_format(Cursor::new(bytes), ImageFormat::Png);
                reader.limits(limits(doc.w, doc.h));
                let patch = reader.decode()?.into_rgba8();
                ensure!(
                    offset.x <= doc.w - patch.width() && offset.y <= doc.h - patch.height(),
                    "Invalid cel offset"
                );
                let mut cel = blank.clone();
                imageops::replace(
                    Arc::make_mut(&mut cel.data),
                    &patch,
                    offset.x.into(),
                    offset.y.into(),
                );
                cel.opacity = part.opacity;
                cels.push(cel);
            }
            doc.layers.push(Layer {
                name: track.name,
                visible: track.visible,
                locked: track.locked,
                reference: track.reference,
                opacity: track.opacity,
                cels,
            });
        }
        Ok(doc)
    }
    fn write_project(&self, f: &mut File) -> Result<()> {
        let mut z = ZipWriter::new(f);
        let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        let mut layers = Vec::new();
        let mut images = Vec::new();
        for (index, l) in self.layers.iter().enumerate() {
            let mut cels = Vec::new();
            for c in &l.cels {
                if c.opacity == 255 && c.data.pixels().all(|p| p[3] == 0) {
                    cels.push(Value::Null);
                    continue;
                }
                let id = images.len();
                images.push(json!({"X":0,"Y":0}));
                cels.push(json!({"Image":id,"Opacity":c.opacity}));
                z.start_file(format!("cels/{id}.png"), opts)?;
                let mut buf = Cursor::new(Vec::new());
                c.data.write_to(&mut buf, ImageFormat::Png)?;
                z.write_all(buf.get_ref())?;
            }
            layers.push(json!({"Name":l.name,"Group":false,"Visible":l.visible,"Locked":l.locked,"Reference":l.reference,"Opacity":l.opacity,"Blend":"Normal","Active":index==self.layer,"Cels":cels}));
        }
        z.start_file("sprite.json", SimpleFileOptions::default())?;
        let data = serde_json::to_vec(
            &json!({"Version":1,"Width":self.w,"Height":self.h,"Frames":self.times,"ActiveFrame":self.frame,"Tags":self.tags,"Slices":self.slices,"Layers":layers,"Images":images,"Palette":self.palette.iter().copied().map(hex).collect::<Vec<_>>()}),
        )?;
        ensure!(data.len() <= 4 << 20, "Oversized project");
        z.write_all(&data)?;
        z.finish()?;
        Ok(())
    }
    pub fn save(&self, path: &Path, kind: Format) -> Result<()> {
        let mut tmp = tempfile::NamedTempFile::new_in(path.parent().context("Missing folder")?)?;
        let f = tmp.as_file_mut();
        match kind {
            Format::Project => self.write_project(f)?,
            Format::Png => self
                .composite(self.frame, false)
                .write_to(f, ImageFormat::Png)?,
            Format::Sheet => {
                let mut sheet = RgbaImage::new(self.w * self.times.len() as u32, self.h);
                for i in 0..self.times.len() {
                    imageops::replace(
                        &mut sheet,
                        &self.composite(i, false),
                        i as i64 * self.w as i64,
                        0,
                    )
                }
                sheet.write_to(f, ImageFormat::Png)?;
            }
            Format::Gif => {
                let mut enc = gif::Encoder::new(f, self.w as u16, self.h as u16, &[])?;
                enc.set_repeat(gif::Repeat::Infinite)?;
                for (i, ms) in self.times.iter().enumerate() {
                    let mut img = self.composite(i, false);
                    for c in img.pixels_mut() {
                        if c[3] < 128 { *c = CLEAR } else { c[3] = 255 }
                    }
                    let mut frame =
                        gif::Frame::from_rgba_speed(self.w as u16, self.h as u16, img.as_mut(), 10);
                    frame.delay = ((ms + 5) / 10).max(1) as u16;
                    frame.dispose = gif::DisposalMethod::Background;
                    enc.write_frame(&frame)?;
                }
                enc.into_inner()?;
            }
        }
        tmp.as_file().sync_all()?;
        tmp.persist_noclobber(path).map_err(|e| e.error)?;
        Ok(())
    }
}
