use crate::native::{self, Rect};
use gpui_kit::{prelude::*, *};

struct Selection {
    start: Option<(i32, i32)>,
    end: (i32, i32),
    focus: FocusHandle,
    done: async_channel::Sender<Rect>,
}
pub fn select(cx: &mut App) -> Task<Option<Rect>> {
    let (done, rx) = async_channel::bounded(1);
    let bounds = native::desktop();
    let task = cx.open_window(
        WindowOptions {
            kind: WindowKind::PopUp,
            titlebar: None,
            is_resizable: false,
            is_minimizable: false,
            is_movable: false,
            window_background: WindowBackgroundAppearance::Transparent,
            ..Default::default()
        },
        move |window, cx| {
            native::overlay(native::hwnd(window), bounds);
            cx.new(|cx| {
                let focus = cx.focus_handle();
                window.focus(&focus, cx);
                Selection {
                    start: None,
                    end: (0, 0),
                    focus,
                    done,
                }
            })
        },
    );
    cx.spawn(async move |_| {
        task.await.ok()?;
        rx.recv().await.ok()
    })
}
impl Render for Selection {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let d = native::desktop();
        let scale = window.scale_factor();
        let mut layer = div()
            .size_full()
            .relative()
            .track_focus(&self.focus)
            .cursor(CursorStyle::Crosshair)
            .bg(rgba(0x00000003))
            .on_key_down(cx.listener(|_, ev: &KeyDownEvent, w, _| {
                if ev.keystroke.key == "escape" {
                    w.remove_window()
                }
            }))
            .on_mouse_down(MouseButton::Right, |_, w, _| w.remove_window())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, _, _, cx| {
                    s.end = native::cursor();
                    s.start = Some(s.end);
                    cx.notify()
                }),
            )
            .on_mouse_move(cx.listener(|s, _, _, cx| {
                if s.start.is_some() {
                    s.end = native::cursor();
                    cx.notify()
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|s, _, w, _| {
                    if let Some(a) = s.start {
                        let r = Rect::from_points(a, native::cursor());
                        if r.w > 1 && r.h > 1 {
                            let _ = s.done.try_send(r);
                        }
                    }
                    w.remove_window();
                }),
            );
        let label = div()
            .absolute()
            .rounded_md()
            .px_3()
            .py_1()
            .bg(rgb(0x17181c))
            .text_color(rgb(0xffffff))
            .text_size(px(13.));
        if let Some(a) = self.start {
            let r = Rect::from_points(a, self.end);
            let x = (r.x - d.x) as f32 / scale;
            let y = (r.y - d.y) as f32 / scale;
            let w = r.w as f32 / scale;
            let h = r.h as f32 / scale;
            let right = d.w as f32 / scale;
            let bottom = d.h as f32 / scale;
            for (l, t, width, height) in [
                (0., 0., right, y),
                (0., y, x, h),
                (x + w, y, right - x - w, h),
                (0., y + h, right, bottom - y - h),
            ] {
                layer = layer.child(
                    div()
                        .absolute()
                        .left(px(l))
                        .top(px(t))
                        .w(px(width.max(0.)))
                        .h(px(height.max(0.)))
                        .bg(rgba(0x080a1066)),
                );
            }
            layer = layer
                .child(
                    div()
                        .absolute()
                        .left(px(x))
                        .top(px(y))
                        .w(px(w))
                        .h(px(h))
                        .border_1()
                        .border_color(rgb(0xff8419)),
                )
                .child(
                    label
                        .left(px(x.min(right - 130.).max(0.)))
                        .top(px((y - 32.).max(0.)))
                        .child(format!("{} × {}", r.w, r.h)),
                );
        } else {
            let m = native::monitor();
            layer = layer.child(div().size_full().bg(rgba(0x080a1033))).child(
                label
                    .left(px((m.x - d.x + m.w / 2) as f32 / scale - 140.))
                    .top(px((m.y - d.y) as f32 / scale + 32.))
                    .child("Выделите область   ·   Esc для отмены"),
            );
        }
        layer
    }
}
