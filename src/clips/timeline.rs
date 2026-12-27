use super::{Format, process};
use crate::native::Rect;
use anyhow::{Context, Result, ensure};
use std::{
    fs::File,
    io::{BufReader, BufWriter, Write},
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Sheet {
    pub count: u32,
    pub columns: u32,
    pub width: u32,
    pub space: u32,
    pub padding: u32,
}
impl Default for Sheet {
    fn default() -> Self {
        Self {
            count: 9,
            columns: 3,
            width: 512,
            space: 10,
            padding: 10,
        }
    }
}
impl Sheet {
    pub fn from_sharex(v: &serde_json::Value) -> Option<Self> {
        v.as_object()?;
        let field =
            |name: &str, n: i64, min, max| v[name].as_i64().unwrap_or(n).clamp(min, max) as u32;
        Some(Self {
            count: field("ThumbnailCount", 9, 1, 36),
            columns: field("ColumnCount", 3, 1, 9),
            width: field("MaxThumbnailWidth", 512, 0, 1024),
            space: field("Spacing", 10, 0, 64),
            padding: field("Padding", 10, 0, 64),
        })
    }
    pub fn grid(self) -> (u32, u32) {
        let n = self.count.clamp(1, 36);
        let columns = self.columns.clamp(1, 9).min(n);
        (columns, n.div_ceil(columns))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Video,
    Gif,
    Sheet,
}
impl Action {
    pub fn parse(job: &str) -> Option<Self> {
        match job {
            "VideoTrimmer" => Some(Self::Video),
            "AnimatedGifTrimmer" => Some(Self::Gif),
            "VideoThumbnailer" => Some(Self::Sheet),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Stamp {
    ms: u64,
    independent: bool,
}
#[derive(Clone)]
pub struct Source {
    pub path: PathBuf,
    pub width: u32,
    pub height: u32,
    pub duration: u64,
    pub step: u64,
    gif: Vec<Stamp>,
    pub audio: bool,
    pub mp4: bool,
    len: u64,
    modified: Option<std::time::SystemTime>,
}
fn decoder(path: &Path) -> Result<gif::Decoder<BufReader<File>>> {
    let mut opt = gif::DecodeOptions::new();
    opt.skip_frame_decoding(true);
    opt.check_frame_consistency(true);
    opt.set_memory_limit(gif::MemoryLimit::Bytes(
        std::num::NonZeroU64::new(32 << 20).unwrap(),
    ));
    Ok(opt.read_info(BufReader::new(File::open(path)?))?)
}
fn valid_size(w: u32, h: u32) -> Result<()> {
    ensure!(
        w > 0 && h > 0 && w.max(h) <= 16384 && u64::from(w) * u64::from(h) <= 33554432,
        tr!("Unsupported frame size", "Недопустимый размер кадра")
    );
    Ok(())
}
impl Source {
    pub fn open(path: &Path) -> Result<Self> {
        let path = path.canonicalize()?;
        let meta = path.metadata()?;
        ensure!(
            meta.is_file(),
            tr!("Choose a video or GIF", "Выберите видео или GIF")
        );
        let ext = path
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase();
        let mut out = Self {
            path,
            width: 0,
            height: 0,
            duration: 0,
            step: 1,
            gif: vec![],
            audio: false,
            mp4: false,
            len: meta.len(),
            modified: meta.modified().ok(),
        };
        if ext == "gif" {
            let mut dec = decoder(&out.path)?;
            out.width = dec.width().into();
            out.height = dec.height().into();
            valid_size(out.width, out.height)?;
            let start = std::time::Instant::now();
            while let Some(f) = dec.read_next_frame()? {
                ensure!(
                    out.gif.len() < 200_000 && start.elapsed().as_secs() < 20,
                    tr!("GIF is too long", "Слишком длинный GIF")
                );
                let independent = out.gif.is_empty()
                    || (f.transparent.is_none()
                        && f.dispose != gif::DisposalMethod::Previous
                        && u32::from(f.width) == out.width
                        && u32::from(f.height) == out.height);
                out.gif.push(Stamp {
                    ms: out.duration,
                    independent,
                });
                out.duration += if f.delay < 2 {
                    100
                } else {
                    u64::from(f.delay) * 10
                };
            }
        } else {
            let doc = process::probe(&out.path)?;
            let streams = doc["streams"]
                .as_array()
                .context(tr!("No streams", "Нет потоков"))?;
            let video = streams
                .iter()
                .find(|s| s["codec_type"] == "video")
                .context(tr!("Missing video stream", "Нет видеодорожки"))?;
            let number = |v: &serde_json::Value| {
                v.as_str()?
                    .parse::<f64>()
                    .ok()
                    .filter(|x| x.is_finite() && *x > 0.)
            };
            out.width = video["width"].as_u64().unwrap_or_default().try_into()?;
            out.height = video["height"].as_u64().unwrap_or_default().try_into()?;
            valid_size(out.width, out.height)?;
            if video["side_data_list"][0]["rotation"]
                .as_i64()
                .unwrap_or(0)
                .rem_euclid(180)
                == 90
            {
                std::mem::swap(&mut out.width, &mut out.height);
            }
            let duration = number(&video["duration"])
                .or_else(|| number(&doc["format"]["duration"]))
                .unwrap_or_default();
            out.duration = (duration * 1000.).round() as u64;
            let fps = video["avg_frame_rate"]
                .as_str()
                .and_then(|v| v.split_once('/'))
                .and_then(|(n, d)| Some(n.parse::<f64>().ok()? / d.parse::<f64>().ok()?))
                .filter(|n| n.is_finite() && *n > 0.)
                .unwrap_or(30.);
            out.step = (1000. / fps).round().clamp(1., 1000.) as u64;
            out.mp4 = ext == "mp4";
            out.audio = streams.iter().any(|v| v["codec_type"] == "audio");
        }
        ensure!(
            (1..=86_400_000).contains(&out.duration),
            tr!(
                "Unknown duration or longer than 24 hours",
                "Нет длительности или запись длиннее суток"
            )
        );
        Ok(out)
    }
    pub fn check(&self) -> Result<()> {
        let m = self.path.metadata()?;
        ensure!(
            self.len == m.len() && self.modified == m.modified().ok(),
            tr!(
                "File changed. Reopen it to continue",
                "Файл изменился. Откройте его заново"
            )
        );
        Ok(())
    }
    pub fn is_gif(&self) -> bool {
        !self.gif.is_empty()
    }
    pub fn index(&self, ms: u64) -> usize {
        if ms >= self.duration {
            return self.gif.len();
        }
        self.gif.partition_point(|f| f.ms <= ms).saturating_sub(1)
    }
    pub fn at(&self, ms: u64) -> u64 {
        let ms = ms.min(self.duration - 1);
        if self.is_gif() {
            self.gif[self.index(ms)].ms
        } else {
            ms.min(self.duration.saturating_sub(self.step))
        }
    }
    pub fn next(&self, ms: u64) -> u64 {
        if self.is_gif() {
            self.gif
                .get(self.index(ms) + 1)
                .map_or(self.duration, |f| f.ms)
        } else {
            ms.saturating_add(self.step).min(self.duration)
        }
    }
    pub fn previous(&self, ms: u64) -> u64 {
        self.at(ms.saturating_sub(if self.is_gif() { 1 } else { self.step }))
    }
    pub fn can_copy(&self, edit: &Edit) -> bool {
        edit.crop.is_none()
            && !edit.sheet
            && ((self.mp4 && edit.format == Format::Mp4)
                || (edit.format == Format::Gif
                    && self
                        .gif
                        .get(self.index(edit.start))
                        .is_some_and(|f| f.independent)))
    }
    pub fn copy_gif(&self, edit: &Edit, path: &Path, stop: &process::Control) -> Result<()> {
        ensure!(self.is_gif() && self.can_copy(edit));
        let mut dec = decoder(&self.path)?;
        let mut enc = gif::Encoder::new(
            BufWriter::new(File::create_new(path)?),
            dec.width(),
            dec.height(),
            dec.global_palette().unwrap_or(&[]),
        )?;
        enc.set_repeat(dec.repeat())?;
        let start = self.index(edit.start);
        let end = self.index(edit.end);
        ensure!(end > start);
        for i in 0..end {
            stop.check()?;
            let frame = dec.read_next_frame()?.context("Incomplete GIF")?;
            if i >= start {
                enc.write_lzw_pre_encoded_frame(frame)?;
            }
        }
        enc.into_inner()?.flush()?;
        Ok(())
    }
    #[cfg(feature = "visual-tests")]
    pub fn demo() -> Self {
        Self {
            path: "RustX_2026-12-27_14-23-01.mp4".into(),
            width: 824,
            height: 568,
            duration: 18200,
            step: 40,
            gif: vec![],
            audio: true,
            mp4: true,
            len: 0,
            modified: None,
        }
    }
}

#[derive(Clone)]
pub struct Edit {
    pub source: Arc<Source>,
    pub start: u64,
    pub end: u64,
    pub pos: u64,
    pub crop: Option<Rect>,
    pub format: Format,
    pub copy: bool,
    pub mute: bool,
    pub sheet: bool,
    pub layout: Sheet,
}
impl Edit {
    pub fn new(source: Source, action: Action, layout: Sheet) -> Self {
        let format = if action == Action::Gif || (source.is_gif() && action != Action::Video) {
            Format::Gif
        } else {
            Format::Mp4
        };
        let copy = source.is_gif() && format == Format::Gif && action != Action::Sheet;
        Self {
            end: source.duration,
            source: Arc::new(source),
            start: 0,
            pos: 0,
            crop: None,
            format,
            mute: false,
            copy,
            sheet: action == Action::Sheet,
            layout,
        }
    }
    pub fn seek(&mut self, ms: u64) {
        self.pos = self.source.at(ms);
    }
    pub fn set_in(&mut self, ms: u64) {
        self.start = self.source.at(ms).min(self.source.previous(self.end));
        self.pos = self.start;
        self.copy &= self.source.can_copy(self);
    }
    pub fn set_out(&mut self, ms: u64) {
        self.end = if ms >= self.source.duration {
            self.source.duration
        } else if self.source.is_gif() {
            self.source.at(ms)
        } else {
            ms
        };
        self.end = self.end.max(self.source.next(self.start));
        self.pos = self.source.previous(self.end);
    }
    pub fn set_crop(&mut self, a: (i32, i32), b: (i32, i32)) {
        let r = Rect {
            x: a.0.min(b.0),
            y: a.1.min(b.1),
            w: a.0.abs_diff(b.0) as i32,
            h: a.1.abs_diff(b.1) as i32,
        };
        if r.w >= 2
            && r.h >= 2
            && r.x >= 0
            && r.y >= 0
            && r.x + r.w <= self.source.width as i32
            && r.y + r.h <= self.source.height as i32
        {
            self.crop = Some(r);
            self.copy = false;
        }
    }
    pub fn dimensions(&self) -> (u32, u32) {
        self.crop
            .map_or((self.source.width, self.source.height), |r| {
                (r.w as u32, r.h as u32)
            })
    }
    pub fn reset(&mut self) {
        self.start = 0;
        self.end = self.source.duration;
        self.pos = 0;
        self.crop = None;
    }
}
