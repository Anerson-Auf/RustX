use super::*;
use std::path::Path;
const START: Rect = Rect {
    x: 0,
    y: 0,
    w: 128,
    h: 72,
};

const NEXT: Rect = Rect {
    x: -200,
    y: 24,
    w: 72,
    h: 72,
};

#[test]
fn recording_canvas_keeps_square_pixels_and_avoids_redundant_scaling() {
    let wide = Rect {
        w: 1921,
        h: 1081,
        ..START
    };
    assert_eq!(
        Recording::canvas(wide, wide, None),
        "pad=1922:1082:(ow-iw)/2:(oh-ih)/2,setsar=1"
    );
    assert_eq!(
        Recording::canvas(wide, wide, Some(Default::default())),
        "scale=960:540:flags=bilinear,setsar=1"
    );
    let moved = Rect { x: -842, ..START };
    assert_eq!(Recording::canvas(START, moved, None), "setsar=1");
    let narrow = Rect {
        w: 5,
        h: 2160,
        ..START
    };
    assert_eq!(
        Recording::canvas(START, narrow, Some(Default::default())),
        "scale=1:72:flags=bilinear,pad=128:72:(ow-iw)/2:(oh-ih)/2,setsar=1"
    );
}

#[test]
fn gif_width_preserves_original_small_regions_and_limits_large_canvases() {
    use encoding::GifWidth::*;
    assert_eq!(Px640.fit(1920, 1080), (640, 360));
    assert_eq!(Px1280.fit(1920, 1080), (1280, 720));
    assert_eq!(Original.fit(1921, 937), (1921, 937));
    assert_eq!(Original.fit(3840, 2160), (1920, 1080));
    assert_eq!(Original.fit(2160, 3840), (1080, 1920));
    for size in [Px640, Px960, Px1280, Original] {
        assert_eq!(size.fit(321, 181), (321, 181));
        for (w, h) in [
            (7, 8192),
            (8192, 7),
            (3841, 2161),
            (1024, 4096),
            (9999, 9999),
        ] {
            let (x, y) = size.fit(w, h);
            assert!((1..=w.min(4096)).contains(&x));
            assert!((1..=h.min(4096)).contains(&y));
            assert!(x * y <= 1920 * 1080);
            assert!((x * h - y * w).abs() <= w.max(h));
        }
    }
    let wide = Rect {
        w: 1920,
        h: 1080,
        ..START
    };
    assert_eq!(
        Recording::canvas(wide, NEXT, Some(Px640)),
        "scale=360:360:flags=bilinear,pad=640:360:(ow-iw)/2:(oh-ih)/2,setsar=1"
    );
    assert_eq!(Recording::canvas(wide, wide, Some(Original)), "setsar=1");
}

