use super::*;
use crate::{launcher, native::Rect};
use async_channel::Sender;
use std::time::Instant;

struct Countdown {
    focus: FocusHandle,
    decision: Sender<bool>,
    seconds: u32,
    area: Rect,
    gif: bool,
}

impl Countdown {
    fn choose(&self, start: bool) {
        let _ = self.decision.try_send(start);
    }

    fn key(&self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" => self.choose(false),
            "enter" if !event.is_held => self.choose(true),
            "tab" if event.keystroke.modifiers.shift => w.focus_prev(cx),
            "tab" => w.focus_next(cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn choice(&self, start: bool, cx: &Context<Self>) -> impl IntoElement {
        let name = if start {
            tr!("Start now", "Начать")
        } else {
            tr!("Cancel", "Отмена")
        };
        row()
            .id(if start { "start" } else { "cancel" })
            .tab_index(0)
            .aria_label(name)
            .cursor_pointer()
            .h(px(32.))
            .px_2()
            .rounded(px(7.))
            .border_1()
            .border_color(transparent_black())
            .text_color(rgb(if start { BG } else { TEXT }))
            .bg(rgb(if start { ORANGE } else { PANEL }))
            .hover(move |d| d.bg(rgb(if start { 0xffa45d } else { HOVER })))
            .active(|d| d.opacity(0.7))
            .focus(|d| d.border_color(rgb(TEXT)))
            .child(name)
            .child(
                div()
                    .text_size(px(11.))
                    .opacity(0.8)
                    .child(if start { "Enter" } else { "Esc" }),
            )
            .on_click(cx.listener(move |s, _, _, _| s.choose(start)))
            .on_key_down(cx.listener(move |s, e: &KeyDownEvent, _, cx| {
                if matches!(e.keystroke.key.as_str(), "space" | "enter") {
                    cx.stop_propagation();
                    if !e.is_held {
                        s.choose(start)
                    }
                }
            }))
    }
}

impl Render for Countdown {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let format = if self.gif { "GIF" } else { "MP4" };
        let Rect { w, h, .. } = self.area;
        row()
            .size_full()
            .gap_2()
            .px_3()
            .bg(rgb(BG))
            .border_1()
            .border_color(rgb(LINE))
            .text_color(rgb(TEXT))
            .font_family("Segoe UI")
            .text_size(px(13.))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|s, e, w, cx| s.key(e, w, cx)))
            .child(
                title(self.seconds.to_string())
                    .w(px(25.))
                    .text_size(px(23.))
                    .text_color(rgb(ORANGE)),
            )
            .child(
                col()
                    .flex_1()
                    .child(
                        div()
                            .truncate()
                            .child(tr!("Recording starts in", "До записи")),
                    )
                    .child(muted(format!("{format} · {w} × {h}"))),
            )
            .child(self.choice(false, cx))
            .child(self.choice(true, cx))
    }
}

fn placement(area: Rect, work: Rect, scale: f32) -> Rect {
    let width = (416. * scale).round() as i32;
    let height = (62. * scale).round() as i32;
    let at = (
        area.x + (area.w - width) / 2,
        area.y + (area.h - height) / 2,
    );
    launcher::popup(work, at, (width, height))
}

fn open(
    cx: &mut App,
    area: Rect,
    gif: bool,
    delay: u32,
    tx: Sender<bool>,
) -> Task<Result<(AnyWindowHandle, Entity<Countdown>)>> {
    let (work, scale) = if cfg!(feature = "visual-tests") {
        (area, 1.)
    } else {
        native::popup_area((area.x + area.w / 2, area.y + area.h / 2))
    };
    let bounds = placement(area, work, scale);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(0.), px(0.)),
            size(px(416.), px(62.)),
        ))),
        kind: WindowKind::PopUp,
        titlebar: None,
        is_resizable: false,
        is_minimizable: false,
        is_movable: false,
        show: false,
        focus: false,
        ..Default::default()
    };
    let opening = gpui_kit::open_window(options, cx, move |w, cx| {
        cx.new(|cx| {
            let focus = cx.focus_handle();
            w.focus(&focus, cx);
            cx.on_release(|s: &mut Countdown, _| s.choose(false))
                .detach();
            Countdown {
                focus,
                decision: tx,
                seconds: delay.div_ceil(1000),
                area,
                gif,
            }
        })
    });
    cx.spawn(async move |cx| {
        let opened = opening.await?;
        let id = opened.0.update(cx, |_, w, _| native::hwnd(w))?;
        native::place_popup(id, bounds, true, false);
        Ok(opened)
    })
}

