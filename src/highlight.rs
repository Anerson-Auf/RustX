use crate::{Cx, Shell, native, region};
use gpui_kit::{prelude::*, *};
use serde_json::Value;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Options {
    pub ripple: bool,
    pub enabled: [bool; 3],
    pub colors: [u32; 3],
    pub cross: [bool; 3],
    pub always: u32,
    pub radius: u16,
    pub delay: u16,
    pub fade: u16,
    pub size: u16,
    pub intensity: u16,
    pub duration: u16,
    pub follow: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            ripple: true,
            enabled: [true; 3],
            colors: [0x36a9e1a6, 0x59b86aa6, 0xf2c14ea6],
            cross: [false; 3],
            always: 0,
            radius: 20,
            delay: 500,
            fade: 250,
            size: 60,
            intensity: 70,
            duration: 500,
            follow: true,
        }
    }
}
impl Options {
    pub fn from_sharex(v: &Value) -> Option<Self> {
        v.as_object()?;
        let mut o = Self::default();
        let number = |k: &str, fallback: u16, min, max| {
            v[k].as_i64().unwrap_or(fallback as i64).clamp(min, max) as u16
        };
        let color = |key: &str, fallback| {
            crate::effects::color(&v[key])
                .map(u32::from_be_bytes)
                .unwrap_or(fallback)
        };
        o.ripple = v["Mode"] != "Circle" && v["Mode"] != 0;
        for (i, button) in ["Primary", "Secondary", "Middle"].iter().enumerate() {
            o.enabled[i] = v[format!("Highlight{button}Clicks")]
                .as_bool()
                .unwrap_or(true);
            o.colors[i] = color(&format!("{button}Color"), o.colors[i]);
            o.cross[i] = v[format!("Show{button}ReleaseCrosshairs")] == true;
        }
        o.always = color("AlwaysColor", 0);
        o.radius = number("Radius", 20, 5, 500);
        o.delay = number("FadeDelay", 500, 0, 10000);
        o.fade = number("FadeDuration", 250, 0, 10000);
        o.size = number("RippleSize", 60, 10, 300);
        o.intensity = (v["RippleIntensity"]
            .as_f64()
            .unwrap_or(0.7)
            .clamp(0.15, 1.35)
            * 100.)
            .round() as u16;
        o.duration = number("RippleDuration", 500, 60, 2000);
        o.follow = v["FollowCursorWhileHeld"] != false;
        Some(o)
    }
    fn side(&self) -> i32 {
        let radius = if self.ripple {
            self.size.min(300)
        } else {
            self.radius.min(500)
        };
        i32::from(if self.always as u8 != 0 {
            radius.max(self.radius.min(500))
        } else {
            radius
        }) * 2
            + 16
    }
}

