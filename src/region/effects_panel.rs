use super::*;
use crate::effects::{Axis, CLEAR, Chain, Effect};
use Axis::{Columns, Rows};
use Effect::*;

use crate::effects::{BLUE, FRAME, INK};

pub(super) struct Panel {
    view: Option<Area>,
    pan: Option<(Point<Pixels>, Area)>,
    pub(super) chain: Chain,
    image: Option<Arc<RenderImage>>,
    axis: Axis,
    pub(super) band: Option<(u32, u32)>,
    message: String,
}
#[derive(Clone, Copy)]
struct Area {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}
impl Area {
    fn zoom(mut self, pt: Point<Pixels>, ratio: f32) -> Self {
        let (x, y) = (f32::from(pt.x), f32::from(pt.y));
        self.x = x + (self.x - x) * ratio;
        self.y = y + (self.y - y) * ratio;
        self.w *= ratio;
        self.h *= ratio;
        self
    }
    fn bounded(mut self, clip: Self) -> Self {
        let constrain = |v: f32, len: f32, start: f32, span: f32| {
            let keep = len.min(span).min(48.);
            let min = start + keep - len;
            v.clamp(min, (start + span - keep).max(min))
        };
        self.x = constrain(self.x, self.w, clip.x, clip.w);
        self.y = constrain(self.y, self.h, clip.y, clip.h);
        self
    }
    fn position(&self, pt: Point<Pixels>, axis: Axis, span: u32) -> u32 {
        let t = match axis {
            Rows => (f32::from(pt.y) - self.y) / self.h,
            Columns => (f32::from(pt.x) - self.x) / self.w,
        };
        (t.clamp(0., 1.) * span as f32).round() as u32
    }
}
impl Panel {
    fn marker(&self, pt: Point<Pixels>, area: Area) -> u32 {
        area.position(pt, self.axis, self.axis.span(self.chain.size()))
    }
    fn fit(&self, monitor: Area, panel: f32) -> Area {
        let (w, h) = self.chain.size();
        let (aw, ah) = (
            (monitor.w - panel - 32.).max(1.),
            (monitor.h - 108.).max(1.),
        );
        let zoom = (aw / w as f32).min(ah / h as f32).min(2.);
        let (w, h) = (w as f32 * zoom, h as f32 * zoom);
        Area {
            x: monitor.x + (monitor.w - panel - w) / 2.,
            y: monitor.y + 50. + (monitor.h - 88. - h) / 2.,
            w,
            h,
        }
    }
}
impl Selection {
    #[cfg(feature = "visual-tests")]
    pub(super) fn check_panel(&self) {
        let panel = self.panel.as_ref().unwrap();
        let mut scene = self.scene.clone();
        scene.effects = Some(panel.chain.clone());
        let pixels = editor::render(scene.flatten());
        assert_eq!(panel.chain.count(), 3);
        assert!(!self.panel_rendering);
        assert!(panel.image.as_ref().unwrap().as_bytes(0) == pixels.as_bytes(0));
    }
    pub(super) fn release_panel(&mut self, app: &mut App) {
        self.panel_version += 1;
        if let Some(image) = self.panel.take().and_then(|p| p.image) {
            app.drop_image(image, None)
        }
    }
    pub(super) fn open_panel(&mut self, framed: bool, cx: &mut Cx) {
        if !has_area(self.active, self.cleared, self.highlight()) {
            self.hint = tr!(
                "Select an area before applying effects",
                "Выделите область перед применением эффектов"
            )
            .into();
            cx.notify();
            return;
        }
        self.commit_highlight();
        // The effect view owns a scaled preview. Release large annotation textures
        // while it is open and rebuild them only when returning to the canvas.
        self.generation += 1;
        if self.preview.as_ref().is_some_and(|img| {
            let size = img.size(0);
            i64::from(size.width.0) * i64::from(size.height.0) > 2_000_000
        }) && let Some(large) = self.preview.take()
        {
            self.preview_bounds = None;
            cx.drop_image(large, None);
        }
        self.auto_panel = false;
        self.active = true;
        self.tool = Tool::Move;
        self.selected = None;
        self.hovered = None;
        let r = self.scene.bounds();
        self.panel = Some(Panel {
            view: None,
            pan: None,
            chain: Chain::new((r.w as u32, r.h as u32)),
            image: None,
            axis: Rows,
            band: None,
            message: String::new(),
        });
        if framed {
            self.append(&FRAME, cx)
        } else if !self.preset.is_empty() {
            self.append(&self.preset.clone(), cx);
        }
        if !self.panel_rendering {
            self.preview_effects(cx)
        }
    }
    fn back(&mut self, cx: &mut Cx) {
        if let Some(panel) = self.panel.as_mut()
            && panel.band.take().is_some()
        {
            cx.notify();
            return;
        }
        self.release_panel(cx);
        self.hint.clear();
        self.refresh(cx)
    }
    fn append(&mut self, ops: &[Effect], cx: &mut Cx) {
        let Some(panel) = self.panel.as_mut() else {
            return;
        };
        panel.band = None;
        let size = panel.chain.size();
        if let Err(e) = panel.chain.append(ops) {
            panel.message = e.to_string();
            cx.notify();
            return;
        }
        if size != panel.chain.size() {
            panel.view = None;
        }
        panel.pan = None;
        panel.message.clear();
        self.preview_effects(cx)
    }
    fn preview_effects(&mut self, cx: &mut Cx) {
        self.panel_version += 1;
        cx.notify();
        if self.panel_rendering {
            return;
        }
        self.panel_rendering = true;
        cx.spawn(async move |weak, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(40))
                    .await;
                let Ok(Some((id, scene))) = weak.update(cx, |s, _| {
                    let Some(panel) = &s.panel else {
                        s.panel_rendering = false;
                        return None;
                    };
                    let mut scene = s.scene.clone();
                    scene.effects = Some(panel.chain.clone());
                    Some((s.panel_version, scene))
                }) else {
                    return;
                };
                let image = cx
                    .background_spawn(async move {
                        let full = scene.flatten();
                        let (w, h) = full.dimensions();
                        let k = (1600. / w as f64).min(1200. / h as f64);
                        if k >= 1. {
                            editor::render(full)
                        } else {
                            editor::render(image::imageops::thumbnail(
                                &full,
                                ((w as f64 * k).round() as u32).max(1),
                                ((h as f64 * k).round() as u32).max(1),
                            ))
                        }
                    })
                    .await;
                let Ok(true) = weak.update(cx, |s, cx| {
                    if id != s.panel_version {
                        return true;
                    }
                    if let Some(p) = &mut s.panel
                        && let Some(old) = p.image.replace(image)
                    {
                        cx.drop_image(old, None)
                    }
                    s.panel_rendering = false;
                    cx.notify();
                    false
                }) else {
                    return;
                };
            }
        })
        .detach()
    }
    fn load_preset(&self, cx: &mut Cx) {
        let id = self.panel_version;
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(
                tr!(
                    "ShareX effects · .sxie or JSON",
                    "Эффекты ShareX · .sxie или JSON"
                )
                .into(),
            ),
        });
        cx.spawn(async move |weak, cx| {
            let Ok(Ok(Some(mut paths))) = picker.await else {
                return;
            };
            let Some(path) = paths.pop() else { return };
            let loaded = cx
                .background_spawn(async move { crate::effects::load(&path) })
                .await;
            let _ = weak.update(cx, |s, cx| {
                if id != s.panel_version {
                    return;
                }
                match loaded {
                    Ok(ops) => s.append(&ops, cx),
                    Err(e) => {
                        if let Some(p) = &mut s.panel {
                            p.message = e.to_string();
                            cx.notify()
                        }
                    }
                }
            });
        })
        .detach()
    }
    fn axis(&mut self, axis: Axis, cx: &mut Cx) {
        if let Some(p) = &mut self.panel {
            p.axis = axis;
            p.band = None;
            p.message.clear();
            cx.notify()
        }
    }
    fn history_step(&mut self, step: fn(&mut Chain), cx: &mut Cx) {
        if let Some(p) = &mut self.panel {
            let size = p.chain.size();
            step(&mut p.chain);
            if size != p.chain.size() {
                p.view = None
            }
            p.pan = None;
            p.band = None;
            p.message.clear();
            self.preview_effects(cx)
        }
    }
    fn panel_key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Cx) {
        let m = e.keystroke.modifiers;
        let key = e.keystroke.key.as_str();
        match key {
            "0" => {
                if let Some(p) = &mut self.panel {
                    p.view = None;
                    p.pan = None;
                    p.band = None;
                    cx.notify()
                }
            }
            "escape" => self.back(cx),
            "y" if m.control => self.history_step(Chain::redo, cx),
            "z" if m.control && m.shift => self.history_step(Chain::redo, cx),
            "z" if m.control => self.history_step(Chain::undo, cx),
            "o" if m.control => self.load_preset(cx),
            "s" if m.control && m.shift => self.finish(Finish::SaveAs, w),
            "s" if m.control => self.finish(Finish::Save, w),
            "c" if m.control => self.finish(Finish::Copy, w),
            "u" if m.control => self.finish(Finish::Upload, w),
            "p" => self.finish(Finish::Pin, w),
            "o" => self.finish(Finish::Ocr, w),
            "q" => self.finish(Finish::ScanQr, w),
            "h" => self.axis(Rows, cx),
            "v" => self.axis(Columns, cx),
            "r" => self.append(&[Rotate(if m.shift { 3 } else { 1 })], cx),
            "enter" => self.finish(Finish::SaveAs, w),
            _ => {}
        }
    }
    fn panel_tools(&self, p: &Panel, cx: &Cx) -> Div {
        let row = || div().flex().gap_1().w_full();
        let group = |text: &'static str| {
            div()
                .mt_2()
                .mb_1()
                .text_size(px(12.))
                .text_color(rgb(0xadafba))
                .child(text)
        };
        let mut tools = div()
            .flex()
            .flex_col()
            .gap_1()
            .p_2()
            .child(group(tr!("Cut out", "Убрать полосу")))
            .child(
                row()
                    .child(chip(
                        cx,
                        tr!("Rows · H", "Строки · H"),
                        p.axis == Rows,
                        |s, cx| s.axis(Rows, cx),
                    ))
                    .child(chip(
                        cx,
                        tr!("Cols · V", "Столбцы · V"),
                        p.axis == Columns,
                        |s, cx| s.axis(Columns, cx),
                    )),
            )
            .child(group(tr!("Geometry", "Геометрия")));
        for pair in [
            [
                (tr!("↶ 90°", "↶ 90°"), Rotate(3)),
                (tr!("↷ 90°", "↷ 90°"), Rotate(1)),
            ],
            [
                (tr!("Flip ↔", "Отразить ↔"), Flip(Columns)),
                (tr!("Flip ↕", "Отразить ↕"), Flip(Rows)),
            ],
            [("× 0.5", Scale(50., 0.)), ("× 2", Scale(200., 0.))],
            [("× 0.9", Scale(90., 0.)), ("× 1.1", Scale(110., 0.))],
        ] {
            tools = tools.child(pair_row(cx, pair))
        }
        tools = tools
            .child(group(tr!("Frame", "Оформление")))
            .child(chip(
                cx,
                tr!("Round and frame", "Скруглить и оформить"),
                false,
                |s, cx| s.append(&FRAME, cx),
            ))
            .child(pair_row(
                cx,
                [
                    (tr!("Radius 12", "Радиус 12"), Round(12)),
                    (tr!("Radius 28", "Радиус 28"), Round(28)),
                ],
            ))
            .child(pair_row(
                cx,
                [
                    (tr!("Pad 16", "Поля 16"), Canvas([16; 4], CLEAR)),
                    (tr!("Pad 48", "Поля 48"), Canvas([48; 4], CLEAR)),
                ],
            ));
        let mut swatches = row();
        for (name, a, b) in [
            (tr!("Slate", "Графит"), INK, INK),
            (tr!("White", "Белый"), [255; 4], [255; 4]),
            (tr!("Dusk", "Сумерки"), BLUE, INK),
            (
                tr!("Sage", "Шалфей"),
                [94, 146, 131, 255],
                [27, 57, 64, 255],
            ),
            (
                tr!("Amber", "Янтарь"),
                [236, 146, 77, 255],
                [117, 56, 73, 255],
            ),
        ] {
            let color = |[r, g, b, _]: [u8; 4]| rgb(u32::from_be_bytes([0, r, g, b]));
            swatches = swatches.child(
                div()
                    .id(name)
                    .aria_label(name)
                    .tab_index(0)
                    .flex()
                    .flex_1()
                    .h(px(25.))
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(0x53545e))
                    .bg(linear_gradient(
                        135.,
                        linear_color_stop(color(a), 0.),
                        linear_color_stop(color(b), 1.),
                    ))
                    .cursor_pointer()
                    .hover(|b| b.border_color(rgb(0xffffff)))
                    .active(|b| b.opacity(0.7))
                    .focus(|b| b.border_color(rgb(0xff8222)))
                    .tooltip(move |w, cx| Tooltip::new(name).build(w, cx))
                    .on_click(cx.listener(move |s, _, _, cx| s.append(&[Backdrop(a, b)], cx))),
            )
        }
        tools = tools
            .child(swatches)
            .child(group(tr!("Adjustments", "Коррекция")));
        for pair in [
            [
                (tr!("Grayscale", "Ч/б"), Gray(1.)),
                (tr!("Sepia", "Сепия"), Sepia(1.)),
            ],
            [
                (tr!("Darker", "Темнее"), Brightness(-0.08)),
                (tr!("Lighter", "Светлее"), Brightness(0.08)),
            ],
            [
                (tr!("Invert", "Негатив"), Invert),
                (tr!("Pixelate", "Пиксели"), Pixelate(10)),
            ],
            [
                (tr!("Opacity −", "Альфа −"), Opacity(0.8, 0.)),
                (tr!("Opacity +", "Альфа +"), Opacity(1.25, 0.)),
            ],
        ] {
            tools = tools.child(pair_row(cx, pair))
        }
        tools
    }

    pub(super) fn panel_view(&self, p: &Panel, cx: &Cx, scale: f32) -> Div {
        let m = self.monitor;
        let viewport = Area {
            x: (m.x - self.desktop.x) as f32 / scale,
            y: (m.y - self.desktop.y) as f32 / scale,
            w: m.w as f32 / scale,
            h: m.h as f32 / scale,
        };
        let sidebar = if viewport.w < 680. { 202. } else { 232. };
        let fitted = p.fit(viewport, sidebar);
        let clip = Area {
            x: viewport.x,
            y: viewport.y + 48.,
            w: (viewport.w - sidebar).max(1.),
            h: (viewport.h - 86.).max(1.),
        };
        let area = p.view.unwrap_or(fitted).bounded(clip);
        let (w, h) = p.chain.size();
        let count = p.chain.count();
        let hint = if !p.message.is_empty() {
            p.message.clone()
        } else if self.panel_rendering {
            tr!("Updating preview…", "Обновляю предпросмотр…").into()
        } else if let Some((a, b)) = p.band {
            tr_format!(
                "Remove {} px · Esc to cancel",
                "Убрать {} px · Esc для отмены",
                a.abs_diff(b)
            )
        } else if p.view.is_some() {
            let zoom = (100. * area.w / fitted.w).round() as i32;
            tr_format!(
                "{zoom}% · Middle drag to pan · 0 to fit",
                "{zoom}% · СКМ для сдвига · 0 — вписать"
            )
        } else if p.axis == Rows {
            tr!(
                "Drag vertically to remove rows",
                "Тяните по вертикали для удаления строк"
            )
            .into()
        } else {
            tr!(
                "Drag horizontally to remove columns",
                "Тяните по горизонтали для удаления столбцов"
            )
            .into()
        };
        let mut header = div()
            .absolute()
            .left(px(viewport.x))
            .top(px(viewport.y))
            .w(px(viewport.w))
            .h(px(48.))
            .bg(rgb(0x16171b))
            .flex()
            .items_center()
            .gap_1()
            .px_2()
            .child(button(
                cx,
                tr!("Discard effects · Esc", "Отменить эффекты · Esc"),
                I::X,
                false,
                |s, _, cx| s.back(cx),
            ))
            .when(viewport.w > 680., |b| {
                b.child(
                    div()
                        .mr_2()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(tr!("Image effects", "Эффекты")),
                )
            })
            .child(
                div()
                    .text_color(rgb(0xbfc4cd))
                    .text_size(px(12.))
                    .child(format!("{w} × {h}")),
            )
            .child(div().flex_1())
            .child(button(
                cx,
                tr!("Undo · Ctrl+Z", "Отменить · Ctrl+Z"),
                I::Undo2,
                false,
                |s, _, cx| s.history_step(Chain::undo, cx),
            ))
            .child(button(
                cx,
                tr!("Redo · Ctrl+Y", "Повторить · Ctrl+Y"),
                I::Redo2,
                false,
                |s, _, cx| s.history_step(Chain::redo, cx),
            ))
            .child(button(
                cx,
                tr!("Reset effects", "Сбросить эффекты"),
                I::RotateCcw,
                false,
                |s, _, cx| s.history_step(Chain::reset, cx),
            ))
            .child(button(
                cx,
                tr!(
                    "Import ShareX .sxie · Ctrl+O",
                    "Импорт .sxie из ShareX · Ctrl+O"
                ),
                I::Download,
                false,
                |s, _, cx| s.load_preset(cx),
            ))
            .child(div().w(px(1.)).mx_1().h(px(18.)).bg(rgb(0x3b3d46)));
        for (action, label, icon) in [
            (
                Finish::Copy,
                tr!("Copy image · Ctrl+C", "Копировать · Ctrl+C"),
                I::Copy,
            ),
            (Finish::Pin, tr!("Pin · P", "Закрепить · P"), I::Pin),
            (
                Finish::Upload,
                tr!("Save and upload · Ctrl+U", "Сохранить и отправить · Ctrl+U"),
                I::CloudUpload,
            ),
            (
                Finish::Save,
                tr!(
                    "Save with capture actions · Ctrl+S",
                    "Сохранить с действиями · Ctrl+S"
                ),
                I::Save,
            ),
            (
                Finish::SaveAs,
                tr!("Save as… · Enter", "Сохранить как… · Enter"),
                I::FolderOpen,
            ),
        ] {
            header = header.child(
                button(cx, label, icon, action == Finish::SaveAs, move |s, w, _| {
                    s.finish(action, w)
                })
                .when(self.panel_rendering, |b| b.opacity(0.45)),
            )
        }
        let mut preview = div()
            .absolute()
            .left(px(area.x - clip.x))
            .top(px(area.y - clip.y))
            .w(px(area.w))
            .h(px(area.h))
            .bg(rgb(0x272a33))
            .overflow_hidden()
            .cursor(if p.pan.is_some() {
                CursorStyle::ClosedHand
            } else {
                CursorStyle::Crosshair
            })
            .on_scroll(cx.listener(move |s, e: &ScrollEvent, _, cx| {
                let delta = e.delta.pixel_delta(px(1.)).y;
                if delta == px(0.) {
                    return;
                }
                if let Some(p) = &mut s.panel
                    && p.band.is_none()
                    && p.pan.is_none()
                {
                    let old = area.w / fitted.w;
                    let next = (old * if delta > px(0.) { 1.25 } else { 0.8 }).clamp(1., 16.);
                    p.view =
                        (next > 1.001).then(|| area.zoom(e.position, next / old).bounded(clip));
                    cx.notify()
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                    if !s.panel_rendering
                        && let Some(p) = &mut s.panel
                        && p.pan.is_none()
                    {
                        let pos = p.marker(e.position, area);
                        p.band = Some((pos, pos));
                        p.message.clear();
                        cx.notify()
                    }
                }),
            )
            .when_some(p.image.clone(), |b, image| {
                b.child(
                    img(image)
                        .size_full()
                        .object_fit(ObjectFit::Fill)
                        .when(self.panel_rendering, |i| i.opacity(0.4)),
                )
            });
        if let Some((a, b)) = p.band {
            let n = p.axis.span((w, h)) as f32;
            let start = a.min(b) as f32 / n;
            let end = a.abs_diff(b) as f32 / n;
            let band = div()
                .absolute()
                .bg(rgba(0xff742e62))
                .border_1()
                .border_color(rgb(0xff903d));
            preview = preview.child(if p.axis == Rows {
                band.left_0()
                    .top(px(start * area.h))
                    .w_full()
                    .h(px((end * area.h).max(1.)))
            } else {
                band.top_0()
                    .left(px(start * area.w))
                    .h_full()
                    .w(px((end * area.w).max(1.)))
            })
        }
        let canvas = div()
            .absolute()
            .left(px(clip.x))
            .top(px(clip.y))
            .w(px(clip.w))
            .h(px(clip.h))
            .overflow_hidden()
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                    if let Some(p) = &mut s.panel
                        && p.band.is_none()
                    {
                        p.pan = Some((e.position, area));
                        cx.notify()
                    }
                }),
            )
            .child(preview);
        let bar = div()
            .absolute()
            .left(px(viewport.x + viewport.w - sidebar))
            .top(px(viewport.y + 48.))
            .w(px(sidebar))
            .h(px(viewport.h - 48.))
            .bg(rgb(0x17181c))
            .flex()
            .flex_col()
            .child(
                div()
                    .id("effect-options")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(self.panel_tools(p, cx)),
            )
            .child(
                div()
                    .px_3()
                    .py_2()
                    .text_size(px(12.))
                    .text_color(rgb(0xbfc4cd))
                    .border_t_1()
                    .border_color(rgb(0x31323a))
                    .child(if let Some(last) = p.chain.list().next_back() {
                        format!("{count} / 32   ·   {}", last.label())
                    } else {
                        tr!("Original", "Оригинал").to_owned()
                    }),
            );
        let status = div()
            .absolute()
            .left(px(viewport.x + 10.))
            .top(px(viewport.y + viewport.h - 35.))
            .w(px(viewport.w - sidebar - 20.))
            .text_center()
            .truncate()
            .text_size(px(12.))
            .text_color(rgb(if p.message.is_empty() {
                0xc9cbd4
            } else {
                0xff9861
            }))
            .child(hint);
        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(rgb(0x0c0d10))
            .text_size(px(13.))
            .text_color(rgb(0xf8f8fa))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::panel_key))
            .on_mouse_down(MouseButton::Right, cx.listener(|s, _, _, cx| s.back(cx)))
            .on_mouse_up(
                MouseButton::Middle,
                cx.listener(|s, _, _, cx| {
                    if let Some(p) = &mut s.panel {
                        p.pan = None;
                        cx.notify()
                    }
                }),
            )
            .on_mouse_move(cx.listener(move |s, e: &MouseMoveEvent, _, cx| {
                if let Some(p) = &mut s.panel
                    && let Some((from, mut view)) = p.pan
                {
                    if e.pressed_button == Some(MouseButton::Middle) {
                        view.x += f32::from(e.position.x - from.x);
                        view.y += f32::from(e.position.y - from.y);
                        p.view = Some(view.bounded(clip));
                    } else {
                        p.pan = None
                    }
                    cx.notify();
                    return;
                }
                if let Some(p) = &mut s.panel
                    && let Some((start, end)) = p.band
                {
                    if e.pressed_button != Some(MouseButton::Left) {
                        p.band = None;
                        cx.notify();
                        return;
                    }
                    let next = p.marker(e.position, area);
                    if next != end {
                        p.band = Some((start, next));
                        cx.notify()
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |s, e: &MouseUpEvent, _, cx| {
                    if let Some(p) = &mut s.panel
                        && let Some((a, _)) = p.band.take()
                    {
                        let b = p.marker(e.position, area);
                        let axis = p.axis;
                        if a != b {
                            s.append(&[Cut(axis, a.min(b), a.max(b))], cx)
                        } else {
                            cx.notify()
                        }
                    }
                }),
            )
            .child(canvas)
            .child(status)
            .child(bar)
            .child(header)
    }
}

fn pair_row(cx: &Cx, pair: [(&'static str, Effect); 2]) -> Div {
    let mut row = div().flex().gap_1().w_full();
    for (name, op) in pair {
        row = row.child(chip(cx, name, false, move |s, cx| {
            s.append(std::slice::from_ref(&op), cx)
        }))
    }
    row
}

#[cfg(test)]
mod tests {
    use super::{Area, Columns, Rows, point, px};
    #[test]
    fn band_edges_use_original_pixels_and_clamp_outside_preview() {
        let area = Area {
            x: 81.,
            y: 12.,
            w: 228.,
            h: 125.,
        };
        let pos = |x, y| point(px(x), px(y));
        let cursor = pos(195., 74.5);
        let zoomed = area.zoom(cursor, 2.5);
        assert_eq!(
            zoomed.position(cursor, Columns, 1824),
            area.position(cursor, Columns, 1824)
        );
        assert_eq!(
            zoomed.position(cursor, Rows, 1000),
            area.position(cursor, Rows, 1000)
        );
        assert_eq!(area.position(pos(80., 10.), Rows, 1000), 0);
        assert_eq!(area.position(pos(80., 10.), Columns, 1824), 0);
        assert_eq!(area.position(pos(80., 74.5), Rows, 1000), 500);
        assert_eq!(area.position(pos(195., 12.), Columns, 1824), 912);
        assert_eq!(area.position(pos(425., 12.), Columns, 1824), 1824);
        assert_eq!(area.position(pos(81., 185.), Rows, 1000), 1000);
    }
}
fn chip(
    cx: &Cx,
    name: &'static str,
    active: bool,
    action: impl Fn(&mut Selection, &mut Cx) + 'static,
) -> Stateful<Div> {
    let action = std::rc::Rc::new(action);
    let click = action.clone();
    div()
        .id(name)
        .aria_label(name)
        .tab_index(0)
        .flex_1()
        .min_h(px(30.))
        .flex()
        .justify_center()
        .items_center()
        .text_size(px(12.))
        .rounded_md()
        .cursor_pointer()
        .border_1()
        .border_color(rgb(if active { 0xff903d } else { 0x2e3036 }))
        .bg(rgb(if active { 0x472f20 } else { 0x24262b }))
        .hover(|b| b.bg(rgb(0x393c44)))
        .active(|b| b.opacity(0.7))
        .focus(|b| b.border_color(rgb(0xff903d)))
        .child(name)
        .on_click(cx.listener(move |s, _, _, cx| click(s, cx)))
        .on_key_down(cx.listener(move |s, e: &KeyDownEvent, _, cx| {
            if matches!(e.keystroke.key.as_str(), "space" | "enter") {
                cx.stop_propagation();
                action(s, cx)
            }
        }))
}
