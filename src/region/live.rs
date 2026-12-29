use super::*;
use crate::{Shell, config::Config, post, workflow::Output};
use std::time::Duration;

const MIN: i32 = 5;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Action {
    Capture,
    Edit,
    Copy,
    Pin,
    Gif,
    Video,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Capture,
    DuringRecording,
    Reframe(Rect),
}
impl Mode {
    fn allows(self, action: Action) -> bool {
        match self {
            Self::Reframe(_) => action == Action::Capture,
            Self::DuringRecording => !matches!(action, Action::Gif | Action::Video),
            Self::Capture => true,
        }
    }
}
#[derive(Clone, Copy)]
enum Gesture {
    Draw(Pt),
    Move(Pt, Rect),
    Resize(Pt),
}
struct Frame {
    screen: Rect,
    cursor: Pt,
    selected: Option<Rect>,
    drag: Option<Gesture>,
    held: bool,
}
impl Frame {
    fn for_mode(screen: Rect, cursor: Pt, mode: Mode) -> Self {
        let mut frame = Self::new(screen, cursor);
        if let Mode::Reframe(r) = mode
            && r.x >= screen.x
            && r.y >= screen.y
            && r.x.saturating_add(r.w) <= screen.x + screen.w
            && r.y.saturating_add(r.h) <= screen.y + screen.h
            && r.w >= MIN
            && r.h >= MIN
        {
            frame.selected = Some(r);
            frame.held = true;
        }
        frame
    }
    fn new(screen: Rect, cursor: Pt) -> Self {
        Self {
            screen,
            cursor,
            selected: None,
            drag: None,
            held: false,
        }
    }
    fn bound(&self, (x, y): Pt) -> Pt {
        let r = self.screen;
        (x.clamp(r.x, r.x + r.w - 1), y.clamp(r.y, r.y + r.h - 1))
    }
    fn endpoint(&self, (x, y): Pt) -> Pt {
        let d = self.screen;
        // Map either end of a drag to the exclusive frame edge.
        (
            x + i32::from(x == d.x + d.w - 1),
            y + i32::from(y == d.y + d.h - 1),
        )
    }
    fn start(&mut self, p: Pt, hold: bool, grip: i32) {
        let (x, y) = self.bound(p);
        self.cursor = (x, y);
        self.held |= hold;
        if let Some(r) = self.selected {
            let right = r.x + r.w;
            let bottom = r.y + r.h;
            let corner = |v: i32, lo: i32, hi: i32| {
                if (v - lo).abs() <= grip {
                    Some(hi)
                } else if (v - hi).abs() <= grip {
                    Some(lo)
                } else {
                    None
                }
            };
            if let (Some(a), Some(b)) = (corner(x, r.x, right), corner(y, r.y, bottom)) {
                self.drag = Some(Gesture::Resize((a, b)));
                self.held = true;
                return;
            }
            if (r.x..right).contains(&x) && (r.y..bottom).contains(&y) {
                self.drag = Some(Gesture::Move((x, y), r));
                self.held = true;
                return;
            }
        }
        self.drag = Some(Gesture::Draw(self.endpoint((x, y))));
        self.selected = None;
    }
    fn motion(&mut self, p: Pt) {
        let p = self.bound(p);
        self.cursor = p;
        let Some(gesture) = self.drag else { return };
        let d = self.screen;
        self.selected = Some(match gesture {
            Gesture::Draw(start) | Gesture::Resize(start) => {
                Rect::from_points(start, self.endpoint(p))
            }
            Gesture::Move(start, r) => Self::move_by(d, r, (p.0 - start.0, p.1 - start.1)),
        });
    }
    fn move_by(d: Rect, r: Rect, (dx, dy): Pt) -> Rect {
        Rect {
            x: (r.x + dx).clamp(d.x, d.x + d.w - r.w),
            y: (r.y + dy).clamp(d.y, d.y + d.h - r.h),
            ..r
        }
    }
    fn valid(&self) -> Option<Rect> {
        self.selected.filter(|r| r.w >= MIN && r.h >= MIN)
    }
    fn release(&mut self, p: Pt, hold: bool) -> bool {
        if self.drag.is_none() {
            return false;
        }
        self.motion(p);
        self.drag = None;
        self.selected = self.valid();
        self.held = self.selected.is_some() && (hold || self.held);
        self.selected.is_some() && !self.held
    }
    fn nudge(&mut self, delta: Pt, resize: bool) {
        if let Some(mut r) = self.valid() {
            let d = self.screen;
            if resize {
                r.w = (r.w + delta.0).clamp(MIN, d.x + d.w - r.x);
                r.h = (r.h + delta.1).clamp(MIN, d.y + d.h - r.y);
            } else {
                r = Self::move_by(d, r, delta)
            }
            self.selected = Some(r);
            self.drag = None;
            self.held = true;
        }
    }
}
struct Live {
    frame: Frame,
    guides: Guides,
    monitor: Rect,
    focus: FocusHandle,
    result: async_channel::Sender<(Rect, Action)>,
    mode: Mode,
}
impl Live {
    fn finish(&mut self, action: Action, w: &mut Window) {
        if !self.mode.allows(action) {
            return;
        }
        if let Some(r) = self.frame.valid() {
            if !cfg!(feature = "visual-tests") {
                native::hide(native::hwnd(w));
            }
            let _ = self.result.try_send((r, action));
            w.remove_window()
        }
    }
    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let step = if e.keystroke.modifiers.shift { 10 } else { 1 };
        let resize = e.keystroke.modifiers.control;
        match e.keystroke.key.as_str() {
            "escape" => w.remove_window(),
            "enter" => self.finish(Action::Capture, w),
            "e" => self.finish(Action::Edit, w),
            "p" => self.finish(Action::Pin, w),
            "c" => self.finish(Action::Copy, w),
            "g" => self.finish(Action::Gif, w),
            "v" => self.finish(Action::Video, w),
            "f4" => self.guides.crosshair = Some(!self.guides.lines()),
            "left" => self.frame.nudge((-step, 0), resize),
            "right" => self.frame.nudge((step, 0), resize),
            "up" => self.frame.nudge((0, -step), resize),
            "down" => self.frame.nudge((0, step), resize),
            _ => return,
        }
        cx.notify()
    }
    fn cancel_or_reset(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.frame.selected.is_none() && self.frame.drag.is_none() {
            w.remove_window()
        } else {
            self.frame = Frame::new(self.frame.screen, self.frame.cursor);
            cx.notify()
        }
    }
}
impl Render for Live {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let scale = w.scale_factor();
        let unit = |v: i32| px(v as f32 / scale);
        let d = self.frame.screen;
        let mut root = div()
            .relative()
            .size_full()
            .overflow_hidden()
            .track_focus(&self.focus)
            .cursor(CursorStyle::Crosshair)
            .font_family("Segoe UI")
            .text_size(px(13.))
            .text_color(rgb(0xf5f6f7))
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                    s.frame
                        .start(native::cursor(), e.modifiers.shift, (7. * scale) as i32);
                    cx.notify()
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|s, _, w, cx| s.cancel_or_reset(w, cx)),
            )
            .on_mouse_move(cx.listener(|s, _: &MouseMoveEvent, _, cx| {
                let p = native::cursor();
                if p != s.frame.cursor {
                    let before = s.monitor;
                    let above = s.frame.cursor.1 < before.y + before.h / 2;
                    s.frame.motion(p);
                    if !s.guides.monitor_only.unwrap_or(false)
                        && (!(before.x..before.x + before.w).contains(&p.0)
                            || !(before.y..before.y + before.h).contains(&p.1))
                    {
                        s.monitor = native::monitor()
                    }
                    if s.frame.drag.is_some()
                        || s.guides.lines()
                        || s.monitor != before
                        || above != (p.1 < before.y + before.h / 2)
                    {
                        cx.notify()
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|s, e: &MouseUpEvent, w, cx| {
                    let hold = e.modifiers.shift || matches!(s.mode, Mode::Reframe(_));
                    if s.frame.release(native::cursor(), hold) {
                        s.finish(Action::Capture, w)
                    } else {
                        cx.notify()
                    }
                }),
            );
        let f = &self.frame;
        let pos = |x: i32, y: i32| div().absolute().left(unit(x - d.x)).top(unit(y - d.y));
        if self.guides.lines() {
            root = root
                .child(
                    pos(f.cursor.0, d.y)
                        .w(unit(1))
                        .h_full()
                        .bg(rgba(0xff9437bd)),
                )
                .child(
                    pos(d.x, f.cursor.1)
                        .h(unit(1))
                        .w_full()
                        .bg(rgba(0xff9437bd)),
                )
        }
        if let Some(r) = f.valid() {
            let dim = rgba(0x10131800 | (self.guides.dim_percent() as u32 * 255 / 100));
            for (x, y, width, height) in [
                (d.x, d.y, d.w, r.y - d.y),
                (d.x, r.y + r.h, d.w, d.y + d.h - r.y - r.h),
                (d.x, r.y, r.x - d.x, r.h),
                (r.x + r.w, r.y, d.x + d.w - r.x - r.w, r.h),
            ] {
                if width > 0 && height > 0 {
                    root = root.child(pos(x, y).w(unit(width)).h(unit(height)).bg(dim))
                }
            }
            root = root.child(
                pos(r.x, r.y)
                    .w(unit(r.w))
                    .h(unit(r.h))
                    .border_1()
                    .border_color(rgb(0xff862e)),
            );
            if f.held {
                for x in [r.x, r.x + r.w] {
                    for y in [r.y, r.y + r.h] {
                        root = root.child(
                            pos(x, y)
                                .ml(px(-4.))
                                .mt(px(-4.))
                                .size(px(9.))
                                .rounded_sm()
                                .bg(rgb(0xff872d))
                                .border_1()
                                .border_color(rgb(0x15161a)),
                        )
                    }
                }
            }
            let left = unit(r.x - d.x).min((unit(d.w) - px(218.)).max(px(0.)));
            let top = if unit(r.y - d.y) > px(40.) {
                unit(r.y - d.y) - px(36.)
            } else {
                unit(r.y - d.y) + px(6.)
            };
            root = root.child(
                strip()
                    .absolute()
                    .left(left)
                    .top(top)
                    .px_2()
                    .child(format!("{} × {} px   ·   {}, {}", r.w, r.h, r.x, r.y)),
            );
        } else if self.guides.dim_all.unwrap_or(false) {
            root = root.child(div().absolute().size_full().bg(rgba(
                0x10131800 | (self.guides.dim_percent() as u32 * 255 / 100),
            )))
        }
        let m = self.monitor;
        let reframe = matches!(self.mode, Mode::Reframe(_));
        let mut hint = if reframe {
            if unit(m.w) < px(580.) {
                tr!("Enter  Resume", "Enter  Продолжить")
            } else {
                tr!(
                    "Move or resize   ·   Enter  Resume",
                    "Сдвигайте рамку или её углы   ·   Enter  Продолжить"
                )
            }
            .to_owned()
        } else if f.held {
            tr!(
                "Enter  Capture    E  Edit    C  Copy    P  Pin",
                "Enter  Снять    E  Редактор    C  Копия    P  Закрепить"
            )
            .to_owned()
        } else {
            tr!(
                "Drag to capture   ·   Hold Shift to adjust",
                "Выделите область   ·   Shift для настройки рамки"
            )
            .to_owned()
        };
        if f.held && self.mode == Mode::Capture {
            hint.push_str("    G  GIF    V  MP4")
        }
        let bottom = f.cursor.1 < m.y + m.h / 2;
        let bar = div()
            .absolute()
            .left(unit(m.x - d.x))
            .w(unit(m.w))
            .flex()
            .justify_center()
            .px_2()
            .top(if bottom {
                (unit(m.y + m.h - d.y) - px(61.)).max(px(0.))
            } else {
                unit(m.y - d.y) + px(14.)
            });
        root.child(
            bar.child(
                strip()
                    .gap_3()
                    .px_3()
                    .py_2()
                    .child(
                        div()
                            .text_color(rgb(0xff913f))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(if reframe {
                                tr!("Paused", "Пауза")
                            } else {
                                tr!("Live", "Без паузы")
                            }),
                    )
                    .child(hint)
                    .child(div().text_color(rgb(0xb6bac4)).child("Esc")),
            ),
        )
    }
}

fn open(
    cx: &mut App,
    screen: Rect,
    monitor: Rect,
    cursor: Pt,
    guides: Guides,
    mode: Mode,
    result: async_channel::Sender<(Rect, Action)>,
) -> Task<anyhow::Result<(AnyWindowHandle, Entity<Live>)>> {
    transparent_window(popup(), cx, move |w, cx| {
        if !cfg!(feature = "visual-tests") {
            native::overlay(native::hwnd(w), screen)
        }
        cx.new(|cx| {
            let focus = cx.focus_handle();
            w.focus(&focus, cx);
            if !cfg!(feature = "visual-tests") {
                cx.observe_window_activation(w, |_, w, _| {
                    if !w.is_window_active() {
                        w.remove_window()
                    }
                })
                .detach()
            }
            Live {
                frame: Frame::for_mode(screen, cursor, mode),
                guides,
                monitor,
                focus,
                result,
                mode,
            }
        })
    })
}

fn select(
    cx: &mut App,
    guides: Guides,
    mode: Mode,
) -> Task<anyhow::Result<Option<(Rect, Action)>>> {
    let monitor = native::monitor();
    let screen = if guides.monitor_only.unwrap_or(false) {
        monitor
    } else {
        native::desktop()
    };
    let (tx, rx) = async_channel::bounded(1);
    let window = open(cx, screen, monitor, native::cursor(), guides, mode, tx);
    cx.spawn(async move |_| {
        let (_, view) = window.await?;
        drop(view);
        Ok(rx.recv().await.ok())
    })
}
fn prepare_plan(plan: &mut Arc<Config>, action: Action) {
    if action == Action::Capture {
        return;
    }
    let cfg = Arc::make_mut(plan);
    cfg.auto = false;
    cfg.review = action == Action::Edit;
    cfg.effects &= cfg.review;
    cfg.output = match action {
        Action::Copy => Output::Copy,
        Action::Pin => Output::Pin,
        _ => Output::Save,
    }
}
impl Shell {
    pub(crate) fn reframe_recording(&mut self, cx: &mut crate::Cx) {
        let Some(rec) = self.recording.as_mut() else {
            return;
        };
        if !rec.paused || rec.pending || rec.confirm {
            return;
        }
        if self.busy {
            return self.message(
                tr!(
                    "Recording paused · finish the current task first",
                    "Запись на паузе · сначала завершите текущую задачу"
                ),
                cx,
            );
        }
        self.busy = true;
        // Keep global resume and save shortcuts from racing the overlay.
        rec.pending = true;
        let restore = native::hide(self.window);
        let selection = select(cx, rec.guides, Mode::Reframe(rec.area));
        cx.spawn(async move |weak, cx| {
            let result = selection.await;
            let _ = weak.update(cx, |s, cx| {
                s.busy = false;
                let Some(rec) = s.recording.as_mut() else {
                    return;
                };
                rec.pending = false;
                if let Ok(Some((next, Action::Capture))) = result {
                    if let Err(error) = next.validate() {
                        native::show(s.window);
                        return s.fail(error, cx);
                    }
                    if restore {
                        native::minimize(s.window);
                    }
                    return s.dispatch_recording(crate::recording::Action::Resume(next), cx);
                }
                if restore || result.is_err() {
                    native::show(s.window);
                }
                match result {
                    Err(error) => s.fail(error, cx),
                    _ => s.message(tr!("Recording paused", "Запись приостановлена"), cx),
                }
            });
        })
        .detach();
    }
    pub(crate) fn live_capture(&mut self, mut plan: Arc<Config>, cx: &mut crate::Cx) {
        let id = self.window;
        let restore = native::hide(id);
        self.busy = true;
        let mode = if self.recording.is_some() {
            Mode::DuringRecording
        } else {
            Mode::Capture
        };
        let selection = select(cx, plan.guides, mode);
        cx.spawn(async move |weak, cx| {
            let selected = selection.await;
            let _ = weak.update(cx, move |s, cx| {
                s.busy = false;
                let (rect, action) = match selected {
                    Ok(Some(choice)) => choice,
                    other => {
                        if restore {
                            native::show(id)
                        }
                        match other {
                            Err(e) => s.fail(e, cx),
                            _ => s.message(tr!("Selection cancelled", "Выделение отменено"), cx),
                        }
                        return;
                    }
                };
                let last = Remembered::live(rect);
                prepare_plan(&mut plan, action);
                if matches!(action, Action::Video | Action::Gif) {
                    if restore {
                        native::minimize(id)
                    }
                    return s.begin_recording(last, plan, action == Action::Gif, restore, cx);
                }
                let cfg = plan.clone();
                s.run(
                    tr!(
                        "Live capture · Esc to cancel",
                        "Снимок области · Esc для отмены"
                    ),
                    cx,
                    move || {
                        let result = (|| {
                            // Wait until Windows has removed the transparent selection surface.
                            std::thread::sleep(Duration::from_millis(50));
                            let deadline = std::time::Instant::now()
                                + Duration::from_millis(cfg.delay.millis().into());
                            loop {
                                let remaining =
                                    deadline.saturating_duration_since(std::time::Instant::now());
                                if remaining.is_zero() {
                                    break;
                                }
                                if native::escape() {
                                    return Ok(None);
                                }
                                std::thread::sleep(remaining.min(Duration::from_millis(50)));
                            }
                            rect.validate()?;
                            let image = native::grab(rect, cfg.cursor)?;
                            post::finish_frame(image, &cfg).map(Some)
                        })();
                        if restore {
                            native::show(id)
                        }
                        result
                    },
                    move |s, result, cx| {
                        if let Some(frame) = result {
                            if !matches!(frame, post::FrameResult::Review(_)) {
                                s.last = Some(last);
                            }
                            s.finish_frame_at(frame, plan, Some(rect), cx)
                        } else {
                            s.message(tr!("Capture cancelled", "Снимок отменён"), cx)
                        }
                    },
                )
            });
        })
        .detach()
    }
}

#[cfg(feature = "visual-tests")]
pub(crate) fn preview(cx: &mut App) -> Task<anyhow::Result<()>> {
    let d = Rect {
        x: 0,
        y: 0,
        w: 824,
        h: 568,
    };
    let (tx, rx) = async_channel::bounded(1);
    let window = open(cx, d, d, (110, 100), Guides::default(), Mode::Capture, tx);
    cx.spawn(async move |cx| {
        let (handle, view) = window.await?;
        handle.update(cx, |_, w, _| w.resize(size(px(824.), px(568.))))?;
        cx.background_executor()
            .timer(Duration::from_millis(140))
            .await;
        handle.update(cx, |_, w, cx| {
            view.update(cx, |s, cx| {
                s.frame.start((125, 143), true, 7);
                assert!(!s.frame.release((630, 402), true));
                s.frame.nudge((1, 0), false);
                s.frame.nudge((1, 0), true);
                cx.notify()
            });
            w.draw(cx).clear(cx);
            let img = w.render_to_image().unwrap();
            img.save("target/live.png").unwrap();
            assert_eq!(
                img.get_pixel(350, 230)[3],
                0,
                "live desktop must show through"
            );
            let alpha = img.get_pixel(5, 5)[3];
            assert!((80..125).contains(&alpha), "dim outside, alpha={alpha}");
            view.update(cx, |s, cx| {
                s.mode = Mode::Reframe(s.frame.valid().unwrap());
                s.finish(Action::Copy, w);
                s.finish(Action::Video, w);
                assert!(rx.is_empty());
                cx.notify();
            });
            w.draw(cx).clear(cx);
            w.render_to_image()
                .unwrap()
                .save("target/reframe.png")
                .unwrap();
            view.update(cx, |s, _| s.mode = Mode::Capture);
            view.update(cx, |s, _| s.finish(Action::Edit, w));
        })?;
        assert_eq!(
            rx.recv().await.unwrap(),
            (
                Rect {
                    x: 126,
                    y: 143,
                    w: 506,
                    h: 259
                },
                Action::Edit
            )
        );
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::{Action, Arc, Config, Frame, Mode, Rect, Remembered, prepare_plan};
    const D: Rect = Rect {
        x: -1920,
        y: -300,
        w: 3840,
        h: 1380,
    };
    #[test]
    fn reframe_requires_confirmation_and_preserves_monitor_bounds() {
        let area = Rect {
            x: -400,
            y: -200,
            w: 800,
            h: 600,
        };
        let mode = Mode::Reframe(area);
        assert!(mode.allows(Action::Capture));
        for action in [
            Action::Edit,
            Action::Copy,
            Action::Pin,
            Action::Video,
            Action::Gif,
        ] {
            assert!(!mode.allows(action));
        }
        let mut frame = Frame::for_mode(D, (50, 50), mode);
        assert_eq!(frame.valid(), Some(area));
        frame.start((0, 0), false, 6);
        assert!(!frame.release((-1000, -100), true));
        assert_eq!(
            frame.valid(),
            Some(Rect {
                x: -1400,
                y: -300,
                ..area
            })
        );
        frame.start((-600, 300), false, 6);
        assert!(!frame.release((-700, 200), true));
        assert_eq!(
            frame.valid(),
            Some(Rect {
                x: -1400,
                y: -300,
                w: 700,
                h: 500
            })
        );
        let single = Rect {
            x: 0,
            y: 0,
            w: 1920,
            h: 1080,
        };
        let mut fresh = Frame::for_mode(single, (10, 10), mode);
        assert_eq!(fresh.valid(), None);
        fresh.start((10, 20), false, 6);
        assert!(!fresh.release((300, 400), true));
        assert!(fresh.held);
    }
    #[test]
    fn release_without_freezing_and_hold_to_adjust() {
        let mut f = Frame::new(D, (0, 0));
        f.start((500, 900), false, 6);
        assert!(f.release((-120, -250), false));
        assert_eq!(
            f.valid(),
            Some(Rect {
                x: -120,
                y: -250,
                w: 620,
                h: 1150
            })
        );
        f.start((0, 0), false, 6);
        assert!(!f.release((3000, 2000), false));
        assert_eq!(
            f.valid(),
            Some(Rect {
                x: 1300,
                y: -70,
                w: 620,
                h: 1150
            })
        );
        f.start((1300, -70), false, 6);
        assert!(!f.release((-3000, -3000), false));
        assert_eq!(f.valid(), Some(D));
        f.nudge((-10, 0), true);
        f.nudge((20, 0), false);
        assert_eq!(
            f.valid(),
            Some(Rect {
                x: -1910,
                w: 3830,
                ..D
            })
        );
    }
    #[test]
    fn drawing_from_any_screen_corner_includes_the_outer_pixels() {
        for (start, end) in [
            ((-1920, -300), (1919, 1079)),
            ((1919, 1079), (-1920, -300)),
            ((1919, -300), (-1920, 1079)),
            ((-1920, 1079), (1919, -300)),
        ] {
            for hold in [false, true] {
                let mut frame = Frame::new(D, start);
                frame.start(start, false, 7);
                assert_eq!(frame.release(end, hold), !hold);
                assert_eq!(frame.valid(), Some(D));
                assert_eq!(frame.cursor, end);
            }
        }
    }

    #[test]
    fn last_pixel_is_selectable_and_tiny_drags_are_rejected() {
        let mut f = Frame::new(D, (0, 0));
        f.start((0, 0), false, 7);
        assert!(!f.release((4, 4), false));
        assert!(f.valid().is_none());
        f.start((-1920, -300), false, 7);
        assert!(!f.release((1919, 1079), true));
        assert_eq!(f.valid(), Some(D));
        assert!(f.held);
    }
    #[test]
    fn explicit_local_actions_never_inherit_auto_upload() {
        let original = Arc::new(Config {
            auto: true,
            review: true,
            effects: true,
            ..Default::default()
        });
        for action in [
            Action::Copy,
            Action::Pin,
            Action::Edit,
            Action::Gif,
            Action::Video,
        ] {
            let mut plan = original.clone();
            prepare_plan(&mut plan, action);
            assert!(!plan.auto);
            assert_eq!(plan.review, action == Action::Edit);
            assert_eq!(plan.effects, action == Action::Edit);
        }
        assert!(original.auto);
        let last = Remembered::live(D);
        assert!(last.review_input(false, 0).is_none());
    }
}