pub(crate) fn wait(
    cx: &mut App,
    area: Rect,
    gif: bool,
    delay: u32,
    tx: Sender<bool>,
    rx: async_channel::Receiver<bool>,
) -> Task<Result<bool>> {
    let delay = delay.min(60_000);
    let opening = open(cx, area, gif, delay, tx);
    cx.spawn(async move |cx| {
        let (window, view) = opening.await?;
        let weak = view.downgrade();
        drop(view);
        let deadline = Instant::now() + Duration::from_millis(delay.into());
        // Wake once per displayed second, with no background polling while idle.
        let timer = cx.spawn(async move |cx| {
            loop {
                let left = deadline.saturating_duration_since(Instant::now());
                let seconds = left.as_nanos().div_ceil(1_000_000_000) as u32;
                if weak
                    .update(cx, |s, cx| {
                        if seconds == 0 {
                            s.choose(true);
                        } else if seconds != s.seconds {
                            s.seconds = seconds;
                            cx.notify();
                        }
                    })
                    .is_err()
                    || seconds == 0
                {
                    break;
                }
                cx.background_executor()
                    .timer(left - Duration::from_secs(u64::from(seconds - 1)))
                    .await;
            }
        });
        let start = rx.recv().await.unwrap_or(false);
        drop(timer);
        let closed = window.update(cx, |_, w, _| {
            if !cfg!(feature = "visual-tests") {
                native::hide(native::hwnd(w));
            }
            w.remove_window();
        });
        Ok(start && closed.is_ok())
    })
}

#[cfg(feature = "visual-tests")]
pub(crate) async fn exercise(shell: &Entity<Shell>, cx: &mut AsyncApp) {
    let area = Rect {
        x: 0,
        y: 0,
        w: 1920,
        h: 1080,
    };
    let (tx, rx) = async_channel::bounded(1);
    let (window, view) = cx
        .update(|cx| open(cx, area, false, 3000, tx))
        .await
        .unwrap();
    cx.background_executor()
        .timer(Duration::from_millis(80))
        .await;
    window
        .update(cx, |_, w, cx| {
            w.draw(cx).clear(cx);
            w.render_to_image()
                .unwrap()
                .save("target/countdown.png")
                .unwrap();
            view.update(cx, |s, cx| {
                let key = |name| KeyDownEvent {
                    keystroke: Keystroke::parse(name).unwrap(),
                    is_held: false,
                    prefer_character_input: false,
                };
                s.key(&key("escape"), w, cx);
                s.choose(true);
            });
            w.remove_window();
        })
        .unwrap();
    assert_eq!(rx.try_recv(), Ok(false));
    for stop in [
        "ScreenRecorderGIF",
        "StopScreenRecording",
        "AbortScreenRecording",
    ] {
        let (tx, rx) = async_channel::bounded(1);
        shell.update(cx, |s, cx| {
            s.countdown = Some(tx);
            s.capture("StartScreenRecorderGIF", None, cx);
            assert!(rx.is_empty());
            s.capture(stop, None, cx);
            assert_eq!(rx.try_recv(), Ok(false));
            s.countdown = None;
        });
    }
    for action in [Some(false), Some(true), None] {
        let (tx, rx) = async_channel::bounded(1);
        if let Some(start) = action {
            tx.try_send(start).unwrap();
        }
        let start = cx
            .update(|cx| wait(cx, area, true, 50, tx, rx))
            .await
            .unwrap();
        assert_eq!(start, action.unwrap_or(true));
    }
}

#[cfg(test)]
mod tests {
    use super::{Rect, placement};
    #[test]
    fn countdown_clamps_to_the_selected_display() {
        let work = Rect {
            x: -1920,
            y: -1080,
            w: 1920,
            h: 1020,
        };
        let area = Rect {
            x: -80,
            y: -90,
            w: 64,
            h: 26,
        };
        let bounds = placement(area, work, 1.5);
        assert_eq!((bounds.x + bounds.w, bounds.y + bounds.h), (0, -60));
        assert_eq!(bounds.w, 624);
        assert_eq!(placement(work, work, 1.).x, -1168);
    }
}
