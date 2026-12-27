use super::*;
use std::time::Instant;

#[derive(Default)]
struct Current(Option<AnyWindowHandle>);
impl Global for Current {}
pub(super) fn dismiss(cx: &mut App) -> bool {
    cx.default_global::<Current>()
        .0
        .take()
        .is_some_and(|handle| handle.update(cx, |_, w, _| w.remove_window()).is_ok())
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Gray,
    Rgb,
    Gradient,
    Grid,
    Motion,
}
const MODES: [Mode; 5] = [
    Mode::Gray,
    Mode::Rgb,
    Mode::Gradient,
    Mode::Grid,
    Mode::Motion,
];
impl Mode {
    fn title(self) -> &'static str {
        match self {
            Self::Gray => tr!("Grayscale", "Серый"),
            Self::Rgb => "RGB",
            Self::Gradient => tr!("Gradient", "Градиент"),
            Self::Grid => tr!("Pattern", "Сетка"),
            Self::Motion => tr!("Motion", "Движение"),
        }
    }
}
#[derive(Clone, Copy)]
enum Action {
    Select(Mode),
    Toggle,
    Next,
    Close,
    Choose(u8),
    Step(i16),
    Color([u8; 3]),
    Pause,
}
struct Monitor {
    focus: FocusHandle,
    mode: Mode,
    screens: Vec<native::Rect>,
    screen: usize,
    controls: bool,
    channel: u8,
    gray: u8,
    rgb: [u8; 3],
    gradient: [[u8; 3]; 2],
    angle: u8,
    side: usize,
    size: u32,
    pattern: u8,
    texture: Option<Arc<RenderImage>>,
    vertical: bool,
    speed: i32,
    started: Instant,
    offset: f32,
    playing: bool,
}
fn packed([r, g, b]: [u8; 3]) -> u32 {
    u32::from_be_bytes([0, r, g, b])
}
fn pixels(size: u32, pattern: u8) -> image::RgbaImage {
    let span = 256 / (size * 2) * size * 2;
    image::RgbaImage::from_fn(span, span, |x, y| {
        let n = match pattern {
            0 => y / size,
            1 => x / size,
            _ => x / size + y / size,
        };
        let v = if n.is_multiple_of(2) { 255 } else { 0 };
        image::Rgba([v, v, v, 255])
    })
}
impl Monitor {
    fn purge(&mut self, cx: &mut App) {
        if let Some(img) = self.texture.take() {
            cx.drop_image(img, None)
        }
    }
    fn phase(&self) -> f32 {
        if self.playing {
            self.offset + self.started.elapsed().as_secs_f32() * self.speed as f32
        } else {
            self.offset
        }
    }
    fn select(&mut self, mode: Mode, cx: &mut App) {
        self.purge(cx);
        self.mode = mode;
        self.channel = 0;
        self.started = Instant::now();
        self.offset = 0.;
    }
    fn handle(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        match action {
            Action::Select(mode) => self.select(mode, cx),
            Action::Close => return w.remove_window(),
            Action::Toggle => self.controls = !self.controls,
            Action::Next => {
                self.screen = (self.screen + 1) % self.screens.len();
                let area = self.screens[self.screen];
                let id = native::hwnd(w);
                cx.spawn(async move |weak, _| {
                    if weak.upgrade().is_some() {
                        native::place_popup(id, area, true, false);
                    }
                })
                .detach();
            }
            Action::Pause => {
                self.offset = self.phase();
                self.started = Instant::now();
                self.playing = !self.playing;
            }
            Action::Color(color) => match self.mode {
                Mode::Gray => self.gray = color[0],
                Mode::Rgb => self.rgb = color,
                _ => self.gradient[self.side] = color,
            },
            Action::Choose(n) => match self.mode {
                Mode::Grid => {
                    self.pattern = n;
                    self.purge(cx);
                }
                Mode::Gradient if n >= 8 => self.angle = n - 8,
                Mode::Gradient if n >= 3 => self.side = (n - 3) as usize,
                Mode::Motion => self.vertical = n == 0,
                _ => self.channel = n,
            },
            Action::Step(n) => {
                let add = |c: &mut u8| *c = (i16::from(*c) + n).clamp(0, 255) as u8;
                let channel = self.channel as usize;
                match self.mode {
                    Mode::Gray => add(&mut self.gray),
                    Mode::Rgb => add(&mut self.rgb[channel]),
                    Mode::Gradient => add(&mut self.gradient[self.side][channel]),
                    Mode::Grid => {
                        self.size = (self.size as i16 + n).clamp(1, 64) as u32;
                        self.purge(cx);
                    }
                    Mode::Motion => {
                        self.offset = self.phase();
                        self.started = Instant::now();
                        self.speed = (self.speed + 30 * n as i32).clamp(30, 1800);
                    }
                }
            }
        }
        cx.notify();
    }
    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let s = e.keystroke.key.as_str();
        let delta = if e.keystroke.modifiers.shift { 16 } else { 1 };
        let action = match s {
            "escape" => Action::Close,
            "h" => Action::Toggle,
            "m" => Action::Next,
            "space" if self.mode == Mode::Motion => Action::Pause,
            "space" => Action::Toggle,
            "right" | "left" => {
                let i = MODES.iter().position(|m| *m == self.mode).unwrap();
                Action::Select(MODES[(i + if s == "right" { 1 } else { 4 }) % 5])
            }
            "up" | "=" | "+" => Action::Step(delta),
            "down" | "-" => Action::Step(-delta),
            "1" | "2" | "3" | "4" | "5" => Action::Select(MODES[(s.as_bytes()[0] - b'1') as usize]),
            _ => return,
        };
        self.handle(action, w, cx)
    }
    fn background(&mut self, w: &mut Window) -> Div {
        let mut root = div().absolute().size_full().overflow_hidden();
        match self.mode {
            Mode::Gray => root.bg(rgb(packed([self.gray; 3]))),
            Mode::Rgb => root.bg(rgb(packed(self.rgb))),
            Mode::Gradient => root.bg(linear_gradient(
                [90., 180., 135., 45.][self.angle as usize],
                linear_color_stop(rgb(packed(self.gradient[0])), 0.),
                linear_color_stop(rgb(packed(self.gradient[1])), 1.),
            )),
            Mode::Grid => {
                let tile = self
                    .texture
                    .get_or_insert_with(|| editor::render(pixels(self.size, self.pattern)));
                let side = tile.size(0).width.0 as f32 / w.scale_factor();
                let nx = (f32::from(w.viewport_size().width) / side).ceil() as usize;
                let ny = (f32::from(w.viewport_size().height) / side).ceil() as usize;
                for y in 0..ny {
                    for x in 0..nx {
                        root = root.child(
                            img(tile.clone())
                                .absolute()
                                .top(px(y as f32 * side))
                                .left(px(x as f32 * side))
                                .size(px(side))
                                .object_fit(ObjectFit::Fill),
                        );
                    }
                }
                root
            }
            Mode::Motion => {
                if self.playing && !cfg!(feature = "visual-tests") {
                    w.request_animation_frame();
                }
                let scale = w.scale_factor();
                let span = if self.vertical {
                    w.viewport_size().width
                } else {
                    w.viewport_size().height
                };
                let offset = (self.phase() % 280.).round() / scale;
                root = root.bg(rgb(0x282828));
                for k in -1..(f32::from(span) * scale / 280.).ceil() as i32 {
                    let at = px(k as f32 * 280. / scale + offset);
                    let bar = div().absolute().bg(rgb(0xffffff));
                    root = root.child(if self.vertical {
                        bar.h_full().w(px(32. / scale)).left(at)
                    } else {
                        bar.w_full().h(px(32. / scale)).top(at)
                    });
                }
                root
            }
        }
    }

    fn controls(&self, cx: &Context<Self>) -> Div {
        let button = |id: usize, label: &'static str, action: Action, selected: bool| {
            row()
                .id(("monitor", id))
                .aria_label(label)
                .tab_index(0)
                .cursor_pointer()
                .flex_shrink_0()
                .h(px(30.))
                .rounded_md()
                .px_2()
                .text_color(rgb(MUTED))
                .border_1()
                .border_color(transparent_black())
                .when(selected, |b| {
                    b.bg(rgb(0x39271d))
                        .text_color(rgb(ORANGE))
                        .border_color(rgb(0xa05e24))
                })
                .hover(|b| b.bg(rgb(HOVER)).text_color(rgb(TEXT)))
                .active(|b| b.opacity(0.7))
                .focus(|b| b.border_color(rgb(ORANGE)))
                .on_click(cx.listener(move |s, _, w, cx| s.handle(action, w, cx)))
                .on_key_down(cx.listener(move |s, e: &KeyDownEvent, w, cx| {
                    if e.keystroke.key == "enter" {
                        cx.stop_propagation();
                        s.handle(action, w, cx);
                    }
                }))
                .child(label)
        };
        let mut tabs = row().flex_wrap().gap_1();
        for (i, m) in MODES.into_iter().enumerate() {
            tabs = tabs.child(button(i, m.title(), Action::Select(m), self.mode == m));
        }
        let mut opts = row().flex_wrap().gap_1();
        if self.mode == Mode::Gradient {
            for (i, title) in [tr!("Start", "Начало"), tr!("End", "Конец")]
                .into_iter()
                .enumerate()
            {
                opts = opts.child(button(
                    10 + i,
                    title,
                    Action::Choose(3 + i as u8),
                    self.side == i,
                ));
            }
            for (i, title) in ["→", "↓", "↘", "↗"].into_iter().enumerate() {
                opts = opts.child(button(
                    12 + i,
                    title,
                    Action::Choose(8 + i as u8),
                    self.angle == i as u8,
                ));
            }
        }
        let mut panel = col()
            .occlude()
            .gap_1()
            .p_3()
            .bg(rgb(BG))
            .border_1()
            .border_color(rgb(LINE))
            .rounded_lg()
            .child(tabs);
        if self.mode == Mode::Gradient {
            panel = panel.child(opts);
            opts = row().flex_wrap().gap_1();
        }
        let desc = match self.mode {
            Mode::Gray => format!("{} / 255", self.gray),
            Mode::Rgb | Mode::Gradient => {
                for (i, ch) in ["R", "G", "B"].into_iter().enumerate() {
                    opts = opts.child(button(
                        20 + i,
                        ch,
                        Action::Choose(i as u8),
                        self.channel == i as u8,
                    ));
                }
                let color = if self.mode == Mode::Gradient {
                    self.gradient[self.side]
                } else {
                    self.rgb
                };
                format!("#{:06X}", packed(color))
            }
            Mode::Grid => {
                for (i, name) in [
                    tr!("Rows", "Строки"),
                    tr!("Columns", "Столбцы"),
                    tr!("Checkers", "Шахматы"),
                ]
                .into_iter()
                .enumerate()
                {
                    opts = opts.child(button(
                        30 + i,
                        name,
                        Action::Choose(i as u8),
                        self.pattern == i as u8,
                    ));
                }
                format!("{} px", self.size)
            }
            Mode::Motion => {
                opts = opts
                    .child(button(
                        40,
                        tr!("Vertical", "Вертикаль"),
                        Action::Choose(0),
                        self.vertical,
                    ))
                    .child(button(
                        41,
                        tr!("Horizontal", "Горизонталь"),
                        Action::Choose(1),
                        !self.vertical,
                    ))
                    .child(button(
                        42,
                        if self.playing {
                            tr!("Pause", "Пауза")
                        } else {
                            tr!("Play", "Пуск")
                        },
                        Action::Pause,
                        false,
                    ));
                format!("{} px/s", self.speed)
            }
        };
        if matches!(self.mode, Mode::Gray | Mode::Rgb | Mode::Gradient) {
            for (i, c) in [
                [0, 0, 0],
                [64; 3],
                [128; 3],
                [192; 3],
                [255; 3],
                [255, 0, 0],
                [0, 255, 0],
                [0, 0, 255],
            ]
            .into_iter()
            .enumerate()
            {
                if self.mode == Mode::Gray && i > 4 {
                    break;
                }
                let name = format!("#{:06X}", packed(c));
                opts = opts.child(
                    div()
                        .id(("color", i))
                        .size(px(21.))
                        .bg(rgb(packed(c)))
                        .cursor_pointer()
                        .aria_label(name.clone())
                        .tab_index(0)
                        .rounded_sm()
                        .border_1()
                        .border_color(rgb(0x67696e))
                        .hover(|b| b.border_color(rgb(ORANGE)))
                        .active(|b| b.opacity(0.7))
                        .focus(|b| b.border_color(rgb(ORANGE)))
                        .tooltip(move |w, cx| Tooltip::new(name.clone()).build(w, cx))
                        .on_click(cx.listener(move |s, _, w, cx| s.handle(Action::Color(c), w, cx)))
                        .on_key_down(cx.listener(move |s, e: &KeyDownEvent, w, cx| {
                            if e.keystroke.key == "enter" {
                                s.handle(Action::Color(c), w, cx);
                            }
                        })),
                );
            }
        }
        let r = self.screens[self.screen];
        let mut last = row()
            .gap_1()
            .flex_wrap()
            .child(muted(format!("{} × {}", r.w, r.h)))
            .child(div().flex_1());
        if self.screens.len() > 1 {
            last = last.child(button(
                60,
                tr!("Display · M", "Монитор · M"),
                Action::Next,
                false,
            ));
        }
        last = last
            .child(button(
                61,
                tr!("Hide · H", "Скрыть · H"),
                Action::Toggle,
                false,
            ))
            .child(button(
                62,
                tr!("Close · Esc", "Выход · Esc"),
                Action::Close,
                false,
            ));
        panel
            .child(opts)
            .child(
                row()
                    .gap_1()
                    .flex_wrap()
                    .child(button(50, "−", Action::Step(-1), false))
                    .child(div().min_w(px(70.)).text_center().child(desc))
                    .child(button(51, "+", Action::Step(1), false))
                    .child(muted(tr!(
                        "↑ ↓ adjust · Shift × 16",
                        "↑ ↓ изменить · Shift × 16"
                    ))),
            )
            .child(last)
    }
}
impl Render for Monitor {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pattern = self.background(w).on_mouse_down(
            MouseButton::Left,
            cx.listener(|s, _, w, cx| s.handle(Action::Toggle, w, cx)),
        );
        let mut root = col()
            .relative()
            .size_full()
            .text_color(rgb(TEXT))
            .font_family("Segoe UI")
            .text_size(px(13.))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .child(pattern);
        if self.controls {
            root = root.child(
                div()
                    .absolute()
                    .left(px(14.))
                    .top(px(14.))
                    .w(px(446.))
                    .max_w(relative(0.94))
                    .child(self.controls(cx)),
            );
        }
        root
    }
}
fn open(cx: &mut App) -> Task<Result<(AnyWindowHandle, Entity<Monitor>)>> {
    let (screen, screens) = if cfg!(feature = "visual-tests") {
        (
            0,
            vec![native::Rect {
                x: 0,
                y: 0,
                w: 640,
                h: 400,
            }],
        )
    } else {
        let current = native::monitor();
        let mut all = native::displays();
        if all.is_empty() {
            all.push(current);
        }
        (all.iter().position(|r| *r == current).unwrap_or(0), all)
    };
    let area = screens[screen];
    let options = WindowOptions {
        kind: WindowKind::PopUp,
        show: false,
        focus: false,
        titlebar: None,
        is_resizable: false,
        is_minimizable: false,
        is_movable: false,
        ..Default::default()
    };
    let opening = gpui_kit::open_window(options, cx, move |w, cx| {
        let handle = w.window_handle();
        cx.default_global::<Current>().0 = Some(handle);
        cx.new(|cx| {
            let focus = cx.focus_handle();
            w.focus(&focus, cx);
            cx.on_release(move |s: &mut Monitor, cx| {
                s.purge(cx);
                let current = &mut cx.default_global::<Current>().0;
                if current.is_some_and(|h| h.window_id() == handle.window_id()) {
                    *current = None;
                }
            })
            .detach();
            if !cfg!(feature = "visual-tests") {
                cx.observe_window_activation(w, |_, w, _| {
                    if !w.is_window_active() {
                        w.remove_window()
                    }
                })
                .detach();
            }
            Monitor {
                focus,
                mode: Mode::Gray,
                gray: 128,
                rgb: [255, 0, 0],
                gradient: [[255; 3], [0; 3]],
                angle: 0,
                side: 0,
                channel: 0,
                size: 8,
                pattern: 2,
                texture: None,
                vertical: true,
                speed: 360,
                playing: true,
                started: Instant::now(),
                offset: 0.,
                controls: true,
                screens,
                screen,
            }
        })
    });
    cx.spawn(async move |cx| {
        let result = opening.await?;
        let id = result.0.update(cx, |_, w, _| native::hwnd(w))?;
        native::place_popup(id, area, true, false);
        Ok(result)
    })
}
impl Shell {
    pub(crate) fn monitor_test(&mut self, cx: &mut Cx) {
        if dismiss(cx) {
            return;
        }
        let task = open(cx);
        cx.spawn(async move |weak, cx| {
            if let Err(e) = task.await {
                let _ = weak.update(cx, |s, cx| s.fail(e, cx));
            }
        })
        .detach()
    }
}

