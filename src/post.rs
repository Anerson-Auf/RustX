use crate::{config::Config, editor, media, recognize};
use anyhow::Result;
use gpui_kit::{ClipboardItem, RenderImage};
use serde::{Deserialize, Serialize};
use std::{path::Path, sync::Arc};

pub enum FrameResult {
    Saved(std::path::PathBuf),
    SaveAs(image::RgbImage),
    Clipboard(ClipboardItem),
    Pin(Arc<RenderImage>),
    PinAndCopy(Arc<RenderImage>, ClipboardItem),
    Review(image::RgbImage),
    Photo(crate::darkroom::Photo),
}

pub fn pin_frame(mut frame: image::RgbaImage, cfg: &Config) -> Result<FrameResult> {
    if cfg.output != crate::workflow::Output::PinAndCopy {
        return Ok(FrameResult::Pin(editor::render(frame)));
    }
    // Encode before render converts the same pixel buffer to BGRA for GPUI.
    editor::clear_transparent(&mut frame);
    let mut buffer = std::io::Cursor::new(Vec::new());
    frame.write_to(&mut buffer, image::ImageFormat::Png)?;
    let item = ClipboardItem::new_image(&gpui_kit::Image::from_bytes(
        gpui_kit::ImageFormat::Png,
        buffer.into_inner(),
    ));
    Ok(FrameResult::PinAndCopy(editor::render(frame), item))
}