type PointPx = (i32, i32);
#[derive(Clone, Copy, Debug)]
struct Pulse {
    at: PointPx,
    start: Instant,
    released: Option<Instant>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Mark {
    at: PointPx,
    color: u32,
    radius: f32,
    ring: bool,
    cross: bool,
}
#[derive(Default, Clone, Copy, PartialEq)]
struct Frame {
    center: Option<PointPx>,
    marks: [Option<Mark>; 4],
}

#[derive(Default)]
struct Clicks([Option<Pulse>; 3]);
impl Clicks {
    fn sample(&mut self, o: Options, at: PointPx, down: [bool; 3], now: Instant) -> Frame {
        let mut frame = Frame::default();
        if o.always as u8 != 0 {
            frame.marks[0] = Some(Mark {
                at,
                color: o.always,
                radius: f32::from(o.radius.min(500)),
                ring: false,
                cross: false,
            });
            frame.center = Some(at);
        }
        let mut latest = None;
        for (i, slot) in self.0.iter_mut().enumerate() {
            if !o.enabled[i] {
                continue;
            }
            if down[i] && slot.is_none_or(|p| p.released.is_some()) {
                *slot = Some(Pulse {
                    at,
                    start: now,
                    released: None,
                })
            }
            let Some(p) = slot.as_mut() else { continue };
            if p.released.is_none() {
                if o.follow {
                    p.at = at;
                }
                if !down[i] {
                    p.released = Some(now);
                }
            }
            let elapsed = |t| now.duration_since(t).as_secs_f32() * 1000.;
            let (radius, alpha) = if o.ripple {
                let t = elapsed(p.released.unwrap_or(p.start)) / f32::from(o.duration.max(1));
                let f = if p.released.is_some() {
                    t.min(1.)
                } else {
                    t.min(0.28)
                };
                (
                    f32::from(o.size.min(300)) * (0.16 + 0.84 * f),
                    (1. - f) * f32::from(o.intensity) / 70.,
                )
            } else {
                let f = p.released.map_or(0., |t| {
                    (elapsed(t) - f32::from(o.delay)).max(0.) / f32::from(o.fade.max(1))
                });
                (f32::from(o.radius.min(500)), 1. - f)
            };
            if alpha <= 0. {
                *slot = None;
                continue;
            }
            let color = o.colors[i];
            let color = (color & 0xffffff00) | ((color as u8 as f32 * alpha).round() as u8 as u32);
            frame.marks[i + 1] = Some(Mark {
                at: p.at,
                color,
                radius,
                ring: o.ripple,
                cross: o.cross[i] && p.released.is_some(),
            });
            if latest.is_none_or(|t| p.start >= t) {
                latest = Some(p.start);
                frame.center = Some(p.at);
            }
        }
        frame
    }
}

struct Overlay(Frame);
impl Render for Overlay {
    fn render(&mut self, w: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let mut layer = div().relative().size_full().overflow_hidden();
        let Some(center) = self.0.center else {
            return layer;
        };
        let scale = w.scale_factor();
        let viewport = w.viewport_size();
        for m in self.0.marks.iter().flatten() {
            let x = viewport.width / 2. + px((m.at.0 - center.0) as f32 / scale);
            let y = viewport.height / 2. + px((m.at.1 - center.1) as f32 / scale);
            let r = px(m.radius / scale);
            let c = rgba(m.color);
            let spot = div()
                .absolute()
                .left(x - r)
                .top(y - r)
                .size(r * 2.)
                .rounded_full();
            layer = layer.child(if m.ring {
                spot.border_2().border_color(c)
            } else {
                spot.bg(c)
            });
            if m.cross {
                layer = layer
                    .child(
                        div()
                            .absolute()
                            .left(x - px(6.))
                            .top(y - px(1.))
                            .w(px(12.))
                            .h(px(2.))
                            .bg(c),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(x - px(1.))
                            .top(y - px(6.))
                            .h(px(12.))
                            .w(px(2.))
                            .bg(c),
                    );
            }
        }
        layer
    }
}
fn open(o: Options, cx: &mut App) -> Task<anyhow::Result<(AnyWindowHandle, Entity<Overlay>)>> {
    let side = px(o.side() as f32);
    region::transparent_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(side, side),
                cx,
            ))),
            kind: WindowKind::PopUp,
            titlebar: None,
            focus: false,
            show: false,
            is_movable: false,
            is_minimizable: false,
            is_resizable: false,
            ..Default::default()
        },
        cx,
        move |w, cx| {
            // Windows can give a hidden popup the default app bounds at creation.
            let logical = side / w.scale_factor();
            w.resize(size(logical, logical));
            cx.new(|_| Overlay(Frame::default()))
        },
    )
}

#[derive(Default)]
pub struct State {
    manual: Option<Options>,
    recording: Option<Options>,
    active: Option<Arc<Options>>,
}
impl State {
    pub fn on(&self) -> bool {
        self.active.is_some()
    }
}

impl Shell {
    pub fn toggle_highlights(&mut self, o: Options, cx: &mut Cx) {
        if self.highlights.on() {
            self.highlights.manual = None;
            self.highlights.recording = None;
        } else {
            self.highlights.manual = Some(o);
        }
        self.refresh_highlights(cx);
        self.message(
            if self.highlights.on() {
                tr!("Click highlights on", "Подсветка кликов включена")
            } else {
                tr!("Click highlights off", "Подсветка кликов выключена")
            },
            cx,
        );
    }

    pub fn recording_highlights(&mut self, o: Option<Options>, cx: &mut Cx) {
        self.highlights.recording = o;
        self.refresh_highlights(cx);
    }

    fn refresh_highlights(&mut self, cx: &mut Cx) {
        let state = &mut self.highlights;
        let desired = state.manual.or(state.recording);
        if desired.as_ref() == state.active.as_deref() {
            return;
        }
        state.active = desired.map(Arc::new);
        cx.notify();
        let Some(token) = &self.highlights.active else {
            return;
        };
        let o = **token;
        let alive = Arc::downgrade(token);
        let opening = open(o, cx);
        cx.spawn(async move |weak, cx| {
            let fail = |s: &mut Shell, cx: &mut Cx| {
                if alive.strong_count() > 0 {
                    s.highlights = State::default();
                    s.fail(
                        tr!(
                            "Cannot start click highlights",
                            "Не удалось включить подсветку кликов"
                        ),
                        cx,
                    );
                }
            };
            let Ok((handle, view)) = opening.await else {
                let _ = weak.update(cx, fail);
                return;
            };
            let id = handle.update(cx, |_, w, _| native::hwnd(w)).ok();
            if let Some(id) = id.filter(|id| native::click_through(*id)) {
                let mut clicks = Clicks::default();
                let mut previous = Frame::default();
                while alive.strong_count() > 0 {
                    let down = native::mouse_buttons();
                    if down.iter().any(|v| *v) || previous.center.is_some() || o.always as u8 != 0 {
                        let frame = clicks.sample(o, native::cursor(), down, Instant::now());
                        if frame != previous {
                            if let Some(at) = frame.center {
                                if previous.center != frame.center
                                    && !native::place_highlighter(id, at, o.side())
                                {
                                    break;
                                }
                                if handle
                                    .update(cx, |_, _, cx| {
                                        view.update(cx, |v, cx| {
                                            v.0 = frame;
                                            cx.notify()
                                        })
                                    })
                                    .is_err()
                                {
                                    break;
                                }
                            } else {
                                native::hide(id);
                            }
                            previous = frame;
                        }
                    }
                    cx.background_executor()
                        .timer(Duration::from_millis(14))
                        .await;
                }
            }
            let _ = handle.update(cx, |_, w, _| w.remove_window());
            let _ = weak.update(cx, fail);
        })
        .detach();
    }
}

