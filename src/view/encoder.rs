use super::*;
use crate::recording::{
    Encoding, Rate,
    encoding::{Engine, GifWidth, Palette},
};

pub(crate) struct EncoderProbe {
    encoding: Encoding,
    result: Option<std::result::Result<(), String>>,
}
#[cfg(feature = "visual-tests")]
impl EncoderProbe {
    pub(crate) fn finished(&self) -> bool {
        self.result.is_some()
    }
    pub(crate) fn passed(&self) -> bool {
        matches!(self.result, Some(Ok(())))
    }
}

impl Shell {
    fn check_encoder(&mut self, enc: Encoding, cx: &mut Cx) {
        if self
            .encoder_probe
            .as_ref()
            .is_some_and(|p| p.result.is_none())
        {
            return;
        }
        self.encoder_probe = Some(EncoderProbe {
            encoding: enc,
            result: None,
        });
        cx.notify();
        let task = cx.background_spawn(async move { enc.probe().map_err(|e| e.to_string()) });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |s, cx| {
                s.encoder_probe = Some(EncoderProbe {
                    encoding: enc,
                    result: Some(result),
                });
                cx.notify()
            });
        })
        .detach();
    }

    fn probe_control(&self, applied: Encoding, cx: &Cx) -> Div {
        let probe = self.encoder_probe.as_ref();
        let running = probe.is_some_and(|p| p.result.is_none());
        let test = if running {
            tr!("Testing…", "Проверка…")
        } else {
            tr!("Test encoder", "Проверить")
        };
        let row = line()
            .flex_wrap()
            .child(row().child(title(applied.encoder())).child(btn(
                cx,
                "probe-encoder",
                test,
                I::Play,
                move |s, cx| s.check_encoder(applied, cx),
            )));
        let note = div().text_size(px(13.)).text_color(rgb(MUTED));
        let status = match probe {
            Some(p) if p.result.is_none() => note.child(tr!(
                "Encoding four test frames…",
                "Кодирую четыре тестовых кадра…"
            )),
            Some(EncoderProbe {
                encoding,
                result: Some(Ok(())),
            }) if *encoding == applied => note.child(tr!(
                "Passed · 320 × 240, video only",
                "Готово · 320 × 240, без звука"
            )),
            Some(EncoderProbe {
                encoding,
                result: Some(Err(message)),
            }) if *encoding == applied => note.text_color(rgb(ORANGE)).child(message.clone()),
            _ => note.child(tr!(
                "Test frames only. No screen or audio capture.",
                "Тестовые кадры без захвата экрана и звука."
            )),
        };
        row.child(status)
    }

    pub(super) fn encoder_settings(
        &self,
        cx: &Cx,
        key: Option<usize>,
        applied: Encoding,
        gif: bool,
    ) -> Div {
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
                    let choice = chip(cx, (stringify!($name), n), text, checked, move |s, cx| {
                        if let Some(i) = key {
                            if let Some(binding) = s.config.keys.get_mut(i) {
                                binding.workflow.encoding.$name = value;
                            }
                        } else {
                            s.config.encoding.$name = value;
                        }
                        s.save(cx)
                    });
                    // Reserve space for the check mark so the scale stays put.
                    options = options.child(choice.when(stringify!($name) == "bayer_scale", |b| {
                        b.w(px(if value.is_some() { 52. } else { 90. }))
                    }));
                }
                block = block.child(line().flex_wrap().child($label).child(options));
            }};
        }

        if gif {
            let width = applied.gif_width();
            field!(
                gif_width,
                tr!("GIF width", "Ширина GIF"),
                width,
                [
                    (GifWidth::Px640, "640"),
                    (GifWidth::Px960, "960"),
                    (GifWidth::Px1280, "1280"),
                    (GifWidth::Original, tr!("Original", "Исходная")),
                ]
            );
            if width == GifWidth::Original {
                block = block.child(div().text_size(px(13.)).text_color(rgb(MUTED)).child(tr!(
                    "Up to 2,073,600 pixels per frame and 4,096 px per side.",
                    "До 2 073 600 пикселей в кадре и 4 096 по каждой стороне."
                )));
            }
            let modes = [
                (Palette::Fast, tr!("Fast", "Быстро")),
                (Palette::Full, tr!("Full", "Весь ролик")),
                (Palette::Diff, tr!("Changes", "Изменения")),
                (Palette::Single, tr!("Per frame", "По кадрам")),
            ];
            let mode = applied.palette();
            let selected = modes.iter().find(|(m, _)| *m == mode).unwrap().1;
            field!(
                palette,
                tr_format!("GIF palette · {selected}", "Палитра GIF · {selected}"),
                mode,
                modes
            );
            if mode == Palette::Fast {
                return block.child(muted(tr!(
                    "Save directly with a fixed palette.",
                    "Сохранять сразу с фиксированной палитрой."
                )));
            }
            let labels = [
                tr!("Off", "Выкл."),
                "Bayer",
                "Heckbert",
                "Floyd–Steinberg",
                "Sierra 2",
                "Sierra Lite",
                "Sierra 3",
                "Burkes",
                "Atkinson",
            ];
            let dither = applied.dither();
            let label = labels[dither as usize];
            field!(
                dither,
                tr_format!("Dither · {label}", "Дизеринг · {label}"),
                dither,
                labels
                    .into_iter()
                    .enumerate()
                    .map(|(i, name)| (i as u8, name))
            );
            if dither == 1 {
                let scale = applied.bayer_scale();
                field!(
                    bayer_scale,
                    tr_format!("Bayer scale · {scale}", "Шкала Bayer · {scale}"),
                    scale,
                    [(0, "0"), (1, "1"), (2, "2"), (3, "3"), (4, "4"), (5, "5")]
                );
            }
            let tip = match mode {
                Palette::Full => tr!(
                    "One palette for the whole recording.",
                    "Общая палитра для всей записи."
                ),
                Palette::Diff => tr!(
                    "Favor colors in moving areas.",
                    "Приоритет цветов в движущихся областях."
                ),
                Palette::Single => tr!(
                    "Refresh colors on each frame. May flicker.",
                    "Цвета подбираются для каждого кадра. Возможно мерцание."
                ),
                Palette::Fast => unreachable!(),
            };
            return block
                .child(div().text_size(px(13.)).text_color(rgb(MUTED)).child(tip))
                .child(div().text_size(px(13.)).text_color(rgb(MUTED)).child(tr!(
                    "Uses temporary disk space. GIF encoding starts when you stop.",
                    "Нужно место на диске. Кодирование GIF начнётся после остановки."
                )));
        }

        field!(
            hevc,
            tr!("Video", "Видео"),
            applied.hevc(),
            [(false, "H.264"), (true, "H.265")]
        );
        field!(
            engine,
            tr!("Encoder", "Кодировщик"),
            applied.engine(),
            [
                (Engine::Cpu, "CPU"),
                (Engine::Nvenc, "NVENC"),
                (Engine::Amf, "AMD AMF"),
                (Engine::Qsv, "Intel QSV")
            ]
        );
        block = block.child(self.probe_control(applied, cx));
        let preset = applied.preset_name();
        let speed = tr_format!("Preset · {preset}", "Пресет · {preset}");
        match applied.engine() {
            Engine::Cpu => {
                field!(
                    preset,
                    speed,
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
            }
            Engine::Nvenc => {
                field!(
                    nv_preset,
                    speed,
                    applied.nv_preset.unwrap_or(3),
                    [
                        (0, "P1"),
                        (1, "P2"),
                        (2, "P3"),
                        (3, "P4"),
                        (4, "P5"),
                        (5, "P6"),
                        (6, "P7")
                    ]
                );
                field!(
                    nv_tune,
                    tr!("Tuning", "Режим"),
                    applied.nv_tune.unwrap_or(1),
                    [(0, "HQ"), (1, "LL"), (2, "ULL"), (3, "Lossless")]
                );
            }
            Engine::Amf => {
                field!(
                    amf_quality,
                    speed,
                    applied.amf_quality.unwrap_or(0),
                    [
                        (0, tr!("Speed", "Скорость")),
                        (1, tr!("Balanced", "Баланс")),
                        (2, tr!("Quality", "Качество"))
                    ]
                );
                field!(
                    amf_usage,
                    tr!("Usage", "Режим"),
                    applied.amf_usage.unwrap_or(2),
                    [
                        (0, tr!("Standard", "Обычный")),
                        (1, "ULL"),
                        (2, "LL"),
                        (3, tr!("Webcam", "Камера")),
                        (4, "HQ"),
                        (5, "LL + HQ")
                    ]
                );
            }
            Engine::Qsv => {
                field!(
                    qsv_preset,
                    speed,
                    applied.qsv_preset.unwrap_or(2),
                    [
                        (0, "veryfast"),
                        (1, "faster"),
                        (2, "fast"),
                        (3, "medium"),
                        (4, "slow"),
                        (5, "slower"),
                        (6, "veryslow")
                    ]
                );
            }
        }
        if applied.engine() != Engine::Cpu
            && let Rate::Kbps(k) = applied.video_rate()
        {
            let mbps = f64::from(k) / 1000.;
            let rate = tr_format!("{mbps} Mbps", "{mbps} Мбит/с");
            let options = [
                (1500, "1.5"),
                (3000, "3"),
                (6000, "6"),
                (8000, "8"),
                (12000, "12"),
                (20000, "20"),
            ];
            match applied.engine() {
                Engine::Nvenc => field!(nv_kbps, rate, k, options),
                Engine::Amf => field!(amf_kbps, rate, k, options),
                Engine::Qsv => field!(qsv_kbps, rate, k, options),
                Engine::Cpu => unreachable!(),
            }
        }
        let aac = applied.audio_rate();
        field!(
            aac,
            tr_format!("AAC · {aac} kbps", "AAC · {aac} кбит/с"),
            aac,
            [(96, "96"), (128, "128"), (192, "192"), (256, "256")]
        );
        let tip = match applied.engine() {
            Engine::Cpu if applied.hevc() => tr!(
                "H.265 uses more CPU. Try ultrafast or select H.264.",
                "H.265 сильнее нагружает CPU. Попробуйте ultrafast или H.264."
            ),
            Engine::Cpu => tr!(
                "Lower CRF improves quality. Faster presets use less CPU.",
                "Ниже CRF — выше качество. Быстрые пресеты снижают нагрузку на процессор."
            ),
            Engine::Nvenc => tr!(
                "P1 favors speed, P7 favors quality. LL and ULL reduce latency.",
                "P1 для скорости, P7 для качества. LL и ULL уменьшают задержку."
            ),
            Engine::Amf => tr!(
                "LL and ULL reduce latency. HQ favors image quality.",
                "LL и ULL уменьшают задержку. HQ повышает качество."
            ),
            Engine::Qsv => tr!(
                "Quick Sync requires a compatible Intel GPU and driver.",
                "Quick Sync требует совместимой графики Intel и драйвера."
            ),
        };
        block.child(div().text_size(px(13.)).text_color(rgb(MUTED)).child(tip))
    }
}