pub fn finish_frame(frame: image::RgbImage, cfg: &Config) -> Result<FrameResult> {
    use crate::workflow::Output;
    if cfg.review || cfg.effects {
        return Ok(FrameResult::Review(frame));
    }
    let rgba = |img| image::DynamicImage::ImageRgb8(img).into_rgba8();
    Ok(match cfg.output {
        Output::Pin | Output::PinAndCopy => pin_frame(rgba(frame), cfg)?,
        Output::Ocr => {
            FrameResult::Clipboard(ClipboardItem::new_string(recognize::text(rgba(frame))?))
        }
        Output::Qr => {
            FrameResult::Clipboard(ClipboardItem::new_string(recognize::qr(rgba(frame))?))
        }
        Output::Save => FrameResult::Saved(media::save(frame, cfg)?),
        Output::Choose => FrameResult::Review(frame),
        Output::PhotoEditor => FrameResult::Photo(crate::darkroom::Photo::from_image(rgba(frame))?),
        Output::SaveAs => FrameResult::SaveAs(frame),
        Output::Copy => {
            let mut buffer = std::io::Cursor::new(Vec::new());
            frame.write_to(&mut buffer, image::ImageFormat::Png)?;
            FrameResult::Clipboard(ClipboardItem::new_image(&gpui_kit::Image::from_bytes(
                gpui_kit::ImageFormat::Png,
                buffer.into_inner(),
            )))
        }
    })
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Clipboard {
    #[default]
    Image,
    Attachment,
    File,
    Folder,
    Ocr,
    Qr,
}

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Tasks {
    pub clipboard: Clipboard,
    pub reveal: bool,
    pub pin: bool,
    pub thumbnail: bool,
    pub link_qr: bool,
}
impl Tasks {
    pub fn apply_sharex_actions(&mut self, actions: &str) -> bool {
        let has = |action| actions.split(',').any(|a| a.trim() == action);
        self.reveal = has("ShowInExplorer") || has("ShowFileInExplorer");
        self.pin = has("PinToScreen");
        self.thumbnail = has("SaveThumbnailImageToFile");
        self.clipboard = if has("CopyFileToClipboard") {
            Clipboard::Attachment
        } else if has("CopyFilePathToClipboard") {
            Clipboard::File
        } else if has("CopyFolderPathToClipboard") {
            Clipboard::Folder
        } else if has("OCR") || has("DoOCR") {
            Clipboard::Ocr
        } else if has("ScanQRCode") {
            Clipboard::Qr
        } else {
            Clipboard::Image
        };
        self.clipboard != Clipboard::Image || has("CopyImageToClipboard")
    }
}
pub struct LocalResult {
    pub item: Option<ClipboardItem>,
    pub pin: Option<Arc<RenderImage>>,
}
pub fn process(path: &Path, cfg: &Config, video: bool) -> Result<LocalResult> {
    let tasks = cfg.tasks;
    let mut result = LocalResult {
        item: None,
        pin: None,
    };
    if cfg.copy {
        let text = match tasks.clipboard {
            Clipboard::File => Some(path.to_string_lossy().to_string()),
            Clipboard::Folder => path.parent().map(|p| p.to_string_lossy().to_string()),
            Clipboard::Image if !video => {
                result.item = Some(ClipboardItem::new_image(&media::clipboard(path)?));
                None
            }
            Clipboard::Ocr if !video => Some(recognize::text(crate::utilities::read(path)?)?),
            Clipboard::Qr if !video => Some(recognize::qr(crate::utilities::read(path)?)?),
            _ => None,
        };
        if let Some(text) = text {
            result.item = Some(ClipboardItem::new_string(text))
        }
    }
    if !video && (tasks.pin || tasks.thumbnail) {
        let img = crate::utilities::read(path)?;
        if tasks.thumbnail {
            let mut cfg = cfg.clone();
            cfg.folder.push("Thumbnails");
            let (w, h) = img.dimensions();
            let scale = 512.0_f64 / w.max(h).max(512) as f64;
            let thumbnail = image::imageops::thumbnail(
                &img,
                ((w as f64 * scale).round() as u32).max(1),
                ((h as f64 * scale).round() as u32).max(1),
            );
            media::save_alpha(thumbnail, &cfg)?;
        }
        if tasks.pin {
            result.pin = Some(editor::render(img))
        }
    }
    Ok(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflow::{Output, Workflow};

    #[test]
    fn photo_editor_receives_pixels_without_local_or_remote_publication() {
        let dir = tempfile::tempdir().unwrap();
        let mut cfg = Config {
            folder: dir.path().to_owned(),
            auto: true,
            ..Default::default()
        };
        let task = serde_json::json!({"AfterCaptureJob":"OpenInPhotoEditor, UploadImageToHost"});
        Workflow::import(&task, true, &mut 0).apply(&mut cfg);
        assert!(cfg.output == Output::PhotoEditor && !cfg.auto);
        let frame = image::RgbImage::from_pixel(32, 16, image::Rgb([124, 67, 13]));
        let FrameResult::Photo(doc) = finish_frame(frame.clone(), &cfg).unwrap() else {
            panic!("expected a photo")
        };
        assert_eq!(doc.size(), [32., 16.]);
        assert_eq!(doc.flatten()[(0, 0)].0, [124, 67, 13, 255]);
        cfg.review = true;
        assert!(matches!(
            finish_frame(frame, &cfg).unwrap(),
            FrameResult::Review(_)
        ));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn pin_and_copy_preserves_alpha_without_saving_or_uploading() {
        let dir = tempfile::tempdir().unwrap();
        let mut cfg = Config {
            folder: dir.path().into(),
            auto: true,
            ..Default::default()
        };
        let task = serde_json::json!({
            "UseDefaultAfterCaptureJob":false,
            "AfterCaptureJob":"CopyImageToClipboard, PinToScreen"
        });
        Workflow::import(&task, false, &mut 0).apply(&mut cfg);
        assert!(cfg.output == Output::PinAndCopy && !cfg.auto);
        assert!(cfg.output.finish() == crate::region::Finish::Pin);
        let mut frame = image::RgbaImage::from_pixel(8, 8, image::Rgba([90, 2, 31, 127]));
        frame[(0, 0)] = image::Rgba([1, 2, 3, 0]);
        let FrameResult::PinAndCopy(pin, item) = pin_frame(frame, &cfg).unwrap() else {
            panic!("expected both results");
        };
        let gpui_kit::ClipboardEntry::Image(img) = &item.entries[0] else {
            panic!("expected PNG");
        };
        let png = image::load_from_memory(&img.bytes).unwrap().to_rgba8();
        assert_eq!(png[(0, 0)].0, [0; 4]);
        assert_eq!(png[(1, 0)].0, [90, 2, 31, 127]);
        assert_eq!(
            &pin.as_bytes(0).unwrap()[..8],
            &[0, 0, 0, 0, 31, 2, 90, 127]
        );
        let capture = |cfg: &Config| finish_frame(image::RgbImage::new(8, 8), cfg).unwrap();
        assert!(matches!(capture(&cfg), FrameResult::PinAndCopy(..)));
        cfg.review = true;
        assert!(matches!(capture(&cfg), FrameResult::Review(_)));
        cfg.review = false;
        cfg.output = Output::Pin;
        assert!(matches!(capture(&cfg), FrameResult::Pin(_)));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn import_actions_and_keep_thumbnails_local() {
        let dir = tempfile::tempdir().unwrap();
        let mut cfg = Config {
            folder: dir.path().to_path_buf(),
            ..Config::default()
        };
        cfg.copy = cfg.tasks.apply_sharex_actions(
            "PinToScreen, SaveThumbnailImageToFile, CopyFilePathToClipboard, ShowInExplorer",
        );
        assert!(cfg.copy && cfg.tasks.reveal && cfg.tasks.pin);
        let path = media::save(image::RgbImage::new(1024, 256), &cfg).unwrap();
        let result = process(&path, &cfg, false).unwrap();
        assert_eq!(result.item.unwrap().text().unwrap(), path.to_string_lossy());
        assert_eq!(result.pin.unwrap().size(0).width.0, 1024);
        let thumb = std::fs::read_dir(dir.path().join("Thumbnails"))
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        assert_eq!(image::image_dimensions(thumb).unwrap(), (512, 128));
    }
}
