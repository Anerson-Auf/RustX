pub mod process;
pub mod timeline;
#[cfg(test)]
#[path = "clips/tests.rs"]
mod trim_tests;
use crate::{config::Config, media};
use anyhow::{Context, Result, bail, ensure};
use std::{
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Mp4,
    Gif,
    Frame,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Clip {
    format: Format,
    start_ms: u64,
    duration_ms: Option<u64>,
}
fn millis(input: &str) -> Result<u64> {
    let s = input.trim().replace(',', ".");
    let n = s
        .parse::<f64>()
        .context(tr!("Enter time in seconds", "Введите время в секундах"))?;
    ensure!(
        (0.0..=86400.0).contains(&n),
        tr!(
            "Time must be between 0 and 86400 seconds",
            "Введите от 0 до 86400 секунд"
        )
    );
    Ok((n * 1000.).round() as u64)
}
impl Clip {
    pub fn new(format: Format, start: &str, duration: &str) -> Result<Self> {
        let start_ms = if start.trim().is_empty() {
            0
        } else {
            millis(start)?
        };
        let duration_ms = if format == Format::Frame || duration.trim().is_empty() {
            None
        } else {
            let d = millis(duration)?;
            ensure!(
                d > 0,
                tr!(
                    "Duration must be positive",
                    "Длительность должна быть больше нуля"
                )
            );
            Some(d)
        };
        Ok(Self {
            format,
            start_ms,
            duration_ms,
        })
    }
    pub fn render(self, input: &Path, cfg: &Config) -> Result<PathBuf> {
        let ext = match self.format {
            Format::Mp4 => "mp4",
            Format::Gif => "gif",
            Format::Frame => "png",
        };
        let output = media::output(cfg, ext, None)?;
        let input = input.canonicalize()?;
        ensure!(
            input.is_file(),
            tr!("Choose a video or GIF", "Выберите видео или GIF")
        );
        let mut cmd = Command::new("ffmpeg.exe");
        let timestamp = |ms: u64| format!("{}.{:03}", ms / 1000, ms % 1000);
        cmd.creation_flags(0x08000000 | 0x00004000)
            .args([
                "-hide_banner",
                "-nostdin",
                "-loglevel",
                "error",
                "-n",
                "-threads",
                "2",
                "-protocol_whitelist",
                "file",
                "-format_whitelist",
                "mov,matroska,webm,gif,avi,mpegts,mpeg",
                "-ss",
                &timestamp(self.start_ms),
                "-i",
            ])
            .arg(input)
            .args([
                "-threads",
                "2",
                "-filter_threads",
                "1",
                "-map",
                "0:v:0",
                "-map_metadata",
                "-1",
            ]);
        if let Some(duration) = self.duration_ms {
            cmd.args(["-t", &timestamp(duration)]);
        }
        match self.format {
            Format::Mp4 => cmd.args([
                "-map",
                "0:a:0?",
                "-vf",
                "pad=ceil(iw/2)*2:ceil(ih/2)*2",
                "-c:v",
                "libx264",
                "-preset",
                "veryfast",
                "-crf",
                "20",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-movflags",
                "+faststart",
            ]),
            Format::Gif => cmd.args([
                "-an",
                "-vf",
                "fps=12,scale='min(960,iw)':-2:flags=bilinear",
                "-loop",
                "0",
            ]),
            Format::Frame => cmd.args(["-an", "-frames:v", "1", "-update", "1"]),
        };
        let dir = tempfile::tempdir_in(&cfg.folder)?;
        let intermediate = dir.path().join(format!("clip.{ext}"));
        let mut child = cmd
            .arg(&intermediate)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .context(tr!(
                "Install FFmpeg and add it to PATH",
                "Установите FFmpeg и добавьте его в PATH"
            ))?;
        let start = Instant::now();
        loop {
            if let Some(status) = child.try_wait()? {
                ensure!(
                    status.success() && intermediate.metadata().is_ok_and(|f| f.len() > 0),
                    tr!(
                        "Check the input format and time range",
                        "Проверьте формат и выбранный интервал"
                    )
                );
                break;
            }
            if start.elapsed() > Duration::from_secs(if cfg!(test) { 15 } else { 600 })
                || (!cfg!(test) && crate::native::escape())
            {
                let _ = child.kill();
                let _ = child.wait();
                bail!(tr!("Conversion stopped", "Преобразование остановлено"))
            }
            thread::sleep(Duration::from_millis(80));
        }
        // Both paths share the output volume. A hard link cannot replace an existing capture.
        std::fs::hard_link(&intermediate, &output).or_else(|_| -> std::io::Result<()> {
            let mut dst = std::fs::File::create_new(&output)?;
            std::io::copy(&mut std::fs::File::open(intermediate)?, &mut dst)?;
            Ok(())
        })?;
        Ok(output)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_times() {
        let c = Clip::new(Format::Mp4, "1,34", "0.2").unwrap();
        assert_eq!((c.start_ms, c.duration_ms), (1340, Some(200)));
        for s in ["NaN", "-2", "0", "1e60", "xyz"] {
            assert!(Clip::new(Format::Gif, "", s).is_err())
        }
    }
}
