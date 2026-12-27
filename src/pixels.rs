//! Pixel art documents. A stroke copies only the cel it touches.
mod file;
use anyhow::{Result, ensure};
pub use file::Format;
use image::{Pixel, Rgba, RgbaImage, imageops};
use std::sync::Arc;

pub type Color = Rgba<u8>;
pub type Pos = (i32, i32);
pub const CLEAR: Color = Rgba([0; 4]);
pub const PALETTE: [u32; 24] = [
    0x151623, 0x35384c, 0x62677c, 0x9ca5b5, 0xd4d8de, 0xffffff, 0x6f2947, 0xba3b56, 0xff695b,
    0xff994a, 0xffcb65, 0xffebad, 0x164044, 0x207064, 0x36af80, 0x89e389, 0x5ed9d0, 0xadebf5,
    0x1e3057, 0x36539b, 0x579cf4, 0x6751ac, 0xad83e6, 0xffabce,
];
pub fn hex(c: Color) -> String {
    let [r, g, b, a] = c.0;
    let mut s = format!("{r:02X}{g:02X}{b:02X}");
    if a != 255 {
        s.push_str(&format!("{a:02X}"))
    }
    s
}
pub fn parse(s: &str) -> Option<Color> {
    let s = s.trim().trim_start_matches('#');
    if !s.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let n = u32::from_str_radix(s, 16).ok()?;
    Some(Rgba(match s.len() {
        3 => [
            (n >> 8) as u8 * 17,
            ((n >> 4) & 15) as u8 * 17,
            (n & 15) as u8 * 17,
            255,
        ],
        6 => ((n << 8) | 255).to_be_bytes(),
        8 => n.to_be_bytes(),
        _ => return None,
    }))
}
fn limit(w: u32, h: u32, frames: usize, layers: usize) -> Result<()> {
    ensure!(
        (1..=1024).contains(&w)
            && (1..=1024).contains(&h)
            && (1..=512).contains(&frames)
            && (1..=64).contains(&layers)
            && (w * h) as usize * frames * layers <= 8_388_608,
        tr!(
            "Limit: 1024 × 1024, 512 frames, 64 layers, 8 MP total",
            "Пределы: 1024 × 1024, 512 кадров, 64 слоя, всего 8 Мп"
        )
    );
    Ok(())
}
#[derive(Clone)]
struct Cel {
    data: Arc<RgbaImage>,
    opacity: u8,
}
impl Cel {
    fn new(img: RgbaImage) -> Self {
        Self {
            data: Arc::new(img),
            opacity: 255,
        }
    }
}
#[derive(Clone)]
pub struct Layer {
    pub name: String,
    pub visible: bool,
    pub locked: bool,
    pub reference: bool,
    pub opacity: u8,
    cels: Vec<Cel>,
}
impl Layer {
    fn new(id: usize, cels: Vec<Cel>) -> Self {
        Self {
            name: tr_format!("Layer {id}", "Слой {id}"),
            visible: true,
            locked: false,
            reference: false,
            opacity: 255,
            cels,
        }
    }
}
#[derive(Clone)]
pub struct Sprite {
    pub w: u32,
    pub h: u32,
    pub layers: Vec<Layer>,
    pub layer: usize,
    pub times: Vec<u32>,
    pub frame: usize,
    pub palette: Vec<Color>,
    tags: Arc<Vec<serde_json::Value>>,
    slices: Arc<Vec<serde_json::Value>>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}
