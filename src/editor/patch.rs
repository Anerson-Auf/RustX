use super::*;

impl Mark {
    // Rectangular patches have two opposite corners. Every other shape keeps
    // its closed path at the destination, translated as one object.
    pub fn shaped_patch(&self) -> bool {
        matches!(self.tool, Tool::Lift(Some(_)) | Tool::Clone(Some(_))) && self.points.len() > 2
    }

    pub fn into_patch(mut self, copy: bool) -> Option<Self> {
        let r = self.bounds();
        if r.w < 2 || r.h < 2 {
            return None;
        }
        if self.tool != Tool::Crop {
            if !self.tool.selects() {
                return None;
            }
            if matches!(self.tool, Tool::Lasso | Tool::Polygon) {
                self.points.dedup();
                let [(x, y), (a, b), rest @ ..] = self.points.as_slice() else {
                    return None;
                };
                // A zero signed area can still describe a self-crossing lasso.
                // Only discard contours if all their points lie on one line.
                if rest.iter().all(|(u, v)| {
                    i64::from(u - x) * i64::from(b - y) == i64::from(v - y) * i64::from(a - x)
                }) {
                    return None;
                }
                if self.points.first() != self.points.last() {
                    self.points.push(self.points[0]);
                }
            } else {
                self.points = self.outline();
            }
        }
        self.tool = if copy {
            Tool::Clone(Some(r))
        } else {
            Tool::Lift(Some(r))
        };
        Some(self)
    }

