use crate::{
    config::Config,
    media,
    native::{self, Rect},
};
use anyhow::{Result, ensure};
use image::RgbImage;
mod automatic;
pub use automatic::automatic;
use std::{
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

fn overlap(prev: &RgbImage, next: &RgbImage) -> Option<u32> {
    let (w, h) = prev.dimensions();
    if (w, h) != next.dimensions() || h < 32 {
        return None;
    }
    let mut best = None;
    // Compare spread-out samples so a blank margin cannot dominate the match.
    for shift in 0..h * 4 / 5 {
        let rows = h - shift;
        let mut good = 0;
        let mut bad = 0;
        'rows: for i in 1..=16 {
            let y = rows * i / 17;
            for x in 1..=12 {
                let x = w * x / 13;
                let a = prev[(x, shift + y)].0;
                let b = next[(x, y)].0;
                if a.iter().zip(b).all(|(a, b)| a.abs_diff(b) < 8) {
                    good += 1
                } else {
                    bad += 1;
                    if bad > 10 {
                        break 'rows;
                    }
                }
            }
        }
        if bad == 0 {
            return Some(rows);
        }
        if good >= 182 && best.is_none_or(|(score, _)| good > score) {
            best = Some((good, rows))
        }
    }
    best.map(|(_, rows)| rows)
}
struct Strip {
    width: u32,
    rows: Vec<u8>,
}
impl Strip {
    fn new(img: &RgbImage) -> Self {
        Self {
            width: img.width(),
            rows: img.as_raw().clone(),
        }
    }
    fn append(&mut self, img: &RgbImage, skip: u32, limit: usize) -> Result<()> {
        let tail = &img.as_raw()[self.width as usize * 3 * skip as usize..];
        ensure!(
            self.rows.len() + tail.len() <= limit,
            tr!(
                "Scrolling capture reached its size limit",
                "Достигнут лимит длинного снимка"
            )
        );
        if self.rows.capacity() - self.rows.len() < tail.len() {
            let extra = tail
                .len()
                .max(self.rows.len().min(4 << 20))
                .min(limit - self.rows.len());
            self.rows.try_reserve_exact(extra).map_err(|_| {
                anyhow::anyhow!(tr!(
                    "Not enough memory to extend the capture",
                    "Недостаточно памяти для продолжения снимка"
                ))
            })?;
        }
        self.rows.extend_from_slice(tail);
        Ok(())
    }
    fn finish(self) -> RgbImage {
        let h = self.rows.len() as u32 / (self.width * 3);
        RgbImage::from_raw(self.width, h, self.rows).unwrap()
    }
}
fn wait(ms: u64, stopped: impl Fn() -> bool) -> bool {
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(ms) {
        if stopped() {
            return false;
        }
        thread::sleep(Duration::from_millis(50));
    }
    !stopped()
}
fn pause(ms: u64) -> Result<()> {
    ensure!(
        wait(ms, native::escape),
        tr!("Capture cancelled", "Съёмка отменена")
    );
    Ok(())
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ScrollEnd {
    Idle,
    Stopped,
    Interrupted,
    WindowChanged,
    Blocked,
    Size,
    FrameLimit,
    TimeLimit,
    LostOverlap,
}

impl ScrollEnd {
    pub fn warning(self) -> Option<&'static str> {
        Some(match self {
            Self::Idle | Self::Stopped => return None,
            Self::Interrupted => tr!(
                "Part saved · a mouse button or modifier key interrupted scrolling",
                "Часть сохранена · прокрутку прервало нажатие кнопки мыши или клавиши-модификатора"
            ),
            Self::WindowChanged => tr!(
                "Part saved · the window lost focus, moved or was covered",
                "Часть сохранена · окно перемещено, перекрыто или потеряло фокус"
            ),
            Self::Blocked => tr!(
                "Part saved · the window stopped responding to scroll requests",
                "Часть сохранена · окно перестало отвечать на прокрутку"
            ),
            Self::Size => tr!(
                "Part saved · size limit. Retry with PNG or a narrower area using ↓",
                "Часть сохранена · лимит размера. Выберите PNG или нажмите ↓ и сузьте область"
            ),
            Self::FrameLimit => tr!(
                "Part saved · frame limit. Use the ↓ button to capture the rest",
                "Часть сохранена · лимит кадров. Нажмите ↓, чтобы снять продолжение"
            ),
            Self::TimeLimit => tr!(
                "Part saved · reached the one-minute auto-scroll limit",
                "Часть сохранена · автопрокрутка ограничена одной минутой"
            ),
            Self::LostOverlap => tr!(
                "Part saved · overlap lost. Retry with the ↓ button and scroll slower",
                "Часть сохранена · строки не совпали. Нажмите ↓ и листайте медленнее"
            ),
        })
    }
}

