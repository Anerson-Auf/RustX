use super::*;
use crate::clips::{
    Format,
    process::{self, Control},
    timeline::{Action, Edit, Source},
};
use std::{cell::Cell, rc::Rc};

type Area = Rc<Cell<Bounds<Pixels>>>;
#[derive(Clone, Copy, PartialEq)]
enum Drag {
    Start,
    End,
    Position,
    Crop((i32, i32)),
    Move((i32, i32), native::Rect),
}

pub struct Trim {
    edit: Edit,
    plan: Arc<Config>,
    frame: Option<Arc<RenderImage>>,
    preview: Option<Arc<Control>>,
    export: Option<Arc<Control>>,
    playing: bool,
    drag: Option<Drag>,
    screen: Area,
    track: Area,
}
impl Drop for Trim {
    fn drop(&mut self) {
        self.pause();
        if let Some(stop) = &self.export {
            stop.stop();
        }
    }
}
fn stamp(ms: u64) -> String {
    let time = format!(
        "{:02}:{:02}.{:03}",
        ms / 60000 % 60,
        ms / 1000 % 60,
        ms % 1000
    );
    if ms >= 3600000 {
        format!("{}:{time}", ms / 3600000)
    } else {
        time
    }
}
fn remember(area: &Area) -> impl IntoElement {
    let area = area.clone();
    canvas(move |b, _, _| area.set(b), |_, _, _, _| {})
        .absolute()
        .size_full()
}
fn fraction(p: Point<Pixels>, b: Bounds<Pixels>) -> (f32, f32) {
    (
        ((p.x - b.origin.x) / b.size.width.max(px(1.))).clamp(0., 1.),
        ((p.y - b.origin.y) / b.size.height.max(px(1.))).clamp(0., 1.),
    )
}
impl Trim {
    fn new(source: Source, action: Action, plan: Arc<Config>) -> Self {
        Self {
            edit: Edit::new(source, action, plan.sheet),
            plan,
            frame: None,
            preview: None,
            export: None,
            playing: false,
            drag: None,
            screen: Default::default(),
            track: Default::default(),
        }
    }
    fn pause(&mut self) {
        if let Some(stop) = self.preview.take() {
            stop.stop();
        }
        self.playing = false;
    }
    fn pixel(&self, pos: Point<Pixels>) -> (i32, i32) {
        let (x, y) = fraction(pos, self.screen.get());
        (
            (x * self.edit.source.width as f32).round() as i32,
            (y * self.edit.source.height as f32).round() as i32,
        )
    }
    fn begin(&mut self, pos: Point<Pixels>, shift: bool) {
        if self.export.is_some() {
            return;
        }
        let track = self.track.get();
        let src = &self.edit.source;
        if track.contains(&pos) {
            let x = fraction(pos, track).0;
            let dist =
                |ms: u64| (x - ms as f32 / src.duration as f32).abs() * f32::from(track.size.width);
            let a = dist(self.edit.start);
            let b = dist(self.edit.end);
            self.drag = Some(if a.min(b) > 10. {
                Drag::Position
            } else if a <= b {
                Drag::Start
            } else {
                Drag::End
            });
        } else if self.screen.get().contains(&pos) {
            let p = self.pixel(pos);
            self.drag = Some(match self.edit.crop {
                Some(r)
                    if !shift
                        && (r.x..r.x + r.w).contains(&p.0)
                        && (r.y..r.y + r.h).contains(&p.1) =>
                {
                    Drag::Move(p, r)
                }
                _ => Drag::Crop(p),
            });
        } else {
            return;
        }
        self.pause();
        self.motion(pos);
    }
    fn motion(&mut self, pos: Point<Pixels>) {
        let Some(drag) = self.drag else { return };
        let p = self.pixel(pos);
        let e = &mut self.edit;
        let ms =
            (fraction(pos, self.track.get()).0 as f64 * e.source.duration as f64).round() as u64;
        match drag {
            Drag::Crop(a) => e.set_crop(a, p),
            Drag::Move((x, y), mut r) => {
                r.x = (r.x + p.0 - x).clamp(0, e.source.width as i32 - r.w);
                r.y = (r.y + p.1 - y).clamp(0, e.source.height as i32 - r.h);
                e.crop = Some(r)
            }
            Drag::Start => e.set_in(ms),
            Drag::End => e.set_out(ms),
            Drag::Position => e.seek(ms),
        }
    }
    #[cfg(feature = "visual-tests")]
    pub(crate) fn demo(plan: Arc<Config>, sheet: bool) -> Self {
        let mut t = Self::new(
            Source::demo(),
            if sheet { Action::Sheet } else { Action::Video },
            plan,
        );
        t.frame = Some(editor::render(
            image::open("target/home.png").unwrap().into_rgba8(),
        ));
        t.edit.set_in(2350);
        t.edit.set_out(14800);
        t.edit.seek(6740);
        if !sheet {
            t.edit.set_crop((90, 98), (746, 408));
        }
        t
    }
}
impl Shell {
    pub(crate) fn pick_trim(&mut self, action: Action, plan: Arc<Config>, cx: &mut Cx) {
        if self.busy || self.trim.is_some() {
            return;
        }
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr!("Open a video or GIF", "Открыть видео или GIF").into()),
        });
        cx.spawn(async move |weak, cx| {
            if let Ok(Ok(Some(mut paths))) = picker.await
                && let Some(path) = paths.pop()
            {
                let _ = weak.update(cx, move |s, cx| s.load_trim(path, action, plan, cx));
            }
        })
        .detach();
    }
    pub(crate) fn load_trim(
        &mut self,
        path: PathBuf,
        action: Action,
        plan: Arc<Config>,
        cx: &mut Cx,
    ) {
        if self.trim.is_some() || self.recording.is_some() {
            return self.fail(
                tr!(
                    "Finish the current edit or recording first",
                    "Сначала завершите редактирование или запись"
                ),
                cx,
            );
        }
        self.run(
            tr!("Reading timeline…", "Читаю временную шкалу…"),
            cx,
            move || Source::open(&path),
            move |s, source, cx| {
                s.trim = Some(Trim::new(source, action, plan));
                s.preview_clip(false, cx)
            },
        );
    }
    pub(crate) fn close_trim(&mut self, cx: &mut Cx) {
        if let Some(t) = &self.trim
            && let Some(stop) = &t.export
        {
            stop.stop();
            return self.message(tr!("Cancelling…", "Отмена…"), cx);
        }
        if let Some(mut t) = self.trim.take()
            && let Some(old) = t.frame.take()
        {
            cx.drop_image(old, None)
        }
        self.message("", cx)
    }
    fn preview_clip(&mut self, play: bool, cx: &mut Cx) {
        let Some(t) = self.trim.as_mut() else { return };
        if t.export.is_some() {
            return;
        }
        t.pause();
        let e = &mut t.edit;
        if play && (e.pos < e.start || e.source.next(e.pos) >= e.end) {
            e.pos = e.start;
        }
        let (src, ms, end) = (e.source.clone(), e.pos, play.then_some(e.end));
        let stop = Arc::new(Control::default());
        t.preview = Some(stop.clone());
        t.playing = play;
        let (tx, rx) = async_channel::bounded(1);
        let token = stop.clone();
        self.message(
            if play {
                tr!(
                    "Silent preview · Space to pause",
                    "Просмотр без звука · пробел для паузы"
                )
            } else {
                ""
            },
            cx,
        );
        cx.spawn(async move |weak, cx| {
            // Coalesce rapid frame steps before starting a decoder.
            if !play {
                cx.background_executor()
                    .timer(Duration::from_millis(60))
                    .await;
                if stop.check().is_err() {
                    return;
                }
            }
            let job = cx
                .background_executor()
                .spawn(async move { process::preview(&src, ms, end, &token, &tx) });
            while let Ok((pos, pixels)) = rx.recv().await {
                if stop.check().is_err() {
                    return;
                }
                if weak
                    .update(cx, |s, cx| {
                        let Some(t) = s.trim.as_mut() else { return };
                        if let Some(old) = t.frame.replace(editor::render(pixels)) {
                            cx.drop_image(old, None);
                        }
                        t.edit.pos = pos;
                        cx.notify()
                    })
                    .is_err()
                {
                    return;
                }
            }
            let result = job.await;
            if stop.check().is_err() {
                return;
            }
            let _ = weak.update(cx, |s, cx| {
                if let Some(t) = s.trim.as_mut() {
                    t.playing = false;
                    t.preview = None;
                    match result {
                        Err(err) => s.fail(err, cx),
                        Ok(()) => s.message("", cx),
                    }
                }
            });
        })
        .detach()
    }
    pub(super) fn trim_key(&mut self, key: &str, shift: bool, cx: &mut Cx) {
        let Some(t) = self.trim.as_mut() else { return };
        if key == "escape" {
            return self.close_trim(cx);
        }
        if t.export.is_some() {
            return;
        }
        if t.drag.is_some() {
            return;
        }
        let e = &mut t.edit;
        match key {
            "space" if t.playing => {
                t.pause();
                return self.message("", cx);
            }
            "space" => return self.preview_clip(true, cx),
            "left" => e.seek(if shift {
                e.pos.saturating_sub(1000)
            } else {
                e.source.previous(e.pos)
            }),
            "right" => e.seek(if shift {
                e.pos + 1000
            } else {
                e.source.next(e.pos)
            }),
            "home" => e.seek(e.start),
            "end" => e.seek(e.source.previous(e.end)),
            "i" => e.set_in(e.pos),
            "o" => e.set_out(e.source.next(e.pos)),
            "r" => e.reset(),
            "c" => {
                e.crop = None;
                cx.notify();
                return;
            }
            "enter" => return self.export_trim(cx),
            _ => return,
        }
        self.preview_clip(false, cx)
    }
    fn export_trim(&mut self, cx: &mut Cx) {
        let Some(t) = self.trim.as_mut() else { return };
        if t.export.is_some() || self.busy {
            return;
        }
        t.pause();
        t.drag = None;
        let edit = t.edit.clone();
        let plan = t.plan.clone();
        let token = Arc::new(Control::default());
        t.export = Some(token.clone());
        let update = token.clone();
        cx.spawn(async move |weak, cx| {
            while update.check().is_ok() {
                cx.background_executor()
                    .timer(Duration::from_millis(200))
                    .await;
                if update.check().is_err() || weak.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        })
        .detach();
        self.busy = true;
        self.message(
            tr!(
                "Exporting a local copy · Esc to cancel",
                "Сохраняю копию · Esc для отмены"
            ),
            cx,
        );
        let job = cx.background_spawn(async move {
            let out = process::export(&edit, &plan, &token);
            token.stop();
            out
        });
        cx.spawn(async move |weak, cx| {
            let out = job.await;
            let _ = weak.update(cx, move |s, cx| {
                s.busy = false;
                if let Some(t) = s.trim.as_mut() {
                    t.export = None;
                }
                match out {
                    Ok(path) => {
                        s.close_trim(cx);
                        s.local_files(vec![path], cx)
                    }
                    Err(err) => s.fail(err, cx),
                }
            });
        })
        .detach()
    }
}
impl Trim {
    pub(super) fn header(&self, cx: &Cx) -> Div {
        let file = self
            .edit
            .source
            .path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let mut r = row()
            .px_3()
            .py_2()
            .child(tool(
                cx,
                "trim-exit",
                tr!("Back · Esc", "Назад · Esc"),
                I::Undo2,
                |s, cx| s.close_trim(cx),
            ))
            .child(title(if self.edit.sheet {
                label("VideoThumbnailer")
            } else {
                tr!("Trim", "Обрезка")
            }))
            .child(
                div()
                    .flex_1()
                    .truncate()
                    .text_color(rgb(MUTED))
                    .text_size(px(13.))
                    .child(file),
            );
        if let Some(job) = &self.export {
            r = r.child(muted(format!("{}%", job.percent()))).child(btn(
                cx,
                "cancel-trim",
                tr!("Cancel", "Отмена"),
                I::Square,
                |s, cx| s.close_trim(cx),
            ));
        } else {
            r = r
                .child(tool(
                    cx,
                    "trim-reset",
                    tr!(
                        "Reset range and crop · R",
                        "Сбросить интервал и кадрирование · R"
                    ),
                    I::RotateCcw,
                    |s, cx| s.trim_key("r", false, cx),
                ))
                .child(primary(btn(
                    cx,
                    "clip-export",
                    tr!("Save copy", "Сохранить копию"),
                    I::Download,
                    |s, cx| s.export_trim(cx),
                )));
        }
        r
    }
    fn surface(&self, w: &Window) -> Div {
        let e = &self.edit;
        let vw = f32::from(w.viewport_size().width) - 44.;
        let vh = (f32::from(w.viewport_size().height) - 279.).max(80.);
        let (iw, ih) = (e.source.width as f32, e.source.height as f32);
        let scale = (vw / iw).min(vh / ih);
        let mut preview = div()
            .relative()
            .w(px(iw * scale))
            .h(px(ih * scale))
            .cursor(CursorStyle::Crosshair)
            .child(remember(&self.screen));
        if let Some(frame) = &self.frame {
            preview = preview.child(img(frame.clone()).size_full().object_fit(ObjectFit::Fill));
        } else {
            preview = preview.child(
                div()
                    .size_full()
                    .bg(rgb(PANEL))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(muted(if self.preview.is_some() {
                        tr!("Loading preview…", "Загрузка кадра…")
                    } else {
                        tr!("No preview", "Нет кадра")
                    })),
            );
        }
        if let Some(crop) = e.crop {
            let rect = |x: i32, y: i32, w: i32, h: i32| {
                div()
                    .absolute()
                    .left(px(x as f32 * scale))
                    .top(px(y as f32 * scale))
                    .w(px(w as f32 * scale))
                    .h(px(h as f32 * scale))
            };
            let (x, y, a, b) = (crop.x, crop.y, crop.w, crop.h);
            let (sw, sh) = (iw as i32, ih as i32);
            for shade in [
                rect(0, 0, sw, y),
                rect(0, y + b, sw, sh - y - b),
                rect(0, y, x, b),
                rect(x + a, y, sw - x - a, b),
            ] {
                preview = preview.child(shade.bg(rgba(0x07080bbd)));
            }
            preview = preview.child(rect(x, y, a, b).border_1().border_color(rgb(ORANGE)));
        }
        row()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .justify_center()
            .bg(rgb(0x07080b))
            .rounded_md()
            .child(preview)
    }
    fn timeline(&self) -> Div {
        let e = &self.edit;
        let ratio = |ms: u64| ms as f32 / e.source.duration as f32;
        let (start, end, at) = (ratio(e.start), ratio(e.end), ratio(e.pos));
        let mut track = div()
            .relative()
            .w_full()
            .h(px(38.))
            .rounded_md()
            .bg(rgb(HOVER))
            .cursor_pointer()
            .child(remember(&self.track))
            .child(
                div()
                    .absolute()
                    .left(relative(start))
                    .right(relative(1. - end))
                    .h_full()
                    .bg(rgb(0x57351e))
                    .border_y_1()
                    .border_color(rgb(ORANGE)),
            );
        for i in 1..60 {
            track = track.child(
                div()
                    .absolute()
                    .left(relative(i as f32 / 60.))
                    .top(px(5.))
                    .w(px(1.))
                    .h(px(if i % 5 == 0 { 13. } else { 6. }))
                    .bg(rgba(0xffffff50)),
            );
        }
        for left in [start, end] {
            track = track.child(
                div()
                    .absolute()
                    .left(relative(left))
                    .ml(px(-4.))
                    .w(px(8.))
                    .h_full()
                    .rounded_sm()
                    .bg(rgb(ORANGE))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(div().w(px(2.)).h(px(12.)).bg(rgb(0x47250b))),
            );
        }
        track.child(
            div()
                .absolute()
                .left(relative(at))
                .ml(px(-1.))
                .w(px(2.))
                .h_full()
                .bg(rgb(TEXT))
                .child(
                    div()
                        .ml(px(-3.))
                        .w(px(8.))
                        .h(px(6.))
                        .rounded_sm()
                        .bg(rgb(TEXT)),
                ),
        )
    }
    fn controls(&self, cx: &Cx) -> Div {
        let e = &self.edit;
        let action = |key: &'static str, name: String, hint: &'static str| {
            button(
                cx,
                ("trim", key.as_bytes()[0] as usize),
                hint,
                move |s, cx| s.trim_key(key, false, cx),
            )
            .bg(rgb(PANEL))
            .text_color(rgb(TEXT))
            .child(name)
            .tooltip(move |w, cx| Tooltip::new(hint).build(w, cx))
        };
        row()
            .gap_1()
            .child(
                tool(
                    cx,
                    "play-fragment",
                    if self.playing {
                        tr!("Pause · Space", "Пауза · Пробел")
                    } else {
                        tr!("Play selection · Space", "Фрагмент · Пробел")
                    },
                    if self.playing { I::Pause } else { I::Play },
                    |s, cx| s.trim_key("space", false, cx),
                )
                .text_color(rgb(ORANGE)),
            )
            .child(action(
                "left",
                "−1".into(),
                tr!("Previous frame · ←", "Предыдущий кадр · ←"),
            ))
            .child(action(
                "right",
                "+1".into(),
                tr!("Next frame · →", "Следующий кадр · →"),
            ))
            .child(div().text_size(px(13.)).pl_1().child(stamp(e.pos)))
            .child(div().flex_1())
            .child(action(
                "i",
                format!("I   {}", stamp(e.start)),
                tr!("Set start here · I", "Начало здесь · I"),
            ))
            .child(action(
                "o",
                format!("O   {}", stamp(e.end)),
                tr!(
                    "Include through this frame · O",
                    "Конец после этого кадра · O"
                ),
            ))
            .child(
                div()
                    .pl_1()
                    .text_color(rgb(ORANGE))
                    .text_size(px(13.))
                    .child(stamp(e.end - e.start)),
            )
    }
    fn options(&self, cx: &Cx) -> Div {
        let e = &self.edit;
        let mut row = row().gap_1();
        if e.sheet {
            let layout = e.layout;
            for (idx, n) in [2, 3, 4, 5].into_iter().enumerate() {
                row = row.child(chip(
                    cx,
                    ("grid", idx),
                    format!("{n}×{n}"),
                    layout.columns == n && layout.count == n * n,
                    move |s, cx| {
                        s.trim_change(cx, |e| {
                            e.layout.columns = n;
                            e.layout.count = n * n;
                        })
                    },
                ));
            }
            row = row.child(div().flex_1()).child(muted(tr_format!(
                "Frames {} · Columns {}",
                "Кадры {} · Столбцы {}",
                layout.count,
                layout.grid().0
            )));
        } else {
            for (i, (fmt, name)) in [
                (Format::Mp4, "MP4"),
                (Format::Gif, "GIF"),
                (Format::Frame, "PNG"),
            ]
            .into_iter()
            .enumerate()
            {
                row = row.child(chip(
                    cx,
                    ("trim-type", i),
                    name,
                    e.format == fmt,
                    move |s, cx| {
                        s.trim_change(cx, |e| {
                            e.format = fmt;
                            e.copy = false;
                        })
                    },
                ));
            }
            if e.source.can_copy(e) {
                row = row.child(chip(
                    cx,
                    "trim-copy",
                    if e.format == Format::Gif {
                        tr!("Lossless", "Без потерь")
                    } else {
                        tr!("Keyframes", "Ключевые")
                    },
                    e.copy,
                    |s, cx| s.trim_change(cx, |e| e.copy = !e.copy),
                ));
            }
            if e.source.audio && e.format == Format::Mp4 {
                row = row.child(chip(
                    cx,
                    "trim-mute",
                    tr!("Mute", "Без звука"),
                    e.mute,
                    |s, cx| s.trim_change(cx, |e| e.mute = !e.mute),
                ));
            }
            let (a, b) = e.dimensions();
            row = row.child(div().flex_1()).child(muted(format!("{a} × {b}")));
        }
        if e.crop.is_some() {
            row = row.child(
                tool(
                    cx,
                    "trim-crop",
                    tr!("Clear crop · C", "Убрать кадрирование · C"),
                    I::Crop,
                    |s, cx| s.trim_key("c", false, cx),
                )
                .text_color(rgb(ORANGE)),
            );
        }
        row
    }
    pub(super) fn body(&self, w: &Window, cx: &Cx) -> Div {
        let mut root = col()
            .gap_2()
            .flex_1()
            .child(self.surface(w))
            .child(self.controls(cx))
            .child(self.timeline())
            .child(self.options(cx));
        if self.export.is_some() {
            return root.opacity(0.65);
        }
        root = root
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, e: &MouseDownEvent, w, cx| {
                    if let Some(t) = &mut s.trim {
                        t.begin(e.position, e.modifiers.shift);
                        if t.drag.is_some() {
                            w.focus(&s.focus, cx);
                            cx.notify();
                        }
                    }
                }),
            )
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
                if let Some(t) = &mut s.trim
                    && t.drag.is_some()
                {
                    if e.pressed_button == Some(MouseButton::Left) {
                        t.motion(e.position);
                        cx.notify();
                    } else {
                        s.release_trim(cx);
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|s, _, _, cx| s.release_trim(cx)),
            );
        root
    }
    pub(super) fn hint(&self) -> &'static str {
        let e = &self.edit;
        if e.copy && e.format == Format::Mp4 {
            tr!(
                "Keyframe copy can include earlier frames. Turn it off for an exact cut.",
                "Начало с ключевого кадра может добавить лишние кадры. Для точной обрезки отключите режим."
            )
        } else if e.crop.is_some() {
            tr!(
                "Drag to move the crop · Shift + drag to redraw · C to clear",
                "Двигайте рамку · Shift для новой рамки · C для сброса"
            )
        } else if e.format == Format::Frame {
            tr!(
                "PNG saves the current frame · Drag on the image to crop",
                "PNG сохранит текущий кадр · Выделите область мышью"
            )
        } else {
            tr!(
                "Drag the orange handles to trim · Drag on the image to crop · Space to play",
                "Маркеры меняют интервал · Выделите область на кадре · Пробел для просмотра"
            )
        }
    }
}

