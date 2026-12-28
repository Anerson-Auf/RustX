use super::*;
use image::{Rgba, RgbaImage};
fn mountains() -> Photo {
    let (w, h) = (1024, 720);
    let mut seed = 1741u32;
    let mut noise = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        ((seed >> 16) as f32 / 65536. - 0.5) * 7.
    };
    let img = RgbaImage::from_fn(w, h, |x, y| {
        let x = x as f32;
        let y = y as f32;
        let mix = (y / 440.).clamp(0., 1.);
        let n = noise();
        let tint = |a: f32, b: f32| (a + (b - a) * mix + n) as u8;
        if (x - 680.).hypot(y - 235.) < 112. {
            return Rgba([255, 244, 197, 255]);
        }
        Rgba([tint(56., 255.), tint(66., 166.), tint(104., 106.), 255])
    });
    let mut d = Photo::from_image(img).unwrap();
    d.edit().name = tr!("Dusk", "Сумерки").into();
    let mut foreground = RgbaImage::new(w, h);
    for (i, [r, g, b]) in [
        [164., 106., 111.],
        [112., 80., 107.],
        [67., 63., 92.],
        [38., 45., 67.],
        [19., 29., 47.],
    ]
    .into_iter()
    .enumerate()
    {
        let mut walk = 0.;
        for x in 0..w {
            let t = x as f32 / 110. + i as f32 * 1.72;
            walk = (walk * 0.986 + noise() * 0.49).clamp(-25., 25.);
            let crest =
                (326. + i as f32 * 70. + 55. * t.sin() + 22. * (2.4 * t).sin() + walk) as u32;
            for y in crest..h {
                let n = noise() * 0.55 + (y - crest) as f32 * 0.13;
                foreground[(x, y)] = Rgba([(r + n) as u8, (g + n) as u8, (b + n) as u8, 255]);
            }
        }
    }
    d.insert(Layer::raster(tr!("Ridges", "Хребты"), foreground))
        .unwrap();
    d
}
pub(crate) async fn exercise(cx: &mut AsyncApp) {
    let (window, view) = cx.update(open).await.unwrap();
    window
        .update(cx, |_, w, _| w.resize(window_size()))
        .unwrap();
    cx.background_executor()
        .timer(Duration::from_millis(100))
        .await;
    for name in [
        "photo-empty",
        "photo",
        "photo-mask",
        "photo-adjust",
        "photo-exit",
    ] {
        window
            .update(cx, |_, w, cx| {
                view.update(cx, |p, cx| {
                    match name {
                        "photo" => {
                            p.reset(mountains(), cx);
                            p.act(A::Adjust(Setting::Vibrance), w, cx);
                            for _ in 0..6 {
                                p.act(A::Value(0, 1), w, cx)
                            }
                            p.act(A::Value(1, -1), w, cx);
                            p.act(A::Mask, w, cx);
                            assert_eq!(p.doc.layers.len(), 3);
                        }
                        "photo-mask" => {
                            p.act(A::Layer(1), w, cx);
                            let center = p.viewport.get().center();
                            p.begin(
                                &MouseDownEvent {
                                    button: MouseButton::Left,
                                    position: center,
                                    modifiers: Default::default(),
                                    click_count: 1,
                                    first_mouse: false,
                                },
                                w,
                                cx,
                            );
                            p.motion((540, 390), cx);
                            p.finish(cx);
                            assert_ne!(p.doc.current().offset, (0, 0));
                            p.act(A::Undo, w, cx);
                            assert_eq!(p.doc.current().offset, (0, 0));
                            p.act(A::Tool(Tool::Select), w, cx);
                            p.begin(
                                &MouseDownEvent {
                                    button: MouseButton::Left,
                                    position: center,
                                    modifiers: Default::default(),
                                    click_count: 1,
                                    first_mouse: false,
                                },
                                w,
                                cx,
                            );
                            p.motion((950, 610), cx);
                            p.finish(cx);
                            let area = p.selection.unwrap();
                            p.act(A::Crop, w, cx);
                            assert_eq!(p.doc.w, area.w);
                            p.act(A::Undo, w, cx);
                            p.selection = Some(area);
                            p.act(A::Mask, w, cx);
                            p.act(A::Invert, w, cx);
                            p.doc.edit().name =
                                "Long layer name · Очень длинное имя слоя для проверки границ"
                                    .into();
                            p.act(A::Tool(Tool::Hide), w, cx);
                        }
                        "photo-adjust" => {
                            p.act(A::Cancel, w, cx);
                            p.act(A::Undo, w, cx);
                            p.act(A::Undo, w, cx);
                            p.act(A::Zoom(true), w, cx);
                            p.act(A::Tab(Tab::Adjust), w, cx);
                        }
                        "photo-exit" => {
                            p.act(A::Tab(Tab::Filters), w, cx);
                            assert!(!p.close(cx));
                            assert_eq!(p.ask, Some(A::Close))
                        }
                        _ => {}
                    }
                    cx.notify()
                });
            })
            .unwrap();
        for i in 0..80 {
            let ready = window
                .update(cx, |_, w, cx| {
                    w.draw(cx).clear(cx);
                    view.read(cx).ready(w.scale_factor())
                })
                .unwrap();
            if ready {
                break;
            }
            assert!(i < 79, "Photo preview timeout");
            cx.background_executor()
                .timer(Duration::from_millis(15))
                .await;
        }
        window
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                w.render_to_image()
                    .unwrap()
                    .save(format!("target/{name}.png"))
                    .unwrap()
            })
            .unwrap();
    }
    window
        .update(cx, |_, w, cx| {
            view.update(cx, |p, cx| {
                p.act(A::Cancel, w, cx);
                assert!(p.history.dirty());
                let old = p.doc.size();
                let capture = || {
                    Photo::from_image(RgbaImage::from_pixel(128, 96, Rgba([150, 27, 77, 255])))
                        .unwrap()
                };
                assert!(p.accept_capture(capture(), cx));
                assert_eq!(p.ask, Some(A::Capture));
                assert_eq!(p.doc.size(), old);
                p.act(A::Cancel, w, cx);
                assert_eq!(p.doc.size(), old);
                assert!(p.pending_capture.is_none());
                assert!(p.accept_capture(capture(), cx));
                p.act(A::Confirm, w, cx);
                assert_eq!(p.doc.size(), [128., 96.]);
                assert!(p.history.dirty());
                assert_eq!(p.doc.flatten()[(0, 0)].0, [150, 27, 77, 255]);
                p.act(A::Close, w, cx);
                p.act(A::Confirm, w, cx)
            })
        })
        .unwrap();
}
