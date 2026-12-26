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

fn output(dir: &Path, ext: &str) -> Result<PathBuf> {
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
    let kind = match path.extension().and_then(|v| v.to_str()) {
        Some("png") => Png,
        Some("jpg") => Jpeg,
        Some("bmp") => Bmp,
        Some("webp") => Webp,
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
pub struct Recording {
    child: Child,
    path: PathBuf,
}
impl Recording {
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
            if gif { "10" } else { "30" },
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
        Self::encode(cmd, path, gif)
    }
    fn encode(mut cmd: Command, path: PathBuf, gif: bool) -> Result<Self> {
        cmd.args(["-an", "-threads", "2", "-filter_threads", "1"]);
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
        Ok(Self { child, path })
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
            let rec = Recording::encode(cmd, path, gif).unwrap();
            thread::sleep(Duration::from_millis(650));
            let out = fs::read(rec.stop().unwrap()).unwrap();
            assert!(out.len() > 512);
            if gif {
                assert!(out.starts_with(b"GIF8"))
            } else {
                assert_eq!(&out[4..8], b"ftyp")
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
