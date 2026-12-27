use super::*;
use image::Rgba;
use std::io::{Cursor, Read, Write};
use std::path::Path;
const RED: Color = Rgba([255, 0, 0, 255]);
const BLUE: Color = Rgba([0, 0, 255, 255]);
const WHITE: Color = Rgba([255; 4]);
fn solid(c: Color) -> Layer {
    Layer::new("Color", Content::Solid(c))
}
fn adjustment(kind: Setting) -> Layer {
    Layer::new(kind.label(), Content::Adjustment(Adjustment::new(kind)))
}
fn line(tool: Tool) -> Stroke {
    Stroke {
        tool,
        points: vec![(0, 1), (4, 1)],
        radius: 1,
        color: RED,
        flow: 255,
        soft: false,
        selection: None,
    }
}
#[test]
fn alpha_masks_clip_and_hide() {
    let mut d = Photo::new(5, 3).unwrap();
    d.paint(&line(Tool::Brush)).unwrap();
    d.insert(solid(BLUE)).unwrap();
    d.edit().opacity = 0.5;
    d.edit().clipped = true;
    assert_eq!(d.sample(0, 0), CLEAR);
    let p = d.sample(2, 1);
    assert!((127..=128).contains(&p[0]));
    assert_eq!(p[3], 255);
    d.mask(Some(Area::between((0, 0), (2, 2)))).unwrap();
    assert_eq!(d.sample(4, 1), RED);
    d.invert_mask().unwrap();
    assert_eq!(d.sample(0, 1), RED);
    d.layers[0].visible = false;
    assert!(d.flatten().pixels().all(|c| c[3] == 0));
}
#[test]
fn blend_and_adjustment_limits() {
    let mut d = Photo::new(3, 3).unwrap();
    d.insert(solid(RED)).unwrap();
    d.insert(solid(BLUE)).unwrap();
    d.edit().blend = Blend::Multiply;
    assert_eq!(d.sample(0, 0), Rgba([0, 0, 0, 255]));
    d.edit().blend = Blend::Screen;
    assert_eq!(d.sample(0, 0), Rgba([255, 0, 255, 255]));
    for &m in Blend::ALL {
        let rgb = m.mix([0., 0.75, 1.], [1., 0.25, 0.]);
        assert!(rgb.iter().all(|v| v.is_finite() && (0. ..=1.).contains(v)))
    }
    d.insert(adjustment(Setting::Invert)).unwrap();
    d.mask(Some(Area::between((1, 1), (1, 1)))).unwrap();
    assert_eq!(d.sample(1, 1), Rgba([0, 255, 0, 255]));
    assert_eq!(d.sample(0, 0), Rgba([255, 0, 255, 255]));
    let mut a = Adjustment::new(Setting::Exposure);
    a.values[0] = 1.;
    let f = a.prepare();
    assert!(f([0.5; 3])[0] > 0.67);
    assert_eq!(f([0.; 3]), [0.; 3]);
    for k in Setting::ALL {
        let a = Adjustment::new(k);
        let f = a.prepare();
        let b = Adjustment::read(a.write()).unwrap();
        assert_eq!(b.kind, k);
        assert_eq!(b.values, a.values);
        let result = f([0.3, 0.7, 0.55]);
        assert!(
            result
                .iter()
                .all(|v| v.is_finite() && (0. ..=1.).contains(v))
        );
    }
}
#[test]
fn document_space_masks_follow_crop_and_not_layer_offsets() {
    let mut d = Photo::new(5, 3).unwrap();
    d.paint(&line(Tool::Brush)).unwrap();
    d.paint(&line(Tool::Hide)).unwrap();
    assert_eq!(d.sample(1, 1), CLEAR);
    d.shift(0, 1).unwrap();
    assert_eq!(d.sample(1, 2), RED);
    d.crop(Area::between((1, 1), (4, 2))).unwrap();
    assert_eq!(d.sample(1, 1), RED);
    assert_eq!(d.current().mask.as_ref().unwrap().dimensions(), (4, 2));
    d.shift(0, -1).unwrap();
    assert_eq!(d.sample(1, 0), CLEAR);
    d.edit().locked = true;
    assert!(d.paint(&line(Tool::Erase)).is_err());
    assert!(d.shift(0, 1).is_err());
}
#[test]
fn history_and_groups_keep_sources_intact() {
    let mut h = History::default();
    h.save();
    let mut d = Photo::new(5, 3).unwrap();
    let orig = d.clone();
    d.paint(&line(Tool::Brush)).unwrap();
    assert_eq!(orig.sample(0, 1), CLEAR);
    h.push(orig);
    d.insert(adjustment(Setting::Invert)).unwrap();
    let expected = d.flatten();
    d.group().unwrap();
    assert_eq!(d.flatten(), expected);
    assert_eq!(d.layers.len(), 1);
    d.group().unwrap();
    assert_eq!(d.flatten(), expected);
    assert!(h.step(&mut d, false) && !h.dirty());
    assert_eq!(d.sample(0, 1), CLEAR);
    assert!(h.step(&mut d, true) && h.dirty());
    assert_eq!(d.flatten(), expected);
}
#[test]
fn signed_offsets_smart_objects_and_band_edges() {
    let mut d = Photo::new(256, 260).unwrap();
    let img = Arc::new(RgbaImage::from_pixel(5, 5, WHITE));
    d.insert(Layer::new(
        "Object",
        Content::Smart(img, [2., 0., -1., 0., 2., 125.]),
    ))
    .unwrap();
    let flat = d.flatten();
    assert_eq!(flat[(8, 128)], WHITE);
    assert_eq!(flat[(9, 130)], CLEAR);
    assert_eq!(flat[(0, 134)], WHITE);
    assert_eq!(flat[(0, 135)], CLEAR);
    let patch = d.render(Area::between((2, 126), (7, 131)), 6, 6, false);
    assert!(patch.pixels().all(|c| *c == WHITE));
}
fn fixture(path: &Path, kind: &str) {
    let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    let opt = zip::write::SimpleFileOptions::default();
    zip.start_file("document.json", opt).unwrap();
    let json = json!({"Version":1,"Width":4,"Height":3,"Resolution":144,"ActiveLayerIndex":1,
"Layers":[{"Kind":"Fill","Name":"Sky","FillKind":"SolidColor","Color":"#0000FFFF"},
{"Kind":kind,"Name":"Foreground","Pixels":"layers/0000.png","OffsetX":2,"OffsetY":1,"Mask":"masks/0001.png","Visible":true,"Opacity":1.0,"BlendMode":"Normal"}],
"Channels":[{"Name":"Alpha","File":"masks/0001.png"}],"Selection":"masks/0001.png","Guides":[{"Position":1.0}]});
    serde_json::to_writer(&mut zip, &json).unwrap();
    let mut mask = GrayImage::new(4, 3);
    mask[(2, 1)] = Luma([255]);
    for (file, img) in [
        (
            "layers/0000.png",
            image::DynamicImage::ImageRgba8(RgbaImage::from_pixel(2, 2, RED)),
        ),
        ("masks/0001.png", image::DynamicImage::ImageLuma8(mask)),
    ] {
        zip.start_file(file, opt).unwrap();
        let mut buf = Cursor::new(Vec::new());
        img.write_to(&mut buf, image::ImageFormat::Png).unwrap();
        zip.write_all(buf.get_ref()).unwrap();
    }
    zip.finish().unwrap();
}
#[test]
fn read_sharex_layout_roundtrip_preserves_auxiliary_data() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("sharex.sxpe");
    fixture(&p, "Raster");
    let mut doc = Photo::open(&p).unwrap();
    assert_eq!(doc.active, 1);
    assert_eq!(doc.sample(2, 1), RED);
    assert_eq!(doc.sample(3, 2), BLUE);
    assert_eq!(doc.channels.len(), 2);
    assert!(doc.crop(Area::between((1, 1), (2, 2))).is_err());
    doc.insert(adjustment(Setting::Vibrance)).unwrap();
    doc.group().unwrap();
    let dst = tmp.path().join("copy.sxpe");
    doc.save(&dst, Format::Project).unwrap();
    let d = Photo::open(&dst).unwrap();
    assert_eq!(d.flatten(), doc.flatten());
    assert_eq!(d.channels, doc.channels);
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&dst).unwrap()).unwrap();
    let mut text = String::new();
    zip.by_name("document.json")
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    let v: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["Guides"][0]["Position"], 1.0);
    assert_eq!(v["Resolution"], 144);
    assert_eq!(
        v["Layers"][1]["Children"][1]["Adjustment"]["Kind"],
        "Vibrance"
    );
    assert!(d.save(&dst, Format::Project).is_err());
    let invalid = tmp.path().join("bad.sxpe");
    fixture(&invalid, "Text");
    assert!(Photo::open(&invalid).is_err());
}
#[test]
fn exports_keep_full_resolution_and_transparency() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = Photo::new(5, 3).unwrap();
    d.paint(&line(Tool::Brush)).unwrap();
    for f in [Format::Png, Format::Webp] {
        let path = dir.path().join(format!("photo.{}", f.extension()));
        d.save(&path, f).unwrap();
        assert_eq!(image::open(&path).unwrap().to_rgba8(), d.flatten());
        assert!(d.save(&path, f).is_err());
    }
    let path = dir.path().join("photo.jpg");
    assert!(d.save(&path, Format::Jpeg).is_err());
    assert!(!path.exists());
    d.insert(solid(WHITE)).unwrap();
    d.reorder(false).unwrap();
    d.save(&path, Format::Jpeg).unwrap();
    assert_eq!(image::image_dimensions(&path).unwrap(), (5, 3));
}
#[test]
fn refuse_overflow_and_enforce_layer_limit() {
    assert!(Photo::new(u32::MAX, 0).is_err());
    let mut d = Photo::new(1, 1).unwrap();
    for _ in 1..64 {
        d.insert(solid(RED)).unwrap()
    }
    assert!(d.insert(solid(RED)).is_err());
}
#[test]
fn scaling_keeps_smart_source_and_avoids_transparent_edges() {
    let mut d = Photo::new(4, 4).unwrap();
    let img = RgbaImage::from_fn(2, 2, |x, _| if x == 0 { RED } else { Rgba([0, 255, 0, 0]) });
    d.insert(Layer::raster("original", img)).unwrap();
    d.scale_layer(None).unwrap();
    let p = d.sample(1, 1);
    assert_eq!([p[0], p[1], p[2]], [255, 0, 0]);
    assert!(p[3] > 128 && p[3] < 255);
    d.scale_layer(Some(0.8)).unwrap();
    d.scale_layer(Some(1.25)).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("scaled.sxpe");
    d.save(&path, Format::Project).unwrap();
    let mut restored = Photo::open(&path).unwrap();
    assert_eq!(restored.flatten(), d.flatten());
    assert!(matches!(&restored.current().content,Content::Smart(img,_) if img.dimensions()==(2,2)));
    restored.rasterize().unwrap();
    assert_eq!(restored.flatten(), d.flatten());
    restored.transform(Transform::BoxBlur).unwrap();
    assert_eq!(restored.sample(0, 0)[0], 255);
}
