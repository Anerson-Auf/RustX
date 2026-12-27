use super::*;
const RED: Color = Rgba([255, 0, 0, 255]);
const BLUE: Color = Rgba([0, 0, 255, 255]);
fn stroke(s: &Sprite, tool: Tool, color: Color) -> Stroke {
    Stroke {
        region: s.area(),
        tool,
        color,
        size: 1,
        solid: false,
        mirror: 0,
    }
}
#[test]
fn continuous_lines_clipped_fill_and_mirror() {
    let mut s = Sprite::new(10, 8).unwrap();
    s.paint((8, 6), (1, 1), stroke(&s, Tool::Rect, RED));
    s.paint((4, 4), (4, 4), stroke(&s, Tool::Fill, BLUE));
    assert_eq!(s.data().pixels().filter(|&&c| c == BLUE).count(), 24);
    assert_eq!(s.data()[(0, 1)], CLEAR);
    let mut pen = stroke(&s, Tool::Pen, RED);
    pen.mirror = 3;
    s.paint((0, 0), (0, 0), pen);
    for p in [(0, 0), (9, 0), (0, 7), (9, 7)] {
        assert_eq!(s.data()[p], RED)
    }
    pen.mirror = 0;
    pen.region = Area::between((2, 2), (4, 5));
    s.paint((9, 3), (0, 3), pen);
    assert_eq!(s.data()[(2, 3)], RED);
    assert_eq!(s.data()[(5, 3)], BLUE);
    let mut oval = stroke(&s, Tool::Oval, BLUE);
    oval.solid = true;
    s.paint((1, 1), (8, 6), oval);
    assert_eq!(s.data()[(1, 1)], RED);
    assert_eq!(s.data()[(4, 3)], BLUE);
}
#[test]
fn move_crop_undo_and_shared_frames() {
    let mut s = Sprite::new(8, 6).unwrap();
    s.data()[(0, 1)] = RED;
    s.add_frame(true).unwrap();
    assert!(Arc::ptr_eq(
        &s.layers[0].cels[0].data,
        &s.layers[0].cels[1].data
    ));
    let mut h = History::default();
    h.push(s.clone());
    let a = s.translate(Area::between((0, 0), (1, 1)), 20, 2);
    assert_eq!(s.data()[(6, 3)], RED);
    assert_eq!(s.data()[(0, 1)], CLEAR);
    assert_eq!(s.composite(0, false)[(0, 1)], RED);
    h.push(s.clone());
    s.crop(a).unwrap();
    assert_eq!(s.data().dimensions(), (2, 2));
    assert_eq!(s.data()[(0, 1)], RED);
    assert!(h.step(&mut s, false));
    assert!(h.step(&mut s, false));
    assert_eq!(s.data()[(0, 1)], RED);
    assert!(h.step(&mut s, true));
    assert_eq!(s.data()[(6, 3)], RED);
    h.push(s.clone());
    assert!(!h.step(&mut s, true));
    for _ in 0..110 {
        h.push(s.clone())
    }
    assert_eq!(h.past.len(), 100);
}
#[test]
fn roundtrip_project_and_exports() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Sprite::new(4, 4).unwrap();
    s.data()[(1, 0)] = RED;
    s.add_frame(false).unwrap();
    s.data()[(2, 2)] = BLUE;
    s.times[1] = 230;
    s.add_layer(false).unwrap();
    s.data()[(3, 2)] = RED;
    s.layers[1].reference = true;
    s.layers[1].locked = true;
    s.layers[1].opacity = 127;
    s.palette.push(parse("#33669980").unwrap());
    let path = dir.path().join("test.sxpixel");
    s.save(&path, Format::Project).unwrap();
    assert!(s.save(&path, Format::Png).is_err());
    let doc = Sprite::open(&path).unwrap();
    assert_eq!(doc.frame, 1);
    assert_eq!(doc.layer, 1);
    assert!(doc.current().reference && doc.current().locked);
    assert_eq!(doc.palette, s.palette);
    assert_eq!(doc.times, s.times);
    assert_eq!(doc.composite(1, true)[(3, 2)][3], 127);
    assert_eq!(doc.composite(1, false)[(3, 2)], CLEAR);
    let gif = dir.path().join("clip.gif");
    doc.save(&gif, Format::Gif).unwrap();
    let anim = Sprite::open(&gif).unwrap();
    assert_eq!(anim.times, s.times);
    for i in 0..2 {
        assert_eq!(anim.composite(i, false), doc.composite(i, false))
    }
    let path = dir.path().join("sheet.png");
    doc.save(&path, Format::Sheet).unwrap();
    let sheet = image::open(path).unwrap().to_rgba8();
    assert_eq!(sheet.dimensions(), (8, 4));
    assert_eq!(sheet[(6, 2)], BLUE);
    let path = dir.path().join("frame.png");
    doc.save(&path, Format::Png).unwrap();
    assert_eq!(
        Sprite::open(&path).unwrap().composite(0, false),
        s.composite(1, false)
    );
}
#[test]
fn sharex_cropped_cels_and_unsupported_layers() {
    use std::io::{Cursor, Write};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("offset.sxpixel");
    for (blend, x) in [("Normal", 3), ("Multiply", 3), ("Normal", 4)] {
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        let opts = zip::write::SimpleFileOptions::default();
        zip.start_file("sprite.json", opts).unwrap();
        serde_json::to_writer(&mut zip,&serde_json::json!({"Version":1,"Width":4,"Height":4,"Frames":[120],"ActiveFrame":0,"Images":[{"X":x,"Y":2}],"Layers":[{"Name":"Dots","Active":true,"Blend":blend,"Cels":[{"Image":0,"Opacity":80}]}],"Tags":[{"Name":"walk","From":0,"To":0}],"Palette":["0F0","FBFEFFFF"]})).unwrap();
        zip.start_file("cels/0.png", opts).unwrap();
        let mut buf = Cursor::new(Vec::new());
        RgbaImage::from_pixel(1, 1, RED)
            .write_to(&mut buf, image::ImageFormat::Png)
            .unwrap();
        zip.write_all(buf.get_ref()).unwrap();
        drop(zip.finish().unwrap());
        let result = Sprite::open(&path);
        if blend == "Normal" && x == 3 {
            let mut doc = result.unwrap();
            assert_eq!(doc.composite(0, true)[(3, 2)], Rgba([255, 0, 0, 80]));
            assert_eq!(hex(doc.palette[0]), "00FF00");
            assert!(doc.add_frame(false).is_err())
        } else {
            assert!(result.is_err())
        }
    }
}
#[test]
fn reject_oversized_input_and_invalid_colors() {
    assert!(Sprite::new(u32::MAX, 0).is_err());
    assert!(limit(1024, 1024, 9, 1).is_err());
    assert!(limit(1024, 1024, 4, 2).is_ok());
    for input in ["ff", "zzzzzz", "00112233aa", "+00001", "☃"] {
        assert!(parse(input).is_none())
    }
    assert_eq!(hex(parse("ffeedd22").unwrap()), "FFEEDD22");
}