fn strip_limit(rect: Rect, format: &str) -> Result<usize> {
    let max_side = match format {
        "WebP" => 16_383,
        "JPEG" => 65_535,
        _ => i32::MAX,
    };
    ensure!(
        (1..=max_side).contains(&rect.w) && (1..max_side).contains(&rect.h),
        tr!(
            "Choose a smaller area or use PNG",
            "Выберите область поменьше или формат PNG"
        )
    );
    Ok((max_side as u64 * rect.w as u64 * 3).min(96_000_000) as usize)
}

pub fn scroll(rect: Rect, cfg: &Config) -> Result<(PathBuf, ScrollEnd)> {
    ensure!(
        rect.h >= 64 && i64::from(rect.w) * i64::from(rect.h) < 10_000_000,
        tr!(
            "Select a text area at least 64 pixels tall",
            "Выберите текстовую область высотой от 64 пикселей"
        )
    );
    let limit = strip_limit(rect, &cfg.format)?;
    pause(450)?;
    let first = native::grab(rect, false)?;
    let start = Instant::now();
    let (image, end) = stitch(first, limit, || {
        pause(280)?;
        Ok((native::grab(rect, false)?, start.elapsed()))
    })?;
    Ok((media::save(image, cfg)?, end))
}

fn stitch(
    mut prev: RgbImage,
    limit: usize,
    mut next: impl FnMut() -> Result<(RgbImage, Duration)>,
) -> Result<(RgbImage, ScrollEnd)> {
    let mut strip = Strip::new(&prev);
    let mut moved = Duration::ZERO;
    let mut steps = 0;
    let mut end = ScrollEnd::FrameLimit;
    for _ in 0..120 {
        let (frame, now) = next()?;
        let matched = overlap(&prev, &frame);
        if let Some(rows) = matched
            && rows < frame.height()
        {
            if let Err(e) = strip.append(&frame, rows, limit) {
                if steps == 0 {
                    return Err(e);
                }
                end = ScrollEnd::Size;
                break;
            }
            steps += 1;
            prev = frame;
            moved = now;
        }
        if now.saturating_sub(moved) > Duration::from_secs(if steps == 0 { 7 } else { 3 }) {
            end = if matched.is_some() {
                ScrollEnd::Idle
            } else {
                ScrollEnd::LostOverlap
            };
            break;
        }
    }
    ensure!(
        steps > 0,
        tr!(
            "No matching rows. Select the scrolling content only and scroll more slowly",
            "Не нашёл совпадений. Выделите только прокручиваемую часть и листайте медленнее"
        )
    );
    Ok((strip.finish(), end))
}
pub fn interval(rect: Rect, cfg: &Config, stop: &AtomicBool) -> (Vec<PathBuf>, Result<()>) {
    series(
        cfg,
        || stop.load(Ordering::Relaxed) || native::escape(),
        || media::save(native::grab(rect, cfg.cursor)?, cfg),
    )
}

