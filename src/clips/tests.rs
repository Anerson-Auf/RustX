use super::{
    Format,
    process::{self, Control},
    timeline::{Action, Edit, Sheet, Source},
};
use crate::config::Config;
use std::{borrow::Cow, fs::File, os::windows::process::CommandExt, path::Path};

fn gif_sample(path: &Path) {
    let mut e = gif::Encoder::new(
        File::create_new(path).unwrap(),
        48,
        32,
        &[240, 15, 10, 0, 216, 40, 40, 40, 230, 0, 0, 0],
    )
    .unwrap();
    e.set_repeat(gif::Repeat::Infinite).unwrap();
    for (i, delay) in [12, 20, 35, 18].into_iter().enumerate() {
        let width = if i == 2 { 10 } else { 48 };
        let f = gif::Frame {
            width,
            height: 32,
            delay,
            buffer: Cow::Owned(vec![i as u8; width as usize * 32]),
            ..Default::default()
        };
        e.write_frame(&f).unwrap();
    }
    e.into_inner().unwrap();
}
#[test]
fn exact_gif_ranges_and_safe_export() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("variable.gif");
    gif_sample(&file);
    let initial = std::fs::read(&file).unwrap();
    let mut edit = Edit::new(Source::open(&file).unwrap(), Action::Gif, Sheet::default());
    assert_eq!(edit.source.duration, 850);
    edit.set_in(190);
    edit.set_out(670);
    assert_eq!((edit.start, edit.end, edit.pos), (120, 670, 320));
    assert!(edit.copy);
    let cfg = Config {
        folder: dir.path().into(),
        ..Default::default()
    };
    let stop = Control::default();
    let dst = process::export(&edit, &cfg, &stop).unwrap();
    let out = Source::open(&dst).unwrap();
    assert_eq!(out.duration, 550);
    let mut dec = gif::DecodeOptions::new()
        .read_info(File::open(dst).unwrap())
        .unwrap();
    assert_eq!(dec.repeat(), gif::Repeat::Infinite);
    assert_eq!(dec.read_next_frame().unwrap().unwrap().buffer[0], 1);
    assert_eq!(dec.read_next_frame().unwrap().unwrap().buffer[0], 2);
    edit.set_in(650);
    assert!(!edit.copy);
    edit.set_out(1);
    assert_eq!((edit.start, edit.end), (320, 670));
    edit.reset();
    edit.set_crop((44, 20), (2, 1));
    assert_eq!(edit.dimensions(), (42, 19));
    stop.stop();
    assert!(process::export(&edit, &cfg, &stop).is_err());
    assert_eq!(dir.path().read_dir().unwrap().count(), 2);
    assert_eq!(std::fs::read(&file).unwrap(), initial);
    std::fs::write(&file, b"replaced").unwrap();
    assert!(edit.source.check().is_err());
}

#[test]
fn real_preview_crop_sheet_and_remux() {
    if std::env::var_os("RUSTX_TEST_FFMPEG").is_none() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("тест clip.mp4");
    let cfg = Config {
        folder: dir.path().into(),
        ..Default::default()
    };
    let status = std::process::Command::new("ffmpeg.exe")
        .creation_flags(0x08000000)
        .args([
            "-v",
            "error",
            "-nostdin",
            "-filter_threads",
            "1",
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=160x96:rate=10",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=600",
            "-t",
            "2",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-threads",
            "1",
            "-g",
            "5",
            "-c:a",
            "aac",
        ])
        .arg(&path)
        .status()
        .unwrap();
    assert!(status.success());
    let mut e = Edit::new(
        Source::open(&path).unwrap(),
        Action::Video,
        Sheet::default(),
    );
    let stop = Control::default();
    assert!(e.source.audio && e.source.mp4);
    assert_eq!(
        (
            e.source.width,
            e.source.height,
            e.source.duration,
            e.source.step
        ),
        (160, 96, 2000, 100)
    );
    e.set_in(500);
    e.set_out(1500);
    e.copy = true;
    let saved = process::export(&e, &cfg, &stop).unwrap();
    assert!(Source::open(&saved).unwrap().audio);
    e.set_crop((10, 20), (110, 80));
    e.mute = true;
    assert!(!e.copy);
    let saved = process::export(&e, &cfg, &stop).unwrap();
    let clipped = Source::open(&saved).unwrap();
    assert_eq!(
        (
            clipped.width,
            clipped.height,
            clipped.duration,
            clipped.audio
        ),
        (100, 60, 1000, false)
    );
    e.sheet = true;
    e.layout = Sheet {
        width: 50,
        columns: 2,
        count: 4,
        padding: 2,
        space: 4,
    };
    let saved = process::export(&e, &cfg, &stop).unwrap();
    let sheet = image::open(saved).unwrap().to_rgb8();
    assert_eq!(sheet.dimensions(), (108, 68));
    assert_ne!(
        image::imageops::crop_imm(&sheet, 2, 2, 50, 30).to_image(),
        image::imageops::crop_imm(&sheet, 56, 36, 50, 30).to_image()
    );
    let (tx, rx) = async_channel::bounded(1);
    process::preview(&e.source, 200, Some(500), &stop, &tx).unwrap();
    assert_eq!(rx.len(), 1);
    assert_eq!(rx.try_recv().unwrap().1.dimensions(), (160, 96));
    let gif = dir.path().join("variable.gif");
    gif_sample(&gif);
    let mut e = Edit::new(Source::open(&gif).unwrap(), Action::Gif, Sheet::default());
    e.set_in(320);
    process::preview(&e.source, 320, None, &stop, &tx).unwrap();
    let frame = rx.try_recv().unwrap().1;
    assert!(frame[(2, 1)][2] > 200 && frame[(30, 1)][1] > 200);
    e.set_crop((1, 2), (41, 26));
    let out = process::export(&e, &cfg, &stop).unwrap();
    let src = Source::open(&out).unwrap();
    assert_eq!((src.width, src.height, src.duration), (40, 24, 530));
    e.format = Format::Frame;
    let out = process::export(&e, &cfg, &stop).unwrap();
    assert_eq!(image::image_dimensions(out).unwrap(), (40, 24));
}