#[test]
fn fill_crosses_split_runs_but_respects_isolated_holes_and_clip() {
    let mut s = Sprite::new(1024, 1024).unwrap();
    s.paint((250, 50), (750, 950), stroke(&s, Tool::Rect, RED));
    let mut fill = stroke(&s, Tool::Fill, BLUE);
    fill.region = Area::between((1, 1), (1022, 1022));
    s.paint((500, 1000), (500, 1000), fill);
    for p in [(249, 500), (751, 500), (500, 49), (500, 951)] {
        assert_eq!(s.data()[p], BLUE)
    }
    for p in [(0, 500), (1, 1023), (500, 500)] {
        assert_eq!(s.data()[p], CLEAR)
    }
    assert_eq!(s.data()[(250, 500)], RED);
}

#[test]
fn saved_state_survives_undo_until_the_history_branches() {
    let mut s = Sprite::new(8, 4).unwrap();
    let mut h = History::default();
    s.data()[(6, 1)] = RED;
    h.push(s.clone());
    s.rotate().unwrap();
    h.mark_saved();
    assert_eq!(s.data().dimensions(), (4, 8));
    assert_eq!(s.data()[(2, 6)], RED);
    assert!(h.step(&mut s, false) && h.dirty());
    assert!(h.step(&mut s, true) && !h.dirty());
    assert!(h.step(&mut s, false));
    h.push(s.clone());
    s.data()[(1, 2)] = BLUE;
    assert!(h.dirty());
    assert!(!h.step(&mut s, true));
}
