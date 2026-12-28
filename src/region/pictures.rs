use super::*;
use std::path::PathBuf;

const PICTURE_BUDGET: usize = 32 << 20;

pub(super) enum PixelsSource {
    Image(Input),
    Emoji(&'static str),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Placement {
    Center,
    At(Pt),
    EmojiAt(Pt),
    Frame(Rect),
    Replace(usize),
}

fn center(r: Rect) -> Pt {
    (r.x + r.w / 2, r.y + r.h / 2)
}

impl Placement {
    pub(super) fn drawn(r: Rect) -> Self {
        if r.w < 3 || r.h < 3 {
            Self::At(center(r))
        } else {
            Self::Frame(r)
        }
    }

    fn destination(self, scene: &Scene, size: (u32, u32)) -> Option<Rect> {
        let fit = |area| interaction::fit(size, center(area), area, f32::INFINITY);
        let region_at = |point| {
            scene
                .marks
                .iter()
                .rev()
                .filter(|m| m.tool.selects())
                .chain(std::iter::once(&scene.crop))
                .find(|m| mouse::inside(m, point))
                .map(Mark::bounds)
        };
        match self {
            Self::Replace(i) => {
                let old = scene.marks.get(i)?;
                old.picture.as_ref()?;
                Some(fit(old.bounds()))
            }
            Self::Center => {
                // The center of a union of disjoint regions can be fully transparent.
                let area = scene.crop.bounds();
                Some(interaction::fit(size, center(area), area, 1.))
            }
            Self::At(p) => Some(interaction::fit(size, p, region_at(p)?, 1.)),
            Self::EmojiAt(p) => Some(interaction::fit(
                size,
                p,
                region_at(p)?,
                72. / size.0.max(size.1) as f32,
            )),
            Self::Frame(r) => {
                let region = region_at(center(r))?;
                let x = r.x.max(region.x);
                let y = r.y.max(region.y);
                let w = (r.x + r.w).min(region.x + region.w) - x;
                let h = (r.y + r.h).min(region.y + region.h) - y;
                Some(fit(Rect { x, y, w, h }))
            }
        }
    }
}

fn decode(input: Input, budget: usize) -> anyhow::Result<image::RgbaImage> {
    anyhow::ensure!(budget >= 4);
    let mut image = input.decode_frame(true)?;
    if image.len() > budget {
        let scale = (budget as f64 / image.len() as f64).sqrt();
        let w = ((image.width() as f64 * scale) as u32).max(1);
        let h = ((image.height() as f64 * scale) as u32).max(1);
        // Very thin images can reach the one-pixel minimum on one axis.
        let w = w.min((budget / 4) as u32);
        let h = h.min((budget / 4) as u32 / w);
        // Premultiply in place before shrinking. Avoid a second full-size RGBA buffer.
        for pixel in image.pixels_mut() {
            let a = u16::from(pixel[3]);
            if a != 255 {
                for c in &mut pixel.0[..3] {
                    *c = ((u16::from(*c) * a + 127) / 255) as u8;
                }
            }
        }
        image = image::imageops::thumbnail(&image, w, h);
        for pixel in image.pixels_mut() {
            let a = u16::from(pixel[3]);
            if a > 0 && a < 255 {
                for c in &mut pixel.0[..3] {
                    *c = ((u16::from(*c) * 255 + a / 2) / a).min(255) as u8;
                }
            }
        }
    }
    editor::clear_transparent(&mut image);
    Ok(image)
}

fn insert(
    scene: &mut Scene,
    history: &mut History,
    placement: Placement,
    pic: image::RgbaImage,
) -> Option<usize> {
    let r = placement.destination(scene, pic.dimensions())?;
    let mark = Mark {
        tool: Tool::Picture,
        patch: None,
        picture: Some(Arc::new(pic)),
        style: Default::default(),
        points: vec![(r.x, r.y), (r.x + r.w, r.y + r.h)],
        width: scene.crop.width,
        color: scene.crop.color,
        text: String::new(),
    };
    if let Placement::Replace(i) = placement {
        history.record(Change::Replace(
            i,
            std::mem::replace(&mut scene.marks[i], mark),
        ));
        Some(i)
    } else {
        history.add(&mut scene.marks, mark);
        Some(scene.marks.len() - 1)
    }
}

impl Selection {
    pub(super) fn picture_ready(&self) -> bool {
        !self.loading
            && self.drag.is_none()
            && !self.asking
            && self.panel.is_none()
            && self.typing.is_none()
            && self.emoji.is_none()
    }

