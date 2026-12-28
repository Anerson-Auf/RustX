use crate::{
    config::Config,
    editor::{Scene, Tool},
    native::{self, Rect},
};
use anyhow::{Context, Result, ensure};
use std::{
    fs::{self, File},
    io::{BufRead, BufReader, BufWriter, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

pub fn output(cfg: &Config, ext: &str, dimensions: Option<(u32, u32)>) -> Result<PathBuf> {
    fs::create_dir_all(&cfg.folder)?;
    let stem = cfg.files.stem(dimensions);
    let mut path = cfg.folder.join(format!("{stem}.{ext}"));
    // Keep the no-clobber check at publication even after choosing an available name.
    if path.try_exists()? {
        path = cfg
            .folder
            .join(format!("{stem}-{}.{ext}", uuid::Uuid::new_v4().simple()));
    }
    Ok(path)
}
pub fn wait_for_capture(delay_ms: u32) {
    // Let Windows finish hiding the RustX window before reading the desktop.
    thread::sleep(Duration::from_millis(170 + u64::from(delay_ms)));
}

pub fn capture_frame(area: Option<Rect>, cursor: bool, delay_ms: u32) -> Result<image::RgbImage> {
    wait_for_capture(delay_ms);
    let rect = match area {
        Some(r) => {
            r.validate()?;
            r
        }
        None => native::active()?,
    };
    native::grab(rect, cursor)
}
pub fn save_scene(scene: &Scene, cfg: &Config) -> Result<PathBuf> {
    let rgba = scene.flatten();
    if scene.shaped()
        || scene
            .marks
            .iter()
            .any(|m| matches!(m.tool, Tool::Cut | Tool::Lift(_)))
        || rgba.pixels().any(|p| p.0[3] != 255)
    {
        write_png(rgba, cfg)
    } else {
        save(image::DynamicImage::ImageRgba8(rgba).into_rgb8(), cfg)
    }
}
pub fn save_as(mut image: image::RgbaImage, mut path: PathBuf, quality: u8) -> Result<PathBuf> {
    if path.extension().is_none() {
        path.set_extension("png");
    }
    let extension = path
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    ensure!(
        matches!(extension.as_str(), "png" | "webp" | "jpg" | "jpeg" | "bmp"),
        tr!(
            "Choose PNG, WebP, JPEG or BMP",
            "Выберите PNG, WebP, JPEG или BMP"
        )
    );
    let alpha = matches!(extension.as_str(), "png" | "webp");
    ensure!(
        alpha || image.pixels().all(|p| p.0[3] == 255),
        tr!(
            "Choose PNG or WebP to keep transparency",
            "Для сохранения прозрачности выберите PNG или WebP"
        )
    );
    let folder = path
        .parent()
        .context(tr!("Choose a folder", "Выберите папку"))?;
    let mut temp = tempfile::NamedTempFile::new_in(folder)?;
    {
        let mut writer = BufWriter::new(temp.as_file_mut());
        if alpha {
            crate::editor::clear_transparent(&mut image);
            image.write_to(
                &mut writer,
                image::ImageFormat::from_extension(&extension).unwrap(),
            )?
        } else {
            let rgb = image::DynamicImage::ImageRgba8(image).into_rgb8();
            if extension == "bmp" {
                rgb.write_to(&mut writer, image::ImageFormat::Bmp)?
            } else {
                image::codecs::jpeg::JpegEncoder::new_with_quality(&mut writer, quality)
                    .encode_image(&rgb)?
            }
        }
        writer.flush()?;
    }
    temp.persist_noclobber(&path).context(tr!(
        "Choose an unused file name",
        "Укажите свободное имя файла"
    ))?;
    Ok(path)
}

pub fn save_alpha(mut img: image::RgbaImage, cfg: &Config) -> Result<PathBuf> {
    crate::editor::clear_transparent(&mut img);
    write_png(img, cfg)
}
fn write_png(img: image::RgbaImage, cfg: &Config) -> Result<PathBuf> {
    let path = output(cfg, "png", Some(img.dimensions()))?;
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
    let path = output(cfg, ext, Some(frame.dimensions()))?;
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
    progress: Option<thread::JoinHandle<Duration>>,
}
impl Recording {
    pub fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }
    pub fn finished(&mut self) -> bool {
        !matches!(self.child.try_wait(), Ok(None))
    }
    pub fn input(
        rect: Rect,
        cfg: &Config,
        gif: bool,
        window: Option<std::num::NonZeroUsize>,
    ) -> Command {
        let size = format!("{}x{}", rect.w, rect.h);
        let mut cmd = Command::new("ffmpeg.exe");
        cmd.creation_flags(0x08000000 | 0x4000).args([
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
            if cfg.record_cursor.unwrap_or(cfg.cursor) {
                "1"
            } else {
                "0"
            },
            "-video_size",
            &size,
        ]);
        if let Some(hwnd) = window {
            // gdigrab's window coordinates start at the client origin. Never
            // reinterpret a failed HWND input as a request for the desktop.
            cmd.arg("-i").arg(format!("hwnd={hwnd}"));
        } else {
            cmd.args([
                "-offset_x",
                &rect.x.to_string(),
                "-offset_y",
                &rect.y.to_string(),
                "-i",
                "desktop",
            ]);
        }
        let audio = cfg.audio.as_ref().filter(|_| !gif);
        if let Some(device) = audio {
            cmd.args(["-f", "dshow", "-i", &format!("audio={device}")]);
        }
        cmd
    }
    // All parts must decode to one canvas, even when the user changes the
    // selection between takes. Scale the chosen pixels, never the input area.
    pub fn canvas(
        first: Rect,
        area: Rect,
        gif: Option<crate::recording::encoding::GifWidth>,
    ) -> String {
        let rounded = |n: i64, d: i64| ((n + d / 2) / d).max(1);
        let (mut width, mut height) = (i64::from(first.w), i64::from(first.h));
        if let Some(size) = gif {
            (width, height) = size.fit(width, height);
        }
        let (iw, ih) = (i64::from(area.w), i64::from(area.h));
        let (w, h) = if iw * height > ih * width {
            (width, rounded(ih * width, iw))
        } else {
            (rounded(iw * height, ih), height)
        };
        if gif.is_none() {
            width += width % 2;
            height += height % 2;
        }
        let mut filter = String::new();
        if (w, h) != (iw, ih) {
            filter.push_str(&format!("scale={w}:{h}:flags=bilinear,"));
        }
        if (w, h) != (width, height) {
            filter.push_str(&format!("pad={width}:{height}:(ow-iw)/2:(oh-ih)/2,"));
        }
        filter.push_str("setsar=1");
        filter
    }
    pub fn encode(
        mut cmd: Command,
        path: PathBuf,
        filter: String,
        encoding: crate::recording::Encoding,
        gif: bool,
        audio: bool,
        limit: u32,
    ) -> Result<Self> {
        if limit > 0 {
            cmd.args(["-t", &format!("{:.3}", limit.min(3_600_000) as f64 / 1000.)]);
        }
        if audio && !gif {
            cmd.args(["-map", "0:v:0", "-map", "1:a:0", "-c:a", "aac"]);
        } else {
            cmd.arg("-an");
        }
        cmd.args(["-threads", "2", "-filter_threads", "1"]);
        cmd.arg("-vf").arg(filter);
        if !gif {
            encoding.configure(&mut cmd, audio);
        } else if encoding.palette() != crate::recording::encoding::Palette::Fast {
            // Lossless RGB, including odd-sized regions. Quantize only once
            // after the last take, so a pause doesn't change the palette.
            cmd.args([
                "-c:v", "ffv1", "-level", "3", "-pix_fmt", "bgr0", "-threads", "1",
            ]);
        }
        let started = Instant::now();
        let mut child = cmd
            .args(["-nostats", "-progress", "pipe:1"])
            .arg(&path)
            .stdin(Stdio::piped())
            .stderr(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .context(tr!(
                "Install FFmpeg and add it to PATH",
                "Установите FFmpeg и добавьте его в PATH"
            ))?;
        let pipe = child.stdout.take().unwrap();
        let mut recording = Self {
            child,
            path,
            started,
            progress: None,
        };
        // Use the media clock for the next segment's time budget. Startup and
        // encoder drain time must not consume the user's recording limit.
        recording.progress = Some(
            thread::Builder::new()
                .name("ffmpeg-progress".into())
                .spawn(move || {
                    let micros = BufReader::new(pipe)
                        .lines()
                        .map_while(Result::ok)
                        .filter_map(|line| line.strip_prefix("out_time_us=")?.parse::<u64>().ok())
                        .max()
                        .unwrap_or_default();
                    Duration::from_micros(micros)
                })?,
        );
        thread::sleep(Duration::from_millis(350));
        ensure!(
            recording
                .child
                .try_wait()?
                .is_none_or(|status| status.success()),
            if gif {
                tr!(
                    "FFmpeg could not start GIF recording",
                    "FFmpeg не смог начать запись GIF"
                )
                .to_owned()
            } else {
                let name = encoding.encoder();
                tr_format!(
                    "Recording failed. Test {name} in Settings and check the audio input.",
                    "Ошибка записи. Проверьте {name} в настройках и источник звука."
                )
            }
        );
        Ok(recording)
    }
    pub fn stop(mut self) -> Result<(PathBuf, Duration)> {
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
                let elapsed = self.progress.take().unwrap().join().unwrap_or_default();
                return Ok((self.path.clone(), elapsed));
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
    fn redacted_source_cannot_change_export_copy_pin_or_thumbnail() {
        use crate::editor::{Mark, render};
        let capture = |format: &str, secret| {
            let dir = tempfile::tempdir().unwrap();
            let mut cfg = Config {
                folder: dir.path().to_owned(),
                format: format.into(),
                ..Config::default()
            };
            cfg.tasks.pin = true;
            cfg.tasks.thumbnail = true;
            let src = Rect {
                x: 10,
                y: 12,
                w: 20,
                h: 16,
            };
            let image = image::RgbaImage::from_fn(80, 60, |x, y| {
                image::Rgba(if (10..30).contains(&x) && (12..28).contains(&y) {
                    secret
                } else {
                    [x as u8, y as u8, 41, 255]
                })
            });
            let mark = |tool, start, end| Mark {
                patch: None,
                picture: None,
                style: Default::default(),
                tool,
                points: vec![start, end],
                text: String::new(),
                color: 0xff3300,
                width: 3,
            };
            let scene = Scene {
                effects: None,
                font: Default::default(),
                frame: render(image),
                crop: mark(Tool::Crop, (75, 58), (5, 6)),
                marks: vec![
                    mark(Tool::Hide, (30, 28), (10, 12)),
                    mark(Tool::Clone(Some(src)), (40, 12), (60, 28)),
                    mark(Tool::Arrow, (20, 40), (54, 46)),
                ],
            };
            let path = save_scene(&scene, &cfg).unwrap();
            let file = fs::read(&path).unwrap();
            assert_eq!(clipboard(&path).unwrap().bytes, file);
            let saved = image::load_from_memory(&file).unwrap().into_rgba8();
            assert_eq!(saved.dimensions(), (70, 52));
            if format != "JPEG" {
                assert_eq!(saved[(5, 6)].0, [16, 17, 20, 255]);
                assert_eq!(saved[(35, 6)].0, [16, 17, 20, 255]);
                assert!(saved.pixels().any(|p| p.0 == [255, 51, 0, 255]));
            }
            let result = crate::post::process(&path, &cfg, false).unwrap();
            let thumb = fs::read_dir(dir.path().join("Thumbnails"))
                .unwrap()
                .next()
                .unwrap()
                .unwrap()
                .path();
            (
                file,
                result.pin.unwrap().as_bytes(0).unwrap().to_vec(),
                fs::read(thumb).unwrap(),
            )
        };
        for format in ["PNG", "JPEG", "WebP", "BMP"] {
            let a = capture(format, [2, 14, 255, 255]);
            let b = capture(format, [235, 32, 1, 255]);
            assert!(a == b, "Redacted source changed {format} output");
        }
    }

    #[test]
    fn save_and_copy_keep_invisible_input_pixels_private() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = Config {
            folder: dir.path().to_owned(),
            format: "JPEG".into(),
            ..Config::default()
        };
        let mut input = image::RgbaImage::from_pixel(32, 24, image::Rgba([1, 2, 3, 255]));
        input[(5, 6)] = image::Rgba([211, 88, 123, 0]);
        input[(6, 6)] = image::Rgba([10, 25, 30, 128]);
        let scene = Scene {
            effects: None,
            font: Default::default(),
            frame: crate::editor::render(input),
            crop: crate::editor::Mark {
                patch: None,
                picture: None,
                style: Default::default(),
                tool: Tool::Crop,
                points: vec![(3, 4), (30, 20)],
                text: String::new(),
                color: 0,
                width: 3,
            },
            marks: vec![],
        };
        let path = save_scene(&scene, &cfg).unwrap();
        assert_eq!(path.extension().unwrap(), "png");
        let img = image::load_from_memory(&clipboard(&path).unwrap().bytes)
            .unwrap()
            .into_rgba8();
        assert_eq!(img.dimensions(), (27, 16));
        assert_eq!(img[(2, 2)].0, [0; 4]);
        assert_eq!(img[(3, 2)].0, [10, 25, 30, 128]);
    }

    #[test]
    fn recording_keeps_odd_edges_and_audio_is_mp4_only() {
        let rect = Rect {
            x: -108,
            y: 29,
            w: 321,
            h: 181,
        };
        let mut cfg = Config::default();
        for gif in [false, true] {
            for audio in [None, Some("Synthetic microphone".into())] {
                cfg.audio = audio;
                let cmd = Recording::input(rect, &cfg, gif, None);
                let args: Vec<_> = cmd.get_args().map(|s| s.to_str().unwrap()).collect();
                let flag = |name| args.windows(2).find(|a| a[0] == name).unwrap()[1];
                assert_eq!(flag("-offset_x"), "-108");
                assert_eq!(flag("-offset_y"), "29");
                assert_eq!(flag("-video_size"), "321x181");
                assert_eq!(flag("-i"), "desktop");
                assert_eq!(args.contains(&"dshow"), !gif && cfg.audio.is_some());
            }
        }
    }

    #[test]
    fn window_input_never_uses_screen_offsets_or_window_titles() {
        let rect = Rect {
            x: -300,
            y: 700,
            w: 801,
            h: 601,
        };
        let cfg = Config {
            audio: Some("Synthetic microphone".into()),
            record_cursor: Some(false),
            ..Default::default()
        };
        for gif in [false, true] {
            let cmd = Recording::input(rect, &cfg, gif, std::num::NonZeroUsize::new(0x1234));
            let args: Vec<_> = cmd.get_args().map(|s| s.to_str().unwrap()).collect();
            let flag = |name| args.windows(2).find(|a| a[0] == name).unwrap()[1];
            assert_eq!(flag("-f"), "gdigrab");
            assert_eq!(flag("-i"), "hwnd=4660");
            assert_eq!(flag("-video_size"), "801x601");
            assert_eq!(flag("-draw_mouse"), "0");
            assert!(
                !args.iter().any(|a| a.starts_with("-offset")
                    || a.starts_with("title=")
                    || *a == "desktop")
            );
            assert_eq!(args.contains(&"dshow"), !gif);
        }
    }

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
        for (gif, audio) in [(true, false), (false, false), (false, true)] {
            let dir = tempfile::tempdir().unwrap();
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
                "testsrc=size=321x181:rate=10",
                "-t",
                "5",
            ]);
            if audio {
                cmd.args([
                    "-f",
                    "lavfi",
                    "-i",
                    "anullsrc=channel_layout=mono:sample_rate=44100",
                    "-t",
                    "5",
                ]);
            }
            let first = Rect {
                x: 0,
                y: 0,
                w: 321,
                h: 181,
            };
            let mut rec = Recording::encode(
                cmd,
                path,
                Recording::canvas(first, first, gif.then_some(Default::default())),
                Default::default(),
                gif,
                audio,
                if gif { 1000 } else { 0 },
            )
            .unwrap();
            if gif {
                while !rec.finished() && rec.elapsed() < Duration::from_secs(4) {
                    thread::sleep(Duration::from_millis(100))
                }
                assert!(rec.finished());
            } else {
                thread::sleep(Duration::from_millis(650));
            }
            let (saved, _) = rec.stop().unwrap();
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
            let size = if gif { (321, 181) } else { (322, 182) };
            assert_eq!(image::image_dimensions(poster).unwrap(), size);
            assert!(out.len() > 512);
            if gif {
                assert!(out.starts_with(b"GIF8"))
            } else {
                assert_eq!(&out[4..8], b"ftyp");
                assert_eq!(out.windows(4).any(|s| s == b"mp4a"), audio);
            }
        }
    }
    #[test]
    fn save_as_preserves_transparency_and_original_files() {
        let dir = tempfile::tempdir().unwrap();
        let image = image::RgbaImage::from_pixel(8, 4, image::Rgba([1, 2, 3, 0]));
        let p = dir.path().join("capture");
        let out = save_as(image.clone(), p.clone(), 90).unwrap();
        assert_eq!(out, p.with_extension("png"));
        assert_eq!(image::open(&out).unwrap().to_rgba8()[(1, 1)].0, [0; 4]);
        let original = std::fs::read(&out).unwrap();
        let opaque = image::RgbaImage::from_pixel(4, 4, image::Rgba([5, 2, 3, 255]));
        assert!(save_as(opaque.clone(), out.clone(), 80).is_err());
        assert_eq!(std::fs::read(out).unwrap(), original);
        assert!(save_as(image, p.with_extension("jpg"), 80).is_err());
        assert!(save_as(opaque.clone(), p.with_extension("txt"), 80).is_err());
        for ext in ["jpg", "jpeg", "bmp", "webp"] {
            let file = save_as(opaque.clone(), p.with_extension(ext), 85).unwrap();
            assert_eq!(image::image_dimensions(file).unwrap(), (4, 4));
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
