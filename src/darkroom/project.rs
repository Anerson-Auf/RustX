use super::*;
use anyhow::Context;
use image::{ImageDecoder, ImageEncoder, ImageFormat, ImageReader, codecs::png::PngEncoder};
use std::{
    fs::File,
    io::{BufReader, Cursor, Read, Write},
    path::Path,
};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Project,
    Png,
    Jpeg,
    Webp,
}
impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Project => "sxpe",
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Webp => "webp",
        }
    }
}
struct Loader {
    zip: ZipArchive<File>,
    w: u32,
    h: u32,
    remaining: usize,
    count: usize,
}
fn bad() -> &'static str {
    tr!(
        "Invalid ShareX photo project",
        "Некорректный фотопроект ShareX"
    )
}
fn read(zip: &mut ZipArchive<File>, name: &str, max: u64) -> Result<Vec<u8>> {
    let f = zip.by_name(name)?;
    ensure!(f.size() <= max, "Oversized project entry");
    let mut data = Vec::new();
    f.take(max + 1).read_to_end(&mut data)?;
    ensure!(data.len() as u64 <= max, "Oversized project entry");
    Ok(data)
}
fn name(value: &Value) -> Result<&str> {
    value.as_str().context(bad())
}
fn number(v: &Value) -> Result<i32> {
    let n = v.as_i64().unwrap_or(0);
    ensure!(n.abs_diff(0) <= 65536, bad());
    Ok(n as i32)
}
fn opacity(v: &Value) -> Result<f32> {
    let value = v.as_f64().unwrap_or(1.);
    ensure!((0. ..=1.).contains(&value), bad());
    Ok(value as f32)
}
impl Loader {
    fn image(&mut self, path: &Value, gray: bool) -> Result<image::DynamicImage> {
        let data = read(&mut self.zip, name(path)?, 80 << 20)?;
        let mut reader =
            ImageReader::with_format(BufReader::new(Cursor::new(data)), ImageFormat::Png);
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(16384);
        limits.max_image_height = Some(16384);
        limits.max_alloc = Some(96 << 20);
        reader.limits(limits);
        let decoder = reader.into_decoder()?;
        let (w, h) = decoder.dimensions();
        bounds(w, h)?;
        ensure!(
            !gray || (w, h) == (self.w, self.h),
            tr!(
                "Mask size does not match the canvas",
                "Размер маски не совпадает с холстом"
            )
        );
        self.remaining = self
            .remaining
            .checked_sub(w as usize * h as usize * if gray { 1 } else { 4 })
            .context(tr!(
                "Project exceeds the 96 MiB layer limit",
                "Слои проекта превышают 96 МиБ"
            ))?;
        Ok(image::DynamicImage::from_decoder(decoder)?)
    }
    fn mask(&mut self, path: &Value) -> Result<Arc<GrayImage>> {
        Ok(Arc::new(self.image(path, true)?.into_luma8()))
    }
    fn layers(&mut self, values: Value, depth: usize) -> Result<Vec<Layer>> {
        ensure!(
            depth <= 8,
            tr!(
                "Too many nested groups",
                "Слишком большая вложенность групп"
            )
        );
        let Value::Array(values) = values else {
            bail!(bad())
        };
        let mut layers = Vec::new();
        for mut v in values {
            self.count += 1;
            ensure!(self.count <= 64, "Too many layers");
            let layer_name = name(&v["Name"])?;
            ensure!(layer_name.len() <= 4096, bad());
            let title = layer_name.to_owned();
            ensure!(
                [
                    "DropShadow",
                    "Stroke",
                    "OuterGlow",
                    "ColorOverlay",
                    "InnerShadow"
                ]
                .iter()
                .all(|k| v["Style"][k] != true),
                tr!(
                    "Layer styles need rasterizing in ShareX",
                    "Сначала растрируйте стили слоя в ShareX"
                )
            );
            let content = match name(&v["Kind"])? {
                "Raster" => {
                    Content::Raster(Arc::new(self.image(&v["Pixels"], false)?.into_rgba8()))
                }
                "Fill" if v["FillKind"] == "SolidColor" => {
                    Content::Solid(crate::pixels::parse(name(&v["Color"])?).context(bad())?)
                }
                "Adjustment" => Content::Adjustment(
                    Adjustment::read(v["Adjustment"].take())
                        .context(tr!("Unsupported adjustment", "Неподдерживаемая коррекция"))?,
                ),
                "Group" if v["Artboard"].is_null() => {
                    Content::Group(self.layers(v["Children"].take(), depth + 1)?)
                }
                "SmartObject" => {
                    ensure!(
                        v["SmartFilters"]
                            .as_array()
                            .is_none_or(|a| a.iter().all(|f| f["Enabled"] == false)),
                        tr!(
                            "Disable smart filters before opening",
                            "Отключите смарт-фильтры перед открытием"
                        )
                    );
                    let m: [f32; 9] = if v["Transform"].is_null() {
                        [1., 0., 0., 0., 1., 0., 0., 0., 1.]
                    } else {
                        serde_json::from_value(v["Transform"].clone())?
                    };
                    ensure!(
                        m[6..] == [0., 0., 1.]
                            && m.iter().all(|x| x.abs() < 1e6)
                            && (m[0] * m[4] - m[1] * m[3]).abs() > 0.000001,
                        tr!("Unsupported transform", "Неподдерживаемое преобразование")
                    );
                    Content::Smart(
                        Arc::new(self.image(&v["Source"], false)?.into_rgba8()),
                        m[..6].try_into().unwrap(),
                    )
                }
                kind => bail!(tr_format!(
                    "Rasterize {kind} in ShareX first",
                    "Сначала растрируйте {kind} в ShareX"
                )),
            };
            let mut l = Layer::new(title, content);
            l.opacity = opacity(&v["Opacity"])?;
            l.fill = opacity(&v["FillOpacity"])?;
            l.visible = v["Visible"] != false;
            l.clipped = v["Clipped"] == true;
            l.locked = v["LockAll"] == true;
            if !v["BlendMode"].is_null() {
                l.blend = serde_json::from_value(v["BlendMode"].clone()).context(tr!(
                    "Unsupported blend mode",
                    "Неподдерживаемый режим наложения"
                ))?;
            }
            l.offset = (number(&v["OffsetX"])?, number(&v["OffsetY"])?);
            if !v["Mask"].is_null() {
                l.mask = Some(self.mask(&v["Mask"])?);
            }
            l.enabled = v["MaskEnabled"] != false;
            l.extra = Arc::new(v);
            layers.push(l);
        }
        Ok(layers)
    }
}
struct Writer<'a> {
    zip: ZipWriter<&'a mut File>,
    index: usize,
}
impl Writer<'_> {
    fn image(
        &mut self,
        folder: &str,
        data: &[u8],
        w: u32,
        h: u32,
        kind: image::ColorType,
    ) -> Result<Value> {
        let path = format!("{folder}/{:04}.png", self.index);
        self.index += 1;
        self.zip.start_file(
            &path,
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
        )?;
        PngEncoder::new(&mut self.zip).write_image(data, w, h, kind.into())?;
        Ok(json!(path))
    }
    fn mask(&mut self, img: &GrayImage) -> Result<Value> {
        self.image(
            "masks",
            img,
            img.width(),
            img.height(),
            image::ColorType::L8,
        )
    }
    fn layer(&mut self, l: &Layer) -> Result<Value> {
        let mut v = (*l.extra).clone();
        v["Name"] = json!(l.name);
        v["Visible"] = json!(l.visible);
        v["Opacity"] = json!(l.opacity);
        v["FillOpacity"] = json!(l.fill);
        v["BlendMode"] = json!(l.blend);
        v["Clipped"] = json!(l.clipped);
        v["LockAll"] = json!(l.locked);
        v["MaskEnabled"] = json!(l.enabled);
        v["Mask"] = if let Some(mask) = &l.mask {
            self.mask(mask)?
        } else {
            Value::Null
        };
        match &l.content {
            Content::Raster(img) => {
                v["Kind"] = json!("Raster");
                v["Pixels"] = self.image(
                    "layers",
                    img,
                    img.width(),
                    img.height(),
                    image::ColorType::Rgba8,
                )?;
                v["OffsetX"] = json!(l.offset.0);
                v["OffsetY"] = json!(l.offset.1);
            }
            Content::Smart(img, m) => {
                v["Kind"] = json!("SmartObject");
                if let Some(obj) = v.as_object_mut() {
                    obj.remove("Pixels");
                    obj.remove("OffsetX");
                    obj.remove("OffsetY");
                }
                v["Source"] = self.image(
                    "sources",
                    img,
                    img.width(),
                    img.height(),
                    image::ColorType::Rgba8,
                )?;
                v["Transform"] = json!([m[0], m[1], m[2], m[3], m[4], m[5], 0, 0, 1]);
            }
            Content::Group(ls) => {
                v["Kind"] = json!("Group");
                v["Children"] =
                    Value::Array(ls.iter().map(|l| self.layer(l)).collect::<Result<_>>()?);
            }
            Content::Solid(c) => {
                v["Kind"] = json!("Fill");
                v["FillKind"] = json!("SolidColor");
                v["Color"] = json!(format!("#{:08X}", u32::from_be_bytes(c.0)));
            }
            Content::Adjustment(a) => {
                v["Kind"] = json!("Adjustment");
                v["Adjustment"] = a.write();
            }
        }
        Ok(v)
    }
}
impl Photo {
    pub fn open(path: &Path) -> Result<Self> {
        if !path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("sxpe"))
        {
            return Self::from_image(crate::utilities::read_oriented(path)?);
        }
        let f = File::open(path)?;
        ensure!(f.metadata()?.len() <= 128 << 20, "Oversized photo project");
        let mut zip = ZipArchive::new(f)?;
        ensure!(zip.len() <= 256, "Too many entries");
        let mut v: Value = serde_json::from_slice(&read(&mut zip, "document.json", 4 << 20)?)?;
        ensure!(
            v["Version"] == 1,
            tr!("Expected .sxpe version 1", "Нужен файл .sxpe версии 1")
        );
        let w = number(&v["Width"])? as u32;
        let h = number(&v["Height"])? as u32;
        bounds(w, h)?;
        let mut loader = Loader {
            zip,
            w,
            h,
            remaining: LIMIT,
            count: 0,
        };
        let layers = loader.layers(v["Layers"].take(), 0)?;
        ensure!(!layers.is_empty(), bad());
        let index = number(&v["ActiveLayerIndex"])? as usize;
        let mut cursor = 0;
        let active = layers
            .iter()
            .position(|l| {
                cursor += l.count();
                cursor > index
            })
            .unwrap_or(layers.len() - 1);
        let mut channels = Vec::new();
        if !v["Selection"].is_null() {
            channels.push(loader.mask(&v["Selection"])?);
        }
        if let Some(cs) = v["Channels"].as_array() {
            ensure!(cs.len() <= 64, "Too many channels");
            for c in cs {
                channels.push(loader.mask(&c["File"])?)
            }
        }
        Ok(Self {
            w,
            h,
            layers,
            active,
            extra: Arc::new(v),
            channels,
        })
    }
    pub fn save(&self, path: &Path, kind: Format) -> Result<()> {
        if kind != Format::Project {
            crate::media::save_as(self.flatten(), path.to_owned(), 94)?;
            return Ok(());
        }
        let mut tmp = tempfile::NamedTempFile::new_in(path.parent().context(bad())?)?;
        {
            let mut writer = Writer {
                zip: ZipWriter::new(tmp.as_file_mut()),
                index: 0,
            };
            let mut v = (*self.extra).clone();
            v["Version"] = json!(1);
            v["Application"] = json!("RustX");
            v["Width"] = json!(self.w);
            v["Height"] = json!(self.h);
            v["ActiveLayerIndex"] = json!(
                self.layers[..self.active]
                    .iter()
                    .map(Layer::count)
                    .sum::<usize>()
            );
            v["Layers"] = Value::Array(
                self.layers
                    .iter()
                    .map(|l| writer.layer(l))
                    .collect::<Result<_>>()?,
            );
            let mut masks = self.channels.iter();
            if !v["Selection"].is_null() {
                v["Selection"] = writer.mask(masks.next().context(bad())?)?
            }
            if let Some(cs) = v.get_mut("Channels").and_then(Value::as_array_mut) {
                for c in cs {
                    c["File"] = writer.mask(masks.next().context(bad())?)?
                }
            }
            let bytes = serde_json::to_vec(&v)?;
            ensure!(bytes.len() <= 4 << 20, "Project metadata too large");
            writer
                .zip
                .start_file("document.json", SimpleFileOptions::default())?;
            writer.zip.write_all(&bytes)?;
            writer.zip.finish()?;
        }
        tmp.as_file().sync_all()?;
        tmp.persist_noclobber(path).context(tr!(
            "Choose an unused file name",
            "Укажите свободное имя файла"
        ))?;
        Ok(())
    }
    pub fn add_file(&mut self, path: &Path) -> Result<()> {
        let img = crate::utilities::read_oriented(path)?;
        let name = path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .chars()
            .take(128)
            .collect::<String>();
        let offset = (
            (self.w as i32 - img.width() as i32) / 2,
            (self.h as i32 - img.height() as i32) / 2,
        );
        let mut layer = Layer::raster(name, img);
        layer.offset = offset;
        self.insert(layer)
    }
    pub fn preset(&mut self, path: &Path) -> Result<()> {
        let l = self.current();
        l.writable()?;
        let Content::Raster(data) = &l.content else {
            bail!(tr!("Choose a pixel layer", "Выберите пиксельный слой"))
        };
        let effects = crate::effects::load(path)?;
        let mut chain = crate::effects::Chain::new(data.dimensions());
        for effect in effects {
            chain.append(&[effect])?;
            let (w, h) = chain.size();
            bounds(w, h)?;
            self.budget((w as usize * h as usize * 4).saturating_sub(data.len()))?;
        }
        let img = chain.apply((**data).clone());
        self.edit().content = Content::Raster(Arc::new(img));
        Ok(())
    }
}
