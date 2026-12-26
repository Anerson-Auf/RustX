use crate::{
    config::Config,
    native::{self, Rect},
};
use anyhow::{Context, Result, ensure};
use std::{
    fs::{self, File},
    io::{BufWriter, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

pub fn output(dir: &Path, ext: &str) -> Result<PathBuf> {
    fs::create_dir_all(dir)?;
    Ok(dir.join(format!(
        "RustX_{}.{ext}",
        chrono::Local::now().format("%Y-%m-%d_%H-%M-%S%.3f")
    )))
}
pub fn capture(area: Option<Rect>, cfg: &Config) -> Result<PathBuf> {
    thread::sleep(Duration::from_millis(170 + cfg.delay as u64 * 1000));
    let rect = match area {
        Some(r) => {
            r.validate()?;
            r
        }
        None => native::active()?,
    };
    let frame = native::grab(rect, cfg.cursor)?;
    save(frame, cfg)
}
pub fn save_alpha(img: image::RgbaImage, cfg: &Config) -> Result<PathBuf> {
    let path = output(&cfg.folder, "png")?;
    let mut tmp = tempfile::NamedTempFile::new_in(&cfg.folder)?;
    let mut writer = BufWriter::new(tmp.as_file_mut());
    img.write_to(&mut writer, image::ImageFormat::Png)?;
    writer.flush()?;
    drop(writer);
    tmp.persist_noclobber(&path)?;
    Ok(path)
}
pub fn save(frame: image::RgbImage, cfg: &Config) -> Result<PathBuf> {
    let ext = match cfg.format.as_str() {
        "JPEG" => "jpg",
        "WebP" => "webp",
        "BMP" => "bmp",
        _ => "png",
    };
    let path = output(&cfg.folder, ext)?;
    let mut tmp = tempfile::NamedTempFile::new_in(&cfg.folder)?;
    let mut buf = BufWriter::new(tmp.as_file_mut());
    if ext == "jpg" {
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, cfg.quality)
            .encode_image(&frame)?
    } else {
        frame.write_to(&mut buf, image::ImageFormat::from_extension(ext).unwrap())?
    }
    buf.flush()?;
    drop(buf);
    tmp.persist_noclobber(&path)?;
    Ok(path)
}
pub fn clipboard(path: &Path) -> Result<gpui_kit::Image> {
    use gpui_kit::ImageFormat::*;
    let kind = match path
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "png" => Png,
        "jpg" | "jpeg" => Jpeg,
        "bmp" => Bmp,
        "webp" => Webp,
        _ => anyhow::bail!(tr!(
            "Copy the video path instead",
            "Скопируйте путь к видео"
        )),
    };
    ensure!(
        path.metadata()?.len() < 100 << 20,
        tr!("Image exceeds 100 MB", "Изображение больше 100 МБ")
    );
    Ok(gpui_kit::Image::from_bytes(kind, fs::read(path)?))
}
fn names(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|line| {
            let name = line.trim().strip_suffix("(audio)")?.trim_end();
            let (_, name) = name.split_once('"')?;
            let name = name.strip_suffix('"')?;
            (!name.is_empty() && !name.contains(['"', '\r', '\n'])).then(|| name.to_owned())
        })
        .collect()
}
pub fn devices() -> Result<Vec<String>> {
    use std::io::{Read, Seek};
    let mut log = tempfile::tempfile()?;
    let mut task = Command::new("ffmpeg.exe")
        .creation_flags(0x08000000 | 0x00004000)
        .args([
            "-hide_banner",
            "-nostdin",
            "-list_devices",
            "true",
            "-f",
            "dshow",
            "-i",
            "dummy",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(log.try_clone()?)
        .spawn()
        .context(tr!(
            "Install FFmpeg and add it to PATH",
            "Установите FFmpeg и добавьте его в PATH"
        ))?;
    let start = Instant::now();
    while task.try_wait()?.is_none() {
        if start.elapsed() > Duration::from_secs(8) {
            let _ = task.kill();
            let _ = task.wait();
            anyhow::bail!(tr!(
                "Device scan timed out",
                "Истекло время поиска устройств"
            ))
        }
        thread::sleep(Duration::from_millis(100));
    }
    log.rewind()?;
    let mut text = String::new();
    log.take(1 << 20).read_to_string(&mut text)?;
    let result = names(&text);
    ensure!(
        !result.is_empty(),
        tr!(
            "No DirectShow audio inputs found",
            "Аудиовходы DirectShow не найдены"
        )
    );
    Ok(result)
}
pub struct Recording {
    child: Child,
    path: PathBuf,
    started: Instant,
}
impl Recording {
    pub fn elapsed(&self) -> u64 {
        self.started.elapsed().as_secs()
    }
    pub fn pid(&self) -> u32 {
        self.child.id()
    }
    pub fn finished(&mut self) -> bool {
        !matches!(self.child.try_wait(), Ok(None))
    }
    pub fn start(rect: Rect, cfg: &Config, gif: bool) -> Result<Self> {
        let path = output(&cfg.folder, if gif { "gif" } else { "mp4" })?;
        let size = format!("{}x{}", rect.w & !1, rect.h & !1);
        let mut cmd = Command::new("ffmpeg.exe");
        cmd.creation_flags(0x08000000).args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-n",
            "-f",
            "gdigrab",
            "-framerate",
            &if gif {
                cfg.gif_fps.clamp(1, 30)
            } else {
                cfg.video_fps.clamp(1, 60)
            }
            .to_string(),
            "-draw_mouse",
            if cfg.cursor { "1" } else { "0" },
            "-offset_x",
            &rect.x.to_string(),
            "-offset_y",
            &rect.y.to_string(),
            "-video_size",
            &size,
            "-i",
            "desktop",
        ]);
        let audio = cfg.audio.as_ref().filter(|_| !gif);
        if let Some(device) = audio {
            cmd.args([
                "-thread_queue_size",
                "64",
                "-f",
                "dshow",
                "-i",
                &format!("audio={device}"),
            ]);
        }
        Self::encode(cmd, path, gif, audio.is_some(), cfg.record_ms)
    }
    fn encode(mut cmd: Command, path: PathBuf, gif: bool, audio: bool, limit: u32) -> Result<Self> {
        if limit > 0 {
            cmd.args([
                "-t",
                &format!("{:.3}", limit.clamp(1000, 3_600_000) as f64 / 1000.),
            ]);
        }
        if audio && !gif {
            cmd.args([
                "-map", "0:v:0", "-map", "1:a:0", "-c:a", "aac", "-b:a", "128k",
            ]);
        } else {
            cmd.arg("-an");
        }
        cmd.args(["-threads", "2", "-filter_threads", "1"]);
        if gif {
            cmd.args(["-vf", "scale='min(960,iw)':-2:flags=bilinear"]);
        } else {
            cmd.args([
                "-c:v",
                "libx264",
                "-preset",
                "veryfast",
                "-crf",
                "20",
                "-pix_fmt",
                "yuv420p",
                "-movflags",
                "+frag_keyframe+empty_moov",
            ]);
        }
        let started = Instant::now();
        let mut child = cmd
            .arg(&path)
            .stdin(Stdio::piped())
            .stderr(Stdio::null())
            .stdout(Stdio::null())
            .spawn()
            .context(tr!(
                "Install FFmpeg and add it to PATH",
                "Установите FFmpeg и добавьте его в PATH"
            ))?;
        thread::sleep(Duration::from_millis(350));
        ensure!(
            child.try_wait()?.is_none(),
            tr!(
                "FFmpeg could not start recording",
                "FFmpeg не смог начать запись"
            )
        );
        Ok(Self {
            child,
            path,
            started,
        })
    }
    pub fn stop(mut self) -> Result<PathBuf> {
        if let Some(mut pipe) = self.child.stdin.take() {
            let _ = pipe.write_all(b"q\n");
        }
        let start = Instant::now();
        loop {
            if let Some(status) = self.child.try_wait()? {
                ensure!(
                    status.success() && File::open(&self.path)?.metadata()?.len() > 0,
                    tr!("Recording was not saved", "Запись не сохранена")
                );
                return Ok(self.path.clone());
            }
            ensure!(
                start.elapsed() < Duration::from_secs(12),
                tr!("FFmpeg is not responding", "FFmpeg не отвечает")
            );
            thread::sleep(Duration::from_millis(70));
        }
    }
}
impl Drop for Recording {
    fn drop(&mut self) {
        if let Some(mut pipe) = self.child.stdin.take() {
            let _ = pipe.write_all(b"q\n");
        }
        if self.child.try_wait().ok() == Some(None) {
            for _ in 0..20 {
                thread::sleep(Duration::from_millis(50));
                if self.child.try_wait().ok() != Some(None) {
                    return;
                }
            }
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_directshow_audio_inputs() {
        let log = "[dshow @ 00] \"Webcam\" (video)\n[dshow @ 00] \"Mic 1\" (audio)\n[dshow @ 00] Alternative name \"id\"\n";
        assert_eq!(names(log), vec!["Mic 1"]);
    }
    #[test]
    fn synthetic_recording() {
        if std::env::var_os("RUSTX_TEST_FFMPEG").is_none() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        for gif in [false, true] {
            let path = dir.path().join(if gif { "test.gif" } else { "test.mp4" });
            let mut cmd = Command::new("ffmpeg.exe");
            cmd.creation_flags(0x08000000).args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-re",
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=320x180:rate=10",
                "-t",
                "5",
            ]);
            if !gif {
                cmd.args([
                    "-f",
                    "lavfi",
                    "-i",
                    "anullsrc=channel_layout=mono:sample_rate=44100",
                    "-t",
                    "5",
                ]);
            }
            let mut rec =
                Recording::encode(cmd, path, gif, !gif, if gif { 1000 } else { 0 }).unwrap();
            if gif {
                while !rec.finished() && rec.elapsed() < 4 {
                    thread::sleep(Duration::from_millis(100))
                }
                assert!(rec.finished());
            } else {
                thread::sleep(Duration::from_millis(650));
            }
            let saved = rec.stop().unwrap();
            let out = fs::read(&saved).unwrap();
            let cfg = Config {
                folder: dir.path().to_path_buf(),
                ..Config::default()
            };
            use crate::clips::{Clip, Format};
            let clip = Clip::new(if gif { Format::Mp4 } else { Format::Gif }, "0", "0.35").unwrap();
            let trimmed = clip.render(&saved, &cfg).unwrap();
            assert!(trimmed.metadata().unwrap().len() > 100);
            let poster = Clip::new(Format::Frame, "0", "")
                .unwrap()
                .render(&saved, &cfg)
                .unwrap();
            assert_eq!(image::image_dimensions(poster).unwrap(), (320, 180));
            assert!(out.len() > 512);
            if gif {
                assert!(out.starts_with(b"GIF8"))
            } else {
                assert_eq!(&out[4..8], b"ftyp");
                assert!(out.windows(4).any(|s| s == b"mp4a"));
            }
        }
    }
    #[test]
    fn encodes_screenshots() {
        let dir = tempfile::tempdir().unwrap();
        for fmt in ["PNG", "JPEG", "WebP", "BMP"] {
            let cfg = Config {
                folder: dir.path().to_owned(),
                format: fmt.into(),
                ..Default::default()
            };
            let file = save(image::RgbImage::new(37, 23), &cfg).unwrap();
            assert_eq!(image::image_dimensions(&file).unwrap(), (37, 23));
            assert!(!clipboard(&file).unwrap().bytes.is_empty());
        }
    }
}
