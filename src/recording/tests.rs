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
        Recording::canvas(wide, wide, false),
        "pad=1922:1082:(ow-iw)/2:(oh-ih)/2,setsar=1"
    );
    assert_eq!(
        Recording::canvas(wide, wide, true),
        "scale=960:540:flags=bilinear,setsar=1"
    );
    let moved = Rect { x: -842, ..START };
    assert_eq!(Recording::canvas(START, moved, false), "setsar=1");
    let narrow = Rect {
        w: 5,
        h: 2160,
        ..START
    };
    assert_eq!(
        Recording::canvas(START, narrow, true),
        "scale=1:72:flags=bilinear,pad=128:72:(ow-iw)/2:(oh-ih)/2,setsar=1"
    );
}

fn parts_for(folder: &Path, gif: bool) -> Parts {
    Parts::new(
        &Config {
            folder: folder.into(),
            ..Default::default()
        },
        gif,
        START,
    )
    .unwrap()
}

#[test]
fn discard_is_explicit_and_never_queued_twice() {
    let (tx, rx) = mpsc::sync_channel(1);
    let mut controls = Controls {
        tx,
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
    let err = parts.publish().unwrap_err();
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
            Recording::canvas(START, area, false),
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
    let output = parts.publish().unwrap();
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
fn pause_releases_encoder_and_keeps_only_active_frames() {
    if std::env::var_os("RUSTX_TEST_FFMPEG").is_none() {
        return;
    }
    for (gif, audio, next) in [
        (true, false, Action::Resume(START)),
        (false, false, Action::Resume(START)),
        (true, false, Action::Resume(NEXT)),
        (false, true, Action::Resume(NEXT)),
        (false, false, Action::Discard),
        (true, false, Action::Save),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let mut parts = parts_for(dir.path(), gif);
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
            .run(&rx, &events, 2000, audio, |area| {
                regions.push(area);
                Ok(input(
                    if regions.len() == 1 { "red" } else { "blue" },
                    audio,
                    area,
                ))
            })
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
            assert!(saved.is_none());
            assert_eq!(dir.path().read_dir().unwrap().count(), 0);
            continue;
        }
        let path = saved.unwrap();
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