    pub(super) fn picture_target(&self, pos: Point<Pixels>) -> Div {
        let valid = !self.cleared
            && Placement::At(self.point())
                .destination(&self.scene, (1, 1))
                .is_some();
        div()
            .absolute()
            .top(pos.y - px(16.))
            .left(pos.x - px(16.))
            .size(px(32.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(rgb(0x15161a))
            .border_2()
            .border_color(rgb(if valid { 0xff8a30 } else { 0xed6c6c }))
            .text_color(rgb(0xffffff))
            .child(Icon::new(if valid { I::Plus } else { I::X }).size(px(18.)))
    }

    pub(super) fn cancel_picture(&mut self, cx: &mut Cx) {
        // Keep the worker slot until decoding stops so repeated cancel cannot stack allocations.
        self.generation += 1;
        self.hint = tr!("Cancelling…", "Отмена…").into();
        cx.notify();
    }

    pub(super) fn paste(&mut self, cx: &mut Cx) {
        if !self.picture_ready() {
            return;
        }
        let Some(input) = Input::clipboard(cx) else {
            self.hint = tr!("Copy an image first", "Сначала скопируйте изображение").into();
            cx.notify();
            return;
        };
        self.layer_clipboard = None;
        self.load_picture(input, Placement::Center, cx);
    }

    pub(super) fn drop_picture(&mut self, paths: &[PathBuf], point: Pt, cx: &mut Cx) {
        if !self.picture_ready() {
            return;
        }
        let [path] = paths else {
            self.hint = tr!("Drop one image at a time", "Перетащите одно изображение").into();
            cx.notify();
            return;
        };
        self.load_picture(Input::File(path.clone()), Placement::At(point), cx);
    }

    pub(super) fn replace_picture(&mut self, cx: &mut Cx) {
        if let Some(i) = self
            .selection_index()
            .filter(|&i| self.scene.marks[i].picture.is_some())
        {
            self.pick_picture(Placement::Replace(i), cx)
        } else {
            self.hint = tr!(
                "Select an image layer to replace",
                "Выберите слой с изображением для замены"
            )
            .into();
            cx.notify();
        }
    }

    pub(super) fn valid_picture_target(&mut self, placement: Placement, cx: &mut Cx) -> bool {
        if !self.picture_ready() {
            return false;
        }
        if self.cleared || placement.destination(&self.scene, (1, 1)).is_none() {
            self.hint = tr!(
                "Place the image inside a selected region",
                "Поместите картинку в выделенную область"
            )
            .into();
            cx.notify();
            return false;
        }
        true
    }

    pub(super) fn pick_picture(&mut self, placement: Placement, cx: &mut Cx) {
        if !self.valid_picture_target(placement, cx) {
            return;
        }
        self.loading = true;
        self.hint = tr!("Choose an image…", "Выберите изображение…").into();
        cx.notify();
        let generation = self.generation;
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr!("Choose an image", "Выберите изображение").into()),
        });
        cx.spawn(async move |weak, cx| {
            let result = picker.await;
            let _ = weak.update(cx, |s, cx| {
                s.loading = false;
                s.hint.clear();
                cx.notify();
                if s.generation != generation {
                    return;
                }
                match result {
                    Ok(Ok(Some(mut paths))) => {
                        if let Some(path) = paths.pop() {
                            s.load_picture(Input::File(path), placement, cx);
                        }
                    }
                    Ok(Ok(None)) => (),
                    _ => {
                        s.hint = tr!(
                            "Could not open the file picker",
                            "Не удалось открыть выбор файла"
                        )
                        .into()
                    }
                }
            });
        })
        .detach();
    }

