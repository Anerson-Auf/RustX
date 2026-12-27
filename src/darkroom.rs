//! Layered photographs. Layer offsets and masks use document coordinates.
mod color;
mod project;
mod render;
use crate::pixels::{Area, CLEAR, Color, Pos};
use anyhow::{Result, bail, ensure};
pub use color::{Adjustment, Blend, Setting};
use image::{GrayImage, Luma, Pixel, RgbaImage, imageops};
pub use project::Format;
use serde_json::{Value, json};
use std::sync::Arc;
pub const MAX_PIXELS: usize = 16_000_000;
const LIMIT: usize = 96 << 20;

#[derive(Clone)]
pub enum Content {
    Raster(Arc<RgbaImage>),
    Solid(Color),
    Adjustment(Adjustment),
    Group(Vec<Layer>),
    Smart(Arc<RgbaImage>, [f32; 6]),
}
#[derive(Clone)]
pub struct Layer {
    pub name: String,
    pub content: Content,
    pub visible: bool,
    pub opacity: f32,
    pub blend: Blend,
    pub clipped: bool,
    pub locked: bool,
    pub offset: Pos,
    pub mask: Option<Arc<GrayImage>>,
    pub enabled: bool,
    fill: f32,
    extra: Arc<Value>,
}
#[derive(Clone)]
pub struct Photo {
    pub w: u32,
    pub h: u32,
    pub layers: Vec<Layer>,
    pub active: usize,
    extra: Arc<Value>,
    channels: Vec<Arc<GrayImage>>,
}
fn bounds(w: u32, h: u32) -> Result<()> {
    ensure!(
        w > 0 && h > 0 && w <= 16384 && h <= 16384 && w as usize * h as usize <= MAX_PIXELS,
        tr!(
            "Choose an image up to 16 MP",
            "Выберите изображение до 16 Мп"
        )
    );
    Ok(())
}
impl Layer {
    pub fn new(name: impl Into<String>, content: Content) -> Self {
        Self {
            name: name.into(),
            content,
            visible: true,
            opacity: 1.,
            blend: Blend::Normal,
            clipped: false,
            locked: false,
            offset: (0, 0),
            mask: None,
            enabled: true,
            fill: 1.,
            extra: Arc::new(json!({})),
        }
    }
    pub fn raster(name: impl Into<String>, img: RgbaImage) -> Self {
        Self::new(name, Content::Raster(Arc::new(img)))
    }
    pub fn kind(&self) -> &'static str {
        match &self.content {
            Content::Raster(_) => tr!("Pixels", "Пиксели"),
            Content::Solid(_) => tr!("Color", "Цвет"),
            Content::Adjustment(a) => a.label(),
            Content::Group(_) => tr!("Group", "Группа"),
            Content::Smart(..) => tr!("Smart object", "Смарт-объект"),
        }
    }
    fn flag(&self, key: &str) -> bool {
        self.extra[key] == true
    }
    fn link(&self) -> i64 {
        self.extra["LinkId"].as_i64().unwrap_or(0)
    }
    fn writable(&self) -> Result<()> {
        ensure!(
            !self.locked && !self.flag("LockPixels") && self.visible,
            tr!(
                "Show and unlock the layer first",
                "Сначала покажите и разблокируйте слой"
            )
        );
        Ok(())
    }
    fn depth(&self) -> usize {
        match &self.content {
            Content::Group(layers) => 1 + layers.iter().map(Self::depth).max().unwrap_or(0),
            _ => 0,
        }
    }
    fn count(&self) -> usize {
        1 + match &self.content {
            Content::Group(layers) => layers.iter().map(Self::count).sum(),
            _ => 0,
        }
    }
    fn bytes(&self) -> usize {
        self.mask.as_ref().map_or(0, |m| m.len())
            + match &self.content {
                Content::Raster(img) | Content::Smart(img, _) => img.len(),
                Content::Group(children) => children.iter().map(Self::bytes).sum(),
                _ => 0,
            }
    }
    fn check_move(&self) -> Result<()> {
        ensure!(
            !self.locked && !self.flag("LockPosition") && !self.flag("Background"),
            tr!("Position locked", "Положение заблокировано")
        );
        if let Content::Group(layers) = &self.content {
            for l in layers {
                l.check_move()?
            }
        }
        Ok(())
    }
    fn translate(&mut self, dx: i32, dy: i32) {
        match &mut self.content {
            Content::Raster(_) => {
                self.offset = (
                    (self.offset.0 + dx).clamp(-65536, 65536),
                    (self.offset.1 + dy).clamp(-65536, 65536),
                )
            }
            Content::Smart(_, m) => {
                m[2] += dx as f32;
                m[5] += dy as f32
            }
            Content::Group(layers) => {
                for l in layers {
                    l.translate(dx, dy)
                }
            }
            _ => {}
        }
    }
    fn trim_mask(&mut self, r: Area) {
        if let Some(mask) = &mut self.mask {
            *mask = Arc::new(imageops::crop_imm(&**mask, r.x, r.y, r.w, r.h).to_image())
        }
        if let Content::Group(ls) = &mut self.content {
            for l in ls {
                l.trim_mask(r)
            }
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Pan,
    Move,
    Select,
    Brush,
    Erase,
    Hide,
    Reveal,
    Pick,
}
impl Tool {
    pub fn mask(self) -> bool {
        matches!(self, Self::Hide | Self::Reveal)
    }
}
pub struct Stroke {
    pub tool: Tool,
    pub points: Vec<Pos>,
    pub color: Color,
    pub radius: i32,
    pub flow: u8,
    pub soft: bool,
    pub selection: Option<Area>,
}
impl Photo {
    pub fn new(w: u32, h: u32) -> Result<Self> {
        bounds(w, h)?;
        Self::from_image(RgbaImage::new(w, h))
    }
    pub fn from_image(img: RgbaImage) -> Result<Self> {
        let (w, h) = img.dimensions();
        bounds(w, h)?;
        Ok(Self {
            w,
            h,
            layers: vec![Layer::raster(tr!("Image", "Изображение"), img)],
            active: 0,
            extra: Arc::new(json!({"Resolution":96.0})),
            channels: Vec::new(),
        })
    }
    pub fn current(&self) -> &Layer {
        &self.layers[self.active]
    }
    pub fn edit(&mut self) -> &mut Layer {
        &mut self.layers[self.active]
    }
    pub fn size(&self) -> [f32; 2] {
        [self.w as f32, self.h as f32]
    }
    fn pixels(&self) -> usize {
        self.w as usize * self.h as usize
    }
    fn bytes(&self) -> usize {
        self.layers.iter().map(Layer::bytes).sum::<usize>() + self.channels.len() * self.pixels()
    }
    fn budget(&self, add: usize) -> Result<()> {
        ensure!(
            self.bytes() + add <= LIMIT,
            tr!(
                "Layer storage limit is 96 MiB",
                "Слои занимают больше 96 МиБ"
            )
        );
        Ok(())
    }
    fn count(&self) -> usize {
        self.layers.iter().map(Layer::count).sum()
    }
    fn check_layers(&self, n: usize) -> Result<()> {
        ensure!(
            self.count() + n <= 64,
            tr!("Up to 64 layers", "Не больше 64 слоёв")
        );
        Ok(())
    }
    pub fn insert(&mut self, l: Layer) -> Result<()> {
        if let Content::Raster(data) = &l.content {
            bounds(data.width(), data.height())?;
        }
        self.budget(l.bytes())?;
        self.check_layers(l.count())?;
        self.active += 1;
        self.layers.insert(self.active, l);
        Ok(())
    }
    pub fn blank(&mut self) -> Result<()> {
        self.budget(4 * self.pixels())?;
        self.check_layers(1)?;
        let name = tr_format!("Layer {}", "Слой {}", self.layers.len() + 1);
        self.insert(Layer::raster(name, RgbaImage::new(self.w, self.h)))
    }
    pub fn remove(&mut self) -> Result<()> {
        ensure!(
            self.layers.len() > 1 && !self.current().locked,
            tr!(
                "Keep one layer and unlock before deleting",
                "Оставьте один слой и снимите блокировку"
            )
        );
        self.layers.remove(self.active);
        self.active = self.active.min(self.layers.len() - 1);
        self.layers[0].clipped = false;
        Ok(())
    }
    pub fn reorder(&mut self, up: bool) -> Result<()> {
        let i = self.active;
        let j = if up { i + 1 } else { i.wrapping_sub(1) };
        ensure!(
            j < self.layers.len(),
            tr!("Already at the edge", "Дальше переместить нельзя")
        );
        ensure!(
            (j != 0 || !self.layers[i].clipped) && (i != 0 || !self.layers[j].clipped),
            tr!(
                "Release the clipping mask first",
                "Сначала отключите обтравку"
            )
        );
        self.layers.swap(i, j);
        self.active = j;
        Ok(())
    }
    pub fn group(&mut self) -> Result<()> {
        let i = self.active;
        if let Content::Group(children) = &self.current().content {
            let l = self.current();
            ensure!(
                l.visible
                    && l.blend == Blend::PassThrough
                    && l.opacity == 1.
                    && l.fill == 1.
                    && !l.clipped
                    && l.mask.is_none()
                    && !l.locked
                    && !children.is_empty(),
                tr!(
                    "Ungroup needs an unlocked, visible Pass Through group without a mask",
                    "Для разгруппировки нужна видимая группа без маски и блокировки в режиме «Сквозной»"
                )
            );
            let children = children.clone();
            self.active += children.len() - 1;
            self.layers.splice(i..=i, children);
        } else {
            self.check_layers(1)?;
            ensure!(
                i > 0
                    && !self.layers[i - 1].clipped
                    && !self.layers.get(i + 1).is_some_and(|l| l.clipped),
                tr!(
                    "Select two adjacent layers without breaking clipping",
                    "Выберите два соседних слоя, сохранив обтравку"
                )
            );
            ensure!(
                self.layers[i].depth().max(self.layers[i - 1].depth()) < 8,
                tr!(
                    "Up to eight levels of groups",
                    "Максимум восемь уровней групп"
                )
            );
            let mut group = Layer::new(
                tr!("Group", "Группа"),
                Content::Group(self.layers.drain(i - 1..=i).collect()),
            );
            group.blend = Blend::PassThrough;
            self.active -= 1;
            self.layers.insert(self.active, group)
        }
        Ok(())
    }
    pub fn shift(&mut self, dx: i32, dy: i32) -> Result<()> {
        let link = self.current().link();
        let i = self.active;
        ensure!(
            matches!(
                self.current().content,
                Content::Group(_) | Content::Raster(_) | Content::Smart(..)
            ),
            tr!(
                "Select an image or group",
                "Выберите изображение или группу"
            )
        );
        for (n, l) in self.layers.iter().enumerate() {
            if n == i || link != 0 && link == l.link() {
                l.check_move()?
            }
        }
        for (n, l) in self.layers.iter_mut().enumerate() {
            if n == i || link != 0 && link == l.link() {
                l.translate(dx, dy)
            }
        }
        Ok(())
    }
    pub fn crop(&mut self, a: Area) -> Result<()> {
        ensure!(
            self.channels.is_empty()
                && self.extra["WorkPath"].is_null()
                && ["Guides", "Notes", "Counts", "Samplers", "Slices", "Paths"]
                    .iter()
                    .all(|k| self.extra[k].as_array().is_none_or(Vec::is_empty)),
            tr!(
                "Remove guides, paths and saved selections before cropping",
                "Перед обрезкой удалите направляющие, контуры и сохранённые выделения"
            )
        );
        for l in &mut self.layers {
            l.translate(-(a.x as i32), -(a.y as i32));
            l.trim_mask(a)
        }
        self.w = a.w;
        self.h = a.h;
        Ok(())
    }
    pub fn mask(&mut self, a: Option<Area>) -> Result<()> {
        self.current().writable()?;
        if self.current().mask.is_none() {
            self.budget(self.pixels())?
        }
        let mut img =
            GrayImage::from_pixel(self.w, self.h, Luma([if a.is_some() { 0 } else { 255 }]));
        if let Some(a) = a {
            for y in a.y..a.y + a.h {
                for x in a.x..a.x + a.w {
                    img[(x, y)] = Luma([255])
                }
            }
        }
        self.edit().enabled = true;
        self.edit().mask = Some(Arc::new(img));
        Ok(())
    }
    pub fn invert_mask(&mut self) -> Result<()> {
        self.current().writable()?;
        if self.current().mask.is_none() {
            self.mask(None)?
        }
        if let Some(m) = &mut self.edit().mask {
            imageops::invert(Arc::make_mut(m))
        }
        Ok(())
    }
    pub fn paint(&mut self, s: &Stroke) -> Result<()> {
        self.current().writable()?;
        if s.tool.mask() {
            if self.current().mask.is_none() {
                self.mask(None)?
            }
            self.edit().enabled = true;
        }
        let area = s.selection.unwrap_or(Area {
            x: 0,
            y: 0,
            w: self.w,
            h: self.h,
        });
        let layer = self.edit();
        let lock = layer.flag("LockTransparency") || layer.flag("Background");
        if !s.tool.mask() && !matches!(layer.content, Content::Raster(_)) {
            bail!(tr!(
                "Use a pixel layer or paint a mask",
                "Выберите пиксельный слой или рисуйте по маске"
            ))
        }
        let mut mask = if s.tool.mask() {
            layer.mask.as_mut().map(Arc::make_mut)
        } else {
            None
        };
        let mut pixels = match &mut layer.content {
            Content::Raster(img) if !s.tool.mask() => Some(Arc::make_mut(img)),
            _ => None,
        };
        let mut brush = |cx: i32, cy: i32| {
            let r = s.radius;
            let x0 = (cx - r).max(area.x as i32);
            let x1 = (cx + r).min((area.x + area.w) as i32 - 1);
            let y0 = (cy - r).max(area.y as i32);
            let y1 = (cy + r).min((area.y + area.h) as i32 - 1);
            for y in y0..=y1 {
                for x in x0..=x1 {
                    let d = (x - cx) * (x - cx) + (y - cy) * (y - cy);
                    if d >= r * r {
                        continue;
                    }
                    let amount = s.flow as f32 / 255.
                        * if s.soft {
                            1. - (d as f32 / (r * r) as f32).sqrt()
                        } else {
                            1.
                        };
                    if let Some(m) = mask.as_deref_mut() {
                        let v = &mut m[(x as u32, y as u32)][0];
                        *v = (*v as f32 * (1. - amount)
                            + if s.tool == Tool::Reveal {
                                255. * amount
                            } else {
                                0.
                            })
                        .round() as u8;
                    } else if let Some(data) = pixels.as_deref_mut() {
                        let pos = ((x - layer.offset.0) as u32, (y - layer.offset.1) as u32);
                        if pos.0 >= data.width() || pos.1 >= data.height() {
                            continue;
                        }
                        let dest = &mut data[pos];
                        let a = dest[3];
                        if s.tool == Tool::Erase {
                            if !lock {
                                dest[3] = (a as f32 * (1. - amount)).round() as u8;
                                if dest[3] == 0 {
                                    *dest = CLEAR
                                }
                            }
                        } else if !lock || a > 0 {
                            let mut c = s.color;
                            c[3] = (c[3] as f32 * amount) as u8;
                            dest.blend(&c);
                            if lock {
                                dest[3] = a
                            }
                        }
                    }
                }
            }
        };
        if let Some(&(x, y)) = s.points.first() {
            brush(x, y)
        }
        for p in s.points.windows(2) {
            let (x, y) = p[0];
            let (dx, dy) = (p[1].0 - x, p[1].1 - y);
            let n = (dx.abs().max(dy.abs()) / (s.radius / 4).max(1)).max(1);
            for i in 1..=n {
                brush(x + dx * i / n, y + dy * i / n)
            }
        }
        Ok(())
    }
    pub fn scale_layer(&mut self, ratio: Option<f32>) -> Result<()> {
        let l = self.current();
        l.check_move()?;
        let (source, mut m) = match &l.content {
            Content::Raster(data) => (
                data.clone(),
                [1., 0., l.offset.0 as f32, 0., 1., l.offset.1 as f32],
            ),
            Content::Smart(data, m) => (data.clone(), *m),
            _ => bail!(tr!("Choose an image layer", "Выберите слой с изображением")),
        };
        let (w, h) = (source.width() as f32, source.height() as f32);
        let width = (m[0] * w).abs() + (m[1] * h).abs();
        let height = (m[3] * w).abs() + (m[4] * h).abs();
        let factor = ratio.unwrap_or_else(|| (self.w as f32 / width).min(self.h as f32 / height));
        ensure!(
            (width.min(height) * factor) >= 0.5 && width.max(height) * factor <= 65536.,
            tr!("Scale limit reached", "Достигнут предел масштаба")
        );
        let (x, y) = if ratio.is_none() {
            (self.w as f32 / 2., self.h as f32 / 2.)
        } else {
            (
                m[2] + (m[0] * w + m[1] * h) / 2.,
                m[5] + (m[3] * w + m[4] * h) / 2.,
            )
        };
        for i in [0, 1, 3, 4] {
            m[i] *= factor
        }
        m[2] = x - (m[0] * w + m[1] * h) / 2.;
        m[5] = y - (m[3] * w + m[4] * h) / 2.;
        ensure!(
            m.iter().all(|n| n.abs() < 1e6) && (m[0] * m[4] - m[1] * m[3]).abs() > 0.000001,
            tr!("Scale limit reached", "Достигнут предел масштаба")
        );
        let l = self.edit();
        l.offset = (0, 0);
        l.content = Content::Smart(source, m);
        Ok(())
    }
    pub fn rasterize(&mut self) -> Result<()> {
        self.current().writable()?;
        ensure!(
            matches!(
                self.current().content,
                Content::Smart(..) | Content::Solid(_)
            ),
            tr!(
                "Select a smart object or solid fill",
                "Выберите смарт-объект или заливку"
            )
        );
        let l = self.current();
        let existing = if let Content::Smart(data, _) = &l.content {
            data.len()
        } else {
            0
        };
        self.budget((self.pixels() * 4).saturating_sub(existing))?;
        let mut source = self.clone();
        let top = source.edit();
        top.blend = Blend::Normal;
        top.opacity = 1.;
        top.fill = 1.;
        top.mask = None;
        let pixels = source.render(source.area(), source.w, source.h, true);
        let l = self.edit();
        l.content = Content::Raster(Arc::new(pixels));
        l.offset = (0, 0);
        let extra = Arc::make_mut(&mut l.extra);
        if let Some(obj) = extra.as_object_mut() {
            for k in ["Source", "Transform", "SmartFilters", "Color", "FillKind"] {
                obj.remove(k);
            }
        }
        Ok(())
    }
    pub fn transform(&mut self, op: Transform) -> Result<()> {
        self.current().writable()?;
        let l = self.edit();
        let Content::Raster(data) = &mut l.content else {
            bail!(tr!("Select a pixel layer", "Выберите пиксельный слой"))
        };
        let img = &**data;
        let next = match op {
            Transform::Rotate => imageops::rotate90(img),
            Transform::Flip => imageops::flip_horizontal(img),
            Transform::FlipY => imageops::flip_vertical(img),
            Transform::Blur => imageops::blur(img, 3.0),
            Transform::Sharp => imageops::unsharpen(img, 1.8, 3),
            Transform::BoxBlur => RgbaImage::from_fn(img.width(), img.height(), |x, y| {
                let mut c = [0u32; 4];
                let mut n = 0;
                for row in y.saturating_sub(1)..=(y + 1).min(img.height() - 1) {
                    for col in x.saturating_sub(1)..=(x + 1).min(img.width() - 1) {
                        let rgba = img[(col, row)];
                        let a = u32::from(rgba[3]);
                        for i in 0..3 {
                            c[i] += u32::from(rgba[i]) * a
                        }
                        c[3] += a;
                        n += 1;
                    }
                }
                if c[3] == 0 {
                    return CLEAR;
                }
                image::Rgba([
                    (c[0] / c[3]) as u8,
                    (c[1] / c[3]) as u8,
                    (c[2] / c[3]) as u8,
                    (c[3] / n) as u8,
                ])
            }),
        };
        *data = Arc::new(next);
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transform {
    Rotate,
    Flip,
    FlipY,
    Blur,
    Sharp,
    BoxBlur,
}

#[derive(Default)]
pub struct History {
    past: Vec<Photo>,
    future: Vec<Photo>,
    base: usize,
    saved: Option<usize>,
}
impl History {
    pub fn save(&mut self) {
        self.saved = Some(self.base + self.past.len())
    }
    pub fn dirty(&self) -> bool {
        self.saved != Some(self.base + self.past.len())
    }
    pub fn push(&mut self, before: Photo) {
        if self.saved.is_some_and(|s| s > self.base + self.past.len()) {
            self.saved = None
        }
        self.future.clear();
        self.past.push(before);
        let mut bytes = 0;
        let mut seen = std::collections::HashSet::new();
        let mut retain = 0;
        for d in self.past.iter().rev().take(48) {
            for l in &d.layers {
                if let Some(m) = &l.mask
                    && seen.insert(m.as_ptr())
                {
                    bytes += m.len()
                }
                match &l.content {
                    Content::Raster(p) | Content::Smart(p, _) => {
                        if seen.insert(p.as_ptr()) {
                            bytes += p.len()
                        }
                    }
                    Content::Group(_) => bytes += l.bytes(),
                    _ => {}
                }
            }
            if retain > 0 && bytes > 64 << 20 {
                break;
            }
            retain += 1;
        }
        let drop = self.past.len() - retain;
        self.base += drop;
        self.past.drain(..drop);
    }
    pub fn step(&mut self, d: &mut Photo, redo: bool) -> bool {
        let (from, to) = if redo {
            (&mut self.future, &mut self.past)
        } else {
            (&mut self.past, &mut self.future)
        };
        let Some(next) = from.pop() else { return false };
        to.push(std::mem::replace(d, next));
        true
    }
}

#[cfg(test)]
mod tests;