impl Shell {
    fn trim_change(&mut self, cx: &mut Cx, change: impl FnOnce(&mut Edit)) {
        if let Some(t) = &mut self.trim
            && t.export.is_none()
        {
            change(&mut t.edit);
            cx.notify()
        }
    }
    fn release_trim(&mut self, cx: &mut Cx) {
        match self.trim.as_mut().and_then(|t| t.drag.take()) {
            Some(Drag::Position | Drag::Start | Drag::End) => self.preview_clip(false, cx),
            Some(_) => self.message("", cx),
            _ => {}
        }
    }
}

#[cfg(feature = "visual-tests")]
impl Trim {
    pub(crate) fn exercise(&mut self) {
        let track = self.track.get();
        let screen = self.screen.get();
        assert!(screen.size.width > px(60.) && screen.size.height > px(50.));
        assert!(track.size.width > px(480.) && screen.bottom() < track.origin.y);
        let at = |part: f32| {
            point(
                track.origin.x + track.size.width * part,
                track.origin.y + px(10.),
            )
        };
        self.begin(
            at(self.edit.start as f32 / self.edit.source.duration as f32),
            false,
        );
        self.motion(at(0.25));
        assert!(self.edit.start.abs_diff(4550) <= 1);
        self.drag = None;
        self.begin(at(0.5), false);
        assert!(self.edit.pos.abs_diff(9100) <= 1);
        self.drag = None;
        self.begin(screen.origin + point(px(1.), px(1.)), true);
        self.motion(screen.center());
        let c = self.edit.crop.unwrap();
        assert!(c.w.abs_diff(412) < 16 && c.h.abs_diff(284) < 16);
        assert!(!self.edit.copy);
    }
}

