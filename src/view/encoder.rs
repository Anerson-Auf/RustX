use super::*;
use crate::recording::{Encoding, Rate};

impl Shell {
    pub(super) fn encoder_settings(&self, cx: &Cx, key: Option<usize>, applied: Encoding) -> Div {
        let local = key.map_or(self.config.encoding, |i| {
            self.config.keys[i].workflow.encoding
        });
        let mut block = col().gap_1();
        macro_rules! field {
            ($name:ident,$label:expr,$selected:expr,$options:expr) => {{
                let mut options = row().gap_1().flex_wrap();
                let values = key
                    .map(|_| (None, tr!("Default", "Общее")))
                    .into_iter()
                    .chain(
                        $options
                            .into_iter()
                            .map(|(value, label)| (Some(value), label)),
                    );
                for (n, (value, text)) in values.enumerate() {
                    let checked = if key.is_some() {
                        local.$name == value
                    } else {
                        value == Some($selected)
                    };
                    options = options.child(chip(
                        cx,
                        (stringify!($name), n),
                        text,
                        checked,
                        move |s, cx| {
                            if let Some(i) = key {
                                if let Some(binding) = s.config.keys.get_mut(i) {
                                    binding.workflow.encoding.$name = value;
                                }
                            } else {
                                s.config.encoding.$name = value;
                            }
                            s.save(cx)
                        },
                    ));
                }
                block = block.child(line().flex_wrap().child($label).child(options));
            }};
        }
        let preset = applied.preset_name();
        field!(
            preset,
            format!("H.264 · {preset}"),
            applied.preset.unwrap_or(2),
            [
                (0, "ultrafast"),
                (2, "veryfast"),
                (4, "fast"),
                (5, "medium")
            ]
        );
        let rate = match applied.video_rate() {
            Rate::Crf(n) => format!("CRF {n}"),
            Rate::Kbps(k) => tr_format!("{k} kbps", "{k} кбит/с"),
        };
        field!(
            rate,
            rate,
            applied.video_rate(),
            [
                (Rate::Crf(18), "CRF 18"),
                (Rate::Crf(20), "20"),
                (Rate::Crf(24), "24"),
                (Rate::Crf(28), "28"),
                (Rate::Kbps(3000), "3 Mbps"),
                (Rate::Kbps(8000), "8 Mbps")
            ]
        );
        let aac = applied.audio_rate();
        field!(
            aac,
            tr_format!("AAC · {aac} kbps", "AAC · {aac} кбит/с"),
            aac,
            [(96, "96"), (128, "128"), (192, "192"), (256, "256")]
        );
        block.child(muted(tr!(
            "Lower CRF improves quality. Faster presets use less CPU.",
            "Ниже CRF — выше качество. Быстрые пресеты снижают нагрузку на процессор."
        )))
    }
}
