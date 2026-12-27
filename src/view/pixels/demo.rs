use super::*;
fn scene(s: &mut Sprite) {
    let mut shape = |tool, a, b, i| {
        s.paint(
            a,
            b,
            Stroke {
                tool,
                color: s.palette[i],
                size: 1,
                solid: true,
                region: s.area(),
                mirror: 0,
            },
        );
    };
    shape(Tool::Rect, (0, 0), (31, 31), 18);
    for (y, c) in [
        (7, 19),
        (11, 21),
        (14, 22),
        (16, 8),
        (18, 9),
        (20, 10),
        (22, 19),
    ] {
        shape(Tool::Rect, (0, y), (31, 31), c)
    }
    for (x, y) in [(3, 6), (8, 2), (12, 9), (16, 4), (27, 2), (30, 9)] {
        shape(Tool::Pen, (x, y), (x, y), 17)
    }
    shape(Tool::Oval, (17, 6), (26, 15), 11);
    for x in 0i32..32 {
        let h = 12 + ((x - 8).abs() * 2 / 3).min((x - 27).abs() + 1);
        shape(Tool::Line, (x, h), (x, 21), 18);
        if x > 8 && x < 18 {
            shape(Tool::Line, (x, h), (x, h + (x - 8) % 4), 22)
        }
        if x <= 9 || x >= 21 {
            let y = (14 + x.min(31 - x)).min(21);
            shape(Tool::Line, (x, y), (x, 22), 0)
        }
    }
    for (y, x, n, c) in [
        (23, 14, 7, 10),
        (24, 17, 6, 9),
        (25, 12, 8, 8),
        (26, 15, 4, 10),
        (27, 17, 5, 8),
        (29, 13, 5, 9),
        (31, 16, 2, 10),
        (24, 1, 7, 18),
        (26, 0, 5, 18),
        (29, 26, 4, 18),
        (24, 24, 7, 18),
    ] {
        shape(Tool::Line, (x, y), (x + n, y), c)
    }
    s.add_layer(false).unwrap();
    for i in 0..5 {
        if i > 0 {
            s.add_frame(true).unwrap()
        }
        let x = 2 + i * 2;
        s.paint(
            (x, 8),
            (x + 3, 7),
            Stroke {
                tool: Tool::Line,
                color: s.palette[11],
                size: 1,
                solid: false,
                region: s.area(),
                mirror: 0,
            },
        );
    }
}
pub(crate) async fn exercise(cx: &mut AsyncApp) {
    let (window, view) = cx.update(open).await.unwrap();
    window
        .update(cx, |_, w, _| w.resize(window_size()))
        .unwrap();
    cx.background_executor()
        .timer(Duration::from_millis(100))
        .await;
    for name in ["pixels-empty", "pixels", "pixels-select", "pixels-exit"] {
        window
            .update(cx, |_, w, cx| {
                view.update(cx, |p, cx| {
                    match name {
                        "pixels" => {
                            let pos = p.viewport.get().center();
                            p.begin(
                                &MouseDownEvent {
                                    button: MouseButton::Left,
                                    position: pos,
                                    modifiers: Default::default(),
                                    click_count: 1,
                                    first_mouse: false,
                                },
                                w,
                                cx,
                            );
                            p.draw((20, 20), cx);
                            p.end(cx);
                            assert!(p.dirty);
                            assert_eq!(p.doc.composite(0, true)[(20, 20)], p.color);
                            p.act(A::Undo, w, cx);
                            assert_eq!(p.doc.composite(0, true)[(20, 20)][3], 0);
                            p.act(A::Redo, w, cx);
                            assert_eq!(p.doc.composite(0, true)[(20, 20)], p.color);
                            p.act(A::Undo, w, cx);
                            assert!(!p.dirty);
                            p.history.push(p.doc.clone());
                            p.dirty = true;
                            scene(&mut p.doc);
                            p.act(A::Grid, w, cx);
                            p.act(A::Frame(2), w, cx);
                        }
                        "pixels-select" => {
                            p.act(A::Use(Tool::Move), w, cx);
                            p.selection = Some(Area::between((2, 6), (10, 9)));
                            p.act(A::Copy, w, cx);
                            p.act(A::Cut, w, cx);
                            p.act(A::Paste, w, cx);
                            p.act(A::Onion, w, cx);
                            p.act(A::Zoom(true), w, cx);
                            p.doc.layers[1].name =
                                "Long layer name · Очень длинное название слоя без сокращений"
                                    .into();
                        }
                        "pixels-exit" => {
                            assert!(!p.close(cx));
                            assert_eq!(p.ask, Some(A::Close))
                        }
                        _ => {}
                    }
                    cx.notify();
                });
                w.draw(cx).clear(cx);
                w.render_to_image()
                    .unwrap()
                    .save(format!("target/{name}.png"))
                    .unwrap();
            })
            .unwrap();
    }
    window
        .update(cx, |_, w, cx| {
            view.update(cx, |p, cx| {
                p.act(A::Cancel, w, cx);
                assert!(p.dirty);
                assert!(p.ask.is_none());
                p.act(A::Play, w, cx);
                assert!(p.playing.is_some());
            })
        })
        .unwrap();
    cx.background_executor()
        .timer(Duration::from_millis(130))
        .await;
    window
        .update(cx, |_, w, cx| {
            view.update(cx, |p, cx| {
                p.act(A::Play, w, cx);
                assert!(p.playing.is_none());
                p.act(A::Close, w, cx);
                p.act(A::Confirm, w, cx)
            })
        })
        .unwrap();
}
