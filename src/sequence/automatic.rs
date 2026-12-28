use super::*;
use native::{RecordingWindow, ScrollWindow};

enum Step {
    Frame(RgbImage),
    End(ScrollEnd),
    Cancel,
}

fn wait_step(ms: u64, stop: &AtomicBool) -> Option<Step> {
    let end = Instant::now() + Duration::from_millis(ms);
    let mut interrupted = None;
    loop {
        if native::escape() {
            return Some(Step::Cancel);
        }
        if stop.load(Ordering::Relaxed) {
            return Some(Step::End(ScrollEnd::Stopped));
        }
        // A modifier often precedes the stop hotkey. Stop scrolling immediately,
        // but give the hotkey listener a moment to distinguish a requested save.
        if interrupted.is_none() && ScrollWindow::interacting() {
            interrupted = Some(Instant::now() + Duration::from_millis(250));
        }
        let remaining = interrupted
            .unwrap_or(end)
            .saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return interrupted.map(|_| Step::End(ScrollEnd::Interrupted));
        }
        thread::sleep(remaining.min(Duration::from_millis(25)));
    }
}

// Keep a 6 KiB sample between refreshes rather than a third screenshot.
fn sample_rows(image: &RgbImage, top: u32, rows: u32) -> Vec<[u8; 3]> {
    let mut pixels = Vec::with_capacity(64 * 32);
    for y in 1..=64 {
        for x in 1..=32 {
            pixels.push(image[(x * image.width() / 33, top + y * rows / 65)].0);
        }
    }
    pixels
}

fn matches_sample(a: &[[u8; 3]], b: &[[u8; 3]], tolerance: usize) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .filter(|(l, r)| l.iter().zip(r.iter()).any(|(x, y)| x.abs_diff(*y) >= 8))
            .nth(tolerance)
            .is_none()
}

fn verified_rows(prev: &RgbImage, frame: &RgbImage) -> Option<u32> {
    let rows = overlap(prev, frame)?;
    if rows == frame.height() {
        return None;
    }
    let tail = sample_rows(prev, prev.height() - rows, rows);
    let head = sample_rows(frame, 0, rows);
    matches_sample(&tail, &head, 96).then_some(rows)
}

fn step(window: ScrollWindow, area: Rect, prev: &RgbImage, stop: &AtomicBool) -> Result<Step> {
    if let Some(reason) = wait_step(0, stop) {
        return Ok(reason);
    }
    if !window.down() {
        return Ok(wait_step(0, stop).unwrap_or_else(|| {
            Step::End(if window.valid() {
                ScrollEnd::Blocked
            } else {
                ScrollEnd::WindowChanged
            })
        }));
    }
    // Smooth scrolling can last several refreshes. Wait for a stable pair before
    // appending and never issue a second wheel request during an animation.
    let before = sample_rows(prev, 0, prev.height());
    let mut prior: Option<Vec<[u8; 3]>> = None;
    for sample in 0..=6 {
        if let Some(reason) = wait_step(if sample == 0 { 225 } else { 85 }, stop) {
            return Ok(reason);
        }
        if !window.valid() {
            return Ok(Step::End(ScrollEnd::WindowChanged));
        }
        let frame = native::grab(area, false)?;
        if let Some(reason) = wait_step(0, stop) {
            return Ok(reason);
        }
        if !window.valid() {
            return Ok(Step::End(ScrollEnd::WindowChanged));
        }
        let current = sample_rows(&frame, 0, frame.height());
        if let Some(last) = prior.as_ref()
            && matches_sample(last, &current, 4)
        {
            if !matches_sample(&before, &current, 4) {
                return Ok(Step::Frame(frame));
            }
            if sample >= 4 {
                return Ok(Step::End(ScrollEnd::Idle));
            }
        }
        prior = Some(current);
    }
    Ok(Step::End(ScrollEnd::LostOverlap))
}

fn assemble(
    mut prev: RgbImage,
    limit: usize,
    mut next: impl FnMut(&RgbImage) -> Result<Step>,
) -> Result<Option<(RgbImage, ScrollEnd)>> {
    let mut strip = Strip::new(&prev);
    let mut end = ScrollEnd::FrameLimit;
    for _ in 0..120 {
        let frame = match next(&prev)? {
            Step::Cancel => return Ok(None),
            Step::End(reason) => {
                end = reason;
                break;
            }
            Step::Frame(frame) => frame,
        };
        let Some(rows) = verified_rows(&prev, &frame) else {
            end = ScrollEnd::LostOverlap;
            break;
        };
        if strip.append(&frame, rows, limit).is_err() {
            end = ScrollEnd::Size;
            break;
        }
        prev = frame;
    }
    if strip.rows.len() == prev.as_raw().len() {
        if matches!(end, ScrollEnd::Stopped | ScrollEnd::Interrupted) {
            return Ok(None);
        }
        anyhow::bail!(match end {
            ScrollEnd::WindowChanged => invalid_window(),
            ScrollEnd::Size => tr!("Choose a smaller area", "Выберите область поменьше"),
            _ => tr!(
                "No matching rows. Select only the scrolling area or use manual scrolling.",
                "Нет совпадений. Выделите только прокручиваемую часть или листайте вручную."
            ),
        })
    }
    Ok(Some((strip.finish(), end)))
}

fn invalid_window() -> &'static str {
    tr!(
        "Select content inside the active window and keep it visible.",
        "Выделите содержимое активного окна и не перекрывайте его."
    )
}

