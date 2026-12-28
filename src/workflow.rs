use crate::{
    config::{Binding, Config},
    native::Rect,
    post::{Clipboard, Tasks},
    region::{Finish, Remembered},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{path::PathBuf, sync::Arc};

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Output {
    #[default]
    Save,
    SaveAs,
    Choose,
    Copy,
    Pin,
    PinAndCopy,
    PhotoEditor,
    Ocr,
    Qr,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Delivery {
    Local,
    ReviewRecording,
    Send,
}
impl Output {
    pub fn delivery(self, auto: bool, video: bool, explicit: bool) -> Delivery {
        if explicit {
            Delivery::Send
        } else if !auto || self == Self::PhotoEditor {
            Delivery::Local
        } else if self != Self::Choose {
            Delivery::Send
        } else if video {
            Delivery::ReviewRecording
        } else {
            Delivery::Local
        }
    }
    pub fn finish(self) -> Finish {
        match self {
            Self::Save | Self::PhotoEditor => Finish::Save,
            Self::SaveAs => Finish::SaveAs,
            Self::Choose => Finish::Choose,
            Self::Copy => Finish::Copy,
            Self::Pin | Self::PinAndCopy => Finish::Pin,
            Self::Ocr => Finish::Ocr,
            Self::Qr => Finish::ScanQr,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Save => tr!("Save", "Сохранить"),
            Self::PhotoEditor => tr!("Photo editor", "Фоторедактор"),
            Self::SaveAs => tr!("Save as…", "Сохранить как…"),
            Self::Choose => tr!("Ask each time", "Спрашивать"),
            Self::Copy => tr!("Copy only", "Только в буфер"),
            Self::Pin => tr!("Pin only", "Закрепить"),
            Self::PinAndCopy => tr!("Pin and copy", "Закрепить и скопировать"),
            Self::Ocr => tr!("Copy text", "Распознать текст"),
            Self::Qr => tr!("Read QR", "Прочитать QR"),
        }
    }
}

// RustX profiles and ShareX imports store seconds. Keep integer milliseconds
// internally so fractional settings survive every capture path.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(from = "f64")]
pub struct CaptureDelay(u32);

impl From<f64> for CaptureDelay {
    fn from(seconds: f64) -> Self {
        Self((seconds.clamp(0., 60.) * 1000.).round() as u32)
    }
}

impl CaptureDelay {
    pub fn millis(self) -> u32 {
        self.0
    }

    pub fn seconds(self) -> f64 {
        f64::from(self.0) / 1000.
    }

    pub fn presets() -> [Self; 4] {
        [Self(0), Self(2000), Self(5000), Self(10_000)]
    }
}

impl Serialize for CaptureDelay {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if self.0.is_multiple_of(1000) {
            serializer.serialize_u32(self.0 / 1000)
        } else {
            serializer.serialize_f64(self.seconds())
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioInput {
    Off,
    DirectShow(String),
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Workflow {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window_title: Option<String>,
    pub work_area: Option<bool>,
    pub close_after_frame: Option<bool>,
    pub folder: Option<PathBuf>,
    pub image_format: Option<String>,
    pub quality: Option<u8>,
    pub region: Option<Remembered>,
    pub delay: Option<CaptureDelay>,
    pub cursor: Option<bool>,
    pub record_cursor: Option<bool>,
    pub record_highlight: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio: Option<AudioInput>,
    pub highlighter: Option<crate::highlight::Options>,
    pub quick: Option<bool>,
    pub sheet: Option<crate::clips::timeline::Sheet>,
    pub cutout: Option<crate::cutout::Options>,
    pub vision: Option<Arc<crate::vision::Options>>,
    pub pin_options: Option<crate::region::PinOptions>,
    pub detect_windows: Option<bool>,
    pub detect_controls: Option<bool>,
    pub guides: crate::region::Guides,
    pub pixel_template: Option<Arc<str>>,
    pub tool_layout: Option<Arc<crate::region::ToolLayout>>,
    pub video_fps: Option<u8>,
    pub gif_fps: Option<u8>,
    pub record_ms: Option<u32>,
    pub record_delay_ms: Option<u32>,
    pub encoding: crate::recording::Encoding,
    pub output: Option<Output>,
    pub copy: Option<bool>,
    pub clipboard: Option<Clipboard>,
    pub reveal: Option<bool>,
    pub pin: Option<bool>,
    pub thumbnail: Option<bool>,
    pub link_qr: Option<bool>,
    pub copy_url: Option<bool>,
    pub clipboard_url: Option<crate::download::ClipboardUrl>,
    pub clipboard_index: Option<bool>,
    pub indexer: Option<crate::indexer::Options>,
    pub files: crate::file_rules::Rules,
    pub after: crate::links::Policy,
    pub review: Option<bool>,
    pub effects: Option<bool>,
    pub preset: Option<Vec<crate::effects::Effect>>,
    pub upload: Option<bool>,
    #[serde(rename = "clipboard_routes")]
    pub routes: Option<[Option<usize>; 3]>,
    pub shortener: LinkRoute,
    pub sharer: LinkRoute<crate::links::ShareVia>,
}
#[derive(Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkRoute<T = usize> {
    #[default]
    Inherit,
    Profile(T),
    Missing,
}
impl<T: Copy> LinkRoute<T> {
    fn remap(&mut self, shift: impl FnOnce(T) -> Option<T>) {
        if let Self::Profile(n) = *self {
            *self = shift(n).map_or(Self::Missing, Self::Profile);
        }
    }
}
pub(crate) fn rectangle(value: &Value) -> Option<Remembered> {
    let [x, y, w, h] = if let Some(raw) = value.as_str() {
        let mut coords = raw.split(',').map(|n| n.trim().parse::<i32>().ok());
        let result = [
            coords.next()??,
            coords.next()??,
            coords.next()??,
            coords.next()??,
        ];
        if coords.next().is_some() {
            return None;
        }
        result
    } else {
        let get = |field: &str| i32::try_from(value[field].as_i64()?).ok();
        [get("X")?, get("Y")?, get("Width")?, get("Height")?]
    };
    if w < 2 || h < 2 || x.checked_add(w).is_none() || y.checked_add(h).is_none() {
        return None;
    }
    Some(Remembered::imported(Rect { x, y, w, h }))
}
fn local_folder(path: &str) -> Option<PathBuf> {
    let b = path.as_bytes();
    if b.len() < 3
        || !b[0].is_ascii_alphabetic()
        || b[1] != b':'
        || !matches!(b[2], b'/' | b'\\')
        || path[2..].contains([':', '*', '?', '|', '<', '>', '"', '%'])
        || path.chars().any(char::is_control)
        || path.split(['\\', '/']).any(|s| s == "..")
    {
        return None;
    }
    Some(PathBuf::from(path))
}
fn action(list: &str, name: &str) -> bool {
    list.split(',').any(|s| s.trim() == name)
}
impl Workflow {
    pub fn import(task: &Value, global: bool, skipped: &mut usize) -> Self {
        let overrides = |key: &str| global || task[key] == false;
        let mut flow = Self {
            files: crate::file_rules::Rules::import(task, global, skipped),
            ..Default::default()
        };
        if !global {
            flow.name = task["Description"]
                .as_str()
                .unwrap_or_default()
                .chars()
                .filter(|c| !c.is_control())
                .take(120)
                .collect();
            if task["OverrideScreenshotsFolder"] == true {
                flow.folder = local_folder(task["ScreenshotsFolder"].as_str().unwrap_or_default());
                *skipped += usize::from(flow.folder.is_none());
            }
        }
        if overrides("UseDefaultImageSettings") {
            let img = &task["ImageSettings"];
            if let Some(fmt) = img["ImageFormat"].as_str() {
                if matches!(fmt, "PNG" | "JPEG" | "BMP" | "WebP") {
                    flow.image_format = Some(fmt.into())
                } else {
                    *skipped += 1
                }
            }
            flow.quality = img["ImageJPEGQuality"]
                .as_u64()
                .map(|q| q.clamp(1, 100) as u8);
        }
        if overrides("UseDefaultToolsSettings") {
            flow.cutout =
                crate::cutout::Options::import(&task["ToolsSettings"]["BackgroundRemoverOptions"]);
            flow.vision =
                crate::vision::Options::import(&task["ToolsSettings"]["AIOptions"]).map(Arc::new);
            let frame = &task["ToolsSettings"]["BorderlessWindowSettings"];
            flow.work_area = frame["ExcludeTaskbarArea"].as_bool();
            flow.close_after_frame = frame["AutoCloseWindow"].as_bool();
            flow.indexer =
                crate::indexer::Options::import(&task["ToolsSettings"]["IndexerSettings"]);
            flow.highlighter = crate::highlight::Options::from_sharex(
                &task["ToolsSettings"]["MouseHighlighterOptions"],
            );
            flow.sheet = crate::clips::timeline::Sheet::from_sharex(
                &task["ToolsSettings"]["VideoThumbnailOptions"],
            );
            flow.pin_options = crate::region::PinOptions::from_sharex(
                &task["ToolsSettings"]["PinToScreenOptions"],
            );
        }
        if overrides("UseDefaultCaptureSettings") {
            let c = &task["CaptureSettings"];
            flow.cursor = c["ShowCursor"].as_bool();
            flow.record_cursor = c["ScreenRecordShowCursor"].as_bool();
            flow.record_highlight = c["ScreenRecordMouseHighlighter"].as_bool();
            let options = &c["RegionCaptureOptions"];
            flow.quick = options["QuickCapture"].as_bool();
            flow.detect_windows = options["DetectWindows"].as_bool();
            flow.detect_controls = options["DetectControls"].as_bool();
            flow.guides = crate::region::Guides::from_sharex(options);
            flow.tool_layout = crate::region::ToolLayout::import(options, skipped);
            if let Some(text) = options["CustomInfoText"].as_str() {
                if text.len() <= 256 {
                    flow.pixel_template = Some(Arc::from(text));
                } else {
                    flow.guides.custom_info = Some(false);
                    *skipped += 1;
                }
            }
            flow.delay = c["ScreenshotDelay"].as_f64().map(CaptureDelay::from);
            flow.video_fps = c["ScreenRecordFPS"].as_u64().map(|v| v.clamp(1, 60) as u8);
            flow.encoding = crate::recording::Encoding::from_sharex(&c["FFmpegOptions"]);
            if let Some(source) = c["FFmpegOptions"].get("AudioSource") {
                // A device name in a backup is not consent to record a local microphone.
                // Explicit silence must also override an existing local default.
                flow.audio = Some(AudioInput::Off);
                if let Some(name) = source.as_str().map(str::trim)
                    && !name.is_empty()
                    && !name.eq_ignore_ascii_case("none")
                {
                    *skipped += 1;
                }
            }
            flow.record_delay_ms = c["ScreenRecordStartDelayEnabled"].as_bool().map(|enabled| {
                if enabled {
                    (1000.
                        * c["ScreenRecordStartDelay"]
                            .as_f64()
                            .unwrap_or(3.)
                            .clamp(0., 60.))
                    .round() as u32
                } else {
                    0
                }
            });
            flow.gif_fps = c["GIFFPS"].as_u64().map(|v| v.clamp(1, 30) as u8);
            flow.record_ms = c["ScreenRecordFixedDuration"].as_bool().map(|fixed| {
                if fixed {
                    (1000.
                        * c["ScreenRecordDuration"]
                            .as_f64()
                            .unwrap_or(3.)
                            .clamp(1., 3600.))
                    .round() as u32
                } else {
                    0
                }
            });
            flow.region = rectangle(&c["CaptureCustomRegion"]);
        }
        if overrides("UseDefaultAfterCaptureJob")
            && let Some(list) = task["AfterCaptureJob"].as_str()
        {
            let mut tasks = Tasks::default();
            let copy = tasks.apply_sharex_actions(list);
            flow.copy = Some(copy);
            flow.clipboard = Some(tasks.clipboard);
            flow.pin = Some(tasks.pin);
            flow.thumbnail = Some(tasks.thumbnail);
            flow.reveal = Some(tasks.reveal);
            flow.review = Some(action(list, "AnnotateImage") || action(list, "ShowImageEditor"));
            let effects = action(list, "AddImageEffects");
            let decorate = action(list, "BeautifyImage");
            flow.effects = Some(effects || decorate);
            if decorate || (effects && overrides("UseDefaultImageSettings")) {
                let mut steps = Vec::new();
                if decorate {
                    steps.extend(crate::effects::FRAME)
                }
                if effects {
                    match crate::effects::selected(&task["ImageSettings"]) {
                        Ok(selected) if steps.len() + selected.len() <= crate::effects::LIMIT => {
                            steps.extend(selected)
                        }
                        _ => {
                            steps.clear();
                            *skipped += 1;
                        }
                    }
                }
                flow.preset = Some(steps);
            }
            let upload = action(list, "UploadImageToHost");
            let photo = action(list, "OpenInPhotoEditor");
            flow.upload = Some(upload && !photo);
            let save = action(list, "SaveImageToFile")
                || action(list, "SaveImageToFileWithDialog")
                || upload
                || tasks.reveal
                || tasks.thumbnail;
            flow.output = Some(if photo {
                Output::PhotoEditor
            } else if action(list, "ShowQuickTaskMenu")
                || action(list, "ShowAfterCaptureWindow")
                || (upload && action(list, "ShowBeforeUploadWindow"))
            {
                Output::Choose
            } else if action(list, "SaveImageToFileWithDialog") {
                Output::SaveAs
            } else if save {
                Output::Save
            } else if tasks.pin && copy && tasks.clipboard == Clipboard::Image {
                Output::PinAndCopy
            } else if tasks.pin {
                Output::Pin
            } else if copy {
                match tasks.clipboard {
                    Clipboard::Image => Output::Copy,
                    Clipboard::Attachment => Output::Save,
                    Clipboard::Ocr => Output::Ocr,
                    Clipboard::Qr => Output::Qr,
                    _ => Output::Save,
                }
            } else {
                Output::Save
            });
        }
        if overrides("UseDefaultAfterUploadJob")
            && let Some(list) = task["AfterUploadJob"].as_str()
        {
            flow.link_qr = Some(action(list, "ShowQRCode"));
            flow.copy_url = Some(action(list, "CopyURLToClipboard"));
            flow.after.panel = Some(
                action(list, "ShowAfterUploadWindow")
                    || action(list, "ShareURL")
                    || action(list, "OpenURL"),
            );
            flow.after.shorten = Some(action(list, "UseURLShortener"));
        }
        if overrides("UseDefaultUploadSettings") {
            flow.clipboard_url = crate::download::ClipboardUrl::import(&task["UploadSettings"]);
            flow.clipboard_index =
                task["UploadSettings"]["ClipboardUploadAutoIndexFolder"].as_bool();
        }
        if overrides("UseDefaultAdvancedSettings") {
            let v = &task["AdvancedSettings"];
            flow.after.threshold = v["AutoShortenURLLength"].as_u64().map(|n| n as usize);
            flow.after.close = v["AutoCloseAfterUploadForm"].as_bool();
            if let Some(fmt) = v["ClipboardContentFormat"].as_str() {
                if fmt.trim().is_empty() {
                    flow.after.format = Some(crate::links::DEFAULT.into())
                } else if crate::links::valid_format(fmt) {
                    flow.after.format = Some(fmt.into())
                } else {
                    *skipped += 1;
                    flow.after.format = Some(crate::links::DEFAULT.into())
                }
            }
        }
        // Preset selection belongs to the image settings. A shortcut can enable
        // effects even when they are disabled for the default capture job.
        let image = &task["ImageSettings"];
        if flow.preset.is_none()
            && overrides("UseDefaultImageSettings")
            && image["ImageEffectPresets"].is_array()
        {
            match crate::effects::selected(image) {
                Ok(ops) => flow.preset = Some(ops),
                Err(_) => {
                    flow.preset = Some(Vec::new());
                    if task["Job"] == "ImageEffects" {
                        *skipped += 1
                    }
                }
            }
        }
        flow
    }
    pub fn apply(&self, cfg: &mut Config) {
        self.files.overlay(&mut cfg.files);
        self.after.apply(&mut cfg.after);
        if let Some(opt) = &self.indexer {
            cfg.indexer.clone_from(opt);
        }
        if let Some(opt) = &self.cutout {
            cfg.cutout.clone_from(opt);
        }
        if let Some(opt) = &self.vision {
            cfg.vision.clone_from(opt);
        }
        self.guides.apply(&mut cfg.guides);
        self.encoding.apply(&mut cfg.encoding);
        match &self.audio {
            None => {}
            Some(AudioInput::Off) => cfg.audio = None,
            Some(AudioInput::DirectShow(name)) => cfg.audio = Some(name.clone()),
        }
        if self.tool_layout.is_some() {
            cfg.tool_layout.clone_from(&self.tool_layout);
        }
        if self.pixel_template.is_some() {
            cfg.pixel_template.clone_from(&self.pixel_template);
        }
        macro_rules! assign{
            ($($field:ident),*)=>{$(if let Some(v)=self.$field{cfg.$field=v;})*}
        }
        if self.record_cursor.is_some() {
            cfg.record_cursor = self.record_cursor;
        }
        assign!(
            work_area,
            close_after_frame,
            record_highlight,
            highlighter,
            quality,
            delay,
            cursor,
            quick,
            detect_windows,
            detect_controls,
            sheet,
            pin_options,
            video_fps,
            gif_fps,
            record_ms,
            record_delay_ms,
            copy,
            copy_url,
            clipboard_url,
            clipboard_index,
            review,
            effects,
            output
        );
        if let Some(steps) = &self.preset {
            cfg.preset.clone_from(steps)
        }
        if let Some(folder) = &self.folder {
            cfg.folder.clone_from(folder)
        }
        if let Some(format) = &self.image_format {
            cfg.format.clone_from(format)
        }
        if self.region.is_some() {
            cfg.region = self.region.clone()
        }
        cfg.auto &= self.upload.unwrap_or(true);
        if let Some(v) = self.clipboard {
            cfg.tasks.clipboard = v
        }
        if let Some(v) = self.reveal {
            cfg.tasks.reveal = v
        }
        if let Some(v) = self.pin {
            cfg.tasks.pin = v
        }
        if let Some(v) = self.thumbnail {
            cfg.tasks.thumbnail = v
        }
        if let Some(v) = self.link_qr {
            cfg.tasks.link_qr = v
        }
    }
    pub fn default_folder(raw: &Value) -> Option<PathBuf> {
        local_folder(raw.as_str()?)
    }
}
impl Config {
    pub fn routes_for(&self, key: Option<&Binding>) -> [Option<usize>; 3] {
        let mut routes = [self.image, self.file, self.text];
        if let Some(key) = key {
            if let Some(map) = key.workflow.routes {
                routes = map;
            }
            if let Some(index) = key.profile {
                match key.job.as_str() {
                    "ShortenURL" => {}
                    "UploadText" | "IndexFolder" => routes[2] = Some(index),
                    _ => routes = [Some(index); 3],
                }
            }
        }
        for (slot, kind) in routes.iter_mut().zip(["img", "file", "text"]) {
            *slot = slot.filter(|&i| self.profiles.get(i).is_some_and(|p| p.supports(kind)));
        }
        routes
    }

    pub fn set_route(&mut self, i: usize, slot: usize, value: Option<usize>) -> bool {
        let Some(kind) = ["img", "file", "text"].get(slot) else {
            return false;
        };
        let Some(key) = self.keys.get(i) else {
            return false;
        };
        if value.is_some_and(|n| !self.profiles.get(n).is_some_and(|p| p.supports(kind))) {
            return false;
        }
        let mut routes = self.routes_for(Some(key));
        routes[slot] = value;
        self.keys[i].profile = None;
        self.keys[i].workflow.routes = Some(routes);
        true
    }

    pub fn remove_shortcut_profile(&mut self, removed: usize) {
        self.keys.retain_mut(|key| {
            if key.profile == Some(removed) {
                if matches!(
                    key.job.as_str(),
                    "ShortenURL" | "UploadText" | "IndexFolder"
                ) {
                    return false;
                }
                key.profile = None;
                key.workflow.routes = Some([None; 3]);
                key.workflow.upload = Some(false);
            }
            let shift = |n: usize| (n != removed).then(|| n - usize::from(n > removed));
            key.profile = key.profile.and_then(shift);
            key.workflow.shortener.remap(shift);
            key.workflow.sharer.remap(|via| via.removed(removed));
            if let Some(routes) = &mut key.workflow.routes {
                for slot in routes {
                    *slot = slot.and_then(shift);
                }
            }
            true
        });
    }

    // Capture workers share immutable profiles and never copy history or the hotkey table.
    pub fn snapshot(&self, binding: Option<&Binding>) -> Arc<Self> {
        let [image, file, text] = self.routes_for(binding);
        let mut cfg = Self {
            profiles: self.profiles.clone(),
            image,
            file,
            text,
            strict_routes: self.strict_routes,
            shortener: self.shortener,
            sharer: self.sharer,
            folder: self.folder.clone(),
            format: self.format.clone(),
            quality: self.quality,
            region: self.region.clone(),
            cursor: self.cursor,
            record_cursor: self.record_cursor,
            record_highlight: self.record_highlight,
            highlighter: self.highlighter,
            delay: self.delay,
            quick: self.quick,
            detect_windows: self.detect_windows,
            detect_controls: self.detect_controls,
            guides: self.guides,
            pixel_template: self.pixel_template.clone(),
            tool_layout: self.tool_layout.clone(),
            sheet: self.sheet,
            cutout: self.cutout.clone(),
            vision: self.vision.clone(),
            pin_options: self.pin_options,
            video_fps: self.video_fps,
            gif_fps: self.gif_fps,
            record_ms: self.record_ms,
            record_delay_ms: self.record_delay_ms,
            encoding: self.encoding,
            audio: self.audio.clone(),
            count: self.count,
            interval: self.interval,
            series_region: self.series_region,
            tasks: self.tasks,
            auto: self.auto,
            copy: self.copy,
            copy_url: self.copy_url,
            clipboard_url: self.clipboard_url,
            clipboard_index: self.clipboard_index,
            indexer: self.indexer.clone(),
            binary_units: self.binary_units,
            files: self.files.clone(),
            watches: Vec::new(),
            after: self.after.clone(),
            link_templates: self.link_templates.clone(),
            trust_shortener: self.trust_shortener,
            output: self.output,
            review: self.review,
            effects: self.effects,
            preset: self.preset.clone(),
            language: self.language,
            close_to_tray: self.close_to_tray,
            keys_paused: self.keys_paused,
            toolbar: crate::launcher::Bar {
                items: Vec::new(),
                position: None,
                locked: false,
                top: false,
                startup: false,
            },
            pause_fullscreen: self.pause_fullscreen,
            work_area: self.work_area,
            close_after_frame: self.close_after_frame,
            updates: false,
            history: Vec::new(),
            keys: Vec::new(),
        };
        if let Some(key) = binding {
            key.workflow.apply(&mut cfg);
            if key.workflow.routes.is_some() || key.profile.is_some() {
                cfg.strict_routes = [true; 3];
            }
            match key.workflow.shortener {
                LinkRoute::Inherit => {}
                LinkRoute::Missing => cfg.shortener = None,
                LinkRoute::Profile(slot) => cfg.shortener = Some(slot),
            }
            match key.workflow.sharer {
                LinkRoute::Inherit => {}
                LinkRoute::Missing => cfg.sharer = None,
                LinkRoute::Profile(slot) => cfg.sharer = Some(slot),
            }
            if key.job == "ShortenURL" && key.profile.is_some() {
                cfg.shortener = key.profile;
            }
        }
        Arc::new(cfg)
    }
    pub fn recording_review(mut self: Arc<Self>) -> Arc<Self> {
        // A GIF recording must keep the file route, even with custom extension rules.
        let plan = Arc::make_mut(&mut self);
        plan.files.images = Some(Arc::default());
        plan.files.text = Some(Arc::default());
        plan.auto = false;
        self
    }

    pub fn checked_destination(&self, current: &Config, video: bool) -> Option<usize> {
        let index = if video { self.file } else { self.image }?;
        let expected = self.profiles.get(index)?;
        current
            .profiles
            .iter()
            .position(|p| Arc::ptr_eq(p, expected))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Entry, Profile};
    use serde_json::json;
    #[test]
    fn mp4_audio_inherits_mutes_and_restores_a_local_device_per_shortcut() {
        let mut cfg = Config {
            audio: Some("Synthetic global".into()),
            ..Default::default()
        };
        let mut binding: Binding = serde_json::from_value(json!({
            "keys":"Control, F6","job":"ScreenRecorder","profile":null
        }))
        .unwrap();
        for choice in [
            None,
            Some(AudioInput::Off),
            Some(AudioInput::DirectShow("Synthetic local".into())),
        ] {
            binding.workflow.audio = choice.clone();
            let saved = serde_json::to_value(&binding).unwrap();
            assert_eq!(saved["workflow"].get("audio").is_some(), choice.is_some());
            let restored: Binding = serde_json::from_value(saved).unwrap();
            assert_eq!(restored.workflow.audio, choice);
            for common in [Some("Synthetic global"), None] {
                cfg.audio = common.map(str::to_owned);
                let plan = cfg.snapshot(Some(&restored));
                let expected = match &choice {
                    None => common,
                    Some(AudioInput::Off) => None,
                    Some(AudioInput::DirectShow(_)) => Some("Synthetic local"),
                };
                assert_eq!(plan.audio.as_deref(), expected);
                assert_eq!(cfg.audio.as_deref(), common);
            }
        }
    }

    #[test]
    fn screenshot_delay_preserves_legacy_seconds_and_fractional_shortcuts() {
        let mut cfg: Config = serde_json::from_value(json!({"delay": 2})).unwrap();
        assert_eq!(cfg.delay.millis(), 2000);
        assert_eq!(serde_json::to_value(cfg.delay).unwrap(), json!(2));
        let mut skipped = 0;
        let mut task = json!({
            "UseDefaultCaptureSettings": true,
            "CaptureSettings": {"ScreenshotDelay": 0.75}
        });
        Workflow::import(&task, false, &mut skipped).apply(&mut cfg);
        assert_eq!(cfg.delay.millis(), 2000);
        task["UseDefaultCaptureSettings"] = false.into();
        let flow = Workflow::import(&task, false, &mut skipped);
        let restored: Workflow =
            serde_json::from_value(serde_json::to_value(flow).unwrap()).unwrap();
        restored.apply(&mut cfg);
        assert_eq!(cfg.delay.millis(), 750);
        assert_eq!(serde_json::to_value(cfg.delay).unwrap(), json!(0.75));
        assert_eq!(skipped, 0);
    }

    #[test]
    fn screenshot_delay_rounds_once_to_milliseconds_and_stays_bounded() {
        for (seconds, ms) in [
            (-1., 0),
            (0., 0),
            (0.001, 1),
            (2.3756, 2376),
            (60., 60_000),
            (61., 60_000),
        ] {
            let delay = CaptureDelay::from(seconds);
            assert_eq!(delay.millis(), ms);
            let restored: CaptureDelay =
                serde_json::from_value(serde_json::to_value(delay).unwrap()).unwrap();
            assert_eq!(restored, delay);
        }
    }

    #[test]
    fn old_bindings_inherit_changes_and_do_not_copy_secrets() {
        let mut cfg:Config=serde_json::from_value(json!({"keys":[{"keys":"Alt, F6","job":"PrintScreen","profile":null}],"format":"JPEG","profiles":[{"RequestURL":"https://example.org/"}],"image":0})).unwrap();
        cfg.history.push(Entry {
            related: Default::default(),
            path: "test.png".into(),
            url: None,
            when: "".into(),
        });
        let plan = cfg.snapshot(Some(&cfg.keys[0]));
        assert!(plan.history.is_empty() && plan.keys.is_empty());
        assert_eq!(plan.format, "JPEG");
        assert!(Arc::ptr_eq(&plan.profiles[0], &cfg.profiles[0]));
        assert_eq!(plan.checked_destination(&cfg, false), Some(0));
        cfg.profiles[0] = Profile(json!({"RequestURL":"https://another.example.org/"})).into();
        assert_eq!(plan.checked_destination(&cfg, false), None);
        cfg.format = "WebP".into();
        assert_eq!(cfg.snapshot(Some(&cfg.keys[0])).format, "WebP");
    }
    #[test]
    fn tasks_only_override_enabled_sections() {
        let mut skipped = 0;
        let task = json!({
            "Description":"Animation", "UseDefaultImageSettings":true,"ImageSettings":{"ImageFormat":"BMP"},
            "UseDefaultAfterCaptureJob":false,"AfterCaptureJob":"SaveImageToFile, CopyFilePathToClipboard, AnnotateImage, UploadImageToHost",
            "UseDefaultAfterUploadJob":false,"AfterUploadJob":"ShowQRCode",
            "UseDefaultCaptureSettings":false,"CaptureSettings":{"ShowCursor":false,"GIFFPS":17,"ScreenshotDelay":3,"ScreenRecordFixedDuration":true,"ScreenRecordDuration":2.2,"CaptureCustomRegion":"-420, 4, 240, 180"},
            "OverrideScreenshotsFolder":true,"ScreenshotsFolder":"D:\\Local"
        });
        let flow = Workflow::import(&task, false, &mut skipped);
        let mut cfg = Config {
            cursor: true,
            ..Default::default()
        };
        flow.apply(&mut cfg);
        assert_eq!(skipped, 0);
        assert!(!cfg.auto && !cfg.cursor && cfg.review && cfg.tasks.link_qr && !cfg.copy_url);
        assert_eq!(cfg.format, "PNG");
        assert_eq!(cfg.folder, PathBuf::from("D:\\Local"));
        assert_eq!(
            (cfg.gif_fps, cfg.record_ms, cfg.delay.millis()),
            (17, 2200, 3000)
        );
        assert!(cfg.tasks.clipboard == Clipboard::File);
        assert!(
            cfg.region
                .as_ref()
                .unwrap()
                .review_input(false, 0)
                .is_some()
        );
        assert_eq!(cfg.region.unwrap().rect.x, -420);
        assert!(rectangle(&json!({"X":1,"Y":0,"Width":8,"Height":9})).is_some());
        assert!(rectangle(&json!("0,0,42,-1")).is_none());
        for invalid in [
            r"\\host\foo",
            r"C:\..\x",
            r"\\?\C:\x",
            "D:folder",
            "D:\\%name%",
        ] {
            assert!(local_folder(invalid).is_none())
        }
    }
    #[test]
    fn quick_task_choice_prevents_unrequested_uploads() {
        for (actions, expected) in [
            ("ShowQuickTaskMenu, UploadImageToHost", Output::Choose),
            (
                "ShowAfterCaptureWindow, CopyImageToClipboard",
                Output::Choose,
            ),
            ("ShowBeforeUploadWindow, UploadImageToHost", Output::Choose),
            (
                "SaveImageToFileWithDialog, CopyFileToClipboard",
                Output::SaveAs,
            ),
            ("DoOCR", Output::Ocr),
            ("PinToScreen", Output::Pin),
            ("PinToScreen, CopyImageToClipboard", Output::PinAndCopy),
            (
                "CopyImageToClipboard, PinToScreen, SaveImageToFile",
                Output::Save,
            ),
        ] {
            let flow = Workflow::import(
                &serde_json::json!({"AfterCaptureJob":actions}),
                true,
                &mut 0,
            );
            assert!(flow.output == Some(expected));
            if expected == Output::SaveAs {
                assert!(flow.clipboard == Some(Clipboard::Attachment));
            }
        }
        assert_eq!(Output::Choose.delivery(true, false, false), Delivery::Local);
        assert_eq!(Output::Choose.delivery(false, false, true), Delivery::Send);
        assert_eq!(Output::Save.delivery(true, false, false), Delivery::Send);
        assert_eq!(Output::Copy.delivery(true, true, false), Delivery::Send);
        assert_eq!(
            Output::Choose.delivery(true, true, false),
            Delivery::ReviewRecording
        );
        assert_eq!(Output::Choose.delivery(false, true, false), Delivery::Local);
        assert_eq!(
            Output::PhotoEditor.delivery(true, true, false),
            Delivery::Local
        );
    }
    #[test]
    fn recording_confirmation_preserves_the_file_destination_for_gif_and_mp4() {
        let cfg = Arc::new(Config {
            image: Some(0),
            file: Some(1),
            auto: true,
            ..Default::default()
        });
        let plan = cfg.clone().recording_review();
        assert!(!plan.auto && cfg.auto);
        assert_eq!(plan.file, Some(1));
        assert_eq!(cfg.files.kind(std::path::Path::new("x.gif")), "img");
        for path in ["x.gif", "x.mp4"] {
            assert_eq!(plan.files.kind(std::path::Path::new(path)), "file");
        }
    }
    #[test]
    fn clipboard_only_has_no_file_side_effects() {
        let dir = tempfile::tempdir().unwrap();
        let mut cfg = Config {
            folder: dir.path().into(),
            auto: true,
            ..Default::default()
        };
        let flow = Workflow::import(
            &json!({"AfterCaptureJob":"CopyImageToClipboard"}),
            true,
            &mut 0,
        );
        flow.apply(&mut cfg);
        assert!(cfg.output == Output::Copy && !cfg.auto);
        let image = image::RgbImage::new(32, 16);
        let result = crate::post::finish_frame(image.clone(), &cfg).unwrap();
        assert!(matches!(result, crate::post::FrameResult::Clipboard(_)));
        cfg.review = true;
        let pending = crate::post::finish_frame(image, &cfg).unwrap();
        assert!(matches!(pending, crate::post::FrameResult::Review(_)));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0)
    }
}
