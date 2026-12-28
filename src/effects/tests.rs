use super::*;
use crate::{
    config::Config,
    editor::{Mark, Scene, Tool, render},
    media,
};
use Axis::{Columns, Rows};
use Effect::*;
use std::io::Write;

fn stripes(w: u32, h: u32) -> RgbaImage {
    RgbaImage::from_fn(w, h, |x, y| Rgba([x as u8, y as u8, (x * y) as u8, 255]))
}

#[test]
fn strips_join_each_side_without_a_gap() {
    let input = stripes(9, 7);
    for axis in [Rows, Columns] {
        let span = axis.span(input.dimensions());
        for a in 0..span {
            for b in a + 1..=span {
                let mut chain = Chain::new(input.dimensions());
                let result = chain.append(&[Cut(axis, a, b)]);
                if span - (b - a) < 2 {
                    assert!(result.is_err());
                    continue;
                }
                result.unwrap();
                let out = chain.apply(input.clone());
                assert_eq!(out.dimensions(), chain.size());
                for (x, y, p) in out.enumerate_pixels() {
                    let shift = |n| if n >= a { n + (b - a) } else { n };
                    assert_eq!(
                        *p,
                        if axis == Rows {
                            input[(x, shift(y))]
                        } else {
                            input[(shift(x), y)]
                        }
                    );
                }
            }
        }
    }
}

#[test]
fn edits_replay_in_order_and_branch_after_undo() {
    let mut q = Chain::new((11, 7));
    q.append(&[
        Cut(Rows, 1, 3),
        Rotate(1),
        Flip(Columns),
        Cut(Columns, 0, 2),
    ])
    .unwrap();
    assert_eq!(q.size(), (3, 11));
    let source = stripes(11, 7);
    let out = q.apply(source.clone());
    for (x, y, p) in out.enumerate_pixels() {
        assert_eq!(*p, source[(y, x + 4)])
    }
    q.undo();
    assert_eq!(q.size(), (5, 11));
    assert!(q.append(&[Invert, Resize(10000, 10000)]).is_err());
    q.redo();
    assert_eq!(q.apply(source.clone()), out);
    q.undo();
    q.append(&[Resize(10, 0)]).unwrap();
    q.redo();
    assert_eq!(q.size(), (10, 22));
    q.reset();
    assert_eq!(q.apply(source.clone()), source);
    q.redo();
    assert_eq!(q.size(), (11, 5));
}

#[test]
fn invalid_dimensions_reject_whole_preset_before_allocating() {
    for op in [
        Resize(0, 0),
        Scale(0., 0.),
        Scale(f32::INFINITY, 0.),
        Resize(16385, 2),
        Canvas([u32::MAX; 4], CLEAR),
        Cut(Columns, 0, 9),
        Cut(Rows, 2, 1),
        Cut(Columns, 0, 12),
        Cut(Rows, 3, 3),
        Resize(8000, 6000),
    ] {
        let mut q = Chain::new((10, 10));
        assert!(q.append(&[Invert, op.clone()]).is_err(), "{op:?}");
        assert_eq!(q.count(), 0);
    }
    let mut q = Chain::new((10, 10));
    assert!(q.append(&[const { Invert }; 33]).is_err());
    assert_eq!(q.count(), 0)
}

#[test]
fn transparent_pixels_do_not_tint_resized_edges_or_reappear() {
    let source = RgbaImage::from_fn(3, 3, |x, _| {
        if x == 0 {
            Rgba([255, 12, 90, 0])
        } else {
            Rgba([0, 136, 222, 255])
        }
    });
    let mut q = Chain::new((3, 3));
    q.append(&[Scale(300., 0.), Opacity(0.75, 0.)]).unwrap();
    let out = q.apply(source.clone());
    for p in out.pixels() {
        if p[3] == 0 {
            assert_eq!(p.0, CLEAR)
        } else {
            assert_eq!(p[0], 0);
            assert_eq!(p[1], 136);
            assert!(p[3] <= 192)
        }
    }
    q.append(&[Opacity(0., 0.), Invert, Opacity(1., 1.)])
        .unwrap();
    assert!(q.apply(source).pixels().all(|p| p.0 == CLEAR));
}

#[test]
fn editor_masks_before_effects_and_exports_the_preview() {
    let mut q = Chain::new((36, 26));
    q.append(&[
        Cut(Rows, 2, 6),
        Rotate(3),
        Round(7),
        Canvas([5, 6, 7, 8], CLEAR),
        Backdrop([25, 30, 44, 255], [80, 65, 71, 255]),
    ])
    .unwrap();
    let make = |secret: u8| {
        let source = RgbaImage::from_fn(40, 30, |x, y| {
            if (6..16).contains(&x) && (13..23).contains(&y) {
                Rgba([secret, 0, 0, 255])
            } else {
                Rgba([56, 132, 78, 255])
            }
        });
        let crop = Mark {
            tool: Tool::Crop,
            points: vec![(2, 2), (38, 28)],
            width: 2,
            color: 0x000000,
            text: String::new(),
            patch: None,
            picture: None,
            style: Default::default(),
        };
        Scene {
            effects: Some(q.clone()),
            frame: render(source),
            font: Default::default(),
            marks: vec![Mark {
                tool: Tool::Hide,
                points: vec![(6, 13), (16, 23)],
                ..crop.clone()
            }],
            crop,
        }
    };
    let scene = make(100);
    let preview = scene.flatten();
    assert_eq!(preview, make(225).flatten());
    assert_eq!(preview.dimensions(), (34, 50));
    assert_eq!(preview[(0, 0)].0, [25, 30, 44, 255]);
    assert!(!scene.plain());
    let tmp = tempfile::tempdir().unwrap();
    let cfg = Config {
        folder: tmp.path().into(),
        ..Default::default()
    };
    let saved = media::save_scene(&scene, &cfg).unwrap();
    assert_eq!(image::open(saved).unwrap().into_rgba8(), preview)
}