fn series(
    cfg: &Config,
    stopped: impl Fn() -> bool,
    mut capture: impl FnMut() -> Result<PathBuf>,
) -> (Vec<PathBuf>, Result<()>) {
    let mut paths = Vec::new();
    for i in 0..cfg.count.clamp(2, 30) {
        let delay = if i == 0 {
            400
        } else {
            (cfg.interval.clamp(1.0, 86400.0) * 1000.0).round() as u64
        };
        if !wait(delay, &stopped) {
            break;
        }
        match capture() {
            Ok(path) => paths.push(path),
            Err(error) => return (paths, Err(error)),
        }
    }
    (paths, Ok(()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stop_interrupts_interval_without_losing_saved_paths() {
        let cfg = Config {
            interval: 60.0,
            count: 10,
            ..Default::default()
        };
        let stopped = AtomicBool::new(false);
        let (paths, result) = series(
            &cfg,
            || stopped.load(Ordering::Relaxed),
            || {
                assert!(!stopped.swap(true, Ordering::Relaxed));
                Ok("first.png".into())
            },
        );
        result.unwrap();
        assert_eq!(paths, [PathBuf::from("first.png")]);
        let (paths, result) = series(&cfg, || true, || panic!("cancelled before capture"));
        result.unwrap();
        assert!(paths.is_empty());
    }
    #[test]
    fn both_scroll_modes_keep_rows_encodable_at_format_boundaries() {
        let rect = Rect {
            x: 0,
            y: 0,
            w: 40,
            h: 180,
        };
        for (format, side) in [("WebP", 16_383), ("JPEG", 65_535)] {
            assert!(
                strip_limit(
                    Rect {
                        w: side + 1,
                        ..rect
                    },
                    format
                )
                .is_err()
            );
            assert!(strip_limit(Rect { h: side, ..rect }, format).is_err());
            let limit = strip_limit(rect, format).unwrap();
            assert_eq!(limit, side as usize * 40 * 3);
            let mut strip = Strip::new(&RgbImage::new(40, side as u32 - 1));
            let frame = RgbImage::new(40, 180);
            strip.append(&frame, 179, limit).unwrap();
            assert!(strip.append(&frame, 179, limit).is_err());
            assert_eq!(strip.finish().height(), side as u32);
        }
        assert_eq!(strip_limit(rect, "PNG").unwrap(), 96_000_000);
        assert_eq!(
            strip_limit(Rect { w: 1920, ..rect }, "WebP").unwrap(),
            94_366_080
        );
    }

    #[test]
    fn scroll_reports_partial_results_and_retains_only_matched_rows() {
        let frame = |start: u32| {
            RgbImage::from_fn(40, 180, |x, y| {
                let y = start + y;
                image::Rgb([x as u8, y as u8, (y * 37 + x * 13) as u8])
            })
        };
        for (limit, last, expected) in [
            (100_000, frame(100), ScrollEnd::Idle),
            (100_000, RgbImage::new(40, 180), ScrollEnd::LostOverlap),
            (280 * 40 * 3, frame(200), ScrollEnd::Size),
        ] {
            let mut frames =
                [(frame(100), Duration::ZERO), (last, Duration::from_secs(4))].into_iter();
            let (image, end) = stitch(frame(0), limit, || Ok(frames.next().unwrap())).unwrap();
            assert_eq!(image.dimensions(), (40, 280));
            assert_eq!(end, expected);
            assert_eq!(end.warning().is_some(), expected != ScrollEnd::Idle);
        }
        let (_, end) = stitch(frame(0), 100_000, || Ok((frame(100), Duration::ZERO))).unwrap();
        assert_eq!(end, ScrollEnd::FrameLimit);
        assert!(end.warning().is_some());
        assert!(stitch(frame(0), 100_000, || Ok((frame(0), Duration::from_secs(8)))).is_err());
    }

    #[test]
    fn stitches_only_new_rows() {
        let src = RgbImage::from_fn(160, 280, |x, y| {
            image::Rgb([x as u8, y as u8, (y * 37 + x * 13) as u8])
        });
        let first = image::imageops::crop_imm(&src, 0, 0, 160, 180).to_image();
        let second = image::imageops::crop_imm(&src, 0, 100, 160, 180).to_image();
        let mut strip = Strip::new(&first);
        assert_eq!(overlap(&first, &first), Some(180));
        assert_eq!(overlap(&first, &second), Some(80));
        strip.append(&second, 80, 96_000_000).unwrap();
        assert_eq!(strip.finish(), src);
        assert_eq!(overlap(&second, &RgbImage::new(160, 180)), None);
    }
}