#[cfg(feature = "visual-tests")]
pub(crate) async fn exercise_export(shell: &Entity<Shell>, cx: &mut AsyncApp) {
    let dir = tempfile::tempdir_in("target").unwrap();
    let path = dir.path().join("timeline.gif");
    let mut encoder = gif::Encoder::new(
        std::fs::File::create_new(&path).unwrap(),
        80,
        60,
        &[251, 50, 20, 40, 220, 120],
    )
    .unwrap();
    for i in 0..8 {
        encoder
            .write_frame(&gif::Frame {
                width: 80,
                height: 60,
                delay: 12,
                buffer: std::borrow::Cow::Owned(vec![i % 2; 80 * 60]),
                ..Default::default()
            })
            .unwrap();
    }
    encoder.into_inner().unwrap();
    let input = std::fs::read(&path).unwrap();
    shell.update(cx, |s, cx| {
        let mut plan = s.config.snapshot(None);
        let config = Arc::make_mut(&mut plan);
        config.folder = dir.path().into();
        config.auto = true;
        s.load_trim(path.clone(), Action::Gif, plan, cx);
    });
    for _ in 0..100 {
        if shell.update(cx, |s, _| {
            s.trim
                .as_ref()
                .is_some_and(|t| t.frame.is_some() && t.preview.is_none())
        }) {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(25))
            .await;
    }
    shell.update(cx, |s, cx| {
        let t = s.trim.as_mut().expect("GIF loaded");
        assert!(t.frame.is_some() && t.preview.is_none(), "{}", s.status);
        t.edit.set_in(120);
        t.edit.set_out(720);
        s.trim_key("space", false, cx);
    });
    for _ in 0..100 {
        if shell.update(cx, |s, _| {
            s.trim
                .as_ref()
                .is_some_and(|t| t.edit.pos > 120 && !t.playing)
        }) {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(25))
            .await;
    }
    shell.update(cx, |s, cx| {
        let t = s.trim.as_ref().unwrap();
        assert!(
            !t.playing && t.edit.pos > 120 && t.edit.pos < 720,
            "{}",
            s.status
        );
        s.trim_key("enter", false, cx);
    });
    for _ in 0..100 {
        if shell.update(cx, |s, _| !s.busy) {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(25))
            .await;
    }
    let file = shell.update(cx, |s, _| {
        assert!(s.trim.is_none() && !s.busy, "{}", s.status);
        assert!(s.config.history[0].url.is_none());
        s.config.history[0].path.clone()
    });
    assert_eq!(Source::open(&file).unwrap().duration, 600);
    assert_eq!(input, std::fs::read(&path).unwrap());
    assert_eq!(dir.path().read_dir().unwrap().count(), 2);
    eprintln!("Timeline: GIF decoded, played and trimmed to 600 ms, original intact");
}
