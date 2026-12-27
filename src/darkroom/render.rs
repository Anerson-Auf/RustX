use super::*;
use color::rgb;
use image::Rgba;

fn byte(n: f32) -> u8 {
    (n.clamp(0., 1.) * 255.).round() as u8
}
fn over(dst: &mut Color, src: Color, amount: f32, mode: Blend) {
    if src[3] == 0 || amount <= 0. {
        return;
    }
    let a = src[3] as f32 / 255. * amount;
    if dst[3] == 0 || a >= 1. && mode == Blend::Normal {
        *dst = src;
        dst[3] = byte(a);
        return;
    }
    let b = dst[3] as f32 / 255.;
    let alpha = a + (1. - a) * b;
    let (back, front) = (rgb(*dst), rgb(src));
    let mixed = mode.mix(back, front);
    for i in 0..3 {
        dst[i] = byte(((1. - a) * b * back[i] + a * ((1. - b) * front[i] + b * mixed[i])) / alpha);
    }
    dst[3] = byte(alpha);
}
fn bilinear(img: &RgbaImage, x: f32, y: f32) -> Color {
    let x = x.max(0.);
    let y = y.max(0.);
    let (u, v) = (x as u32, y as u32);
    let (a, b) = (x.fract(), y.fract());
    if a == 0. && b == 0. {
        return img[(u, v)];
    }
    let mut sum = [0.; 4];
    for (col, wx) in [(u, 1. - a), ((u + 1).min(img.width() - 1), a)] {
        for (row, wy) in [(v, 1. - b), ((v + 1).min(img.height() - 1), b)] {
            let c = img[(col, row)];
            let w = wx * wy * c[3] as f32;
            sum[3] += w;
            for i in 0..3 {
                sum[i] += w * c[i] as f32
            }
        }
    }
    if sum[3] < 0.5 {
        return CLEAR;
    }
    Rgba([
        (sum[0] / sum[3]).round() as u8,
        (sum[1] / sum[3]).round() as u8,
        (sum[2] / sum[3]).round() as u8,
        sum[3].round() as u8,
    ])
}
struct Tile<'a> {
    xs: &'a [u32],
    ys: &'a [u32],
}
impl Tile<'_> {
    fn positions(&self) -> impl Iterator<Item = (u32, u32)> + '_ {
        self.ys
            .iter()
            .flat_map(|&y| self.xs.iter().map(move |&x| (x, y)))
    }
    fn compose(&self, ls: &[Layer], out: &mut [Color]) {
        let mut start = 0;
        while start < ls.len() {
            let l = &ls[start];
            start += 1;
            let end = start + ls[start..].iter().take_while(|l| l.clipped).count();
            let clips = &ls[start..end];
            start = end;
            if !l.visible || l.opacity == 0. {
                continue;
            }
            if clips.is_empty() || matches!(l.content, Content::Adjustment(_)) {
                self.draw(l, out, None);
                for clip in clips.iter().filter(|l| l.visible) {
                    self.draw(clip, out, None)
                }
            } else {
                let mut base = vec![CLEAR; out.len()];
                let mut isolated = l.clone();
                isolated.opacity = 1.;
                isolated.blend = Blend::Normal;
                self.draw(&isolated, &mut base, None);
                let alpha: Vec<_> = base.iter().map(|p| p[3]).collect();
                for clip in clips.iter().filter(|l| l.visible) {
                    self.draw(clip, &mut base, Some(&alpha))
                }
                for (p, c) in out.iter_mut().zip(base) {
                    over(p, c, l.opacity, l.blend)
                }
            }
        }
    }
    fn draw(&self, l: &Layer, out: &mut [Color], clip: Option<&[u8]>) {
        let mask = l.mask.as_ref().filter(|_| l.enabled);
        let weight = |p| l.opacity * l.fill * mask.map_or(1., |m| m[p][0] as f32 / 255.);
        if let Content::Adjustment(adj) = &l.content {
            let f = adj.prepare();
            for (dest, pos) in out.iter_mut().zip(self.positions()) {
                if dest[3] == 0 {
                    continue;
                }
                let v = rgb(*dest);
                let target = l.blend.mix(v, f(v));
                let w = weight(pos);
                for i in 0..3 {
                    dest[i] = byte(v[i] + w * (target[i] - v[i]))
                }
            }
            return;
        }
        let mut group = None;
        if let Content::Group(children) = &l.content {
            if l.blend == Blend::PassThrough && clip.is_none() {
                if mask.is_none() && l.opacity == 1. && l.fill == 1. {
                    self.compose(children, out);
                    return;
                }
                let mut after = out.to_vec();
                self.compose(children, &mut after);
                for ((dst, src), p) in out.iter_mut().zip(after).zip(self.positions()) {
                    let w = weight(p);
                    let a = (1. - w) * dst[3] as f32;
                    let b = w * src[3] as f32;
                    if a + b == 0. {
                        *dst = CLEAR;
                        continue;
                    }
                    for i in 0..3 {
                        dst[i] = ((dst[i] as f32 * a + src[i] as f32 * b) / (a + b)).round() as u8
                    }
                    dst[3] = (a + b).round() as u8;
                }
                return;
            }
            let mut local = vec![CLEAR; out.len()];
            self.compose(children, &mut local);
            group = Some(local);
        }
        for (i, (dst, (x, y))) in out.iter_mut().zip(self.positions()).enumerate() {
            let src = match &l.content {
                Content::Raster(data) => {
                    let pos = (
                        (x as i32 - l.offset.0) as u32,
                        (y as i32 - l.offset.1) as u32,
                    );
                    if pos.0 >= data.width() || pos.1 >= data.height() {
                        continue;
                    }
                    data[pos]
                }
                Content::Smart(data, [a, b, tx, c, d, ty]) => {
                    let (dx, dy) = (x as f32 + 0.5 - tx, y as f32 + 0.5 - ty);
                    let det = a * d - b * c;
                    let (u, v) = ((d * dx - b * dy) / det, (a * dy - c * dx) / det);
                    if !(0. ..data.width() as f32).contains(&u)
                        || !(0. ..data.height() as f32).contains(&v)
                    {
                        continue;
                    }
                    bilinear(data, u - 0.5, v - 0.5)
                }
                Content::Solid(c) => *c,
                Content::Group(_) => group.as_ref().unwrap()[i],
                Content::Adjustment(_) => unreachable!(),
            };
            let opacity = weight((x, y)) * clip.map_or(1., |m| m[i] as f32 / 255.);
            over(dst, src, opacity, l.blend);
        }
    }
}
impl Photo {
    /// A small row band bounds temporary buffers even with nested groups.
    pub fn render(&self, region: Area, w: u32, h: u32, solo: bool) -> RgbaImage {
        let mut img = RgbaImage::new(w, h);
        let coords = |start: u32, len: u32, count: u32| -> Vec<u32> {
            (0..count)
                .map(|i| start + (2 * i + 1) * len / (2 * count))
                .collect()
        };
        let xs = coords(region.x, region.w, w);
        let ys = coords(region.y, region.h, h);
        let layers = if solo {
            std::slice::from_ref(self.current())
        } else {
            &self.layers
        };
        let step = (32768 / w as usize).max(1);
        for (band, ys) in ys.chunks(step).enumerate() {
            let mut strip = vec![CLEAR; xs.len() * ys.len()];
            Tile { xs: &xs, ys }.compose(layers, &mut strip);
            let start = band * step * w as usize * 4;
            for (out, c) in img.as_flat_samples_mut().samples[start..]
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(strip)
            {
                out.copy_from_slice(if c[3] == 0 { &CLEAR.0 } else { &c.0 });
            }
        }
        img
    }
    pub fn area(&self) -> Area {
        Area {
            x: 0,
            y: 0,
            w: self.w,
            h: self.h,
        }
    }
    pub fn flatten(&self) -> RgbaImage {
        self.render(self.area(), self.w, self.h, false)
    }
    pub fn sample(&self, x: u32, y: u32) -> Color {
        self.render(Area { x, y, w: 1, h: 1 }, 1, 1, false)[(0, 0)]
    }
    pub fn preview(&self, region: Area, w: u32, h: u32, solo: bool) -> RgbaImage {
        let mut img = self.render(region, w, h, solo);
        for (x, y, c) in img.enumerate_pixels_mut() {
            if c[3] != 255 {
                let v = if (x / 10 + y / 10) % 2 == 0 { 43 } else { 55 };
                let mut bg = Rgba([v, v, v + 3, 255]);
                bg.blend(c);
                *c = bg
            }
        }
        img
    }
}
