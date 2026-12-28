use super::*;
fn control(cx: &Context<Panel>, a: A, name: impl Into<SharedString>, on: bool) -> Stateful<Div> {
    let text = name.into();
    row()
        .id(SharedString::from(format!("photo-{a:?}")))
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
    a: A,
    name: impl Into<SharedString>,
    i: I,
    on: bool,
) -> Stateful<Div> {
    control(cx, a, name, on).w(px(28.)).child(icon(i))
}
fn text(cx: &Context<Panel>, a: A, name: impl Into<SharedString>, on: bool) -> Stateful<Div> {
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
fn tools() -> [(Tool, I, &'static str); 8] {
    [
        (Tool::Move, I::Move, tr!("Move layer · V", "Сдвиг слоя · V")),
        (Tool::Select, I::Scan, tr!("Selection · M", "Выделение · M")),
        (Tool::Pan, I::Hand, tr!("Pan · H", "Панорама · H")),
        (Tool::Pick, I::Pipette, tr!("Sample · I", "Пипетка · I")),
        (Tool::Brush, I::Paintbrush, tr!("Brush · B", "Кисть · B")),
        (Tool::Erase, I::Eraser, tr!("Eraser · E", "Ластик · E")),
        (
            Tool::Hide,
            I::CircleOff,
            tr!("Hide on mask · D", "Скрыть на маске · D"),
        ),
        (
            Tool::Reveal,
            I::Circle,
            tr!("Reveal on mask · R", "Проявить на маске · R"),
        ),
    ]
}
impl Panel {
    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let key = e.keystroke.key.as_str();
        let m = e.keystroke.modifiers;
        let field = self.field.focus_handle(cx).is_focused(w);
        let dims = self.dimensions.focus_handle(cx).is_focused(w);
        let n = if m.shift { 10 } else { 1 };
        let a = if key == "escape" {
            A::Cancel
        } else if field || dims {
            if key != "enter" {
                return;
            }
            if field { A::Color } else { A::New }
        } else if m.control {
            match key {
                "s" => A::Save(Format::Project),
                "o" => A::Open,
                "n" => A::New,
                "z" if !m.shift => A::Undo,
                "z" | "y" => A::Redo,
                "c" => A::Copy,
                "v" => A::Paste,
                "j" => A::Duplicate,
                "g" => A::Group,
                "e" => A::Stamp,
                _ => return,
            }
        } else {
            match key {
                "b" => A::Tool(Tool::Brush),
                "e" => A::Tool(Tool::Erase),
                "v" => A::Tool(Tool::Move),
                "m" => A::Tool(Tool::Select),
                "h" => A::Tool(Tool::Pan),
                "i" => A::Tool(Tool::Pick),
                "d" => A::Tool(Tool::Hide),
                "r" => A::Tool(Tool::Reveal),
                "left" => A::Move(-n, 0),
                "right" => A::Move(n, 0),
                "down" => A::Move(0, n),
                "up" => A::Move(0, -n),
                "0" => A::Fit,
                "[" => A::Brush(-1),
                "]" => A::Brush(1),
                "enter" if self.selection.is_some() => A::Crop,
                _ => return,
            }
        };
        self.act(a, w, cx);
        cx.stop_propagation()
    }
    fn header(&self, compact: bool, cx: &Context<Self>) -> Div {
        band()
            .when(!compact, |b| b.child(muted(tr!("New", "Создать"))))
            .child(
                div().w(px(100.)).child(
                    Input::new(&self.dimensions)
                        .aria_label(tr!("New canvas size", "Размер нового холста")),
                ),
            )
            .child(glyph(
                cx,
                A::New,
                tr!("New · Ctrl+N", "Создать · Ctrl+N"),
                I::Plus,
                false,
            ))
            .child(
                glyph(
                    cx,
                    A::Open,
                    tr!(
                        "Open image or .sxpe · Ctrl+O",
                        "Изображение или .sxpe · Ctrl+O"
                    ),
                    I::FolderOpen,
                    false,
                )
                .when(!compact, |b| {
                    b.w_auto().px_2().gap_1().child(tr!("Open", "Открыть"))
                }),
            )
            .child(
                glyph(
                    cx,
                    A::Save(Format::Project),
                    tr!(
                        "Save project as… · Ctrl+S",
                        "Сохранить проект как… · Ctrl+S"
                    ),
                    I::Save,
                    self.history.dirty(),
                )
                .when(!compact, |b| {
                    b.w_auto()
                        .px_2()
                        .gap_1()
                        .child(tr!("Save as…", "Сохранить как…"))
                }),
            )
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
            ))
            .child(sep())
            .child(glyph(
                cx,
                A::Copy,
                tr!(
                    "Copy visible layers · Ctrl+C",
                    "Копировать видимые слои · Ctrl+C"
                ),
                I::Copy,
                false,
            ))
            .child(glyph(
                cx,
                A::Paste,
                tr!("Paste as layer · Ctrl+V", "Вставить слоем · Ctrl+V"),
                I::Clipboard,
                false,
            ))
            .child(glyph(
                cx,
                A::Crop,
                tr!(
                    "Crop canvas to selection · Enter",
                    "Обрезать холст по выделению · Enter"
                ),
                I::Crop,
                false,
            ))
            .child(div().flex_1())
            .when(!compact, |b| b.child(muted(tr!("Export", "Экспорт"))))
            .child(text(cx, A::Save(Format::Png), "PNG", false))
            .child(text(cx, A::Save(Format::Jpeg), "JPEG", false))
            .child(text(cx, A::Save(Format::Webp), "WebP", false))
    }
    fn options(&self, compact: bool, cx: &Context<Self>) -> Div {
        let mut bar = band().bg(rgb(BG));
        if matches!(
            self.tool,
            Tool::Brush | Tool::Erase | Tool::Hide | Tool::Reveal
        ) {
            bar = bar
                .child(glyph(
                    cx,
                    A::Brush(-1),
                    tr!("Smaller brush · [", "Уменьшить кисть · ["),
                    I::Minus,
                    false,
                ))
                .child(muted(format!("{} px", self.radius * 2)))
                .child(glyph(
                    cx,
                    A::Brush(1),
                    tr!("Larger brush · ]", "Увеличить кисть · ]"),
                    I::Plus,
                    false,
                ))
                .child(text(cx, A::Soft, tr!("Soft", "Мягкая"), self.soft))
                .child(
                    control(
                        cx,
                        A::Flow,
                        tr!("Brush opacity", "Непрозрачность кисти"),
                        false,
                    )
                    .px_1()
                    .child(format!("{}%", self.flow as u32 * 100 / 255)),
                );
        } else {
            bar = bar
                .child(glyph(
                    cx,
                    A::Transform(Transform::Flip),
                    tr!("Flip layer horizontally", "Отразить по горизонтали"),
                    I::FlipHorizontal2,
                    false,
                ))
                .child(glyph(
                    cx,
                    A::Transform(Transform::FlipY),
                    tr!("Flip layer vertically", "Отразить по вертикали"),
                    I::FlipVertical2,
                    false,
                ))
                .child(glyph(
                    cx,
                    A::Transform(Transform::Rotate),
                    tr!("Rotate layer 90°", "Повернуть слой на 90°"),
                    I::RotateCw,
                    false,
                ))
                .child(glyph(
                    cx,
                    A::Solo,
                    tr!(
                        "Preview selected layer only",
                        "Показать только выбранный слой"
                    ),
                    I::Focus,
                    self.solo,
                ));
        }
        bar = bar
            .child(sep())
            .child(
                div()
                    .size(px(19.))
                    .rounded_md()
                    .bg(rgba(u32::from_be_bytes(self.color.0))),
            )
            .child(
                div()
                    .w(px(92.))
                    .child(Input::new(&self.field).aria_label(tr!("Color HEX", "Цвет HEX"))),
            )
            .child(glyph(
                cx,
                A::Color,
                tr!("Apply color", "Применить цвет"),
                I::Check,
                false,
            ));
        if !compact {
            for i in [0, 5, 8, 9, 10, 14, 16, 20, 22] {
                bar = bar.child(
                    control(
                        cx,
                        A::Swatch(i),
                        format!("#{:06X}", crate::pixels::PALETTE[i]),
                        false,
                    )
                    .size(px(21.))
                    .p(px(2.))
                    .child(
                        div()
                            .rounded_sm()
                            .size_full()
                            .bg(rgb(crate::pixels::PALETTE[i])),
                    ),
                )
            }
        }
        bar.child(div().flex_1())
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
                self.camera.zoom.is_none(),
            ))
            .child(glyph(
                cx,
                A::Zoom(true),
                tr!("Zoom in", "Приблизить"),
                I::ZoomIn,
                false,
            ))
    }
    fn layers(&self, short: bool, cx: &Context<Self>) -> Div {
        let l = self.doc.current();
        let group = matches!(l.content, Content::Group(_));
        let mut pane = col().flex_shrink_0().gap_1().when(short, |b| b.gap_0());
        pane = pane.child(
            row()
                .gap_0()
                .flex_shrink_0()
                .child(glyph(
                    cx,
                    A::Blank,
                    tr!("Blank layer", "Пустой слой"),
                    I::Plus,
                    false,
                ))
                .child(glyph(
                    cx,
                    A::AddFile,
                    tr!("Add image layer", "Добавить слой из файла"),
                    I::ImagePlus,
                    false,
                ))
                .child(glyph(
                    cx,
                    A::Fill,
                    tr!("Solid color layer", "Цветовая заливка"),
                    I::PaintBucket,
                    false,
                ))
                .child(glyph(
                    cx,
                    A::Duplicate,
                    tr!("Duplicate · Ctrl+J", "Дублировать · Ctrl+J"),
                    I::CopyPlus,
                    false,
                ))
                .child(glyph(
                    cx,
                    A::Group,
                    if group {
                        tr!("Ungroup · Ctrl+G", "Разгруппировать · Ctrl+G")
                    } else {
                        tr!(
                            "Group with layer below · Ctrl+G",
                            "Объединить с нижним в группу · Ctrl+G"
                        )
                    },
                    if group { I::FolderMinus } else { I::FolderPlus },
                    false,
                ))
                .child(glyph(
                    cx,
                    A::Stamp,
                    tr!(
                        "Merge visible to new layer · Ctrl+E",
                        "Свести видимые на новый слой · Ctrl+E"
                    ),
                    I::Stamp,
                    false,
                ))
                .child(div().flex_1())
                .child(glyph(
                    cx,
                    A::Delete,
                    tr!("Remove layer", "Удалить слой"),
                    I::Trash,
                    false,
                )),
        );
        let mut list = col().gap(px(2.)).flex_shrink_0().when(short, |b| b.gap_0());
        for (i, layer) in self.doc.layers.iter().enumerate().rev() {
            let ico = match &layer.content {
                Content::Raster(_) => I::Image,
                Content::Adjustment(_) => I::SlidersHorizontal,
                Content::Group(_) => I::FolderOpen,
                Content::Solid(_) => I::PaintBucket,
                Content::Smart(..) => I::AppWindow,
            };
            let note = format!("{} · {}", layer.name, layer.kind());
            list = list.child(
                row()
                    .gap_0()
                    .flex_shrink_0()
                    .child(glyph(
                        cx,
                        A::Visible(i),
                        tr!("Toggle visibility", "Видимость слоя"),
                        if layer.visible { I::Eye } else { I::EyeOff },
                        false,
                    ))
                    .child(
                        control(cx, A::Layer(i), note, i == self.doc.active)
                            .flex_1()
                            .justify_start()
                            .px_1()
                            .gap_1()
                            .when(layer.clipped, |b| b.child(icon(I::ArrowDown).size(px(12.))))
                            .child(icon(ico).size(px(14.)))
                            .child(div().flex_1().truncate().child(layer.name.clone()))
                            .when(layer.mask.is_some(), |b| {
                                b.child(
                                    icon(if layer.enabled {
                                        I::Circle
                                    } else {
                                        I::CircleOff
                                    })
                                    .size(px(12.)),
                                )
                            })
                            .when(layer.locked, |b| b.child(icon(I::Lock).size(px(12.)))),
                    ),
            );
        }
        pane = pane
            .child(list)
            .child(
                row()
                    .gap_0()
                    .flex_shrink_0()
                    .child(glyph(
                        cx,
                        A::Raise(true),
                        tr!("Raise", "Поднять"),
                        I::ChevronUp,
                        false,
                    ))
                    .child(glyph(
                        cx,
                        A::Raise(false),
                        tr!("Lower", "Опустить"),
                        I::ChevronDown,
                        false,
                    ))
                    .child(glyph(
                        cx,
                        A::Lock,
                        tr!("Lock", "Блокировка"),
                        I::Lock,
                        l.locked,
                    ))
                    .child(glyph(
                        cx,
                        A::Clip,
                        tr!("Clip to lower layer", "Обтравка по нижнему слою"),
                        I::ArrowDown,
                        l.clipped,
                    ))
                    .child(div().flex_1())
                    .child(glyph(
                        cx,
                        A::Opacity(-1),
                        tr!("Reduce opacity", "Прозрачнее"),
                        I::Minus,
                        false,
                    ))
                    .child(muted(format!("{:.0}%", l.opacity * 100.)))
                    .child(glyph(
                        cx,
                        A::Opacity(1),
                        tr!("Increase opacity", "Плотнее"),
                        I::Plus,
                        false,
                    )),
            )
            .child(
                row()
                    .gap_1()
                    .flex_shrink_0()
                    .child(icon(I::Blend).text_color(rgb(MUTED)))
                    .child(glyph(
                        cx,
                        A::Blend(false),
                        tr!("Previous blend mode", "Предыдущий режим"),
                        I::ChevronLeft,
                        false,
                    ))
                    .child(muted(l.blend.label()).flex_1().text_center())
                    .child(glyph(
                        cx,
                        A::Blend(true),
                        tr!("Next blend mode", "Следующий режим"),
                        I::ChevronRight,
                        false,
                    )),
            );
        if let Content::Adjustment(adj) = &l.content {
            for (i, p) in adj.kind.params().iter().enumerate() {
                let v = adj.values[i];
                let val = if p.3 <= 5. {
                    format!("{v:.2}")
                } else {
                    format!("{v:.0}")
                };
                pane = pane.child(
                    row()
                        .flex_shrink_0()
                        .gap_0()
                        .child(muted(p.1).flex_1())
                        .child(glyph(
                            cx,
                            A::Value(i, -1),
                            format!("{} −", p.1),
                            I::Minus,
                            false,
                        ))
                        .child(
                            control(cx, A::Reset(i), tr!("Reset value", "Сбросить"), false)
                                .w(px(44.))
                                .child(val),
                        )
                        .child(glyph(
                            cx,
                            A::Value(i, 1),
                            format!("{} +", p.1),
                            I::Plus,
                            false,
                        )),
                )
            }
        }
        pane.child(
            row()
                .flex_shrink_0()
                .gap_0()
                .child(muted(tr!("Mask", "Маска")).flex_1())
                .child(glyph(
                    cx,
                    A::Mask,
                    tr!(
                        "Mask from selection or reveal all",
                        "Маска из выделения или показать всё"
                    ),
                    I::Plus,
                    false,
                ))
                .when(l.mask.is_some(), |b| {
                    b.child(glyph(
                        cx,
                        A::Enable,
                        tr!("Toggle mask", "Включить маску"),
                        if l.enabled { I::Eye } else { I::EyeOff },
                        l.enabled,
                    ))
                    .child(glyph(
                        cx,
                        A::Invert,
                        tr!("Invert mask", "Инверсия маски"),
                        I::Contrast,
                        false,
                    ))
                    .child(glyph(
                        cx,
                        A::DropMask,
                        tr!("Remove mask", "Снять маску"),
                        I::Trash,
                        false,
                    ))
                }),
        )
    }
    fn sidebar(&self, short: bool, cx: &Context<Self>) -> Div {
        let tabs = row()
            .flex_shrink_0()
            .gap_1()
            .child(glyph(
                cx,
                A::Tab(Tab::Layers),
                tr!("Layers", "Слои"),
                I::Layers,
                self.tab == Tab::Layers,
            ))
            .child(glyph(
                cx,
                A::Tab(Tab::Adjust),
                tr!("Adjustments", "Коррекция"),
                I::SlidersHorizontal,
                self.tab == Tab::Adjust,
            ))
            .child(glyph(
                cx,
                A::Tab(Tab::Filters),
                tr!("Filters", "Фильтры"),
                I::Sun,
                self.tab == Tab::Filters,
            ))
            .child(div().flex_1())
            .child(muted(match self.tab {
                Tab::Layers => tr!("Layers", "Слои"),
                Tab::Adjust => tr!("Adjustments", "Коррекция"),
                Tab::Filters => tr!("Filters", "Фильтры"),
            }));
        let mut content = col().gap_1().flex_shrink_0();
        match self.tab {
            Tab::Layers => content = self.layers(short, cx),
            Tab::Adjust => {
                for k in Setting::ALL {
                    content =
                        content.child(text(cx, A::Adjust(k), k.label(), false).justify_start())
                }
            }
            Tab::Filters => {
                content = content
                    .child(
                        row()
                            .gap_1()
                            .flex_shrink_0()
                            .child(glyph(
                                cx,
                                A::Scale(-1),
                                tr!("Shrink layer", "Уменьшить слой"),
                                I::Minus,
                                false,
                            ))
                            .child(
                                text(cx, A::Scale(0), tr!("Fit layer", "Вписать слой"), false)
                                    .flex_1(),
                            )
                            .child(glyph(
                                cx,
                                A::Scale(1),
                                tr!("Enlarge layer", "Увеличить слой"),
                                I::Plus,
                                false,
                            )),
                    )
                    .child(
                        text(cx, A::Rasterize, tr!("Rasterize", "Растрировать"), false)
                            .justify_start(),
                    );
                for (t, label) in [
                    (Transform::Blur, tr!("Gaussian blur", "Размытие по Гауссу")),
                    (Transform::Sharp, tr!("Sharpen", "Резкость")),
                    (Transform::BoxBlur, tr!("Box blur", "Усреднение")),
                ] {
                    content = content.child(text(cx, A::Transform(t), label, false).justify_start())
                }
                content = content.child(
                    text(
                        cx,
                        A::Preset,
                        tr!("ShareX effects · .sxie", "Эффекты ShareX · .sxie"),
                        false,
                    )
                    .justify_start(),
                )
            }
        }
        col()
            .w(px(236.))
            .flex_shrink_0()
            .bg(rgb(PANEL))
            .p_2()
            .gap_1()
            .when(short, |b| b.py_1().gap_0())
            .child(tabs)
            .child(
                col()
                    .flex_1()
                    .id("photo-settings")
                    .overflow_y_scroll()
                    .child(content),
            )
    }
    fn status(&self, w: &Window, cx: &Context<Self>) -> Div {
        let bar = band().bg(rgb(BG)).h(px(32.)).gap_2();
        if self.ask.is_some() {
            return bar
                .child(
                    muted(if self.ask == Some(A::Capture) {
                        tr!(
                            "Discard edits and open capture?",
                            "Сбросить правки и открыть снимок?"
                        )
                    } else {
                        tr!(
                            "Discard unsaved edits?",
                            "Сбросить несохранённые изменения?"
                        )
                    })
                    .flex_1(),
                )
                .child(text(cx, A::Cancel, tr!("Cancel", "Отмена"), false))
                .child(text(cx, A::Confirm, tr!("Discard", "Сбросить"), true));
        }
        let detail = if self.busy {
            tr!("Working…", "Обработка…").to_string()
        } else if !self.note.is_empty() {
            self.note.clone()
        } else if self.solo {
            tr!(
                "Solo preview · exports include all visible layers",
                "Один слой · экспорт всех видимых слоёв"
            )
            .into()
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
        let zoom = self
            .camera
            .scale(self.viewport.get(), self.doc.size(), w.scale_factor())
            * 100.
            * w.scale_factor();
        bar.child(
            muted(detail)
                .id("photo-status")
                .flex_1()
                .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx)),
        )
        .when_some(self.hover, |b, (x, y)| b.child(muted(format!("{x}, {y}"))))
        .child(muted(format!("{} × {} px", self.doc.w, self.doc.h)))
        .child(muted(format!("{zoom:.0}%")))
    }
}
impl Render for Panel {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let compact = w.viewport_size().width < px(815.);
        let mut rail = col().flex_shrink_0().p_1().gap(px(2.)).bg(rgb(PANEL));
        for (tool, i, name) in tools() {
            rail = rail.child(glyph(cx, A::Tool(tool), name, i, self.tool == tool))
        }
        let body = row()
            .gap_0()
            .items_stretch()
            .flex_1()
            .min_h_0()
            .child(rail)
            .child(self.surface(w, cx))
            .child(self.sidebar(w.viewport_size().height < px(510.), cx));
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
                        .child(icon(I::Layers).text_color(rgb(ORANGE)))
                        .child(title(label("PhotoEditor")))
                        .when(self.history.dirty(), |b| {
                            b.child(muted(tr!("Unsaved", "Не сохранено")))
                        }),
                ),
            )
            .child(self.header(compact, cx))
            .child(self.options(compact, cx))
            .child(body)
            .child(self.status(w, cx))
    }
}
