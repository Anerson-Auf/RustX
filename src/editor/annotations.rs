use super::{Pt, Rect, draw_text};
use image::{Pixel, Rgba, RgbaImage};
use tiny_skia::{FillRule, Paint, PathBuilder, PixmapMut, Stroke, Transform};

pub(super) fn paste(img: &mut RgbaImage, r: Rect, source: &RgbaImage) {
    if source.width() == 0 || source.height() == 0 {
        return;
    }
    if r.w as u32 == source.width() && r.h as u32 == source.height() {
        image::imageops::overlay(img, source, r.x as i64, r.y as i64);
        return;
    }
    // Sample only the visible part. Preview and export share the same source pixels.
    let scale_x = source.width() as f32 / r.w as f32;
    let scale_y = source.height() as f32 / r.h as f32;
    for y in r.y.max(0)..(r.y + r.h).min(img.height() as i32) {
        let v = ((y - r.y) as f32 + 0.5) * scale_y - 0.5;
        for x in r.x.max(0)..(r.x + r.w).min(img.width() as i32) {
            let u = ((x - r.x) as f32 + 0.5) * scale_x - 0.5;
            let pixel = sample_picture(source, u, v);
            img.get_pixel_mut(x as u32, y as u32).blend(&pixel)
        }
    }
}

// Interpolate premultiplied samples so the invisible side of an edge cannot tint it.
// Keep the source in straight RGBA for native-size overlays and undo.
fn sample_picture(image: &RgbaImage, u: f32, v: f32) -> Rgba<u8> {
    let axis = |position: f32, length: u32| {
        let p = position.clamp(0., (length - 1) as f32);
        let i = p as u32;
        (i, (i + 1).min(length - 1), p - i as f32)
    };
    let (x, right, dx) = axis(u, image.width());
    let (y, bottom, dy) = axis(v, image.height());
    let mut alpha = 0.;
    let mut rgb = [0.; 3];
    for (a, b, weight) in [
        (x, y, (1. - dx) * (1. - dy)),
        (right, y, dx * (1. - dy)),
        (x, bottom, (1. - dx) * dy),
        (right, bottom, dx * dy),
    ] {
        let pixel = image.get_pixel(a, b);
        let coverage = weight * f32::from(pixel[3]);
        alpha += coverage;
        for i in 0..3 {
            rgb[i] += coverage * f32::from(pixel[i]);
        }
    }
    if alpha < 0.5 {
        return Rgba([0; 4]);
    }
    let [r, g, b] = rgb.map(|c| (c / alpha).round() as u8);
    Rgba([r, g, b, alpha.round() as u8])
}

#[test]
fn transparent_edges_keep_the_visible_color_when_scaled() {
    let mut src = RgbaImage::from_pixel(2, 1, Rgba([12, 180, 90, 0]));
    src.put_pixel(0, 0, Rgba([255, 80, 14, 255]));
    assert_eq!(sample_picture(&src, 0.5, 0.), Rgba([255, 80, 14, 128]));
    assert_eq!(sample_picture(&src, -1., 1.), src[(0, 0)]);
    assert_eq!(sample_picture(&src, 1., 0.), Rgba([0; 4]));
    let mut canvas = RgbaImage::new(1, 1);
    paste(
        &mut canvas,
        Rect {
            x: -1,
            y: 0,
            w: 3,
            h: 1,
        },
        &src,
    );
    assert_eq!(canvas[(0, 0)], Rgba([255, 80, 14, 128]));
}

fn edge(
    a: Option<&Rgba<u8>>,
    b: Option<&Rgba<u8>>,
    pos: u32,
    span: u32,
) -> Option<(u32, Rgba<u8>)> {
    match (a, b) {
        (Some(a), Some(b)) => {
            let mut diff = 0;
            let mut px = Rgba([0; 4]);
            for i in 0..4 {
                diff += u32::from(a[i].abs_diff(b[i]));
                px[i] = ((u32::from(a[i]) * (span - pos) + u32::from(b[i]) * (pos + 1))
                    / (span + 1)) as u8;
            }
            Some((diff, px))
        }
        (Some(p), _) | (_, Some(p)) => Some((1024, *p)),
        _ => None,
    }
}

pub(super) fn erase(img: &mut RgbaImage, x: u32, y: u32, w: u32, h: u32) {
    // Match opposite edges along the smoother axis to continue horizontal and vertical bands.
    for row in y..y + h {
        let left = x.checked_sub(1).map(|a| img[(a, row)]);
        let right = img.get_pixel_checked(x + w, row).copied();
        for col in x..x + w {
            let top = y.checked_sub(1).map(|a| &img[(col, a)]);
            let bottom = img.get_pixel_checked(col, y + h);
            let across = edge(left.as_ref(), right.as_ref(), col - x, w);
            let down = edge(top, bottom, row - y, h);
            if let Some((_, pixel)) = across.into_iter().chain(down).min_by_key(|(diff, _)| *diff) {
                img[(col, row)] = pixel
            }
        }
    }
}