    pub(super) fn draw_patch(&self, img: &mut RgbaImage, origin: Rect, src: Rect) {
        let dst = self.bounds();
        let (dx, dy) = (dst.x - src.x, dst.y - src.y);
        if dx == 0 && dy == 0 {
            return;
        }
        let x = src.x.max(origin.x);
        let y = src.y.max(origin.y);
        let width = (src.x + src.w).min(origin.x + origin.w) - x;
        let height = (src.y + src.h).min(origin.y + origin.h) - y;
        if width <= 0 || height <= 0 {
            return;
        }
        let area = Rect {
            x: x + dx,
            y: y + dy,
            w: width,
            h: height,
        };
        let Some(path) = self.path(area) else { return };
        let Some(mut mask) = tiny_skia::Mask::new(width as u32, height as u32) else {
            return;
        };
        mask.fill_path(&path, FillRule::EvenOdd, true, Transform::identity());
        let lift = matches!(self.tool, Tool::Lift(_));
        // Read from the leading edge, like memmove. Overlap needs no second
        // RGBA buffer, only one byte of coverage per clipped source pixel.
        for j in 0..height {
            let v = if dy > 0 { height - 1 - j } else { j };
            let sy = y + v - origin.y;
            let ty = sy + dy;
            let row = &mask.data()[(v * width) as usize..];
            for i in 0..width {
                let u = if dx > 0 { width - 1 - i } else { i };
                let a = u16::from(row[u as usize]);
                if a == 0 {
                    continue;
                }
                let sx = x + u - origin.x;
                let tx = sx + dx;
                let src = &mut img[(sx as u32, sy as u32)];
                let mut piece = *src;
                piece.0[3] = ((u16::from(src.0[3]) * a + 127) / 255) as u8;
                if lift {
                    src.0[3] -= piece.0[3];
                    if src.0[3] == 0 {
                        src.0 = [0; 4];
                    }
                }
                if piece.0[3] != 0 && (0..origin.w).contains(&tx) && (0..origin.h).contains(&ty) {
                    let dst = &mut img[(tx as u32, ty as u32)];
                    if piece.0[3] == 255 || dst.0[3] == 0 {
                        *dst = piece;
                    } else {
                        dst.blend(&piece);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene() -> Scene {
        Scene {
            frame: render(RgbaImage::from_fn(160, 110, |x, y| {
                image::Rgba([x as u8, y as u8, 93, 255])
            })),
            crop: Mark {
                picture: None,
                style: Default::default(),
                tool: Tool::Crop,
                points: vec![(0, 0), (160, 110)],
                width: 2,
                text: String::new(),
                color: 0,
            },
            marks: vec![],
            effects: None,
            font: Default::default(),
        }
    }

    #[test]
    fn shaped_move_and_clone_match_preview_without_touching_corners() {
        for tool in [Tool::Oval, Tool::Rounded, Tool::Polygon, Tool::Lasso] {
            for copy in [false, true] {
                let mut s = scene();
                let original = s.flatten();
                let points = if matches!(tool, Tool::Polygon | Tool::Lasso) {
                    vec![(10, 10), (50, 10), (30, 50)]
                } else {
                    vec![(10, 10), (50, 50)]
                };
                let mut m = Mark {
                    tool,
                    points,
                    ..s.crop.clone()
                }
                .into_patch(copy)
                .unwrap();
                m.shift(64, 14);
                s.marks.push(m);
                let output = s.flatten();
                assert_eq!(
                    output[(30, 23)].0,
                    if copy { original[(30, 23)].0 } else { [0; 4] }
                );
                assert_eq!(output[(94, 37)], original[(30, 23)]);
                for p in [(11, 49), (75, 63)] {
                    assert_eq!(output[p], original[p]);
                }
                let (r, preview) = s.preview();
                let expected = render(
                    image::imageops::crop_imm(
                        &output, r.x as u32, r.y as u32, r.w as u32, r.h as u32,
                    )
                    .to_image(),
                );
                assert!(expected.as_bytes(0).unwrap() == preview.as_bytes(0).unwrap());
            }
        }
    }

    #[test]
    fn overlapping_moves_preserve_original_pixels_in_every_direction() {
        for (dx, dy) in [(7, 0), (-7, 0), (0, 9), (0, -9), (6, -9), (-6, 9)] {
            let mut s = scene();
            let mut m = Mark {
                tool: Tool::Polygon,
                points: vec![(20, 20), (60, 20), (60, 60), (20, 60)],
                ..s.crop.clone()
            }
            .into_patch(false)
            .unwrap();
            m.shift(dx, dy);
            s.marks.push(m);
            let output = s.flatten();
            for y in 20..60 {
                for x in 20..60 {
                    assert_eq!(
                        output[((x + dx) as u32, (y + dy) as u32)].0,
                        [x as u8, y as u8, 93, 255]
                    );
                }
            }
        }
    }

    #[test]
    fn clipped_source_never_reads_beyond_the_crop() {
        let mut s = scene();
        s.crop.points = vec![(20, 20), (120, 80)];
        let mut m = Mark {
            tool: Tool::Lasso,
            points: vec![(10, 10), (50, 10), (50, 50), (10, 50)],
            ..s.crop.clone()
        }
        .into_patch(true)
        .unwrap();
        m.shift(80, 40);
        s.marks.push(m);
        let out = s.flatten();
        assert_eq!(out[(79, 42)].0, [99, 62, 93, 255]);
        assert_eq!(out[(82, 39)].0, [102, 59, 93, 255]);
        assert_eq!(out[(82, 42)].0, [22, 22, 93, 255]);
    }

    #[test]
    fn crossing_lassos_are_valid_but_straight_lines_are_not() {
        let mut m = scene().crop;
        m.tool = Tool::Lasso;
        m.points = vec![(1, 1), (1, 1), (5, 5), (10, 10)];
        assert!(m.clone().into_patch(false).is_none());
        m.points = vec![(1, 1), (10, 10), (10, 1), (1, 10)];
        assert!(m.into_patch(false).is_some());
    }

    #[test]
    fn clone_keeps_alpha_and_respects_later_redactions() {
        let mut s = scene();
        s.frame = render(RgbaImage::from_fn(160, 110, |x, _| {
            image::Rgba([100, 120, 130, if x < 60 { 128 } else { 0 }])
        }));
        let mut m = Mark {
            tool: Tool::Oval,
            points: vec![(10, 10), (50, 50)],
            ..s.crop.clone()
        }
        .into_patch(true)
        .unwrap();
        m.shift(60, 0);
        s.marks.push(m);
        let output = s.flatten();
        assert_eq!(output[(90, 30)].0, [100, 120, 130, 128]);
        assert_eq!(output[(70, 10)].0, [0; 4]);
        assert!(output.pixels().any(|p| (1..128).contains(&p.0[3])));
        s.marks.push(Mark {
            tool: Tool::Hide,
            points: vec![(20, 20), (40, 40)],
            ..s.crop.clone()
        });
        assert_eq!(s.flatten()[(90, 30)].0, [16, 17, 20, 255]);
    }
}
