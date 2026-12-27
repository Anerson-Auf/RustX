use super::*;
fn control(
    cx: &Context<Panel>,
    a: Action,
    name: impl Into<SharedString>,
    on: bool,
) -> Stateful<Div> {
    let text = name.into();
    row()
        .id(SharedString::from(format!("sprite-{a:?}")))
        .aria_label(text.clone())
        .tab_index(0)
        .cursor_pointer()
        .flex_shrink_0()
        .justify_center()
        .gap_0()
        .h(px(28.))
        .rounded_md()
        .border_1()
        .border_color(transparent_black())
        .text_color(rgb(MUTED))
        .when(on, |b| {
            b.bg(rgb(0x39271d))
                .border_color(rgb(0x99501c))
                .text_color(rgb(ORANGE))
        })
        .hover(|b| b.bg(rgb(HOVER)).text_color(rgb(TEXT)))
        .active(|b| b.opacity(0.7))
        .focus(|b| b.border_color(rgb(ORANGE)))
        .on_click(cx.listener(move |p, _, w, cx| p.act(a, w, cx)))
        .on_key_down(cx.listener(move |p, e: &KeyDownEvent, w, cx| {
            if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                cx.stop_propagation();
                p.act(a, w, cx)
            }
        }))
        .tooltip(move |w, cx| Tooltip::new(text.clone()).build(w, cx))
}
fn glyph(
    cx: &Context<Panel>,
    a: Action,
    name: impl Into<SharedString>,
    i: I,
    on: bool,
) -> Stateful<Div> {
    control(cx, a, name, on).w(px(28.)).child(icon(i))
}
fn text(cx: &Context<Panel>, a: Action, name: impl Into<SharedString>, on: bool) -> Stateful<Div> {
    let name = name.into();
    control(cx, a, name.clone(), on).px_2().child(name)
}
fn band() -> Div {
    row()
        .gap(px(2.))
        .flex_shrink_0()
        .bg(rgb(PANEL))
        .h(px(38.))
        .px_2()
}
fn sep() -> Div {
    div().w(px(1.)).h(px(16.)).mx_1().bg(rgb(LINE))
}
fn tools() -> [(Tool, I, &'static str); 10] {
    [
        (Tool::Pen, I::Pencil, tr!("Pencil · B", "Карандаш · B")),
        (Tool::Erase, I::Eraser, tr!("Eraser · E", "Ластик · E")),
        (
            Tool::Fill,
            I::PaintBucket,
            tr!("Flood fill · G", "Заливка · G"),
        ),
        (Tool::Pick, I::Pipette, tr!("Eyedropper · I", "Пипетка · I")),
        (Tool::Line, I::Slash, tr!("Line · L", "Линия · L")),
        (
            Tool::Rect,
            I::RectangleHorizontal,
            tr!("Rectangle · R", "Прямоугольник · R"),
        ),
        (Tool::Oval, I::Circle, tr!("Ellipse · O", "Эллипс · O")),
        (Tool::Select, I::Scan, tr!("Select · M", "Выделить · M")),
        (
            Tool::Move,
            I::Move,
            tr!("Move selection · V", "Сдвинуть область · V"),
        ),
        (Tool::Pan, I::Hand, tr!("Pan · H", "Панорама · H")),
    ]
}
impl Panel {
    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let key = e.keystroke.key.as_str();
        let m = e.keystroke.modifiers;
        let field = self.field.focus_handle(cx).is_focused(w);
        let dims = self.dimensions.focus_handle(cx).is_focused(w);
        let a = if key == "escape" {
            A::Cancel
        } else if field || dims {
            if key != "enter" {
                return;
            }
            if field { A::Hex } else { A::New }
        } else if m.control {
            match key {
                "s" => A::Save(Format::Project),
                "o" => A::Open,
                "n" => A::New,
                "z" if !m.shift => A::Undo,
                "y" | "z" => A::Redo,
                "a" => A::All,
                "c" => A::Copy,
                "v" => A::Paste,
                "x" => A::Cut,
                "d" => A::Insert(true),
                _ => return,
            }
        } else {
            match key {
                "b" => A::Use(Tool::Pen),
                "e" => A::Use(Tool::Erase),
                "g" => A::Use(Tool::Fill),
                "i" => A::Use(Tool::Pick),
                "l" => A::Use(Tool::Line),
                "r" => A::Use(Tool::Rect),
                "o" => A::Use(Tool::Oval),
                "m" => A::Use(Tool::Select),
                "v" => A::Use(Tool::Move),
                "h" => A::Use(Tool::Pan),
                "x" => A::Swap,
                "delete" | "backspace" => A::Clear,
                "space" => A::Play,
                "left" => A::Next(false),
                "right" => A::Next(true),
                "0" => A::Fit,
                "[" => A::Size(-1),
                "]" => A::Size(1),
                _ => return,
            }
        };
        self.act(a, w, cx);
        cx.stop_propagation()
    }
    fn header(&self, compact: bool, cx: &Context<Self>) -> Div {
        let mut bar = band()
            .child(
                div().w(px(82.)).child(
                    Input::new(&self.dimensions)
                        .aria_label(tr!("New sprite size", "Размер нового холста")),
                ),
            )
            .child(glyph(
                cx,
                A::New,
                tr!("New sprite · Ctrl+N", "Новый холст · Ctrl+N"),
                I::Plus,
                false,
            ))
            .child(glyph(
                cx,
                A::Open,
                tr!(
                    "Open image or project · Ctrl+O",
                    "Изображение или проект · Ctrl+O"
                ),
                I::FolderOpen,
                false,
            ))
            .child(glyph(
                cx,
                A::Save(Format::Project),
                tr!(
                    "Save .sxpixel as… · Ctrl+S",
                    "Сохранить .sxpixel как… · Ctrl+S"
                ),
                I::Save,
                self.dirty,
            ))
            .child(sep())
            .child(glyph(
                cx,
                A::Undo,
                tr!("Undo · Ctrl+Z", "Отменить · Ctrl+Z"),
                I::Undo2,
                false,
            ))
            .child(glyph(
                cx,
                A::Redo,
                tr!("Redo · Ctrl+Y", "Повторить · Ctrl+Y"),
                I::Redo2,
                false,
            ));
        if !compact {
            bar = bar
                .child(sep())
                .child(glyph(
                    cx,
                    A::Cut,
                    tr!("Cut · Ctrl+X", "Вырезать · Ctrl+X"),
                    I::Scissors,
                    false,
                ))
                .child(glyph(
                    cx,
                    A::Copy,
                    tr!("Copy · Ctrl+C", "Копировать · Ctrl+C"),
                    I::Copy,
                    false,
                ))
                .child(glyph(
                    cx,
                    A::Paste,
                    tr!("Paste · Ctrl+V", "Вставить · Ctrl+V"),
                    I::Clipboard,
                    false,
                ))
        }
        bar.child(glyph(
            cx,
            A::Crop,
            tr!(
                "Crop all layers to selection",
                "Обрезать все слои по выделению"
            ),
            I::Crop,
            false,
        ))
        .child(glyph(
            cx,
            A::Flip(false),
            tr!("Flip horizontally", "Отразить по горизонтали"),
            I::FlipHorizontal2,
            false,
        ))
        .child(glyph(
            cx,
            A::Flip(true),
            tr!("Flip vertically", "Отразить по вертикали"),
            I::FlipVertical2,
            false,
        ))
        .child(glyph(
            cx,
            A::Rotate,
            tr!("Rotate all layers 90°", "Повернуть все слои на 90°"),
            I::RotateCw,
            false,
        ))
        .child(div().flex_1())
        .when(!compact, |b| b.child(muted(tr!("Export", "Экспорт"))))
        .child(text(cx, A::Save(Format::Png), "PNG", false))
        .child(text(cx, A::Save(Format::Gif), "GIF", false))
        .child(text(
            cx,
            A::Save(Format::Sheet),
            tr!("Sheet", "Лента"),
            false,
        ))
    }
    fn options(&self, compact: bool, cx: &Context<Self>) -> Div {
        let mirror = ["–", "X", "Y", "XY"][self.mirror as usize];
        band()
            .bg(rgb(BG))
            .child(glyph(
                cx,
                A::Size(-1),
                tr!("Smaller brush · [", "Уменьшить кисть · ["),
                I::Minus,
                false,
            ))
            .child(muted(format!("{} px", self.radius)))
            .child(glyph(
                cx,
                A::Size(1),
                tr!("Larger brush · ]", "Увеличить кисть · ]"),
                I::Plus,
                false,
            ))
            .child(text(cx, A::Solid, tr!("Filled", "Заливка"), self.solid))
            .child(text(
                cx,
                A::Mirror,
                tr_format!("Mirror {mirror}", "Симметрия {mirror}"),
                self.mirror > 0,
            ))
            .child(glyph(
                cx,
                A::Grid,
                tr!("Pixel grid from 6×", "Сетка от 6×"),
                I::Grid2x2,
                self.grid,
            ))
            .child(div().flex_1())
            .when(!compact, |b| {
                b.child(muted(tr!(
                    "Alt · pick color     X · swap",
                    "Alt · пипетка     X · сменить цвет"
                )))
                .child(sep())
            })
            .child(glyph(
                cx,
                A::Zoom(false),
                tr!("Zoom out", "Отдалить"),
                I::ZoomOut,
                false,
            ))
            .child(glyph(
                cx,
                A::Fit,
                tr!("Fit · 0", "Вписать · 0"),
                I::Maximize2,
                self.zoom.is_none(),
            ))
            .child(glyph(
                cx,
                A::Zoom(true),
                tr!("Zoom in", "Приблизить"),
                I::ZoomIn,
                false,
            ))
    }
    fn colors(&self, cx: &Context<Self>) -> Div {
        let mut pane = col().gap_1().flex_shrink_0().child(
            row()
                .gap_1()
                .child(
                    control(
                        cx,
                        A::Swap,
                        tr!("Swap colors · X", "Сменить цвет · X"),
                        false,
                    )
                    .w(px(34.))
                    .child(
                        div()
                            .size(px(16.))
                            .rounded_sm()
                            .bg(rgba(u32::from_be_bytes(self.secondary.0))),
                    )
                    .child(
                        div()
                            .size(px(16.))
                            .rounded_sm()
                            .bg(rgba(u32::from_be_bytes(self.color.0))),
                    ),
                )
                .child(
                    div()
                        .flex_1()
                        .child(Input::new(&self.field).aria_label(tr!("Hex color", "Цвет HEX"))),
                )
                .child(glyph(
                    cx,
                    A::Hex,
                    tr!("Apply and add to palette", "Применить и добавить в палитру"),
                    I::Check,
                    false,
                )),
        );
        for (r, chunk) in self
            .doc
            .palette
            .iter()
            .skip(self.page * 24)
            .take(24)
            .collect::<Vec<_>>()
            .chunks(6)
            .enumerate()
        {
            let mut line = row().gap(px(3.));
            for (i, &&c) in chunk.iter().enumerate() {
                let selected = c == self.color;
                line = line.child(
                    control(
                        cx,
                        A::Pick(self.page * 24 + r * 6 + i),
                        format!("#{}", hex(c)),
                        false,
                    )
                    .size(px(27.))
                    .p(px(2.))
                    .when(selected, |b| b.border_color(rgb(TEXT)))
                    .child(
                        div()
                            .rounded_sm()
                            .size_full()
                            .bg(rgba(u32::from_be_bytes(c.0))),
                    ),
                );
            }
            pane = pane.child(line)
        }
        if self.doc.palette.len() > 24 {
            pane = pane.child(text(
                cx,
                A::Page,
                tr_format!(
                    "Palette {}/{} ›",
                    "Палитра {}/{} ›",
                    self.page + 1,
                    self.doc.palette.len().div_ceil(24)
                ),
                false,
            ))
        }
        pane
    }
    fn sidebar(&self, cx: &Context<Self>) -> Div {
        let layer = self.doc.current();
        let mut layers = col().gap(px(2.)).flex_shrink_0();
        for (i, l) in self.doc.layers.iter().enumerate().rev() {
            layers = layers.child(
                row()
                    .gap_0()
                    .child(glyph(
                        cx,
                        A::Toggle(i),
                        tr!("Visibility", "Видимость"),
                        if l.visible { I::Eye } else { I::EyeOff },
                        false,
                    ))
                    .child(
                        control(cx, A::Layer(i), l.name.clone(), i == self.doc.layer)
                            .flex_1()
                            .justify_start()
                            .px_1()
                            .child(div().truncate().child(l.name.clone()))
                            .when(l.reference, |b| b.child(icon(I::Pin)))
                            .when(l.locked, |b| b.child(icon(I::Lock))),
                    ),
            );
        }
        let head = row()
            .gap_0()
            .flex_shrink_0()
            .child(muted(tr!("Layers", "Слои")).flex_1())
            .child(glyph(
                cx,
                A::Add(false),
                tr!("Add layer", "Добавить слой"),
                I::Plus,
                false,
            ))
            .child(glyph(
                cx,
                A::Add(true),
                tr!("Duplicate layer", "Дублировать слой"),
                I::CopyPlus,
                false,
            ))
            .child(glyph(
                cx,
                A::Remove,
                tr!("Delete layer", "Удалить слой"),
                I::Trash,
                false,
            ));
        let opts = row()
            .gap_0()
            .flex_shrink_0()
            .child(glyph(
                cx,
                A::Raise(true),
                tr!("Move layer up", "Поднять слой"),
                I::ChevronUp,
                false,
            ))
            .child(glyph(
                cx,
                A::Raise(false),
                tr!("Move layer down", "Опустить слой"),
                I::ChevronDown,
                false,
            ))
            .child(glyph(
                cx,
                A::Lock,
                tr!("Lock or unlock", "Блокировка слоя"),
                I::Lock,
                layer.locked,
            ))
            .child(div().flex_1())
            .child(
                control(
                    cx,
                    A::Opacity,
                    tr!("Layer opacity", "Непрозрачность слоя"),
                    false,
                )
                .px_1()
                .child(format!("{}%", (layer.opacity as u32 * 100 + 127) / 255)),
            );
        col().w(px(198.)).flex_shrink_0().bg(rgb(PANEL)).child(
            col()
                .id("pixel-sidebar")
                .overflow_y_scroll()
                .flex_1()
                .p_2()
                .gap_1()
                .child(self.colors(cx))
                .child(div().h(px(1.)).bg(rgb(LINE)).flex_shrink_0())
                .child(head)
                .child(opts)
                .child(layers),
        )
    }
    fn timeline(&self, compact: bool, cx: &Context<Self>) -> Div {
        let playing = self.playing.is_some();
        let frame = self.doc.frame;
        let n = self.doc.times.len();
        let mut bar = band()
            .child(glyph(
                cx,
                A::Play,
                tr!("Play or pause · Space", "Пуск или пауза · Пробел"),
                if playing { I::Pause } else { I::Play },
                playing,
            ))
            .child(glyph(
                cx,
                A::Next(false),
                tr!("Previous frame · ←", "Предыдущий кадр · ←"),
                I::ChevronLeft,
                false,
            ))
            .child(muted(format!("{} / {}", frame + 1, n)))
            .child(glyph(
                cx,
                A::Next(true),
                tr!("Next frame · →", "Следующий кадр · →"),
                I::ChevronRight,
                false,
            ))
            .child(sep())
            .child(glyph(
                cx,
                A::Insert(false),
                tr!("Blank frame", "Пустой кадр"),
                I::Plus,
                false,
            ))
            .child(glyph(
                cx,
                A::Insert(true),
                tr!("Duplicate frame · Ctrl+D", "Дублировать кадр · Ctrl+D"),
                I::CopyPlus,
                false,
            ))
            .child(glyph(
                cx,
                A::Delete,
                tr!("Remove frame", "Удалить кадр"),
                I::Trash,
                false,
            ));
        let start = frame.saturating_sub(2).min(n.saturating_sub(5));
        if !compact {
            bar = bar.child(sep());
            for i in start..(start + 5).min(n) {
                bar = bar.child(text(cx, A::Frame(i), (i + 1).to_string(), i == frame))
            }
        }
        bar.child(div().flex_1())
            .child(glyph(
                cx,
                A::Onion,
                tr!(
                    "Show previous frame underneath",
                    "Показывать предыдущий кадр под текущим"
                ),
                I::Layers,
                self.onion,
            ))
            .child(glyph(
                cx,
                A::Delay(-10),
                tr!("Shorten frame", "Уменьшить время кадра"),
                I::Minus,
                false,
            ))
            .child(muted(format!(
                "{} {}",
                self.doc.times[frame],
                tr!("ms", "мс")
            )))
            .child(glyph(
                cx,
                A::Delay(10),
                tr!("Extend frame", "Увеличить время кадра"),
                I::Plus,
                false,
            ))
    }
    fn status(&self, cx: &Context<Self>) -> Div {
        let bar = band().bg(rgb(BG)).h(px(32.)).gap_2();
        if self.ask.is_some() {
            return bar
                .child(
                    muted(tr!(
                        "Discard unsaved edits?",
                        "Сбросить несохранённые изменения?"
                    ))
                    .flex_1(),
                )
                .child(text(cx, A::Cancel, tr!("Cancel", "Отмена"), false))
                .child(text(cx, A::Confirm, tr!("Discard", "Сбросить"), true));
        }
        let detail = if self.busy {
            tr!("Working…", "Обработка…").to_string()
        } else if !self.note.is_empty() {
            self.note.clone()
        } else if let Some(a) = self.selection {
            format!("{} × {} px · Esc", a.w, a.h)
        } else {
            tools()
                .into_iter()
                .find(|t| t.0 == self.tool)
                .unwrap()
                .2
                .into()
        };
        let tip = detail.clone();
        bar.child(
            muted(detail)
                .id("pixel-status")
                .flex_1()
                .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx)),
        )
        .when_some(self.hover, |b, (x, y)| b.child(muted(format!("{x}, {y}"))))
        .child(muted(format!("{} × {} px", self.doc.w, self.doc.h)))
    }
}
impl Render for Panel {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let compact = w.viewport_size().width < px(806.);
        let short = w.viewport_size().height < px(530.);
        let mut rail = col().flex_shrink_0().p_1().gap(px(2.)).bg(rgb(PANEL));
        for pair in tools().chunks(if short { 2 } else { 1 }) {
            let mut line = row().gap(px(2.));
            for &(tool, i, name) in pair {
                line = line.child(glyph(cx, A::Use(tool), name, i, self.tool == tool))
            }
            rail = rail.child(line);
        }
        let body = row()
            .gap_0()
            .items_stretch()
            .flex_1()
            .min_h_0()
            .child(rail)
            .child(self.surface(cx))
            .child(self.sidebar(cx));
        col()
            .size_full()
            .track_focus(&self.focus)
            .text_size(px(13.))
            .font_family("Segoe UI")
            .text_color(rgb(TEXT))
            .bg(rgb(BG))
            .on_key_down(cx.listener(Self::key))
            .child(
                TitleBar::new().bg(rgb(BG)).child(
                    row()
                        .pl_3()
                        .child(icon(I::Grid2x2).text_color(rgb(ORANGE)))
                        .child(title(label("PixelEditor")))
                        .when(self.dirty, |b| {
                            b.child(muted(tr!("Unsaved", "Не сохранено")))
                        }),
                ),
            )
            .child(self.header(compact, cx))
            .child(self.options(compact, cx))
            .child(body)
            .child(self.timeline(compact, cx))
            .child(self.status(cx))
    }
}
