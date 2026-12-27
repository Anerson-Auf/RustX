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
    Review(image::RgbImage),
}

pub fn finish_frame(frame: image::RgbImage, cfg: &Config) -> Result<FrameResult> {
    use crate::workflow::Output;
    if cfg.review || cfg.effects {
        return Ok(FrameResult::Review(frame));
    }
    let rgba = |img| image::DynamicImage::ImageRgb8(img).into_rgba8();
    Ok(match cfg.output {
        Output::Pin => FrameResult::Pin(editor::render(rgba(frame))),
        Output::Ocr => {
            FrameResult::Clipboard(ClipboardItem::new_string(recognize::text(rgba(frame))?))
        }
        Output::Qr => {
            FrameResult::Clipboard(ClipboardItem::new_string(recognize::qr(rgba(frame))?))
        }
        Output::Save => FrameResult::Saved(media::save(frame, cfg)?),
        Output::Choose => FrameResult::Review(frame),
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
