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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rate {
    Crf(u8),
    Kbps(u32),
}

#[derive(Default, Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Encoding {
    pub preset: Option<u8>,
    pub rate: Option<Rate>,
    pub aac: Option<u16>,
}

impl Encoding {
    pub fn from_sharex(options: &Value) -> Self {
        let mut result = Self::default();
        let codec = &options["VideoCodec"];
        if options["UseCustomCommands"] == true
            || !(codec.is_null()
                || codec == 0
                || codec
                    .as_str()
                    .is_some_and(|s| s.eq_ignore_ascii_case("libx264")))
        {
            return result;
        }
        let preset = &options["x264_Preset"];
        result.preset = preset
            .as_u64()
            .filter(|n| *n < PRESETS.len() as u64)
            .map(|n| n as u8)
            .or_else(|| {
                PRESETS
                    .iter()
                    .position(|name| {
                        preset
                            .as_str()
                            .is_some_and(|s| s.eq_ignore_ascii_case(name))
                    })
                    .map(|n| n as u8)
            });
        result.rate = if options["x264_Use_Bitrate"] == true {
            Some(Rate::Kbps(
                options["x264_Bitrate"]
                    .as_u64()
                    .unwrap_or(3000)
                    .clamp(100, 100_000) as u32,
            ))
        } else {
            options["x264_CRF"]
                .as_u64()
                .or_else(|| (options["x264_Use_Bitrate"] == false).then_some(28))
                .map(|n| Rate::Crf(n.min(51) as u8))
        };
        result.aac = options["AAC_Bitrate"]
            .as_u64()
            .map(|n| n.clamp(32, 320) as u16);
        result
    }

    pub fn apply(self, target: &mut Self) {
        target.preset = self.preset.or(target.preset);
        target.rate = self.rate.or(target.rate);
        target.aac = self.aac.or(target.aac);
    }

    pub fn preset_name(self) -> &'static str {
        PRESETS
            .get(self.preset.unwrap_or(2) as usize)
            .copied()
            .unwrap_or("veryfast")
    }
    pub fn video_rate(self) -> Rate {
        match self.rate {
            Some(Rate::Kbps(k)) => Rate::Kbps(k.clamp(100, 100_000)),
            Some(Rate::Crf(c)) => Rate::Crf(c.min(51)),
            None => Rate::Crf(20),
        }
    }
    pub fn audio_rate(self) -> u16 {
        self.aac.unwrap_or(128).clamp(32, 320)
    }

    pub fn configure(self, cmd: &mut Command, audio: bool) {
        cmd.args(["-preset", self.preset_name()]);
        match self.video_rate() {
            Rate::Kbps(k) => cmd.args(["-b:v", &format!("{k}k")]),
            Rate::Crf(crf) => cmd.args(["-crf", &crf.to_string()]),
        };
        if audio {
            cmd.args(["-b:a", &format!("{}k", self.audio_rate())]);
        }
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
            ["-preset", "superfast", "-b:v", "7400k", "-b:a", "200k"]
        );
        for key in ["UseCustomCommands", "VideoCodec"] {
            let mut custom = raw.clone();
            custom[key] = if key == "VideoCodec" {
                json!("libx265")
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
            ["-preset", "veryfast", "-crf", "51"]
        );
        assert_eq!(options.audio_rate(), 320);
    }
}
