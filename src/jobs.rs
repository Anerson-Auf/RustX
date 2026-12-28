use crate::clips::{Clip, Format};
use crate::utilities::Operation;

pub const GROUPS: [&[&str]; 5] = [
    &[
        "RectangleRegion",
        "RectangleTransparent",
        "PrintScreen",
        "ActiveWindow",
        "Monitor",
        "WindowMenu",
        "LastRegion",
        "CustomRegion",
        "ScrollingCapture",
        "AutoScrollingCapture",
        "AutoCapture",
        "StartAutoCapture",
        "StopAutoCapture",
    ],
    &[
        "ScreenRecorder",
        "ScreenRecorderGIF",
        "ScreenRecorderActiveWindow",
        "ScreenRecorderGIFActiveWindow",
        "ScreenRecorderFollowWindow",
        "ScreenRecorderGIFFollowWindow",
        "ScreenRecorderCustomRegion",
        "ScreenRecorderGIFCustomRegion",
        "StartScreenRecorder",
        "StartScreenRecorderGIF",
        "PauseScreenRecording",
        "ReframeRecording",
        "StopScreenRecording",
        "AbortScreenRecording",
    ],
    &[
        "ImageEditor",
        "PhotoEditor",
        "PixelEditor",
        "ImageViewer",
        "BackgroundRemover",
        "AnalyzeImage",
        "ImageEffects",
        "ImageBeautifier",
        "ImageEditorFromClipboard",
        "PinToScreenMenu",
        "PinToScreen",
        "PinToScreenFromFile",
        "PinToScreenFromClipboard",
        "PinToScreenCloseAll",
        "ColorPicker",
        "Ruler",
        "MouseHighlighter",
        "OCR",
        "ScanQR",
        "QRCode",
    ],
    &[
        "ImageCombiner",
        "ImageComparer",
        "ImageConverter",
        "ImageResizer",
        "ImageSplitter",
        "ImageWatermark",
        "IconConverter",
        "ImageThumbnailer",
        "StripMetadata",
        "Metadata",
        "HashCheck",
        "VideoTrimmer",
        "AnimatedGifTrimmer",
        "VideoThumbnailer",
        "VideoConverter",
        "GifConverter",
        "MonitorTest",
        "NetworkMonitor",
        "InspectWindow",
        "BorderlessWindow",
        "ActiveWindowBorderless",
        "ActiveWindowTopMost",
    ],
    &[
        "FileUpload",
        "FolderUpload",
        "IndexFolder",
        "DragDropUpload",
        "UploadURL",
        "StopUploads",
        "UploadText",
        "ClipboardUpload",
        "ClipboardUploadWithContentViewer",
        "ShortenURL",
        "FormatClipboardURL",
        "LastUpload",
        "OpenMainWindow",
        "OpenScreenshotsFolder",
        "OpenHistory",
        "OpenImageHistory",
        "DisableHotkeys",
        "ToggleActionsToolbar",
        "ToggleTrayMenu",
        "ExitShareX",
    ],
];

pub fn window_tool(job: &str) -> bool {
    matches!(
        job,
        "InspectWindow" | "BorderlessWindow" | "ActiveWindowBorderless" | "ActiveWindowTopMost"
    )
}
pub fn local_tool(job: &str) -> bool {
    crate::photos::Kind::from_job(job).is_some()
        || matches!(
            job,
            "BackgroundRemover"
                | "AnalyzeImage"
                | "MonitorTest"
                | "NetworkMonitor"
                | "PhotoEditor"
                | "PixelEditor"
                | "ImageViewer"
                | "Metadata"
                | "StripMetadata"
        )
        || window_tool(job)
        || matches!(
            job,
            "DisableHotkeys" | "ToggleActionsToolbar" | "ToggleTrayMenu" | "ExitShareX"
        )
}
pub fn file_upload(job: &str) -> bool {
    matches!(
        job,
        "FileUpload" | "FolderUpload" | "DragDropUpload" | "UploadURL"
    )
}