    pub(super) fn load_picture(&mut self, input: Input, placement: Placement, cx: &mut Cx) {
        self.insert_pixels(placement, PixelsSource::Image(input), cx);
    }

    pub(super) fn insert_pixels(
        &mut self,
        placement: Placement,
        source: PixelsSource,
        cx: &mut Cx,
    ) {
        let is_emoji = matches!(source, PixelsSource::Emoji(_));
        let placement = match (is_emoji, placement) {
            (true, Placement::At(p)) => Placement::EmojiAt(p),
            _ => placement,
        };
        if !self.valid_picture_target(placement, cx) {
            return;
        }
        let clipboard = self.layer_clipboard.iter().map(|(_, m)| m);
        let used = self
            .history
            .picture_bytes(self.scene.marks.iter().chain(clipboard));
        let budget = PICTURE_BUDGET.saturating_sub(used);
        if budget < 4096 {
            self.hint = tr!(
                "Image layer limit reached",
                "Достигнут лимит слоёв с изображениями"
            )
            .into();
            cx.notify();
            return;
        }
        self.loading = true;
        self.hint = tr!("Inserting image…", "Вставляю изображение…").into();
        cx.notify();
        let generation = self.generation;
        let worker = cx.background_spawn(async move {
            match source {
                PixelsSource::Image(input) => decode(input, budget),
                PixelsSource::Emoji(glyph) => emoji::rasterize(glyph, budget),
            }
        });
        cx.spawn(async move |weak, cx| {
            let result = worker.await;
            let _ = weak.update(cx, |s, cx| {
                s.loading = false;
                cx.notify();
                if generation != s.generation || !s.picture_ready() {
                    s.hint.clear();
                    return;
                }
                let Ok(pic) = result else {
                    if is_emoji {
                        s.hint = tr!(
                            "Windows couldn't draw this emoji. Try another.",
                            "Windows не удалось отобразить эмодзи. Попробуйте другой."
                        )
                        .into();
                        return;
                    }
                    s.hint = tr!(
                        "Cannot read this image. Try a smaller PNG",
                        "Не удалось прочитать изображение. Попробуйте PNG поменьше"
                    )
                    .into();
                    return;
                };
                let Some(i) = insert(&mut s.scene, &mut s.history, placement, pic) else {
                    return;
                };
                s.selected = Some(i);
                s.tool = Tool::Move;
                s.hint = tr!(
                    "Drag to move · Shift+wheel to resize",
                    "Перетащите картинку · Shift+колесо для размера"
                )
                .into();
                s.refresh(cx)
            });
        })
        .detach();
    }
}
#[cfg(test)]
mod tests {
    use super::{Arc, History, Input, Mark, Placement, Rect, Tool, decode, insert};
    use crate::region::tests::selection;
    use image::{Rgba, RgbaImage};

    #[test]
    fn click_frame_and_center_target_individual_regions() {
        let mut scene = selection();
        scene.marks.push(Mark {
            points: vec![(80, 5), (100, 25)],
            ..scene.crop.clone()
        });
        let at = |placement: Placement| placement.destination(&scene, (16, 8));
        assert_eq!(
            at(Placement::Center),
            Some(Rect {
                x: 37,
                y: 31,
                w: 16,
                h: 8
            })
        );
        assert_eq!(at(Placement::At((75, 15))), None);
        assert_eq!(at(Placement::EmojiAt((75, 15))), None);
        let emoji = Placement::EmojiAt((99, 24))
            .destination(&scene, (256, 256))
            .unwrap();
        assert_eq!((emoji.w, emoji.h), (20, 20));
        assert_eq!((emoji.x, emoji.y), (80, 5));
        assert_eq!(
            at(Placement::At((99, 24))),
            Some(Rect {
                x: 84,
                y: 17,
                w: 16,
                h: 8
            })
        );
        let click = Placement::drawn(Rect {
            x: 80,
            y: 5,
            w: 1,
            h: 1,
        });
        assert_eq!(
            at(click),
            Some(Rect {
                x: 80,
                y: 5,
                w: 16,
                h: 8
            })
        );
        let frame = Placement::drawn(Rect {
            x: 14,
            y: 10,
            w: 46,
            h: 40,
        });
        assert_eq!(
            at(frame),
            Some(Rect {
                x: 20,
                y: 20,
                w: 40,
                h: 20
            })
        );
        scene.marks[0].tool = Tool::Oval;
        assert!(click.destination(&scene, (16, 8)).is_none());
    }