#[test]
fn gif_width_shortcut_inherits_or_overrides_global_setting() {
    use encoding::GifWidth::*;
    let mut cfg: Config = serde_json::from_str(r#"{"encoding":{}}"#).unwrap();
    assert_eq!(cfg.encoding.gif_width(), Px960);
    cfg.encoding.gif_width = Some(Px1280);
    let mut binding = crate::config::Binding {
        workflow: Default::default(),
        job: "ScreenRecorderGIF".into(),
        keys: "Control, F6".into(),
        profile: None,
    };
    assert_eq!(cfg.snapshot(Some(&binding)).encoding.gif_width(), Px1280);
    binding.workflow.encoding.gif_width = Some(Original);
    let restored = serde_json::from_slice(&serde_json::to_vec(&binding).unwrap()).unwrap();
    assert_eq!(cfg.snapshot(Some(&restored)).encoding.gif_width(), Original);
    assert_eq!(cfg.snapshot(None).encoding.gif_width(), Px1280);
}

#[test]
fn gif_width_applies_to_synthetic_recordings() {
    if std::env::var_os("RUSTX_TEST_FFMPEG").is_none() {
        return;
    }
    use encoding::GifWidth::*;
    for (width, dimensions) in [(Px640, (640, 360)), (Original, (1280, 720))] {
        let dir = tempfile::tempdir().unwrap();
        let mut parts = parts_for(dir.path(), true);
        parts.first = Rect {
            w: 1280,
            h: 720,
            ..START
        };
        parts.encoding.gif_width = Some(width);
        let (_tx, rx) = mpsc::sync_channel(1);
        let (events, _stream) = async_channel::bounded(4);
        let Outcome::Saved(output) = parts
            .run(
                &rx,
                &events,
                300,
                false,
                || true,
                |area| Ok(input("blue", false, area)),
            )
            .unwrap()
        else {
            panic!("complete GIF was interrupted");
        };
        assert_eq!(image::image_dimensions(output).unwrap(), dimensions);
        assert!(!parts.dir.exists());
    }
}

fn parts_for(folder: &Path, gif: bool) -> Parts {
    Parts::new(
        &Config {
            folder: folder.into(),
            ..Default::default()
        },
        gif,
        START,
        false,
    )
    .unwrap()
}

#[test]
fn window_pause_accepts_resume_but_not_reframing() {
    let (tx, rx) = mpsc::sync_channel(1);
    let mut controls = Controls {
        tx,
        window_bound: true,
        area: START,
        guides: Default::default(),
        reframe: false,
        paused: true,
        confirm: false,
        pending: false,
        seconds: 1,
    };
    assert!(controls.window_bound());
    assert!(!controls.send(Action::Resume(NEXT)));
    assert_eq!(controls.area, START);
    assert!(rx.try_recv().is_err());
    assert!(controls.send(Action::Resume(START)));
    assert_eq!(rx.recv().unwrap(), Action::Resume(START));
}

#[test]
fn losing_the_window_before_start_or_resume_never_opens_an_input() {
    let dir = tempfile::tempdir().unwrap();
    let mut parts = parts_for(dir.path(), false);
    parts.window_bound = true;
    let (_tx, rx) = mpsc::sync_channel(1);
    let (events, stream) = async_channel::bounded(4);
    let run = |parts: &mut Parts| {
        parts.run(
            &rx,
            &events,
            0,
            false,
            || false,
            |_| panic!("lost target must not open another source"),
        )
    };
    assert!(run(&mut parts).is_err());
    assert!(!parts.output.exists());
    assert!(stream.is_empty());
    let segment = b"previous complete take";
    fs::write(parts.dir.join(parts.name(0)), segment).unwrap();
    parts.count = 1;
    let Outcome::WindowLost(saved) = run(&mut parts).unwrap() else {
        panic!("lost target must not use normal post-capture tasks");
    };
    assert!(
        saved
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("RustX-partial-")
    );
    assert_eq!(fs::read(saved).unwrap(), segment);
    assert!(!parts.dir.exists());
    assert!(stream.is_empty());
}

#[test]
fn paused_window_loss_finishes_without_a_resume_request_and_respects_discard() {
    let dir = tempfile::tempdir().unwrap();
    let mut parts = parts_for(dir.path(), false);
    let (tx, rx) = mpsc::sync_channel(1);
    tx.send(Action::Resume(NEXT)).unwrap();
    assert_eq!(
        parts.after_pause(&rx, || panic!("region pause must not poll")),
        Some(Action::Resume(NEXT))
    );
    parts.window_bound = true;
    assert_eq!(parts.after_pause(&rx, || false), None);
    tx.send(Action::Save).unwrap();
    assert_eq!(parts.after_pause(&rx, || false), None);
    tx.send(Action::Discard).unwrap();
    assert_eq!(parts.after_pause(&rx, || false), Some(Action::Discard));
    tx.send(Action::Resume(START)).unwrap();
    assert_eq!(parts.after_pause(&rx, || true), Some(Action::Resume(START)));
}

#[test]
fn target_change_while_opening_discards_unverified_synthetic_take() {
    if std::env::var_os("RUSTX_TEST_FFMPEG").is_none() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let mut parts = parts_for(dir.path(), false);
    let (_tx, rx) = mpsc::sync_channel(1);
    let (events, stream) = async_channel::bounded(4);
    let mut checks = [true, false].into_iter();
    let result = parts.run(
        &rx,
        &events,
        3000,
        false,
        || checks.next().unwrap(),
        |r| Ok(input("blue", false, r)),
    );
    assert!(result.is_err());
    assert_eq!(checks.len(), 0);
    assert!(stream.is_empty());
    assert_eq!(parts.count, 0);
    assert!(!parts.output.exists());
    assert_eq!(parts.dir.read_dir().unwrap().count(), 0);
}

#[test]
fn lost_window_finishes_active_synthetic_take() {
    if std::env::var_os("RUSTX_TEST_FFMPEG").is_none() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let mut parts = parts_for(dir.path(), false);
    let (_tx, rx) = mpsc::sync_channel(1);
    let (events, _stream) = async_channel::bounded(4);
    let mut probes = 0;
    parts.window_bound = true;
    let Outcome::WindowLost(saved) = parts
        .run(
            &rx,
            &events,
            3000,
            false,
            || {
                probes += 1;
                probes < 3
            },
            |r| Ok(input("blue", false, r)),
        )
        .unwrap()
    else {
        panic!("active window loss must not trigger uploads");
    };
    assert_eq!(probes, 3);
    assert_eq!(parts.count, 1);
    assert!(saved.metadata().unwrap().len() > 0);
    assert!(!parts.dir.exists());
}

#[test]
fn discard_is_explicit_and_never_queued_twice() {
    let (tx, rx) = mpsc::sync_channel(1);
    let mut controls = Controls {
        tx,
        window_bound: false,
        area: START,
        guides: Default::default(),
        reframe: false,
        paused: false,
        confirm: false,
        pending: false,
        seconds: 0,
    };
    assert!(!controls.send(Action::Discard));
    assert!(!controls.send(Action::Resume(NEXT)));
    assert_eq!(controls.area, START);
    controls.paused = true;
    assert!(!controls.send(Action::Discard));
    controls.confirm = true;
    assert!(!controls.send(Action::Resume(NEXT)));
    assert!(controls.send(Action::Discard));
    assert_eq!(rx.recv().unwrap(), Action::Discard);
    assert!(!controls.send(Action::Discard));
    assert!(rx.try_recv().is_err());
}

#[test]
fn filename_collision_keeps_both_files_and_cleanup_is_scoped() {
    let dir = tempfile::tempdir().unwrap();
    let mut parts = parts_for(dir.path(), false);
    let source = parts.dir.join(parts.name(0));
    fs::write(&source, b"part").unwrap();
    fs::write(&parts.output, b"existing").unwrap();
    parts.count = 1;
    let err = parts.publish(None).unwrap_err();
    assert!(parts.recovery(err).to_string().contains("RustX-parts-"));
    assert_eq!(fs::read(&source).unwrap(), b"part");
    assert_eq!(fs::read(&parts.output).unwrap(), b"existing");
    let other = parts.dir.join("other");
    fs::write(&other, b"other").unwrap();
    parts.clean().unwrap();
    assert_eq!(fs::read(other).unwrap(), b"other");
    assert!(!source.exists());
}

fn input(color: &str, audio: bool, area: Rect) -> Command {
    let mut cmd = Command::new("ffmpeg.exe");
    cmd.creation_flags(0x08000000 | 0x4000).args([
        "-loglevel",
        "error",
        "-n",
        "-threads",
        "1",
        "-f",
        "lavfi",
        "-i",
        &format!(
            "color=c={color}:size={}x{}:rate=10:duration=5,realtime",
            area.w, area.h
        ),
    ]);
    if audio {
        cmd.args([
            "-f",
            "lavfi",
            "-i",
            "anullsrc=channel_layout=mono:sample_rate=44100:duration=5,arealtime",
        ]);
    }
    cmd
}

fn read_output(name: &str, args: &[&str], path: &Path) -> Vec<u8> {
    let mut child = Command::new(name)
        .creation_flags(0x08000000 | 0x4000)
        .args(["-v", "error", "-threads", "1", "-i"])
        .arg(path)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let start = Instant::now();
    while child.try_wait().unwrap().is_none() {
        if start.elapsed() > Duration::from_secs(12) {
            let _ = child.kill();
            let _ = child.wait();
            panic!("test decoder timed out");
        }
        thread::sleep(Duration::from_millis(40));
    }
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    output.stdout
}

#[test]
fn check_synthetic_mp4_encoders() {
    if std::env::var_os("RUSTX_TEST_FFMPEG").is_none() {
        return;
    }
    use encoding::Engine;
    for engine in [Engine::Cpu, Engine::Nvenc, Engine::Amf, Engine::Qsv] {
        for hevc in [false, true] {
            let enc = Encoding {
                engine: Some(engine),
                hevc: Some(hevc),
                ..Default::default()
            };
            let result = enc.probe();
            println!("{} probe: {result:?}", enc.encoder());
            if engine == Engine::Cpu {
                result.unwrap()
            }
        }
    }
}

#[test]
fn synthetic_files_from_available_engines_have_four_frames_and_aac() {
    if std::env::var_os("RUSTX_TEST_FFMPEG").is_none() {
        return;
    }
    use encoding::Engine;
    let dir = tempfile::tempdir().unwrap();
    for engine in [Engine::Cpu, Engine::Nvenc, Engine::Amf, Engine::Qsv] {
        for hevc in [false, true] {
            let enc = Encoding {
                engine: Some(engine),
                hevc: Some(hevc),
                ..Default::default()
            };
            if engine != Engine::Cpu && enc.probe().is_err() {
                continue;
            }
            let mut cmd = Command::new("ffmpeg.exe");
            cmd.creation_flags(0x08000000 | 0x4000).args([
                "-loglevel",
                "error",
                "-n",
                "-cpucount",
                "1",
                "-threads",
                "1",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=320x240:rate=10:duration=0.4",
                "-f",
                "lavfi",
                "-i",
                "anullsrc=channel_layout=mono:sample_rate=44100:duration=0.4",
            ]);
            let path = dir.path().join(format!("{}.mp4", enc.encoder()));
            let mut video =
                Recording::encode(cmd, path.clone(), "setsar=1".into(), enc, false, true, 400)
                    .unwrap();
            let start = Instant::now();
            while !video.finished() && start.elapsed() < Duration::from_secs(10) {
                thread::sleep(Duration::from_millis(30));
            }
            assert!(video.finished());
            video.stop().unwrap();
            let info = read_output(
                "ffprobe.exe",
                &[
                    "-count_frames",
                    "-show_entries",
                    "stream=codec_name,codec_tag_string,nb_read_frames",
                    "-of",
                    "json",
                ],
                &path,
            );
            let data: serde_json::Value = serde_json::from_slice(&info).unwrap();
            let streams = &data["streams"];
            assert_eq!(streams[0]["nb_read_frames"], "4");
            assert_eq!(streams[0]["codec_name"], if hevc { "hevc" } else { "h264" });
            assert_eq!(
                streams[0]["codec_tag_string"],
                if hevc { "hvc1" } else { "avc1" }
            );
            assert_eq!(streams[1]["codec_name"], "aac");
            println!("{} probe: 4 video frames with AAC decoded", enc.encoder());
        }
    }
}

#[test]
fn hevc_parts_keep_sample_entry_size_and_colors_after_reframe() {
    if std::env::var_os("RUSTX_TEST_FFMPEG").is_none() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let mut parts = parts_for(dir.path(), false);
    parts.encoding = Encoding::from_sharex(
        &serde_json::json!({"VideoCodec":1,"x264_Preset":"ultrafast","x264_CRF":24}),
    );
    for (color, area) in [("red", START), ("blue", NEXT)] {
        let mut cmd = Command::new("ffmpeg.exe");
        cmd.creation_flags(0x08000000 | 0x4000).args([
            "-loglevel",
            "error",
            "-n",
            "-cpucount",
            "1",
            "-threads",
            "1",
            "-f",
            "lavfi",
            "-i",
            &format!(
                "color=c={color}:size={}x{}:rate=10:duration=0.6",
                area.w, area.h
            ),
        ]);
        let mut part = Recording::encode(
            cmd,
            parts.dir.join(parts.name(parts.count)),
            Recording::canvas(START, area, None),
            parts.encoding,
            false,
            false,
            600,
        )
        .unwrap();
        let start = Instant::now();
        while !part.finished() && start.elapsed() < Duration::from_secs(10) {
            thread::sleep(Duration::from_millis(30));
        }
        assert!(part.finished());
        part.stop().unwrap();
        parts.count += 1;
    }
    let output = parts.publish(None).unwrap();
    assert!(!parts.dir.exists());
    let info = read_output(
        "ffprobe.exe",
        &[
            "-show_entries",
            "stream=codec_name,codec_tag_string,width,height",
            "-of",
            "json",
        ],
        &output,
    );
    let data: serde_json::Value = serde_json::from_slice(&info).unwrap();
    let stream = &data["streams"][0];
    assert_eq!(stream["codec_name"], "hevc");
    assert_eq!(stream["codec_tag_string"], "hvc1");
    assert_eq!(stream["width"], 128);
    assert_eq!(stream["height"], 72);
    let rgb = read_output(
        "ffmpeg.exe",
        &[
            "-filter_threads",
            "1",
            "-vf",
            "scale=8:1",
            "-frames:v",
            "20",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
            "pipe:1",
        ],
        &output,
    );
    assert_eq!(rgb.len(), 12 * 24);
    assert!(rgb[0] > 175 && rgb[2] < 80);
    let last = &rgb[rgb.len() - 24..];
    assert!(last[14] > 175 && last[12] < 80 && last[2] < 40 && last[23] < 40);
}

#[test]
fn gif_settings_accept_only_supported_names_and_numbers() {
    use encoding::{GIF_DITHERS, Palette};
    for (i, name) in GIF_DITHERS.iter().enumerate() {
        for value in [serde_json::json!(name), serde_json::json!(i)] {
            let enc = Encoding::from_sharex(
                &serde_json::json!({"GIFStatsMode":"1","GIFDither":value,"GIFBayerScale":450}),
            );
            assert_eq!(enc.palette(), Palette::Diff);
            assert_eq!(enc.dither() as usize, i);
            assert_eq!(enc.bayer_scale(), 5);
        }
    }
    let restored: Encoding = serde_json::from_str(r#"{"dither":255,"bayer_scale":255}"#).unwrap();
    assert_eq!(
        (
            restored.palette(),
            restored.dither(),
            restored.bayer_scale()
        ),
        (Palette::Fast, 5, 5)
    );
}

#[test]
fn adaptive_gif_keeps_frames_across_takes_and_cleans_scratch_files() {
    if std::env::var_os("RUSTX_TEST_FFMPEG").is_none() {
        return;
    }
    use encoding::{GIF_DITHERS, Palette};
    for (i, dither) in GIF_DITHERS.iter().enumerate() {
        let dir = tempfile::tempdir().unwrap();
        let mut parts = parts_for(dir.path(), true);
        let mode = [Palette::Full, Palette::Diff, Palette::Single][i % 3];
        parts.encoding = Encoding {
            palette: Some(mode),
            dither: Some(i as u8),
            bayer_scale: Some(0),
            ..Default::default()
        };
        let takes = if i < 3 { 2 } else { 1 };
        for (color, area) in [("red", START), ("blue", NEXT)].into_iter().take(takes) {
            let mut cmd = Command::new("ffmpeg.exe");
            let source = format!(
                "color=c={color}:size={}x{}:rate=10:duration=0.4,format=rgb24,drawbox=w=10:h=10:c=green:t=fill",
                area.w, area.h
            );
            cmd.creation_flags(0x08000000 | 0x4000).args([
                "-loglevel",
                "error",
                "-n",
                "-cpucount",
                "1",
                "-threads",
                "1",
                "-f",
                "lavfi",
                "-i",
                &source,
            ]);
            let path = parts.dir.join(parts.name(parts.count));
            assert_eq!(path.extension().unwrap(), "mkv");
            let mut video = Recording::encode(
                cmd,
                path,
                Recording::canvas(START, area, Some(parts.encoding.gif_width())),
                parts.encoding,
                true,
                false,
                400,
            )
            .unwrap();
            let start = Instant::now();
            while !video.finished() && start.elapsed() < Duration::from_secs(10) {
                thread::sleep(Duration::from_millis(30));
            }
            assert!(video.finished());
            video.stop().unwrap();
            parts.count += 1;
        }
        let (tx, rx) = async_channel::bounded(4);
        parts.elapsed = Duration::from_millis(400 * takes as u64);
        let output = parts.publish(Some(&tx)).unwrap();
        assert!(matches!(rx.try_recv(), Ok(Event::GifProgress(1..=99))));
        assert!(!parts.dir.exists());
        assert_eq!(dir.path().read_dir().unwrap().count(), 1);
        let mut decoder = gif::DecodeOptions::new();
        decoder.set_color_output(gif::ColorOutput::RGBA);
        let mut reader = decoder.read_info(fs::File::open(output).unwrap()).unwrap();
        assert_eq!((reader.width(), reader.height()), (128, 72));
        let mut count = 0;
        let mut image = vec![[0u8; 3]; 128 * 72];
        while let Some(frame) = reader.read_next_frame().unwrap() {
            assert_eq!(frame.delay, 10);
            for (p, rgba) in frame.buffer.chunks_exact(4).enumerate() {
                if rgba[3] == 0 {
                    continue;
                }
                let x = p % frame.width as usize + frame.left as usize;
                let y = p / frame.width as usize + frame.top as usize;
                image[128 * y + x].copy_from_slice(&rgba[..3]);
            }
            let [r, _, b] = image[36 * 128 + 64];
            if count < 4 {
                assert!(r > 225 && b < 20)
            } else {
                assert!(b > 225 && r < 20);
                assert!(image[36 * 128].iter().all(|v| *v < 20));
            }
            count += 1;
        }
        assert_eq!(count, 4 * takes);
        println!("GIF {mode:?} {dither}: {count} frames decoded");
    }
}

#[test]
fn bayer_scale_changes_gradient_pixels_without_resizing_odd_regions() {
    if std::env::var_os("RUSTX_TEST_FFMPEG").is_none() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let mut parts = parts_for(dir.path(), true);
    parts.first = Rect {
        w: 129,
        h: 73,
        ..START
    };
    parts.encoding.palette = Some(encoding::Palette::Full);
    parts.encoding.dither = Some(1);
    let mut cmd = Command::new("ffmpeg.exe");
    cmd.creation_flags(0x08000000 | 0x4000).args([
        "-loglevel",
        "error",
        "-n",
        "-cpucount",
        "1",
        "-threads",
        "1",
        "-f",
        "lavfi",
        "-i",
        "nullsrc=s=129x73:r=10:d=0.3,format=gbrp,geq=r=2*X:g=3*Y:b=X+Y",
    ]);
    let mut take = Recording::encode(
        cmd,
        parts.dir.join(parts.name(0)),
        Recording::canvas(parts.first, parts.first, Some(parts.encoding.gif_width())),
        parts.encoding,
        true,
        false,
        300,
    )
    .unwrap();
    let start = Instant::now();
    while !take.finished() && start.elapsed() < Duration::from_secs(10) {
        thread::sleep(Duration::from_millis(30));
    }
    assert!(take.finished());
    take.stop().unwrap();
    parts.count = 1;
    let mut first = None;
    for scale in [0, 5] {
        parts.encoding.bayer_scale = Some(scale);
        let out = parts.join(None).unwrap();
        let frame = image::open(&out).unwrap().to_rgb8();
        assert_eq!(frame.dimensions(), (129, 73));
        if let Some(earlier) = first.take() {
            let changed = frame.pixels().zip(earlier).filter(|(a, b)| *a != b).count();
            assert!(changed > 100, "Only {changed} pixels changed");
        }
        first = Some(frame.pixels().copied().collect::<Vec<_>>());
        fs::remove_file(out).unwrap();
    }
    parts.clean().unwrap();
    assert!(!parts.dir.exists());
}

#[test]
fn pause_releases_encoder_and_keeps_only_active_frames() {
    if std::env::var_os("RUSTX_TEST_FFMPEG").is_none() {
        return;
    }
    use encoding::Palette::{Diff, Fast, Full, Single};
    for (gif, audio, next, palette) in [
        (true, false, Action::Resume(START), Fast),
        (false, false, Action::Resume(START), Full),
        (true, false, Action::Resume(NEXT), Fast),
        (false, true, Action::Resume(NEXT), Fast),
        (false, false, Action::Discard, Fast),
        (true, false, Action::Save, Fast),
        (true, false, Action::Resume(NEXT), Diff),
        (true, false, Action::Save, Single),
        (true, false, Action::Discard, Full),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let mut parts = parts_for(dir.path(), gif);
        parts.encoding.palette = Some(palette);
        if audio {
            parts.encoding = Encoding {
                preset: Some(0),
                rate: Some(Rate::Kbps(1800)),
                aac: Some(96),
                ..Default::default()
            };
        }
        let (tx, rx) = mpsc::sync_channel(1);
        let (events, stream) = async_channel::bounded(4);
        let handle = thread::spawn(move || {
            assert!(matches!(stream.recv_blocking(), Ok(Event::Running)));
            thread::sleep(Duration::from_millis(380));
            tx.send(Action::Pause).unwrap();
            while let Ok(event) = stream.recv_blocking() {
                if let Event::Paused(_) = event {
                    if matches!(next, Action::Resume(_)) {
                        thread::sleep(Duration::from_millis(1100));
                    }
                    tx.send(next).unwrap();
                    break;
                }
            }
            while stream.recv_blocking().is_ok() {}
        });
        let mut regions = Vec::new();
        let saved = parts
            .run(
                &rx,
                &events,
                2000,
                audio,
                || true,
                |area| {
                    regions.push(area);
                    Ok(input(
                        if regions.len() == 1 { "red" } else { "blue" },
                        audio,
                        area,
                    ))
                },
            )
            .unwrap();
        drop(events);
        handle.join().unwrap();
        if let Action::Resume(area) = next {
            assert_eq!(regions, [START, area]);
        } else {
            assert_eq!(regions, [START]);
        }
        assert!(!parts.dir.exists());
        if next == Action::Discard {
            assert!(matches!(saved, Outcome::Discarded));
            assert_eq!(dir.path().read_dir().unwrap().count(), 0);
            continue;
        }
        let Outcome::Saved(path) = saved else {
            panic!("uninterrupted recording must use normal post-capture tasks");
        };
        let info = read_output(
            "ffprobe.exe",
            &[
                "-show_entries",
                "format=duration:stream=codec_type,width,height",
                "-of",
                "json",
            ],
            &path,
        );
        let data: serde_json::Value = serde_json::from_slice(&info).unwrap();
        let streams = data["streams"].as_array().unwrap();
        assert_eq!(streams[0]["width"], 128);
        assert_eq!(streams[0]["height"], 72);
        assert_eq!(streams.iter().any(|s| s["codec_type"] == "audio"), audio);
        let duration: f64 = data["format"]["duration"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap();
        println!("{} audio={audio} {next:?} {duration}s", parts.extension);
        if next == Action::Save {
            assert!(duration < 1.6);
            continue;
        }
        assert!((1.90..=2.15).contains(&duration), "{duration}");
        let rgb = read_output(
            "ffmpeg.exe",
            &[
                "-filter_threads",
                "1",
                "-vf",
                "scale=8:1",
                "-frames:v",
                "40",
                "-pix_fmt",
                "rgb24",
                "-f",
                "rawvideo",
                "pipe:1",
            ],
            &path,
        );
        assert!((15..=24).contains(&(rgb.len() / 24)), "{}", rgb.len() / 24);
        assert!(rgb[0] > 175 && rgb[2] < 80);
        let end = &rgb[rgb.len() - 24..];
        assert!(end[14] > 175 && end[12] < 80, "{end:?}");
        if next == Action::Resume(NEXT) {
            assert!(end[2] < 40 && end[23] < 40, "expected black bars {end:?}");
        } else {
            assert!(end[2] > 175 && end[23] > 175, "unexpected padding {end:?}");
        }
    }
}
