use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::process::Command;

const PRESETS: [&str; 10] = [
    "ultrafast",
    "superfast",
    "veryfast",
    "faster",
    "fast",
    "medium",
    "slow",
    "slower",
    "veryslow",
    "placebo",
];
pub const NV_PRESETS: [&str; 7] = ["p1", "p2", "p3", "p4", "p5", "p6", "p7"];
pub const NV_TUNES: [&str; 4] = ["hq", "ll", "ull", "lossless"];
pub const AMF_USAGE: [&str; 6] = [
    "transcoding",
    "ultralowlatency",
    "lowlatency",
    "webcam",
    "high_quality",
    "lowlatency_high_quality",
];
pub const AMF_QUALITY: [&str; 3] = ["speed", "balanced", "quality"];
pub const QSV_PRESETS: [&str; 7] = [
    "veryfast", "faster", "fast", "medium", "slow", "slower", "veryslow",
];

pub const GIF_DITHERS: [&str; 9] = [
    "none",
    "bayer",
    "heckbert",
    "floyd_steinberg",
    "sierra2",
    "sierra2_4a",
    "sierra3",
    "burkes",
    "atkinson",
];

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Palette {
    #[default]
    Fast,
    Full,
    Diff,
    Single,
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GifWidth {
    Px640,
    #[default]
    Px960,
    Px1280,
    Original,
}

impl GifWidth {
    pub fn fit(self, width: i64, height: i64) -> (i64, i64) {
        // Bound both the palette working set and unusually long, thin regions.
        const MAX_PIXELS: i64 = 1920 * 1080;
        const MAX_EDGE: i64 = 4096;
        let limit = match self {
            Self::Px640 => 640,
            Self::Px960 => 960,
            Self::Px1280 => 1280,
            Self::Original => MAX_EDGE,
        };
        let mut w = width.min(limit);
        let mut h = ((height * w + width / 2) / width).max(1);
        if h > MAX_EDGE {
            w = ((width * MAX_EDGE + height / 2) / height).max(1);
            h = MAX_EDGE;
        }
        if w * h > MAX_PIXELS {
            let scale = (MAX_PIXELS as f64 / (width * height) as f64).sqrt();
            w = (width as f64 * scale) as i64;
            h = (height as f64 * scale) as i64;
        }
        (w, h)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rate {
    Crf(u8),
    Kbps(u32),
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Engine {
    #[default]
    Cpu,
    Nvenc,
    Amf,
    Qsv,
}

impl Engine {
    pub fn encoder(self, hevc: bool) -> &'static str {
        match (self, hevc) {
            (Self::Cpu, false) => "libx264",
            (Self::Cpu, true) => "libx265",
            (Self::Nvenc, false) => "h264_nvenc",
            (Self::Nvenc, true) => "hevc_nvenc",
            (Self::Amf, false) => "h264_amf",
            (Self::Amf, true) => "hevc_amf",
            (Self::Qsv, false) => "h264_qsv",
            (Self::Qsv, true) => "hevc_qsv",
        }
    }

    fn parse(value: &Value) -> Option<(Self, bool)> {
        let text = value.as_str().unwrap_or_default().trim();
        let ordinal = value.as_u64().or_else(|| text.parse().ok());
        for (engine, first) in [
            (Self::Cpu, 0),
            (Self::Nvenc, 5),
            (Self::Amf, 7),
            (Self::Qsv, 9),
        ] {
            for hevc in [false, true] {
                if ordinal == Some(first + u64::from(hevc))
                    || text.eq_ignore_ascii_case(engine.encoder(hevc))
                {
                    return Some((engine, hevc));
                }
            }
        }
        None
    }
}

fn index(v: &Value, choices: &[&str]) -> Option<u8> {
    let s = v.as_str().unwrap_or_default().trim();
    v.as_u64()
        .or_else(|| s.parse().ok())
        .filter(|n| *n < choices.len() as u64)
        .map(|n| n as u8)
        .or_else(|| {
            choices
                .iter()
                .position(|choice| choice.eq_ignore_ascii_case(s))
                .map(|n| n as u8)
        })
}

// Before ShareX 16 the numeric NVENC presets used a different enum.
pub(crate) fn normalize_nvenc(task: &mut Value, major: u8) {
    if !matches!(major, 14 | 15) {
        return;
    }
    const OLD: [&str; 12] = [
        "default",
        "slow",
        "medium",
        "fast",
        "hp",
        "hq",
        "bd",
        "ll",
        "llhq",
        "llhp",
        "lossless",
        "losslesshp",
    ];
    if let Some(value) = task.pointer_mut("/CaptureSettings/FFmpegOptions/NVENC_Preset")
        && let Some(n) = index(value, &OLD)
    {
        *value = OLD[n as usize].into();
    }
}

#[derive(Default, Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Encoding {
    pub gif_width: Option<GifWidth>,
    pub palette: Option<Palette>,
    pub dither: Option<u8>,
    pub bayer_scale: Option<u8>,
    pub engine: Option<Engine>,
    pub hevc: Option<bool>,
    pub preset: Option<u8>,
    pub rate: Option<Rate>,
    pub aac: Option<u16>,
    pub nv_preset: Option<u8>,
    pub nv_tune: Option<u8>,
    pub nv_kbps: Option<u32>,
    pub amf_usage: Option<u8>,
    pub amf_quality: Option<u8>,
    pub amf_kbps: Option<u32>,
    pub qsv_preset: Option<u8>,
    pub qsv_kbps: Option<u32>,
}

impl Encoding {
    pub fn from_sharex(options: &Value) -> Self {
        let mut result = Self::default();
        if options["UseCustomCommands"] == true {
            return result;
        }
        // ShareX stores GIF preferences alongside the current video encoder.
        // Keep them even if the selected video codec is unavailable here.
        result.dither = index(&options["GIFDither"], &GIF_DITHERS);
        result.bayer_scale = options["GIFBayerScale"].as_u64().map(|n| n.min(5) as u8);
        result.palette = match index(&options["GIFStatsMode"], &["full", "diff", "single"]) {
            Some(0) => Some(Palette::Full),
            Some(1) => Some(Palette::Diff),
            Some(2) => Some(Palette::Single),
            _ => None,
        };
        if !options["VideoCodec"].is_null() {
            let Some((engine, hevc)) = Engine::parse(&options["VideoCodec"]) else {
                return result;
            };
            result.engine = Some(engine);
            result.hevc = Some(hevc);
        }
        let kbps = |key: &str| options[key].as_u64().map(|n| n.clamp(100, 100000) as u32);
        result.preset = index(&options["x264_Preset"], &PRESETS);
        result.rate = if options["x264_Use_Bitrate"] == true {
            Some(Rate::Kbps(kbps("x264_Bitrate").unwrap_or(3000)))
        } else {
            options["x264_CRF"]
                .as_u64()
                .or_else(|| (options["x264_Use_Bitrate"] == false).then_some(28))
                .map(|n| Rate::Crf(n.min(51) as u8))
        };
        result.aac = options["AAC_Bitrate"]
            .as_u64()
            .map(|n| n.clamp(32, 320) as u16);
        let nv = &options["NVENC_Preset"];
        result.nv_preset = index(nv, &NV_PRESETS);
        result.nv_tune = index(&options["NVENC_Tune"], &NV_TUNES);
        if let Some(name) = nv.as_str().filter(|_| result.nv_preset.is_none()) {
            // Older preset names combined speed and tuning. Keep each choice
            // within the modern FFmpeg preset/tune lists.
            if let Some((preset, tune)) = match name.to_ascii_lowercase().as_str() {
                "default" | "medium" => Some((3, 0)),
                "hq" | "slow" | "bd" => Some((5, 0)),
                "fast" | "hp" => Some((1, 0)),
                "ll" => Some((3, 1)),
                "llhp" => Some((1, 1)),
                "llhq" => Some((5, 1)),
                "lossless" => Some((3, 3)),
                "losslesshp" => Some((1, 3)),
                _ => None,
            } {
                result.nv_preset = Some(preset);
                result.nv_tune.get_or_insert(tune);
            }
        }
        result.nv_kbps = kbps("NVENC_Bitrate");
        result.amf_usage = index(&options["AMF_Usage"], &AMF_USAGE);
        result.amf_quality = index(&options["AMF_Quality"], &AMF_QUALITY);
        result.amf_kbps = kbps("AMF_Bitrate");
        result.qsv_preset = index(&options["QSV_Preset"], &QSV_PRESETS);
        result.qsv_kbps = kbps("QSV_Bitrate");
        result
    }

    pub fn apply(self, target: &mut Self) {
        macro_rules! overlay {($($key:ident),*)=>{$(target.$key=self.$key.or(target.$key);)*};}
        overlay!(
            gif_width,
            palette,
            dither,
            bayer_scale,
            engine,
            hevc,
            preset,
            rate,
            aac,
            nv_preset,
            nv_tune,
            nv_kbps,
            amf_usage,
            amf_quality,
            amf_kbps,
            qsv_preset,
            qsv_kbps
        );
    }

    pub fn engine(self) -> Engine {
        self.engine.unwrap_or_default()
    }
    pub fn palette(self) -> Palette {
        self.palette.unwrap_or_default()
    }
    pub fn gif_width(self) -> GifWidth {
        self.gif_width.unwrap_or_default()
    }
    pub fn dither(self) -> u8 {
        self.dither
            .filter(|n| (*n as usize) < GIF_DITHERS.len())
            .unwrap_or(5)
    }
    pub fn bayer_scale(self) -> u8 {
        self.bayer_scale.unwrap_or(2).min(5)
    }
    pub fn hevc(self) -> bool {
        self.hevc.unwrap_or_default()
    }
    pub fn encoder(self) -> &'static str {
        self.engine().encoder(self.hevc())
    }
    pub fn preset_name(self) -> &'static str {
        match self.engine() {
            Engine::Cpu => PRESETS
                .get(self.preset.unwrap_or(2) as usize)
                .copied()
                .unwrap_or("veryfast"),
            Engine::Nvenc => NV_PRESETS
                .get(self.nv_preset.unwrap_or(3) as usize)
                .copied()
                .unwrap_or("p4"),
            Engine::Amf => AMF_QUALITY
                .get(self.amf_quality.unwrap_or(0) as usize)
                .copied()
                .unwrap_or("speed"),
            Engine::Qsv => QSV_PRESETS
                .get(self.qsv_preset.unwrap_or(2) as usize)
                .copied()
                .unwrap_or("fast"),
        }
    }
    pub fn nv_mode(self) -> &'static str {
        NV_TUNES
            .get(self.nv_tune.unwrap_or(1) as usize)
            .copied()
            .unwrap_or("ll")
    }
    pub fn amf_mode(self) -> &'static str {
        AMF_USAGE
            .get(self.amf_usage.unwrap_or(2) as usize)
            .copied()
            .unwrap_or("lowlatency")
    }
    pub fn video_rate(self) -> Rate {
        let kbps = match self.engine() {
            Engine::Cpu => {
                return match self.rate {
                    Some(Rate::Kbps(k)) => Rate::Kbps(k.clamp(100, 100000)),
                    Some(Rate::Crf(c)) => Rate::Crf(c.min(51)),
                    None => Rate::Crf(20),
                };
            }
            Engine::Nvenc => self.nv_kbps,
            Engine::Amf => self.amf_kbps,
            Engine::Qsv => self.qsv_kbps,
        };
        Rate::Kbps(kbps.unwrap_or(3000).clamp(100, 100000))
    }
    pub fn audio_rate(self) -> u16 {
        self.aac.unwrap_or(128).clamp(32, 320)
    }

    pub fn configure(self, cmd: &mut Command, audio: bool) {
        cmd.args(["-c:v", self.encoder()]);
        match self.engine() {
            Engine::Cpu => {
                cmd.args(["-preset", self.preset_name(), "-tune", "zerolatency"]);
                if self.hevc() {
                    // x265 would otherwise create a pool for every NUMA node.
                    cmd.args(["-x265-params", "pools=none:frame-threads=1:log-level=error"]);
                }
            }
            Engine::Nvenc => {
                cmd.args(["-preset", self.preset_name(), "-tune", self.nv_mode()]);
            }
            Engine::Amf => {
                cmd.args(["-quality", self.preset_name(), "-usage", self.amf_mode()]);
            }
            Engine::Qsv => {
                cmd.args(["-preset", self.preset_name(), "-async_depth", "2"]);
            }
        }
        match self.video_rate() {
            Rate::Kbps(k) => cmd.args(["-b:v", &format!("{k}k")]),
            Rate::Crf(n) => cmd.args(["-crf", &n.to_string()]),
        };
        if audio {
            cmd.args(["-b:a", &format!("{}k", self.audio_rate())]);
        }
        if self.hevc() {
            cmd.args(["-tag:v", "hvc1"]);
        }
        // Avoid frame reordering at pause boundaries. Quick Sync requires NV12.
        cmd.args([
            "-bf",
            "0",
            "-pix_fmt",
            if self.engine() == Engine::Qsv {
                "nv12"
            } else {
                "yuv420p"
            },
            "-movflags",
            "+frag_keyframe+empty_moov",
        ]);
    }

    // An encoder in "ffmpeg -encoders" may still have no compatible GPU or driver.
    // Send synthetic frames through the same video and fragmented MP4 settings.
    pub fn probe(self) -> anyhow::Result<()> {
        use anyhow::Context;
        use std::{
            os::windows::process::CommandExt,
            process::Stdio,
            time::{Duration, Instant},
        };
        let mut cmd = Command::new("ffmpeg.exe");
        cmd.creation_flags(0x08000000 | 0x4000).args([
            "-nostdin",
            "-v",
            "error",
            "-cpucount",
            "1",
            "-threads",
            "1",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=320x240:rate=15:duration=1",
            "-an",
            "-threads",
            "1",
            "-filter_threads",
            "1",
            "-frames:v",
            "4",
        ]);
        self.configure(&mut cmd, false);
        let mut child = cmd
            .args(["-f", "mp4", "pipe:1"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .context(tr!(
                "Install FFmpeg and add it to PATH",
                "Установите FFmpeg и добавьте его в PATH"
            ))?;
        let started = Instant::now();
        loop {
            match child.try_wait() {
                Ok(Some(status)) if status.success() => return Ok(()),
                Ok(Some(_)) => break,
                Ok(None) if started.elapsed() < Duration::from_secs(10) => {
                    std::thread::sleep(Duration::from_millis(40))
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    anyhow::bail!(tr!(
                        "Encoder test timed out",
                        "Истекло время проверки кодировщика"
                    ))
                }
            }
        }
        let name = self.encoder();
        if self.engine() == Engine::Cpu {
            anyhow::bail!(tr_format!(
                "Check that FFmpeg includes {name}",
                "Убедитесь, что FFmpeg поддерживает {name}"
            ))
        }
        anyhow::bail!(tr_format!(
            "{name} unavailable. Check your driver or choose CPU.",
            "{name} недоступен. Проверьте драйвер или выберите CPU."
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn only_known_parameters_reach_ffmpeg() {
        let raw = json!({"VideoCodec":0,"x264_Preset":"superfast","x264_CRF":24,"x264_Use_Bitrate":true,
            "x264_Bitrate":7400,"AAC_Bitrate":200,"UserArgs":"-i another","AudioSource":"ignored","OverrideCLIPath":true});
        let options = Encoding::from_sharex(&raw);
        let mut cmd = Command::new("ffmpeg.exe");
        options.configure(&mut cmd, true);
        assert_eq!(
            cmd.get_args().collect::<Vec<_>>(),
            [
                "-c:v",
                "libx264",
                "-preset",
                "superfast",
                "-tune",
                "zerolatency",
                "-b:v",
                "7400k",
                "-b:a",
                "200k",
                "-bf",
                "0",
                "-pix_fmt",
                "yuv420p",
                "-movflags",
                "+frag_keyframe+empty_moov"
            ]
        );
        for key in ["UseCustomCommands", "VideoCodec"] {
            let mut custom = raw.clone();
            custom[key] = if key == "VideoCodec" {
                json!("libx265 -i other")
            } else {
                json!(true)
            };
            assert_eq!(Encoding::from_sharex(&custom), Encoding::default());
        }
    }
    #[test]
    fn clamped_values_and_disabled_audio() {
        let options = Encoding::from_sharex(
            &json!({"x264_Preset":"-filter_complex","x264_CRF":999,"AAC_Bitrate":500}),
        );
        let mut cmd = Command::new("ffmpeg.exe");
        options.configure(&mut cmd, false);
        assert_eq!(
            cmd.get_args().collect::<Vec<_>>(),
            [
                "-c:v",
                "libx264",
                "-preset",
                "veryfast",
                "-tune",
                "zerolatency",
                "-crf",
                "51",
                "-bf",
                "0",
                "-pix_fmt",
                "yuv420p",
                "-movflags",
                "+frag_keyframe+empty_moov"
            ]
        );
        assert_eq!(options.audio_rate(), 320);
    }

    #[test]
    fn hardware_and_software_use_independent_fields() {
        for (index, name, preset, rate, mode) in [
            (0, "libx264", "faster", "21", ("tune", "zerolatency")),
            (1, "libx265", "faster", "21", ("tune", "zerolatency")),
            (5, "h264_nvenc", "p6", "7100k", ("tune", "ull")),
            (6, "hevc_nvenc", "p6", "7100k", ("tune", "ull")),
            (7, "h264_amf", "balanced", "4600k", ("usage", "webcam")),
            (8, "hevc_amf", "balanced", "4600k", ("usage", "webcam")),
            (9, "h264_qsv", "veryslow", "9000k", ("async_depth", "2")),
            (10, "hevc_qsv", "veryslow", "9000k", ("async_depth", "2")),
        ] {
            let mut profile = json!({"VideoCodec":index,"x264_Preset":"faster","x264_CRF":21,
                "NVENC_Preset":5,"NVENC_Bitrate":7100,"NVENC_Tune":"ULL",
                "QSV_Preset":6,"QSV_Bitrate":9000,"AMF_Usage":3,"AMF_Quality":"balanced","AMF_Bitrate":4600});
            let enc = Encoding::from_sharex(&profile);
            profile["VideoCodec"] = name.into();
            assert_eq!(enc, Encoding::from_sharex(&profile));
            let mut cmd = Command::new("ffmpeg.exe");
            enc.configure(&mut cmd, false);
            let args = cmd
                .get_args()
                .map(|a| a.to_str().unwrap())
                .collect::<Vec<_>>();
            let arg = |k: &str| args.windows(2).find(|a| a[0] == k).map(|p| p[1]);
            assert_eq!(arg("-c:v"), Some(name));
            assert_eq!(arg("-preset").or_else(|| arg("-quality")), Some(preset));
            assert_eq!(arg("-b:v").or_else(|| arg("-crf")), Some(rate));
            assert_eq!(arg(&format!("-{}", mode.0)), Some(mode.1));
            assert_eq!(
                arg("-pix_fmt"),
                Some(if name.ends_with("qsv") {
                    "nv12"
                } else {
                    "yuv420p"
                })
            );
            assert_eq!(
                arg("-tag:v") == Some("hvc1"),
                name.starts_with("hevc") || name == "libx265"
            );
            assert_eq!(arg("-x265-params").is_some(), index == 1);
        }
    }

    #[test]
    fn untrusted_hardware_fields_cannot_add_command_arguments() {
        for name in ["h264_nvenc", "hevc_amf", "h264_qsv"] {
            let mut o = json!({"VideoCodec":name,"NVENC_Bitrate":0,"QSV_Bitrate":500000});
            for key in [
                "AMF_Usage",
                "AMF_Quality",
                "NVENC_Preset",
                "NVENC_Tune",
                "QSV_Preset",
                "CustomCommands",
                "AudioSource",
                "UserArgs",
            ] {
                o[key] = "-i".into();
            }
            let enc = Encoding::from_sharex(&o);
            let mut cmd = Command::new("ffmpeg.exe");
            enc.configure(&mut cmd, false);
            assert!(!cmd.get_args().any(|a| a == "-i"));
            assert_eq!(
                enc.video_rate(),
                Rate::Kbps(match enc.engine() {
                    Engine::Nvenc => 100,
                    Engine::Qsv => 100000,
                    _ => 3000,
                })
            );
        }
        let old: Encoding =
            serde_json::from_value(json!({"preset":4,"rate":{"crf":17},"aac":128})).unwrap();
        assert_eq!(old.encoder(), "libx264");
        assert_eq!(old.video_rate(), Rate::Crf(17));
    }
}
