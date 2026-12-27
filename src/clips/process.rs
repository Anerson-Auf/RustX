use super::{
    Format,
    timeline::{Edit, Source},
};
use crate::{config::Config, media};
use anyhow::{Context, Result, bail, ensure};
use std::{
    io::{BufRead, BufReader, Read},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{ChildStdout, Command, Stdio},
    sync::atomic::{AtomicBool, AtomicU32, Ordering},
    thread,
    time::{Duration, Instant},
};
const FORMATS: &str = "mov,matroska,webm,gif,avi,mpegts,mpeg";
const HIDDEN: u32 = 0x08000000 | 0x00004000;
#[derive(Default)]
pub struct Control {
    cancel: AtomicBool,
    progress: AtomicU32,
}
impl Control {
    pub fn check(&self) -> Result<()> {
        ensure!(
            !self.cancel.load(Ordering::Relaxed),
            tr!("Cancelled", "Отменено")
        );
        Ok(())
    }
    pub fn stop(&self) {
        self.cancel.store(true, Ordering::Relaxed)
    }
    pub fn percent(&self) -> u32 {
        self.progress.load(Ordering::Relaxed)
    }
    fn report(&self, ms: u64, total: u64) {
        self.progress.store(
            ((ms.saturating_mul(100) / total.max(1)).min(99)) as u32,
            Ordering::Relaxed,
        );
    }
}