pub(super) fn cursor(img: &mut RgbaImage, at: Pt, weight: i32) {
    let scale = 0.75 + weight as f32 / 8.;
    let mut path = PathBuilder::new();
    path.move_to(at.0 as f32, at.1 as f32);
    for (x, y) in [
        (1., 23.),
        (6.5, 17.5),
        (11., 27.),
        (15., 25.),
        (10.5, 16.),
        (19., 16.),
    ] {
        path.line_to(at.0 as f32 + x * scale, at.1 as f32 + y * scale)
    }
    path.close();
    let path = path.finish().unwrap();
    let (w, h) = img.dimensions();
    let mut pix = PixmapMut::from_bytes(img.as_mut(), w, h).unwrap();
    let mut p = Paint::default();
    p.set_color_rgba8(255, 255, 255, 255);
    pix.stroke_path(
        &path,
        &p,
        &Stroke {
            width: 3.0 * scale,
            line_join: tiny_skia::LineJoin::Round,
            ..Default::default()
        },
        Transform::identity(),
        None,
    );
    p.set_color_rgba8(18, 19, 21, 255);
    pix.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
}

pub(super) fn label_bounds(
    (x, y): Pt,
    text: &str,
    weight: i32,
    font: Option<&fontdue::Font>,
    balloon: Option<(u32, u32)>,
) -> Rect {
    let size = 14 + 3 * weight;
    let length = |line: &str| {
        line.chars()
            .map(|c| {
                font.map_or(size * 3 / 5, |f| {
                    f.metrics(c, size as f32).advance_width.round() as i32
                })
            })
            .sum::<i32>()
    };
    let w = text.lines().map(length).max().unwrap_or(0);
    let h = (size + 6) * text.lines().count().max(1) as i32;
    let Some((width, height)) = balloon else {
        return Rect {
            x,
            y,
            w: w.max(1),
            h,
        };
    };
    let w = w + 24;
    let h = h + 12;
    let x = (x - w / 3).clamp(0, (width as i32 - w).max(0));
    let y = if y >= h + 16 {
        y - h - 16
    } else {
        (y + 16).min(height as i32 - h).max(0)
    };
    Rect { x, y, w, h }
}

pub(super) fn balloon(
    img: &mut RgbaImage,
    (x, y): Pt,
    text: &str,
    color: [u8; 3],
    weight: i32,
    font: &fontdue::Font,
) {
    let Rect {
        x: l,
        y: top,
        w: width,
        h: height,
    } = label_bounds((x, y), text, weight, Some(font), Some(img.dimensions()));
    let bottom = top + height;
    let base = (x + 5).clamp(l + 10, l + width - 10);
    let mut path = PathBuilder::new();
    let (a, b, c, d) = (l as f32, top as f32, (l + width) as f32, bottom as f32);
    path.move_to(a + 8., b);
    path.line_to(c - 8., b);
    path.quad_to(c, b, c, b + 8.);
    path.line_to(c, d - 8.);
    path.quad_to(c, d, c - 8., d);
    path.line_to(a + 8., d);
    path.quad_to(a, d, a, d - 8.);
    path.line_to(a, b + 8.);
    path.quad_to(a, b, a + 8., b);
    path.close();
    let (w, h) = img.dimensions();
    let mut pix = PixmapMut::from_bytes(img.as_mut(), w, h).unwrap();
    let mut p = Paint::default();
    let [red, green, blue] = color;
    p.set_color_rgba8(red, green, blue, 255);
    pix.fill_path(
        &path.finish().unwrap(),
        &p,
        FillRule::Winding,
        Transform::identity(),
        None,
    );
    let mut tail = PathBuilder::new();
    let by = if y < top { b + 1. } else { d - 1. };
    tail.move_to((base - 8) as f32, by);
    tail.line_to(x as f32, y as f32);
    tail.line_to((base + 8) as f32, by);
    tail.close();
    pix.fill_path(
        &tail.finish().unwrap(),
        &p,
        FillRule::Winding,
        Transform::identity(),
        None,
    );
    let fg = if 299 * red as u32 + 587 * green as u32 + 114 * blue as u32 > 128000 {
        [14, 15, 18]
    } else {
        [255; 3]
    };
    draw_text(img, (l + 12, top + 6), text, fg, false, weight, font)
}
