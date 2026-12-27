use super::*;
use crate::connectivity::{
    self as net, Chart, History, INTERVALS, RANGES, Sample, State, Stats, Target,
};
use std::time::Instant;

const CYAN: u32 = 0x70dace;
const LOST: u32 = 0xff8585;
#[derive(Default)]
struct Current(Option<AnyWindowHandle>);
impl Global for Current {}
pub(super) fn dismiss(cx: &mut App) {
    if let Some(window) = cx.default_global::<Current>().0.take() {
        let _ = window.update(cx, |_, w, _| w.remove_window());
    }
}

struct Panel {
    focus: FocusHandle,
    history: History,
    interval: usize,
    range: usize,
    traffic: bool,
    polling: Option<Task<()>>,
    stats: Stats,
    chart: Arc<Chart>,
    width: usize,
    cursor: Option<i64>,
    note: String,
    clearing: bool,
    writing: bool,
}

fn window_size() -> Size<Pixels> {
    let compact = cfg!(feature = "visual-tests") && std::env::args().any(|a| a == "--compact");
    let tall = cfg!(feature = "visual-tests") && std::env::args().any(|a| a == "--tall");
    if compact {
        size(px(590.), px(450.))
    } else if tall {
        size(px(610.), px(1000.))
    } else {
        size(px(824.), px(568.))
    }
}
fn open(cx: &mut App) -> Task<Result<(AnyWindowHandle, Entity<Panel>)>> {
    let bounds = window_size();
    let options = WindowOptions {
        window_min_size: Some(size(px(590.), px(450.))),
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, bounds, cx))),
        show: !cfg!(feature = "visual-tests"),
        focus: !cfg!(feature = "visual-tests"),
        ..TitleBar::window_options()
    };
    gpui_kit::open_window(options, cx, |w, cx| {
        w.set_window_title(label("NetworkMonitor"));
        native::icon(native::hwnd(w));
        let handle = w.window_handle();
        cx.default_global::<Current>().0 = Some(handle);
        cx.new(|cx| {
            let focus = cx.focus_handle();
            w.focus(&focus, cx);
            cx.on_release(move |_: &mut Panel, cx| {
                let slot = &mut cx.default_global::<Current>().0;
                if slot.is_some_and(|h| h.window_id() == handle.window_id()) {
                    *slot = None;
                }
            })
            .detach();
            let history = History::default();
            Panel {
                focus,
                interval: 1,
                range: 0,
                traffic: false,
                polling: None,
                stats: Stats::default(),
                chart: Arc::new(history.chart(RANGES[0], false, 2)),
                width: 2,
                cursor: None,
                history,
                note: String::new(),
                clearing: false,
                writing: false,
            }
        })
    })
}
impl Shell {
    pub(crate) fn network_monitor(&mut self, cx: &mut Cx) {
        if let Some(handle) = cx.default_global::<Current>().0
            && let Ok(id) = handle.update(cx, |_, w, _| native::hwnd(w))
        {
            if !cfg!(feature = "visual-tests") {
                native::show(id);
            }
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

#[derive(Clone, Copy)]
enum Action {
    Toggle,
    Target(Target),
    Interval,
    Range(usize),
    Graph(bool),
    Copy,
    Export,
    Reveal,
    Clear,
    Cancel,
}
fn latency(v: Option<f32>) -> String {
    v.map_or_else(|| "—".into(), |ms| format!("{ms:.1} {}", tr!("ms", "мс")))
}
fn speed(v: Option<f32>) -> String {
    let Some(n) = v else {
        return "—".into();
    };
    if n >= 1_048_576. {
        format!("{:.1} MiB/s", n / 1_048_576.)
    } else if n >= 1024. {
        format!("{:.1} KiB/s", n / 1024.)
    } else {
        format!("{n:.0} B/s")
    }
}
fn clock(at: i64) -> String {
    net::time(at, "%H:%M:%S")
}

impl Panel {
    fn refresh(&mut self) {
        let range = RANGES[self.range];
        self.stats = self.history.stats(range);
        self.chart = Arc::new(self.history.chart(range, self.traffic, self.width));
        if self.cursor.is_some_and(|at| at < self.chart.start) {
            self.cursor = None;
        }
    }
    fn inspect(&mut self, step: i32, cx: &mut Context<Self>) {
        let samples = &self.history.samples;
        if samples.is_empty() {
            return;
        }
        let at = self.cursor.unwrap_or(self.chart.end);
        let index = samples.partition_point(|s| s.at < at);
        let pos = if self.cursor.is_none() {
            samples.len() - 1
        } else {
            index
                .saturating_add_signed(step as isize)
                .min(samples.len() - 1)
        };
        if samples[pos].at >= self.chart.start {
            self.cursor = Some(samples[pos].at);
            cx.notify();
        }
    }
    fn toggle(&mut self, cx: &mut Context<Self>) {
        if self.polling.take().is_some() {
            return;
        }
        self.history.reset_connection();
        let target = self.history.target;
        self.polling = Some(cx.spawn(async move |weak, cx| {
            let mut last = None;
            loop {
                let pending = target
                    .indices()
                    .map(|i| {
                        let ip = net::ENDPOINTS[i].1;
                        cx.background_spawn(async move { (i, net::echo(ip)) })
                    })
                    .collect::<Vec<_>>();
                let (now, at, counts) = cx
                    .background_spawn(async {
                        (
                            Instant::now(),
                            chrono::Local::now().timestamp_millis(),
                            net::counters(),
                        )
                    })
                    .await;
                let mut replies = Vec::with_capacity(3);
                for task in pending {
                    replies.push(task.await);
                }
                let rates = last
                    .as_ref()
                    .and_then(|(then, prev)| counts.rates(prev, now.duration_since(*then)));
                let sample = Sample {
                    at,
                    ping: Sample::fastest(replies),
                    rates,
                    gap: last.is_none(),
                };
                last = Some((now, counts));
                let Ok((delay, event)) = weak.update(cx, |p, cx| {
                    let event = p.history.push(sample);
                    let delay = if p.history.state() == State::Checking {
                        1
                    } else {
                        INTERVALS[p.interval]
                    };
                    p.refresh();
                    cx.notify();
                    (delay, event)
                }) else {
                    break;
                };
                if let Some(event) = event
                    && cx
                        .background_spawn(
                            async move { net::write_log(&net::log_path(), Some(event)) },
                        )
                        .await
                        .is_err()
                {
                    let _ = weak.update(cx, |p, cx| {
                        p.note = tr!(
                            "Could not write the event log",
                            "Не удалось записать журнал"
                        )
                        .into();
                        cx.notify();
                    });
                }
                cx.background_executor()
                    .timer(Duration::from_secs(delay.into()))
                    .await;
            }
        }));
    }
    fn export(&mut self, cx: &mut Context<Self>) {
        if self.writing || self.history.samples.is_empty() {
            return;
        }
        let dir = dirs::document_dir().unwrap_or_else(config::root);
        let path = cx.prompt_for_new_path(&dir, Some("RustX-network.csv"));
        let target = self.history.target;
        let samples = self
            .history
            .visible(RANGES[self.range])
            .copied()
            .collect::<Vec<_>>();
        self.writing = true;
        cx.spawn(async move |weak, cx| {
            let result = if let Ok(Ok(Some(path))) = path.await {
                Some(
                    cx.background_spawn(async move { net::export(&path, target, &samples) })
                        .await,
                )
            } else {
                None
            };
            let _ = weak.update(cx, |p, cx| {
                p.writing = false;
                p.note = match result {
                    None => "",
                    Some(Ok(())) => tr!("Saved CSV", "CSV сохранён"),
                    Some(Err(_)) => tr!(
                        "Cannot save. Choose a new filename",
                        "Не удалось сохранить. Выберите новое имя"
                    ),
                }
                .into();
                cx.notify()
            });
        })
        .detach()
    }
    fn clear(&mut self, cx: &mut Context<Self>) {
        if self.writing || self.polling.is_some() {
            return;
        }
        if !self.clearing {
            self.clearing = true;
            return;
        }
        self.clearing = false;
        self.writing = true;
        cx.spawn(async move |weak, cx| {
            let result = cx
                .background_spawn(async { net::write_log(&net::log_path(), None) })
                .await;
            let _ = weak.update(cx, |p, cx| {
                p.writing = false;
                if result.is_ok() {
                    p.history.events.clear();
                    p.note = tr!("Event log cleared", "Журнал очищен").into();
                } else {
                    p.note = tr!("Could not clear the log", "Не удалось очистить журнал").into();
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn action(&mut self, action: Action, cx: &mut Context<Self>) {
        self.note.clear();
        if !matches!(action, Action::Clear) {
            self.clearing = false;
        }
        match action {
            Action::Toggle if !self.writing || self.polling.is_some() => self.toggle(cx),
            Action::Target(target) if self.polling.is_none() => {
                self.cursor = None;
                self.history.select(target);
                self.traffic = target == Target::Local;
                self.refresh();
            }
            Action::Interval => self.interval = (self.interval + 1) % INTERVALS.len(),
            Action::Range(i) => {
                self.range = i;
                self.refresh();
            }
            Action::Graph(t) => {
                self.traffic = t;
                self.refresh();
            }
            Action::Copy => {
                let text = self
                    .history
                    .events
                    .iter()
                    .rev()
                    .map(|e| e.line())
                    .collect::<String>();
                if !text.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                    self.note = tr!("Events copied", "События скопированы").into();
                }
            }
            Action::Export => self.export(cx),
            Action::Reveal => {
                let path = net::log_path();
                if path.exists() {
                    cx.reveal_path(&path);
                } else {
                    self.note = tr!("No log on disk yet", "На диске ещё нет журнала").into();
                }
            }
            Action::Clear => self.clear(cx),
            _ => {}
        }
        cx.notify();
    }
}

fn graph(chart: Arc<Chart>, traffic: bool, cursor: Option<i64>) -> Div {
    let data = canvas(
        |_, _, _| (),
        move |b, _, w, _| {
            let width = f32::from(b.size.width) - 6.;
            let height = f32::from(b.size.height) - 10.;
            if width <= 1. || height <= 1. {
                return;
            }
            let x = |i: usize| {
                b.origin.x + px(3. + i as f32 * width / (chart.columns.len() - 1) as f32)
            };
            let y = |v: f32| b.origin.y + px(5. + height * (1. - v / chart.peak.max(1.)));
            for i in 0..=4 {
                w.paint_quad(fill(
                    Bounds::new(
                        point(x(0), b.origin.y + px(5. + i as f32 * height * 0.25)),
                        size(px(width), px(1.)),
                    ),
                    rgb(LINE),
                ));
            }
            let colors = if traffic {
                &[CYAN, ORANGE][..]
            } else {
                &[ORANGE][..]
            };
            for (index, &color) in colors.iter().enumerate() {
                let mut line = PathBuilder::stroke(px(1.7));
                let mut linked = false;
                for (i, column) in chart.columns.iter().enumerate() {
                    let c = column[index];
                    let x = x(i);
                    if c.gap || c.missing {
                        linked = false;
                        if c.missing && !traffic {
                            w.paint_quad(fill(
                                Bounds::new(
                                    point(x - px(1.), b.origin.y),
                                    size(px(2.), b.size.height),
                                ),
                                rgba(0xf763653d),
                            ));
                            w.paint_quad(fill(
                                Bounds::new(
                                    point(x - px(2.), y(0.) - px(4.)),
                                    size(px(4.), px(5.)),
                                ),
                                rgb(LOST),
                            ));
                        }
                    }
                    if let Some(first) = c.first {
                        let start = point(x, y(first));
                        if linked {
                            line.line_to(start);
                        } else {
                            line.move_to(start);
                            w.paint_quad(fill(
                                Bounds::new(start - point(px(1.5), px(1.5)), size(px(3.), px(3.))),
                                rgb(color),
                            ));
                        }
                        if c.max > c.min {
                            w.paint_quad(fill(
                                Bounds::new(point(x, y(c.max)), size(px(1.5), y(c.min) - y(c.max))),
                                rgb(color),
                            ));
                        }
                        if let Some(last) = c.last
                            && first != last
                        {
                            line.move_to(point(x, y(last)));
                        }
                        linked = !c.missing;
                    }
                }
                if let Ok(path) = line.build() {
                    w.paint_path(path, rgb(color));
                }
            }
            if let Some(at) = cursor {
                let f = (at - chart.start) as f32 / (chart.end - chart.start) as f32;
                w.paint_quad(fill(
                    Bounds::new(
                        point(x(0) + px(f * width), b.origin.y),
                        size(px(1.), b.size.height),
                    ),
                    rgb(TEXT),
                ));
            }
        },
    )
    .size_full();
    div()
        .flex_1()
        .min_h_0()
        .bg(rgb(0x15171b))
        .rounded_md()
        .px_1()
        .child(data)
}

fn metric(name: &'static str, value: String, color: u32) -> Div {
    col().flex_1().child(muted(name).text_size(px(12.))).child(
        div()
            .truncate()
            .text_size(px(17.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(color))
            .child(value),
    )
}
impl Panel {
    fn button(
        cx: &Context<Self>,
        id: usize,
        text: impl Into<SharedString>,
        action: Action,
        selected: bool,
    ) -> Stateful<Div> {
        let name = text.into();
        row()
            .id(("net", id))
            .aria_label(name.clone())
            .tab_index(0)
            .cursor_pointer()
            .flex_shrink_0()
            .px_2()
            .gap_1()
            .h(px(30.))
            .rounded_md()
            .border_1()
            .border_color(transparent_black())
            .text_color(rgb(MUTED))
            .when(selected, |b| {
                b.bg(rgb(0x39271d))
                    .text_color(rgb(ORANGE))
                    .border_color(rgb(0xa05e24))
            })
            .hover(|b| b.bg(rgb(HOVER)).text_color(rgb(TEXT)))
            .active(|b| b.opacity(0.7))
            .focus(|b| b.border_color(rgb(ORANGE)))
            .on_click(cx.listener(move |p, _, _, cx| p.action(action, cx)))
            .on_key_down(cx.listener(move |p, e: &KeyDownEvent, _, cx| {
                if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                    cx.stop_propagation();
                    p.action(action, cx);
                }
            }))
            .child(name)
    }
    fn tool(
        cx: &Context<Self>,
        id: usize,
        name: &'static str,
        action: Action,
        i: I,
    ) -> Stateful<Div> {
        Self::button(cx, id, "", action, false)
            .aria_label(name)
            .justify_center()
            .w(px(32.))
            .gap_0()
            .child(icon(i))
            .tooltip(move |w, cx| Tooltip::new(name).build(w, cx))
    }
    fn targets(&self, cx: &Context<Self>) -> Div {
        let selected = self.history.target;
        let running = self.polling.is_some();
        let mut line = row().gap_1().flex_wrap();
        if running {
            let state = self.history.state();
            let online = state == State::Online || selected == Target::Local;
            let name = if selected == Target::Local {
                tr!("Measuring", "Замер")
            } else if state == State::Waiting {
                tr!("Checking", "Проверка")
            } else {
                state.label()
            };
            line = line
                .child(
                    row()
                        .gap_1()
                        .text_color(rgb(if online {
                            CYAN
                        } else if state == State::Offline {
                            LOST
                        } else {
                            MUTED
                        }))
                        .child(icon(if online {
                            I::CircleCheck
                        } else if state == State::Offline {
                            I::X
                        } else {
                            I::Clock
                        }))
                        .child(name),
                )
                .child(muted(format!(" · {}", selected.label())));
            if let Some((i, _)) = self.history.samples.back().and_then(|s| s.ping)
                && selected == Target::Auto
            {
                line = line.child(muted(format!(" · {}", net::ENDPOINTS[i].0)));
            }
        } else {
            for (i, target) in [
                Target::Auto,
                Target::Service(0),
                Target::Service(1),
                Target::Service(2),
                Target::Local,
            ]
            .into_iter()
            .enumerate()
            {
                line = line.child(
                    Self::button(
                        cx,
                        i,
                        target.label(),
                        Action::Target(target),
                        target == selected,
                    )
                    .when(self.width < 625, |b| b.px_1()),
                );
            }
        }
        let interval = format!("{} {}", INTERVALS[self.interval], tr!("s", "с"));
        let start = if running {
            tr!("Stop", "Стоп")
        } else {
            tr!("Start", "Старт")
        };
        line.child(div().flex_1())
            .child(
                Self::button(cx, 6, interval, Action::Interval, false)
                    .when(self.width < 625, |b| b.px_1())
                    .when(self.width >= 625, |b| b.child(icon(I::Timer)))
                    .tooltip(|w, cx| {
                        Tooltip::new(tr!("Change interval", "Изменить интервал")).build(w, cx)
                    }),
            )
            .child(
                Self::button(cx, 7, start, Action::Toggle, false)
                    .child(icon(if running { I::Square } else { I::Play }))
                    .when(!running, |b| {
                        b.bg(rgb(ORANGE))
                            .text_color(rgb(BG))
                            .hover(|b| b.bg(rgb(0xffa45d)).text_color(rgb(BG)))
                    })
                    .when(running, |b| b.bg(rgb(HOVER)).text_color(rgb(TEXT))),
            )
    }
    fn summary(&self) -> Div {
        let s = &self.stats;
        let latest = self.history.samples.back();
        let rates = latest.and_then(|s| s.rates);
        let mut line = row().gap_2();
        if !self.traffic {
            let available = if s.total == 0 {
                "—".to_owned()
            } else {
                format!("{:.2}%", s.success as f32 * 100. / s.total as f32)
            };
            let count = self
                .history
                .events
                .iter()
                .filter(|e| e.status == State::Offline && e.target == self.history.target)
                .count();
            line = line
                .child(metric(
                    tr!("Latest", "Сейчас"),
                    latency(latest.and_then(|s| s.ms())),
                    ORANGE,
                ))
                .child(metric(tr!("Average", "Среднее"), latency(s.average), TEXT))
                .child(metric("P95", latency(s.p95), TEXT))
                .child(metric(tr!("Jitter", "Джиттер"), latency(s.jitter), TEXT))
                .child(metric(tr!("Availability", "Доступность"), available, CYAN))
                .child(metric(
                    tr!("Outages", "Обрывы"),
                    count.to_string(),
                    if count == 0 { TEXT } else { LOST },
                ));
        } else {
            line = line
                .child(metric(
                    tr!("↓ Received", "↓ Получено"),
                    speed(rates.map(|r| r[0])),
                    CYAN,
                ))
                .child(metric(
                    tr!("↑ Sent", "↑ Отправлено"),
                    speed(rates.map(|r| r[1])),
                    ORANGE,
                ))
                .child(metric(
                    tr!("Peak", "Пик"),
                    speed((self.chart.peak > 0.).then_some(self.chart.peak)),
                    TEXT,
                ))
                .child(metric(tr!("Samples", "Замеры"), s.total.to_string(), TEXT));
        }
        line
    }
    fn chart_tabs(&self, cx: &Context<Self>) -> Div {
        let mut bar = row().gap_1().flex_wrap();
        if self.history.target != Target::Local {
            bar = bar.child(Self::button(
                cx,
                10,
                tr!("Latency", "Задержка"),
                Action::Graph(false),
                !self.traffic,
            ));
        }
        bar = bar
            .child(Self::button(
                cx,
                11,
                tr!("Traffic", "Трафик"),
                Action::Graph(true),
                self.traffic,
            ))
            .child(div().flex_1());
        for (i, name) in [
            tr!("5 min", "5 мин"),
            tr!("15 min", "15 мин"),
            tr!("1 h", "1 ч"),
            tr!("6 h", "6 ч"),
            tr!("Session", "Сеанс"),
        ]
        .into_iter()
        .enumerate()
        {
            bar = bar.child(Self::button(
                cx,
                20 + i,
                name,
                Action::Range(i),
                i == self.range,
            ));
        }
        bar
    }
    fn log(&self, short: bool, cx: &Context<Self>) -> Div {
        let len = self.history.events.len();
        let mut actions = row()
            .gap_1()
            .child(title(tr!("Events", "События")))
            .child(muted(format!(" · {len}")))
            .child(div().flex_1());
        if self.clearing {
            actions = actions
                .child(muted(tr!("Clear saved log?", "Очистить журнал?")))
                .child(Self::button(
                    cx,
                    30,
                    tr!("Cancel", "Отмена"),
                    Action::Cancel,
                    false,
                ))
                .child(
                    Self::button(cx, 31, tr!("Clear", "Очистить"), Action::Clear, false)
                        .text_color(rgb(LOST)),
                );
        } else {
            if len != 0 {
                actions = actions.child(Self::tool(
                    cx,
                    32,
                    tr!("Copy events", "Копировать события"),
                    Action::Copy,
                    I::Copy,
                ));
            }
            actions = actions.child(Self::tool(
                cx,
                33,
                tr!("Show log in Explorer", "Показать журнал в проводнике"),
                Action::Reveal,
                I::FolderOpen,
            ));
            if !self.history.samples.is_empty() && !self.writing {
                actions = actions.child(
                    Self::button(cx, 34, "CSV", Action::Export, false)
                        .child(icon(I::Download))
                        .tooltip(|w, cx| {
                            Tooltip::new(tr!("Save samples in range", "Сохранить замеры за период"))
                                .build(w, cx)
                        }),
                );
            }
            if self.polling.is_none() && !self.writing {
                actions = actions.child(Self::tool(
                    cx,
                    35,
                    tr!("Clear event log", "Очистить журнал"),
                    Action::Clear,
                    I::Trash,
                ));
            }
        }
        let panel = col().gap_1().child(actions);
        if len == 0 {
            return panel.child(muted(tr!(
                "Connection changes will appear here",
                "Здесь появятся изменения состояния связи"
            )));
        }
        let rows = uniform_list(
            "events",
            len,
            cx.processor(move |p, range: std::ops::Range<usize>, _, _| {
                range
                    .filter_map(|i| p.history.events.get(i))
                    .map(|e| {
                        let online = e.status == State::Online;
                        row()
                            .h(px(24.))
                            .child(muted(net::time(e.at, "%d.%m %H:%M:%S")).w(px(108.)))
                            .child(
                                row()
                                    .w(px(126.))
                                    .gap_1()
                                    .text_color(rgb(if online { CYAN } else { LOST }))
                                    .child(icon(if online { I::CircleCheck } else { I::X }))
                                    .child(e.status.label()),
                            )
                            .child(muted(e.target.label()))
                            .child(div().flex_1())
                            .child(muted(e.target.addresses()))
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .h(px((len.min(if short { 2 } else { 4 }) * 24) as f32))
        .w_full();
        panel.child(rows)
    }
}
impl Render for Panel {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = ((f32::from(w.viewport_size().width) - 52.) as usize).clamp(2, 1200);
        if self.width != width {
            self.width = width;
            self.refresh();
        }
        let target = self.history.target;
        let status = if !self.note.is_empty() {
            self.note.clone()
        } else if self.writing {
            tr!("Saving…", "Сохранение…").into()
        } else if target == Target::Local {
            tr!(
                "Physical adapters · no network requests",
                "Физические адаптеры · без сетевых запросов"
            )
            .into()
        } else {
            format!(
                "ICMP · {} · {}",
                target.addresses(),
                tr!("2 s timeout", "таймаут 2 с")
            )
        };
        let mut content = col()
            .px_4()
            .pt_2()
            .pb_3()
            .flex_1()
            .gap_2()
            .child(self.targets(cx))
            .child(self.summary())
            .child(self.chart_tabs(cx));
        if self.history.samples.is_empty() {
            content = content.child(
                col()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .bg(rgb(PANEL))
                    .rounded_md()
                    .gap_2()
                    .child(icon(I::Activity).text_color(rgb(ORANGE)).size(px(24.)))
                    .child(muted(if self.polling.is_some() {
                        tr!("Waiting for a sample…", "Ожидание замера…")
                    } else {
                        tr!(
                            "Choose a target and press Start",
                            "Выберите цель и нажмите «Старт»"
                        )
                    })),
            );
        } else {
            let peak = if self.traffic {
                speed(Some(self.chart.peak))
            } else {
                latency(Some(self.chart.peak))
            };
            let selected = self.cursor.and_then(|at| {
                self.history
                    .samples
                    .get(self.history.samples.partition_point(|s| s.at < at))
            });
            let detail = if let Some(s) = selected {
                let value = if self.traffic {
                    format!(
                        "↓ {}  ↑ {}",
                        speed(s.rates.map(|r| r[0])),
                        speed(s.rates.map(|r| r[1]))
                    )
                } else {
                    s.ping.map_or_else(
                        || State::Offline.label().to_string(),
                        |(i, v)| format!("{} · {}", net::ENDPOINTS[i].0, latency(Some(v))),
                    )
                };
                format!("{} · {value}", clock(s.at))
            } else if self.traffic {
                tr!("Click to inspect · ← →", "Нажмите для просмотра · ← →").into()
            } else {
                format!("{} · {peak}", tr!("Peak", "Пик"))
            };
            content = content
                .child(
                    graph(self.chart.clone(), self.traffic, self.cursor)
                        .cursor(CursorStyle::Crosshair)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|p, e: &MouseDownEvent, w, cx| {
                                let f = ((f32::from(e.position.x) - 23.)
                                    / (f32::from(w.viewport_size().width) - 46.))
                                    .clamp(0., 1.);
                                let at = p.chart.start
                                    + ((p.chart.end - p.chart.start) as f32 * f) as i64;
                                let samples = &p.history.samples;
                                let i = samples.partition_point(|s| s.at < at);
                                let pos = if i > 0
                                    && (i == samples.len()
                                        || at - samples[i - 1].at < samples[i].at - at)
                                    && samples[i - 1].at >= p.chart.start
                                {
                                    i - 1
                                } else {
                                    i
                                };
                                let next = samples.get(pos).map(|s| s.at);
                                p.cursor = if p.cursor == next { None } else { next };
                                w.focus(&p.focus, cx);
                                cx.notify();
                            }),
                        ),
                )
                .child(
                    row()
                        .child(muted(clock(self.chart.start)))
                        .child(div().flex_1())
                        .child(muted(detail))
                        .child(div().flex_1())
                        .child(muted(clock(self.chart.end))),
                );
        }
        col()
            .size_full()
            .track_focus(&self.focus)
            .text_size(px(13.))
            .font_family("Segoe UI")
            .text_color(rgb(TEXT))
            .bg(rgb(BG))
            .on_key_down(cx.listener(|p, e: &KeyDownEvent, w, cx| {
                match e.keystroke.key.as_str() {
                    "escape" if p.clearing => p.action(Action::Cancel, cx),
                    "escape" if p.cursor.take().is_some() => cx.notify(),
                    "escape" => w.remove_window(),
                    "left" => p.inspect(-1, cx),
                    "right" => p.inspect(1, cx),
                    "space" => p.action(Action::Toggle, cx),
                    "c" if e.keystroke.modifiers.control => p.action(Action::Copy, cx),
                    "s" if e.keystroke.modifiers.control => p.action(Action::Export, cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .child(
                TitleBar::new().bg(rgb(BG)).child(
                    row()
                        .pl_3()
                        .child(icon(I::Activity).text_color(rgb(ORANGE)))
                        .child(title(label("NetworkMonitor"))),
                ),
            )
            .child(content.child(self.log(w.viewport_size().height < px(500.), cx)))
            .child(
                row()
                    .h(px(32.))
                    .flex_shrink_0()
                    .px_4()
                    .bg(rgb(PANEL))
                    .child(muted(status)),
            )
    }
}

#[cfg(feature = "visual-tests")]
pub(crate) async fn exercise_network(cx: &mut AsyncApp) {
    let (window, view) = cx.update(open).await.unwrap();
    window
        .update(cx, |_, w, _| w.resize(window_size()))
        .unwrap();
    cx.background_executor()
        .timer(Duration::from_millis(100))
        .await;
    for name in ["network-empty", "network", "traffic", "network-clear"] {
        window
            .update(cx, |_, w, cx| {
                view.update(cx, |p, cx| {
                    match name {
                        "network" => {
                            for i in 0..=150 {
                                let latency = 14.
                                    + (i as f32 * 0.19).sin() * 3.
                                    + ((i * 71) % 19) as f32 / 4.
                                    + if i % 47 == 0 { 30. } else { 0. };
                                let down = (50..=54).contains(&i);
                                let rx = 450000.
                                    + 360000. * (i as f32 * 0.17).cos()
                                    + ((i * 99) % 28) as f32 * 6700.;
                                p.history.push(Sample {
                                    at: 1781607600000 + i * 2000,
                                    ping: (!down).then_some((0, latency)),
                                    rates: Some(if down { [0.; 2] } else { [rx, rx * 0.19] }),
                                    gap: i == 0,
                                });
                            }
                            assert_eq!(p.history.events.len(), 3);
                            p.refresh();
                        }
                        "traffic" => {
                            p.action(Action::Graph(true), cx);
                            p.inspect(-1, cx);
                            p.inspect(-1, cx);
                            assert_eq!(p.cursor, Some(p.chart.end - 2000));
                        }
                        "network-clear" => p.action(Action::Clear, cx),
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
    view.update(cx, |p, cx| {
        p.action(Action::Cancel, cx);
        p.action(Action::Target(Target::Local), cx);
        assert!(p.history.samples.is_empty() && p.history.target == Target::Local);
        p.action(Action::Toggle, cx);
    });
    for _ in 0..50 {
        cx.background_executor()
            .timer(Duration::from_millis(20))
            .await;
        if view.update(cx, |p, _| !p.history.samples.is_empty()) {
            break;
        }
    }
    view.update(cx, |p, cx| {
        assert!(!p.history.samples.is_empty());
        assert_eq!(p.history.events.len(), 3);
        assert_eq!(p.history.state(), State::Waiting);
        cx.notify();
    });
    window
        .update(cx, |_, w, cx| {
            w.draw(cx).clear(cx);
            w.render_to_image()
                .unwrap()
                .save("target/network-local.png")
                .unwrap();
        })
        .unwrap();
    view.update(cx, |p, cx| {
        p.action(Action::Toggle, cx);
        assert!(p.polling.is_none());
    });
    window.update(cx, |_, w, _| w.remove_window()).unwrap();
}