impl Area {
    pub fn between(a: Pos, b: Pos) -> Self {
        Self {
            x: a.0.min(b.0) as u32,
            y: a.1.min(b.1) as u32,
            w: a.0.abs_diff(b.0) + 1,
            h: a.1.abs_diff(b.1) + 1,
        }
    }
    fn inside(self, (x, y): Pos) -> bool {
        (self.x..self.x + self.w).contains(&(x as u32))
            && (self.y..self.y + self.h).contains(&(y as u32))
    }
    fn copy(self, img: &RgbaImage) -> RgbaImage {
        imageops::crop_imm(img, self.x, self.y, self.w, self.h).to_image()
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Pen,
    Erase,
    Fill,
    Pick,
    Line,
    Rect,
    Oval,
    Select,
    Move,
    Pan,
}
#[derive(Clone, Copy)]
pub struct Stroke {
    pub tool: Tool,
    pub color: Color,
    pub size: i32,
    pub mirror: u8,
    pub solid: bool,
    pub region: Area,
}

impl Sprite {
    pub fn new(w: u32, h: u32) -> Result<Self> {
        limit(w, h, 1, 1)?;
        Ok(Self {
            w,
            h,
            layers: vec![Layer::new(1, vec![Cel::new(RgbaImage::new(w, h))])],
            layer: 0,
            frame: 0,
            times: vec![100],
            palette: PALETTE
                .map(|n| Rgba(((n << 8) | 255).to_be_bytes()))
                .to_vec(),
            tags: Arc::default(),
            slices: Arc::default(),
        })
    }
    pub fn area(&self) -> Area {
        Area {
            x: 0,
            y: 0,
            w: self.w,
            h: self.h,
        }
    }
    pub fn clamp(&self, p: Pos) -> Pos {
        (
            p.0.clamp(0, self.w as i32 - 1),
            p.1.clamp(0, self.h as i32 - 1),
        )
    }
    pub fn current(&self) -> &Layer {
        &self.layers[self.layer]
    }
    pub fn editable(&self) -> bool {
        self.current().visible && !self.current().locked
    }
    fn data(&mut self) -> &mut RgbaImage {
        Arc::make_mut(&mut self.layers[self.layer].cels[self.frame].data)
    }
    pub fn composite(&self, i: usize, refs: bool) -> RgbaImage {
        let mut img = RgbaImage::new(self.w, self.h);
        for l in self
            .layers
            .iter()
            .filter(|l| l.visible && (refs || !l.reference))
        {
            let c = &l.cels[i];
            let alpha = (u32::from(l.opacity) * u32::from(c.opacity) + 127) / 255;
            for (dest, src) in img.pixels_mut().zip(c.data.pixels()) {
                if src[3] == 0 {
                    continue;
                }
                let mut pixel = *src;
                pixel[3] = ((u32::from(pixel[3]) * alpha + 127) / 255) as u8;
                if dest[3] == 0 || pixel[3] == 255 {
                    *dest = pixel
                } else {
                    dest.blend(&pixel)
                }
            }
        }
        img
    }
    pub fn add_frame(&mut self, copy: bool) -> Result<()> {
        self.change_timeline()?;
        limit(self.w, self.h, self.times.len() + 1, self.layers.len())?;
        let blank = Cel::new(RgbaImage::new(self.w, self.h));
        for l in &mut self.layers {
            l.cels.insert(
                self.frame + 1,
                if copy {
                    l.cels[self.frame].clone()
                } else {
                    blank.clone()
                },
            )
        }
        self.times.insert(self.frame + 1, self.times[self.frame]);
        self.frame += 1;
        Ok(())
    }
    fn change_timeline(&self) -> Result<()> {
        ensure!(
            self.tags.is_empty(),
            tr!(
                "Frame order is fixed for tagged animations",
                "Для анимаций с метками порядок кадров защищён"
            )
        );
        Ok(())
    }
    pub fn remove_frame(&mut self) -> Result<()> {
        self.change_timeline()?;
        ensure!(
            self.times.len() > 1,
            tr!("Keep one frame", "Нужен хотя бы один кадр")
        );
        self.times.remove(self.frame);
        for l in &mut self.layers {
            l.cels.remove(self.frame);
        }
        self.frame = self.frame.min(self.times.len() - 1);
        Ok(())
    }
    pub fn add_layer(&mut self, copy: bool) -> Result<()> {
        limit(self.w, self.h, self.times.len(), self.layers.len() + 1)?;
        let layer = if copy {
            let mut layer = self.current().clone();
            if layer.name.len() <= 4094 {
                layer.name.push_str(" +");
            }
            layer
        } else {
            Layer::new(
                self.layers.len() + 1,
                vec![Cel::new(RgbaImage::new(self.w, self.h)); self.times.len()],
            )
        };
        self.layer += 1;
        self.layers.insert(self.layer, layer);
        Ok(())
    }
    pub fn remove_layer(&mut self) -> Result<()> {
        ensure!(
            self.layers.len() > 1 && !self.current().locked,
            tr!(
                "Cannot remove the last or a locked layer",
                "Нельзя удалить последний или заблокированный слой"
            )
        );
        self.layers.remove(self.layer);
        self.layer = self.layer.min(self.layers.len() - 1);
        Ok(())
    }
    fn geometry_edit(&self) -> Result<()> {
        ensure!(
            self.slices.is_empty() && !self.layers.iter().any(|l| l.locked),
            tr!(
                "Unlock layers and use a project without slices",
                "Разблокируйте слои и выберите проект без срезов"
            )
        );
        Ok(())
    }
    pub fn rotate(&mut self) -> Result<()> {
        self.geometry_edit()?;
        for l in &mut self.layers {
            for c in &mut l.cels {
                c.data = Arc::new(imageops::rotate90(&*c.data))
            }
        }
        std::mem::swap(&mut self.w, &mut self.h);
        Ok(())
    }
    pub fn crop(&mut self, a: Area) -> Result<()> {
        self.geometry_edit()?;
        for l in &mut self.layers {
            for c in &mut l.cels {
                c.data = Arc::new(a.copy(&c.data))
            }
        }
        self.w = a.w;
        self.h = a.h;
        Ok(())
    }
    pub fn copy(&self, a: Area) -> RgbaImage {
        a.copy(&self.current().cels[self.frame].data)
    }
    pub fn clear(&mut self, a: Area) {
        let img = self.data();
        for y in a.y..a.y + a.h {
            for x in a.x..a.x + a.w {
                img[(x, y)] = CLEAR;
            }
        }
    }
    pub fn paste(&mut self, p: Pos, patch: &RgbaImage) {
        imageops::overlay(self.data(), patch, p.0.into(), p.1.into());
    }
    pub fn translate(&mut self, a: Area, dx: i32, dy: i32) -> Area {
        let x = (a.x as i32 + dx).clamp(0, (self.w - a.w) as i32);
        let y = (a.y as i32 + dy).clamp(0, (self.h - a.h) as i32);
        let patch = self.copy(a);
        self.clear(a);
        self.paste((x, y), &patch);
        Area {
            x: x as u32,
            y: y as u32,
            ..a
        }
    }
    pub fn flip(&mut self, a: Area, vertical: bool) {
        let patch = self.copy(a);
        let patch = if vertical {
            imageops::flip_vertical(&patch)
        } else {
            imageops::flip_horizontal(&patch)
        };
        imageops::replace(self.data(), &patch, a.x.into(), a.y.into());
    }
    pub fn paint(&mut self, a: Pos, b: Pos, brush: Stroke) {
        let Stroke {
            tool,
            color,
            size,
            mirror,
            solid,
            region,
        } = brush;
        if !self.editable() {
            return;
        }
        let w = self.w as i32;
        let h = self.h as i32;
        let img = self.data();
        if tool == Tool::Fill {
            if !region.inside(a) {
                return;
            }
            let old = img[(a.0 as u32, a.1 as u32)];
            if old == color {
                return;
            }
            // Each adjacent run needs only one seed.
            let mut stack = vec![a];
            while let Some((x, y)) = stack.pop() {
                let matches =
                    |u: i32, v: i32| region.inside((u, v)) && img[(u as u32, v as u32)] == old;
                if !matches(x, y) {
                    continue;
                }
                let mut start = x;
                while matches(start - 1, y) {
                    start -= 1
                }
                let mut end = x;
                while matches(end + 1, y) {
                    end += 1
                }
                for row in [y - 1, y + 1] {
                    let mut run = false;
                    for col in start..=end {
                        let found = matches(col, row);
                        if found && !run {
                            stack.push((col, row));
                        }
                        run = found;
                    }
                }
                for col in start..=end {
                    img[(col as u32, y as u32)] = color;
                }
            }
            return;
        }
        let size = if solid && matches!(tool, Tool::Rect | Tool::Oval) {
            1
        } else {
            size
        };
        let mut stamp = |x: i32, y: i32| {
            for i in 0..size {
                for j in 0..size {
                    let x = x + i - size / 2;
                    let y = y + j - size / 2;
                    for m in 0..=3 {
                        if m & !mirror != 0 {
                            continue;
                        }
                        let u = if m & 1 != 0 { w - 1 - x } else { x };
                        let v = if m & 2 != 0 { h - 1 - y } else { y };
                        if region.inside((u, v)) {
                            img[(u as u32, v as u32)] =
                                if tool == Tool::Erase { CLEAR } else { color };
                        }
                    }
                }
            }
        };
        let r = Area::between(a, b);
        let left = r.x as i32;
        let top = r.y as i32;
        let right = left + r.w as i32 - 1;
        let bottom = top + r.h as i32 - 1;
        match tool {
            Tool::Rect => {
                for y in top..=bottom {
                    if solid || y == top || y == bottom {
                        for x in left..=right {
                            stamp(x, y)
                        }
                    } else {
                        stamp(left, y);
                        stamp(right, y)
                    }
                }
            }
            Tool::Oval => {
                let inside = |x: i32, y: i32| {
                    let dx = (2 * x - left - right) as f64 / r.w as f64;
                    let dy = (2 * y - top - bottom) as f64 / r.h as f64;
                    dx * dx + dy * dy <= 1.
                };
                for y in top..=bottom {
                    for x in left..=right {
                        if inside(x, y)
                            && (solid
                                || !inside(x + 1, y)
                                || !inside(x - 1, y)
                                || !inside(x, y + 1)
                                || !inside(x, y - 1))
                        {
                            stamp(x, y)
                        }
                    }
                }
            }
            _ => {
                let (mut x, mut y) = a;
                let dx = (b.0 - x).abs();
                let dy = -(b.1 - y).abs();
                let mut err = dx + dy;
                loop {
                    stamp(x, y);
                    if (x, y) == b {
                        break;
                    }
                    let e = err * 2;
                    if e >= dy {
                        err += dy;
                        x += (b.0 - x).signum()
                    }
                    if e <= dx {
                        err += dx;
                        y += (b.1 - y).signum()
                    }
                }
            }
        }
    }
    fn bytes(&self) -> usize {
        (self.w * self.h * 4) as usize * self.layers.len() * self.times.len()
            + self
                .layers
                .iter()
                .map(|l| l.name.len() + 128 + self.times.len() * 16)
                .sum::<usize>()
            + self.palette.len() * 4
    }
}

pub struct History {
    saved: Option<usize>,
    past: Vec<Sprite>,
    future: Vec<Sprite>,
}
impl Default for History {
    fn default() -> Self {
        Self {
            saved: Some(0),
            past: Vec::new(),
            future: Vec::new(),
        }
    }
}
impl History {
    pub fn mark_saved(&mut self) {
        self.saved = Some(self.past.len());
    }
    pub fn dirty(&self) -> bool {
        self.saved != Some(self.past.len())
    }
    pub fn push(&mut self, old: Sprite) {
        self.saved = self.saved.filter(|n| *n <= self.past.len());
        self.future.clear();
        self.past.push(old);
        let mut bytes = 0;
        let count = self
            .past
            .iter()
            .rev()
            .take(100)
            .take_while(|s| {
                bytes += s.bytes();
                bytes <= 32 << 20
            })
            .count()
            .max(1);
        let dropped = self.past.len() - count;
        self.saved = self.saved.and_then(|n| n.checked_sub(dropped));
        self.past.drain(..dropped);
    }
    pub fn step(&mut self, s: &mut Sprite, redo: bool) -> bool {
        let (from, to) = if redo {
            (&mut self.future, &mut self.past)
        } else {
            (&mut self.past, &mut self.future)
        };
        let Some(next) = from.pop() else { return false };
        to.push(std::mem::replace(s, next));
        true
    }
}

#[cfg(test)]
mod tests;