fn package(files: &[(&str, &[u8])]) -> tempfile::NamedTempFile {
    let mut f = tempfile::Builder::new().suffix(".sxie").tempfile().unwrap();
    let mut zip = zip::ZipWriter::new(&mut f);
    for (name, bytes) in files {
        zip.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(bytes).unwrap()
    }
    zip.finish().unwrap();
    f
}

#[test]
fn sxie_reads_only_the_root_config_in_declared_order() {
    let data=br#"{"Name":"Sample","Effects":[
        {"$type":"ShareX.ImageEffectsLib.Scale, ShareX.ImageEffectsLib","WidthPercentage":50.0},
        {"$type":"ShareX.ImageEffectsLib.DrawImage, ShareX.ImageEffectsLib","Enabled":false,"ImageFilePath":"absent.png"},
        {"$type":"ShareX.ImageEffectsLib.Canvas, ShareX.ImageEffectsLib","Margin":"1, 2, 3, 4","Color":"Transparent"},
        {"$type":"ShareX.ImageEffectsLib.Rotate, ShareX.ImageEffectsLib","Angle":-90},
        {"$type":"ShareX.ImageEffectsLib.Flip, ShareX.ImageEffectsLib","Vertically":true},
        {"$type":"ShareX.ImageEffectsLib.DrawBackground, ShareX.ImageEffectsLib","Color":"9, 17, 21"},
        {"$type":"ShareX.ImageEffectsLib.Inverse, ShareX.ImageEffectsLib","Enabled":true}
    ]}"#;
    let f = package(&[
        ("sub/Config.json", b"ignored"),
        ("Config.json", data),
        ("assets/test.png", b"not an image"),
    ]);
    let ops = load(f.path()).unwrap();
    let bg = [9, 17, 21, 255];
    assert_eq!(
        ops,
        [
            Scale(50., 0.),
            Canvas([1, 2, 3, 4], CLEAR),
            Rotate(3),
            Flip(Rows),
            Backdrop(bg, bg),
            Invert
        ]
    );
    let mut chain = Chain::new((100, 64));
    chain.append(&ops).unwrap();
    let out = chain.apply(stripes(100, 64));
    assert_eq!(out.dimensions(), (38, 54));
    assert_eq!(out[(0, 0)].0, [246, 238, 234, 255]);
    let mut file = tempfile::Builder::new().suffix(".json").tempfile().unwrap();
    file.write_all(b"\xef\xbb\xbf").unwrap();
    file.write_all(data).unwrap();
    assert_eq!(load(file.path()).unwrap(), ops);
}

#[test]
fn preset_is_atomic_and_rejects_external_assets_or_ambiguous_config() {
    let bad =
        br#"{"Effects":[{"$type":"Inverse"},{"$type":"DrawImage","ImageFilePath":"absent.png"}]}"#;
    let ok = br#"{"Effects":[{"$type":"Inverse"}]}"#;
    let items = [
        package(&[("Config.json", bad)]),
        package(&[("Config.json", ok), ("config.json", ok)]),
        package(&[("assets/Config.json", ok)]),
        package(&[("Config.json", &vec![32; 2 * 1024 * 1024 + 1])]),
        package(&[(
            "Config.json",
            br#"{"Effects":[{"$type":"Rotate","Angle":45}]}"#,
        )]),
    ];
    for item in items {
        assert!(load(item.path()).is_err())
    }
}

#[test]
fn effects_keep_valid_channels_at_extremes() {
    let mut chain = Chain::new((256, 256));
    chain
        .append(&[
            Pixelate(256),
            Gray(1.),
            Sepia(1.),
            Contrast(1.1),
            Brightness(1.),
            Rotate(2),
        ])
        .unwrap();
    let white = RgbaImage::from_pixel(256, 256, Rgba([255; 4]));
    assert_eq!(chain.apply(white.clone()), white);
}

