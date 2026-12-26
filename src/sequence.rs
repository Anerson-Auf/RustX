use crate::{
    config::Config,
    media,
    native::{self, Rect},
};
use anyhow::{Result, ensure};
use image::RgbImage;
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
    fn append(&mut self, img: &RgbImage, skip: u32) -> Result<()> {
        let tail = &img.as_raw()[self.width as usize * 3 * skip as usize..];
        ensure!(
            self.rows.len() + tail.len() <= 96_000_000,
            tr!(
                "Scrolling capture reached its size limit",
                "Достигнут лимит длинного снимка"
            )
        );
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
pub fn scroll(rect: Rect, cfg: &Config) -> Result<PathBuf> {
    ensure!(
        rect.h >= 64 && i64::from(rect.w) * i64::from(rect.h) < 10_000_000,
        tr!(
            "Select a text area at least 64 pixels tall",
            "Выберите текстовую область высотой от 64 пикселей"
        )
    );
    pause(450)?;
    let mut prev = native::grab(rect, false)?;
    let mut strip = Strip::new(&prev);
    let mut moved = Instant::now();
    let mut steps = 0;
    for _ in 0..120 {
        pause(280)?;
        let frame = native::grab(rect, false)?;
        if let Some(rows) = overlap(&prev, &frame)
            && rows < frame.height()
        {
            if let Err(e) = strip.append(&frame, rows) {
                if steps == 0 {
                    return Err(e);
                }
                break;
            }
            steps += 1;
            prev = frame;
            moved = Instant::now()
        }
        if moved.elapsed() > Duration::from_secs(if steps == 0 { 7 } else { 3 }) {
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
    media::save(strip.finish(), cfg)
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
    fn stitches_only_new_rows() {
        let src = RgbImage::from_fn(160, 280, |x, y| {
            image::Rgb([x as u8, y as u8, (y * 37 + x * 13) as u8])
        });
        let first = image::imageops::crop_imm(&src, 0, 0, 160, 180).to_image();
        let second = image::imageops::crop_imm(&src, 0, 100, 160, 180).to_image();
        let mut strip = Strip::new(&first);
        assert_eq!(overlap(&first, &first), Some(180));
        assert_eq!(overlap(&first, &second), Some(80));
        strip.append(&second, 80).unwrap();
        assert_eq!(strip.finish(), src);
        assert_eq!(overlap(&second, &RgbImage::new(160, 180)), None);
    }
}