pub fn imported(name: &str) -> Option<&'static str> {
    let name = match name {
        "ActiveMonitor" => "Monitor",
        "ClipboardViewer" => "ClipboardUploadWithContentViewer",
        "ScreenColorPicker" => "ColorPicker",
        "ClassicRuler" => "Ruler",
        "QRCodeDecodeFromScreen" | "QRCodeScanRegion" => "ScanQR",
        "PinToScreenFromScreen" => "PinToScreen",
        "PinToScreen" => "PinToScreenMenu",
        "CustomWindow" => "WindowMenu",
        name => name,
    };
    GROUPS
        .into_iter()
        .flatten()
        .copied()
        .find(|job| *job == name)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Area {
    Choose,
    Window,
    FollowWindow,
    Fixed,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Recorder {
    pub gif: bool,
    pub area: Area,
    pub start_only: bool,
}
impl Recorder {
    pub fn from_job(name: &str) -> Option<Self> {
        let (gif, area, start_only) = match name {
            "ScreenRecorder" => (false, Area::Choose, false),
            "ScreenRecorderGIF" => (true, Area::Choose, false),
            "StartScreenRecorder" => (false, Area::Choose, true),
            "StartScreenRecorderGIF" => (true, Area::Choose, true),
            "ScreenRecorderActiveWindow" => (false, Area::Window, false),
            "ScreenRecorderGIFActiveWindow" => (true, Area::Window, false),
            "ScreenRecorderFollowWindow" => (false, Area::FollowWindow, false),
            "ScreenRecorderGIFFollowWindow" => (true, Area::FollowWindow, false),
            "ScreenRecorderCustomRegion" => (false, Area::Fixed, false),
            "ScreenRecorderGIFCustomRegion" => (true, Area::Fixed, false),
            _ => return None,
        };
        Some(Self {
            gif,
            area,
            start_only,
        })
    }
}
pub fn utility(name: &str) -> Option<Operation> {
    Some(match name {
        "ImageCombiner" => Operation::JoinV,
        "ImageComparer" => Operation::Diff,
        "ImageThumbnailer" => Operation::Small,
        "StripMetadata" => Operation::Strip,
        "HashCheck" => Operation::Digest,
        "VideoConverter" => Operation::Clip(Clip::new(Format::Mp4, "0", "").ok()?),
        "GifConverter" => Operation::Clip(Clip::new(Format::Gif, "0", "").ok()?),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shortcut_names_match_sharex() {
        for (alias, job) in [
            ("ScrollingCapture", "ScrollingCapture"),
            ("AutoScrollingCapture", "AutoScrollingCapture"),
            ("ActiveMonitor", "Monitor"),
            ("RectangleTransparent", "RectangleTransparent"),
            ("UploadURL", "UploadURL"),
            ("UploadText", "UploadText"),
            ("ScreenColorPicker", "ColorPicker"),
            ("PinToScreenFromScreen", "PinToScreen"),
            ("PinToScreen", "PinToScreenMenu"),
            ("QRCodeScanRegion", "ScanQR"),
            ("ClassicRuler", "Ruler"),
            ("ClipboardViewer", "ClipboardUploadWithContentViewer"),
            ("FormatClipboardURL", "FormatClipboardURL"),
            ("LastUpload", "LastUpload"),
        ] {
            assert_eq!(imported(alias), Some(job));
        }
        assert_eq!(imported("UnknownAction"), None);
        for &name in GROUPS[1] {
            assert_eq!(imported(name), Some(name));
            if !name.ends_with("Recording") {
                let rec = Recorder::from_job(name).unwrap();
                assert_eq!(rec.gif, name.contains("GIF"));
                assert_eq!(rec.start_only, name.starts_with("Start"));
                assert_eq!(rec.area == Area::Fixed, name.ends_with("CustomRegion"));
                assert_eq!(
                    rec.area == Area::FollowWindow,
                    name.ends_with("FollowWindow")
                );
                assert_eq!(rec.area == Area::Window, name.ends_with("ActiveWindow"));
            }
        }
        for &name in GROUPS[3] {
            assert!(
                window_tool(name)
                    || matches!(name, "MonitorTest" | "NetworkMonitor" | "Metadata")
                    || utility(name).is_some()
                    || crate::photos::Kind::from_job(name).is_some()
                    || crate::clips::timeline::Action::parse(name).is_some()
            );
            assert_eq!(imported(name), Some(name))
        }
    }
}