#[cfg(feature = "visual-tests")]
pub fn preview(cx: &mut App) -> Task<anyhow::Result<()>> {
    let o = Options {
        size: 100,
        ..Default::default()
    };
    let window = open(o, cx);
    cx.spawn(async move |cx| {
        let (handle, view) = window.await?;
        cx.background_executor()
            .timer(Duration::from_millis(120))
            .await;
        handle.update(cx, |_, w, cx| {
            assert!(native::click_through(native::hwnd(w)));
            let mut clicks = Clicks::default();
            let now = Instant::now();
            clicks.sample(o, (160, 160), [true, false, false], now);
            clicks.sample(o, (160, 160), [false; 3], now);
            let frame = clicks.sample(o, (200, 160), [false; 3], now + Duration::from_millis(170));
            view.update(cx, |v, cx| {
                v.0 = frame;
                cx.notify()
            });
            w.draw(cx).clear(cx);
            let img = w.render_to_image().unwrap();
            img.save("target/highlight.png").unwrap();
            for side in [img.width(), img.height()] {
                assert!(
                    side.abs_diff(o.side() as u32) <= 2,
                    "unexpected overlay size {side}"
                );
            }
            assert_eq!(img.get_pixel(img.width() / 2, img.height() / 2)[3], 0);
            assert!(img.pixels().filter(|p| p[3] > 40).count() > 100);
            w.remove_window();
        })?;
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::{Clicks, Duration, Instant, Options};
    use serde_json::json;
    #[test]
    fn import_mouse_highlighter_bounds_and_argb() {
        let v = json!({"Mode":"Circle","HighlightMiddleClicks":false,"ShowPrimaryReleaseCrosshairs":true,
            "PrimaryColor":"122, 15, 26, 255","SecondaryColor":"#99ff1020","AlwaysColor":"Transparent",
            "Radius":-10,"RippleSize":700,"RippleDuration":20,"RippleIntensity":2,"FadeDelay":-90,
            "FadeDuration":19000,"FollowCursorWhileHeld":false});
        let o = Options::from_sharex(&v).unwrap();
        assert!(!o.ripple && !o.enabled[2] && o.cross[0] && !o.follow);
        assert_eq!(
            (o.colors[0], o.colors[1], o.always),
            (0x0f1aff7a, 0xff102099, 0)
        );
        assert_eq!(
            (o.radius, o.size, o.duration, o.intensity, o.delay, o.fade),
            (5, 300, 60, 135, 0, 10000)
        );
        assert_eq!(Options::from_sharex(&json!({})), Some(Options::default()));
    }
    #[test]
    fn holds_and_releases_are_independent_and_bounded() {
        let o = Options {
            ripple: false,
            cross: [true, false, false],
            enabled: [true, false, true],
            ..Default::default()
        };
        let t = Instant::now();
        let mut clicks = Clicks::default();
        let mut sample =
            |ms, pos, down| clicks.sample(o, (pos, 0), down, t + Duration::from_millis(ms));
        assert!(sample(0, -7, [false, true, false]).center.is_none());
        assert_eq!(sample(20, -8, [true, true, false]).center, Some((-8, 0)));
        assert_eq!(sample(2000, 60, [true, false, false]).center, Some((60, 0)));
        let a = sample(2010, 70, [false; 3]).marks[1].unwrap();
        assert!(a.cross);
        let b = sample(2640, 90, [false, false, true]);
        assert_eq!(b.center, Some((90, 0)));
        assert!(b.marks[1].unwrap().color < a.color);
        assert_eq!(b.marks[1].unwrap().at, (70, 0));
        assert!(sample(2770, 90, [false; 3]).marks[1].is_none());
        assert!(sample(4000, 90, [false; 3]).center.is_none());
    }
    #[test]
    fn ripple_expires_without_new_input() {
        let o = Options {
            follow: false,
            ..Default::default()
        };
        let t = Instant::now();
        let mut clicks = Clicks::default();
        let a = clicks.sample(o, (0, 0), [true, false, false], t).marks[1].unwrap();
        clicks.sample(o, (10, 20), [false; 3], t);
        let b = clicks
            .sample(o, (90, 90), [false; 3], t + Duration::from_millis(250))
            .marks[1]
            .unwrap();
        assert_eq!(a.at, b.at);
        assert!(a.ring && b.radius > a.radius && b.color < a.color);
        assert!(
            clicks
                .sample(o, (90, 90), [false; 3], t + Duration::from_secs(1))
                .center
                .is_none()
        );
    }
}