    #[test]
    fn replace_preserves_order_center_and_undoable_pixels() {
        let mut scene = selection();
        let mut history = History::default();
        let before = scene.flatten();
        let add = RgbaImage::from_pixel(20, 10, Rgba([255, 0, 0, 255]));
        let index = insert(&mut scene, &mut history, Placement::Center, add).unwrap();
        let original = scene.flatten();
        assert_ne!(before, original);
        let first = scene.marks[index].picture.clone().unwrap();
        history.add(
            &mut scene.marks,
            Mark {
                tool: Tool::Hide,
                points: vec![(44, 34), (46, 36)],
                ..scene.crop.clone()
            },
        );
        let replacement = RgbaImage::from_pixel(10, 20, Rgba([0, 55, 255, 255]));
        assert_eq!(
            insert(
                &mut scene,
                &mut history,
                Placement::Replace(index),
                replacement
            ),
            Some(0)
        );
        assert_eq!(scene.marks.len(), 2);
        assert_eq!(
            scene.marks[0].bounds(),
            Rect {
                x: 43,
                y: 30,
                w: 5,
                h: 10
            }
        );
        assert!(scene.marks[1].tool == Tool::Hide);
        let changed = scene.flatten();
        assert_eq!(history.picture_bytes(scene.marks.iter()), 1600);
        history.apply(&mut scene.marks, false);
        assert!(Arc::ptr_eq(
            &first,
            scene.marks[0].picture.as_ref().unwrap()
        ));
        history.apply(&mut scene.marks, true);
        assert_eq!(changed, scene.flatten());
        for _ in 0..3 {
            history.apply(&mut scene.marks, false);
        }
        assert_eq!(before, scene.flatten());
        assert_eq!(history.picture_bytes(scene.marks.iter()), 0);
    }

    #[test]
    fn file_layers_honor_camera_orientation() {
        use image::ImageEncoder;
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("orientation.jpg");
        let mut writer =
            image::codecs::jpeg::JpegEncoder::new(std::fs::File::create(&file).unwrap());
        writer
            .set_exif_metadata(vec![
                73, 73, 42, 0, 8, 0, 0, 0, 1, 0, 18, 1, 3, 0, 1, 0, 0, 0, 6, 0, 0, 0, 0, 0, 0, 0,
            ])
            .unwrap();
        writer
            .encode(&[64; 18], 2, 3, image::ExtendedColorType::Rgb8)
            .unwrap();
        drop(writer);
        assert_eq!(
            decode(Input::File(file), 4096).unwrap().dimensions(),
            (3, 2)
        );
    }

    #[test]
    fn layer_decode_caps_retained_bytes_and_scrubs_hidden_color() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("layer.png");
        RgbaImage::from_pixel(4096, 2, Rgba([10, 55, 90, 0]))
            .save(&path)
            .unwrap();
        let layer = decode(Input::File(path.clone()), 4096).unwrap();
        assert!(layer.len() <= 4096);
        assert!(layer.as_raw().iter().all(|v| *v == 0));
        std::fs::write(&path, b"wrong format").unwrap();
        assert!(decode(Input::File(path), 4096).is_err());
    }
}