// Monitor the encoder independently of pipe reads so a stalled input can still be cancelled.
fn run<T: Send>(
    mut cmd: Command,
    stop: &Control,
    seconds: u64,
    read: impl FnOnce(ChildStdout) -> Result<T> + Send,
) -> Result<T> {
    stop.check()?;
    let mut child = cmd
        .creation_flags(HIDDEN)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context(tr!(
            "Add FFmpeg and ffprobe to PATH",
            "Добавьте FFmpeg и ffprobe в PATH"
        ))?;
    let pipe = child.stdout.take().unwrap();
    let start = Instant::now();
    thread::scope(|scope| {
        let reader = scope.spawn(move || read(pipe));
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if stop.check().is_ok() && start.elapsed().as_secs() < seconds => {
                    thread::sleep(Duration::from_millis(20))
                }
                result => {
                    let _ = child.kill();
                    let _ = child.wait();
                    stop.check()?;
                    result?;
                    bail!(tr!("Media processing timed out", "Истекло время обработки"))
                }
            }
        };
        stop.check()?;
        let out = reader
            .join()
            .map_err(|_| anyhow::anyhow!("Media reader failed"))??;
        ensure!(
            status.success(),
            tr!(
                "Cannot decode or export this range. Check the format and try again",
                "Не удалось обработать фрагмент. Проверьте формат и интервал"
            )
        );
        Ok(out)
    })
}
pub(super) fn probe(path: &Path) -> Result<serde_json::Value> {
    let mut cmd = Command::new("ffprobe.exe");
    cmd.args(["-v","error","-protocol_whitelist","file","-format_whitelist",FORMATS,
        "-threads","1","-show_entries","format=duration:stream=codec_type,width,height,avg_frame_rate,duration:stream_side_data=rotation",
        "-of","json","-i"]).arg(path);
    run(cmd, &Control::default(), 12, |out| {
        let data = serde_json::from_reader(out.take(256 * 1024))
            .context(tr!("Cannot read this video", "Не удалось прочитать видео"))?;
        Ok(data)
    })
}
fn time(ms: u64) -> String {
    format!("{}.{:03}", ms / 1000, ms % 1000)
}
fn input(src: &Source, at: u64) -> Command {
    let mut cmd = Command::new("ffmpeg.exe");
    cmd.args([
        "-hide_banner",
        "-nostdin",
        "-loglevel",
        "error",
        "-n",
        "-threads",
        "2",
        "-filter_threads",
        "1",
        "-filter_complex_threads",
        "1",
        "-protocol_whitelist",
        "file",
        "-format_whitelist",
        FORMATS,
    ]);
    if !src.is_gif() {
        cmd.args(["-ss", &time(at)]);
    }
    cmd.arg("-i").arg(&src.path).args([
        "-threads",
        "2",
        "-map",
        "0:v:0",
        "-map_metadata",
        "-1",
        "-map_chapters",
        "-1",
    ]);
    cmd
}
pub type Picture = (u64, image::RgbaImage);
pub fn preview(
    src: &Source,
    ms: u64,
    end: Option<u64>,
    stop: &Control,
    tx: &async_channel::Sender<Picture>,
) -> Result<()> {
    src.check()?;
    let mut cmd = input(src, ms);
    let scale = (720. / src.width as f64)
        .min(406. / src.height as f64)
        .min(1.);
    let (w, h) = (
        (src.width as f64 * scale).round().max(1.) as u32,
        (src.height as f64 * scale).round().max(1.) as u32,
    );
    let mut filters = Vec::new();
    if src.is_gif() {
        filters.push(format!("trim=start_frame={}", src.index(ms)));
        filters.push("setpts=PTS-STARTPTS".into());
    }
    if let Some(end) = end {
        filters.push("fps=12:round=up".into());
        cmd.args(["-t", &time(end.saturating_sub(ms).max(1))]);
    } else {
        cmd.args(["-frames:v", "1"]);
    }
    filters.push(format!("scale={w}:{h}:flags=bilinear"));
    cmd.args([
        "-an",
        "-vf",
        &filters.join(","),
        "-pix_fmt",
        "rgba",
        "-f",
        "rawvideo",
        "pipe:1",
    ]);
    run(
        cmd,
        stop,
        if end.is_some() { 3600 } else { 15 },
        |mut pipe| {
            let mut n = 0u64;
            let mut start = None;
            loop {
                let mut img = image::RgbaImage::new(w, h);
                let bytes: &mut [u8] = img.as_mut();
                if pipe.read(&mut bytes[..1])? == 0 {
                    break;
                }
                pipe.read_exact(&mut bytes[1..])?;
                let elapsed = n * 1000 / 12;
                let base = *start.get_or_insert_with(Instant::now);
                while base.elapsed().as_millis() < elapsed as u128 {
                    stop.check()?;
                    thread::sleep(Duration::from_millis(6));
                }
                stop.check()?;
                // Do not accumulate decoded frames when the UI is busy.
                if tx.try_send((src.at(ms + elapsed), img)).is_err() && tx.is_closed() {
                    bail!("Preview closed")
                }
                n += 1;
            }
            ensure!(
                n != 0,
                tr!("No frame here. Step back", "Кадра нет. Перейдите назад")
            );
            Ok(())
        },
    )
}
fn sheet_filter(edit: &Edit) -> Result<String> {
    let layout = edit.layout;
    let (cols, rows) = layout.grid();
    let count = layout.count.clamp(1, 36);
    let (iw, ih) = edit.dimensions();
    let mut width = if layout.width == 0 {
        iw
    } else {
        layout.width.min(iw)
    };
    width = width.min(1024);
    let scale = (width as f64 / iw as f64).min(768. / ih as f64);
    let w = ((iw as f64 * scale).round() as u32).max(1);
    let h = ((ih as f64 * scale).round() as u32).max(1);
    let (gap, pad) = (layout.space.min(64), layout.padding.min(64));
    let pixels = (cols * (w + gap) + 2 * pad) as u64 * (rows * (h + gap) + 2 * pad) as u64;
    ensure!(
        pixels <= 16_777_216,
        tr!(
            "Reduce the sheet size or number of frames",
            "Уменьшите размер сетки или число кадров"
        )
    );
    let length = edit.end - edit.start;
    Ok(format!(
        "trim=duration={},setpts=PTS-STARTPTS,fps={}/{}:round=up,scale={w}:{h}:flags=bilinear,tpad=stop={count}:stop_mode=clone,tile={cols}x{rows}:nb_frames={count}:padding={gap}:margin={pad}:color=0x101114",
        time(length),
        count * 1000,
        length
    ))
}
fn encode(edit: &Edit, path: &Path, stop: &Control) -> Result<()> {
    let src = &edit.source;
    let mut cmd = input(
        src,
        if edit.format == Format::Frame && !edit.sheet {
            edit.pos
        } else {
            edit.start
        },
    );
    let duration = edit.end - edit.start;
    let mut filters = Vec::new();
    if src.is_gif() {
        let first = src.index(if edit.format == Format::Frame && !edit.sheet {
            edit.pos
        } else {
            edit.start
        });
        filters.push(format!(
            "trim=start_frame={first}:end_frame={}",
            if edit.format == Format::Frame && !edit.sheet {
                first + 1
            } else {
                src.index(edit.end)
            }
        ));
        filters.push("setpts=PTS-STARTPTS".to_owned());
    }
    if let Some(r) = edit.crop {
        filters.push(format!("crop={}:{}:{}:{}:exact=1", r.w, r.h, r.x, r.y));
    }
    if edit.sheet {
        filters.push(sheet_filter(edit)?);
        cmd.args(["-an", "-frames:v", "1", "-update", "1"]);
    } else if edit.format == Format::Frame {
        cmd.args(["-an", "-frames:v", "1", "-update", "1"]);
    } else {
        cmd.args(["-t", &time(duration)]);
        if edit.format == Format::Mp4 {
            if !edit.mute && src.audio {
                cmd.args(["-map", "0:a:0?"]);
            } else {
                cmd.arg("-an");
            }
            if edit.copy {
                ensure!(src.can_copy(edit));
                cmd.args(["-c", "copy"]);
            } else {
                filters.push("pad=ceil(iw/2)*2:ceil(ih/2)*2".into());
                cmd.args([
                    "-c:v", "libx264", "-preset", "veryfast", "-crf", "20", "-pix_fmt", "yuv420p",
                    "-c:a", "aac",
                ]);
            }
            cmd.args(["-movflags", "+faststart"]);
        } else {
            if !src.is_gif() {
                filters.push("fps=12:round=up,scale='min(960,iw)':-2:flags=bilinear".into());
            }
            filters.push(
                "split[a][b];[a]palettegen=stats_mode=single[p];[b][p]paletteuse=new=1".to_owned(),
            );
            cmd.args(["-an", "-fps_mode", "vfr", "-loop", "0"]);
            if src.is_gif() {
                let delay = edit.end - src.previous(edit.end);
                cmd.args(["-final_delay", &(delay / 10).to_string()]);
            }
        }
    }
    if !filters.is_empty() {
        cmd.args(["-vf", &filters.join(",")]);
    }
    cmd.args(["-progress", "pipe:1", "-nostats"]).arg(path);
    run(cmd, stop, if cfg!(test) { 20 } else { 1200 }, |pipe| {
        for line in BufReader::new(pipe).lines() {
            if let Some(us) = line?
                .strip_prefix("out_time_us=")
                .and_then(|v| v.parse::<u64>().ok())
            {
                stop.report(us / 1000, duration);
            }
        }
        Ok(())
    })
}
pub fn export(edit: &Edit, cfg: &Config, stop: &Control) -> Result<PathBuf> {
    stop.check()?;
    edit.source.check()?;
    ensure!(edit.start < edit.end && edit.end <= edit.source.duration);
    let ext = match (edit.sheet, edit.format) {
        (true, _) | (_, Format::Frame) => "png",
        (_, Format::Mp4) => "mp4",
        (_, Format::Gif) => "gif",
    };
    let output = media::output(cfg, ext, None)?;
    let dir = tempfile::tempdir_in(&cfg.folder)?;
    let path = dir.path().join(format!("clip.{ext}"));
    if edit.copy && !edit.sheet && edit.format == Format::Gif {
        edit.source.copy_gif(edit, &path, stop)?;
    } else {
        encode(edit, &path, stop)?;
    }
    stop.check()?;
    ensure!(
        path.metadata()?.len() > 0,
        tr!("Empty result", "Пустой результат")
    );
    tempfile::TempPath::try_from_path(path)?.persist_noclobber(&output)?;
    Ok(output)
}