#[cfg(feature = "visual-tests")]
pub(crate) async fn exercise_monitor(cx: &mut AsyncApp) {
    let (window, view) = cx.update(open).await.unwrap();
    cx.background_executor()
        .timer(Duration::from_millis(160))
        .await;
    for (mode, name) in MODES
        .into_iter()
        .zip(["gray", "rgb", "gradient", "pattern", "motion"])
    {
        window
            .update(cx, |_, w, cx| {
                view.update(cx, |s, cx| {
                    s.handle(Action::Select(mode), w, cx);
                    if mode == Mode::Gradient {
                        s.gradient = [[16, 35, 67], [232, 118, 36]];
                    }
                    s.controls = mode != Mode::Grid;
                    if mode == Mode::Motion {
                        s.handle(Action::Pause, w, cx);
                    }
                })
            })
            .unwrap();
        window
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                let image = w.render_to_image().unwrap();
                assert_eq!(image.dimensions(), (640, 400));
                image.save(format!("target/{name}.png")).unwrap();
                if mode == Mode::Grid {
                    assert_ne!(image.get_pixel(252, 12), image.get_pixel(260, 12));
                    assert_eq!(image.get_pixel(252, 12), image.get_pixel(268, 12));
                }
            })
            .unwrap();
    }
    window.update(cx, |_, w, _| w.remove_window()).unwrap();
}

#[cfg(test)]
mod tests {
    use super::{packed, pixels};
    #[test]
    fn texture_tiles_fit_whole_cycles() {
        for n in 1..=64 {
            for kind in 0..3 {
                let tile = pixels(n, kind);
                assert!((2 * n..=256).contains(&tile.width()));
                assert_eq!(tile.width() % (2 * n), 0);
                assert_eq!(tile.get_pixel(0, 0) == tile.get_pixel(n, 0), kind == 0);
                assert_eq!(tile.get_pixel(0, 0) == tile.get_pixel(0, n), kind == 1);
            }
        }
        assert_eq!(packed([1, 2, 3]), 0x010203);
    }
}