pub fn automatic(
    root: RecordingWindow,
    rect: Rect,
    cfg: &Config,
    stop: &AtomicBool,
) -> Result<Option<(PathBuf, ScrollEnd, u32)>> {
    ensure!(
        rect.h >= 240 && rect.w >= 32 && i64::from(rect.w) * i64::from(rect.h) < 10_000_000,
        tr!(
            "Select a scrolling area at least 32 × 240 px, under 10 MP",
            "Выберите прокручиваемую область от 32 × 240 пикселей и меньше 10 Мп"
        )
    );
    let limit = strip_limit(rect, &cfg.format)?;
    if !wait(450, || native::escape() || stop.load(Ordering::Relaxed)) {
        return Ok(None);
    }
    let window = ScrollWindow::bind(root, rect).ok_or_else(|| anyhow::anyhow!(invalid_window()))?;
    let first = native::grab(rect, false)?;
    ensure!(window.valid(), invalid_window());
    let start = Instant::now();
    let result = assemble(first, limit, |prev| {
        if start.elapsed() >= Duration::from_secs(60) {
            return Ok(Step::End(ScrollEnd::TimeLimit));
        }
        step(window, rect, prev, stop)
    })?;
    save_result(result, native::escape(), |image| media::save(image, cfg))
}

fn save_result(
    result: Option<(RgbImage, ScrollEnd)>,
    cancelled: bool,
    save: impl FnOnce(RgbImage) -> Result<PathBuf>,
) -> Result<Option<(PathBuf, ScrollEnd, u32)>> {
    let Some((image, end)) = result.filter(|_| !cancelled) else {
        return Ok(None);
    };
    let height = image.height();
    Ok(Some((save(image)?, end, height)))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn frame(top: u32) -> RgbImage {
        RgbImage::from_fn(80, 320, |x, y| {
            let n = y + top;
            image::Rgb([x as u8, n as u8, (n * 37 + x * 13) as u8])
        })
    }
    #[test]
    fn dense_check_rejects_an_accidental_match_in_blank_columns() {
        let first = frame(0);
        let mut second = frame(100);
        for (x, _, pixel) in second.enumerate_pixels_mut() {
            if !(1..=12).any(|i| x == i * 80 / 13) {
                *pixel = image::Rgb([255, 255, 255]);
            }
        }
        assert_eq!(overlap(&first, &second), Some(220));
        assert_eq!(verified_rows(&first, &second), None);
        let before = sample_rows(&first, 0, 320);
        assert_eq!(before.len() * 3, 6144);
        assert!(matches_sample(&before, &before, 4));
        assert!(!matches_sample(&before, &sample_rows(&second, 0, 320), 4));
    }

    #[test]
    fn exact_tail_and_no_more_wheel_requests_at_bottom() {
        let mut frames = [
            Step::Frame(frame(100)),
            Step::Frame(frame(163)),
            Step::End(ScrollEnd::Idle),
        ]
        .into_iter();
        let (image, end) = assemble(frame(0), 200_000, |_| Ok(frames.next().unwrap()))
            .unwrap()
            .unwrap();
        assert_eq!(end, ScrollEnd::Idle);
        assert_eq!(image.dimensions(), (80, 483));
        assert_eq!(image[(40, 482)], frame(163)[(40, 319)]);
    }
    #[test]
    fn interrupted_capture_warns_and_late_escape_prevents_saving() {
        let result = || Some((frame(0), ScrollEnd::Interrupted));
        assert!(
            save_result(result(), true, |_| panic!("cancelled before save"))
                .unwrap()
                .is_none()
        );
        let (_, end, height) = save_result(result(), false, |_| Ok("partial.png".into()))
            .unwrap()
            .unwrap();
        assert!(end.warning().is_some());
        assert_eq!(height, 320);
        assert!(ScrollEnd::Stopped.warning().is_none());
        assert!(
            assemble(frame(0), 200_000, |_| Ok(Step::End(ScrollEnd::Interrupted)))
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn stop_and_window_changes_keep_only_the_verified_strip() {
        for end in [
            ScrollEnd::Stopped,
            ScrollEnd::Interrupted,
            ScrollEnd::WindowChanged,
            ScrollEnd::Blocked,
        ] {
            let mut steps = [Step::Frame(frame(100)), Step::End(end)].into_iter();
            let (image, reason) = assemble(frame(0), 200_000, |_| Ok(steps.next().unwrap()))
                .unwrap()
                .unwrap();
            assert_eq!(reason, end);
            assert_eq!(image.height(), 420);
        }
        let mut steps = [Step::Frame(frame(100)), Step::Cancel].into_iter();
        assert!(
            assemble(frame(0), 200_000, |_| Ok(steps.next().unwrap()))
                .unwrap()
                .is_none()
        );
        assert!(
            assemble(frame(0), 200_000, |_| Ok(Step::End(
                ScrollEnd::WindowChanged
            )))
            .is_err()
        );
    }
    #[test]
    fn no_extra_scroll_after_missing_overlap_or_memory_limit() {
        for (limit, expected) in [
            (200_000, ScrollEnd::LostOverlap),
            (110_000, ScrollEnd::Size),
        ] {
            let next = if expected == ScrollEnd::Size {
                frame(200)
            } else {
                RgbImage::new(80, 320)
            };
            let mut steps = [Step::Frame(frame(100)), Step::Frame(next)].into_iter();
            let (image, end) = assemble(frame(0), limit, |_| Ok(steps.next().unwrap()))
                .unwrap()
                .unwrap();
            assert_eq!(end, expected);
            assert_eq!(image.height(), 420);
        }
    }
}