#[test]
fn hotkey_can_activate_the_inactive_default_preset() {
    use crate::{config::Binding, workflow::Workflow};
    use serde_json::json;
    let mut cfg = Config::default();
    let mut skipped = 0;
    let defaults = json!({"AfterCaptureJob":"SaveImageToFile","ImageSettings":{
        "SelectedImageEffectPreset":0,"ImageEffectPresets":[{"Effects":[{"$type":"Inverse"}]}]
    }});
    Workflow::import(&defaults, true, &mut skipped).apply(&mut cfg);
    let task = json!({"UseDefaultImageSettings":true,"UseDefaultAfterCaptureJob":false,"AfterCaptureJob":"AddImageEffects, CopyImageToClipboard"});
    let binding = Binding {
        job: "RectangleRegion".into(),
        keys: "Control, F4".into(),
        profile: None,
        workflow: Workflow::import(&task, false, &mut skipped),
    };
    let plan = cfg.snapshot(Some(&binding));
    assert!(!cfg.effects && plan.effects);
    assert_eq!(plan.preset, [Invert]);
    assert_eq!(skipped, 0)
}

#[test]
fn imported_workflow_uses_selected_preset_and_never_auto_sends() {
    use crate::{post, workflow::Workflow};
    use serde_json::json;
    let task = json!({
        "AfterCaptureJob":"AddImageEffects, UploadImageToHost",
        "ImageSettings":{"SelectedImageEffectPreset":1, "ImageEffectPresets":[
            {"Effects":[{"$type":"Inverse"}]},
            {"Effects":[
                {"$type":"ShareX.ImageEffectsLib.Canvas, ShareX.ImageEffectsLib","Margin":"0, 0, 0, 30","MarginMode":"AbsoluteSize","Color":"Transparent"},
                {"$type":"ShareX.ImageEffectsLib.DrawText, ShareX.ImageEffectsLib","Placement":"BottomRight","Offset":"0, 0","Text":"Sample","TextFont":"Arial, 11.25pt","UseGradient":true,"Gradient":{"Type":"Vertical","Colors":[
                    {"Color":"68, 120, 194","Location":0.0},{"Color":"13, 58, 122","Location":50.0},
                    {"Color":"6, 36, 78","Location":50.0},{"Color":"23, 89, 174","Location":100.0}
                ]}}
            ]}
        ]}
    });
    let mut cfg = Config::default();
    let mut skipped = 0;
    Workflow::import(&task, true, &mut skipped).apply(&mut cfg);
    let restored: Config = serde_json::from_slice(&serde_json::to_vec(&cfg).unwrap()).unwrap();
    let plan = restored.snapshot(None);
    assert!(plan.effects && !plan.auto);
    assert_eq!(plan.preset.len(), 2);
    assert_eq!(skipped, 0);
    assert!(matches!(
        post::finish_frame(image::RgbImage::new(112, 36), &plan).unwrap(),
        post::FrameResult::Review(_)
    ));
    let mut chain = Chain::new((112, 36));
    chain.append(&plan.preset).unwrap();
    let base = stripes(112, 36);
    let dst = chain.apply(base.clone());
    assert_eq!(dst.dimensions(), (112, 66));
    assert_eq!(dst[(0, 65)].0, CLEAR);
    assert!(dst.rows().skip(36).flatten().filter(|p| p[3] > 0).count() > 200);
    assert_eq!(dst, chain.apply(base));
    let mut changed = task;
    changed["UseDefaultAfterCaptureJob"] = json!(false);
    changed["UseDefaultImageSettings"] = json!(true);
    let flow = Workflow::import(&changed, false, &mut skipped);
    assert!(flow.preset.is_none());
    changed["UseDefaultImageSettings"] = json!(false);
    changed["ImageSettings"]["SelectedImageEffectPreset"] = json!(0);
    let flow = Workflow::import(&changed, false, &mut skipped);
    assert_eq!(flow.preset, Some(vec![Invert]));
    changed["ImageSettings"]["SelectedImageEffectPreset"] = json!(9);
    Workflow::import(&changed, false, &mut skipped).apply(&mut cfg);
    assert!(cfg.effects && cfg.preset.is_empty());
    assert_eq!(skipped, 1)
}

#[test]
fn gradient_and_bad_text_are_checked_during_import() {
    let paint=br#"{"Effects":[{"$type":"DrawBackground","UseGradient":true,"Gradient":{"Type":"Horizontal","Colors":[{"Location":0,"Color":"Black"},{"Location":100,"Color":"White"}]}}]}"#;
    let f = package(&[("Config.json", paint)]);
    let mut q = Chain::new((3, 2));
    q.append(&load(f.path()).unwrap()).unwrap();
    let img = q.apply(RgbaImage::new(3, 2));
    assert_eq!(img[(0, 0)].0, [0, 0, 0, 255]);
    assert_eq!(img[(1, 1)].0, [128, 128, 128, 255]);
    assert_eq!(img[(2, 1)].0, [255; 4]);
    for bad in [
        r#"{"Effects":[{"$type":"DrawText","Text":"%custom"}]}"#,
        r#"{"Effects":[{"$type":"DrawText","Padding":"0,0,0,999999"}]}"#,
        r#"{"Effects":[{"$type":"DrawText","TextFont":"Arial, 999999pt"}]}"#,
        r#"{"Effects":[{"$type":"DrawBackground","UseGradient":true,"Gradient":{"Colors":[]}}]}"#,
    ] {
        let f = package(&[("Config.json", bad.as_bytes())]);
        assert!(load(f.path()).is_err());
    }
}
