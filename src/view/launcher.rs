use super::*;
use crate::launcher::{self, Bar};

#[derive(Default)]
struct Popups {
    menu: Option<AnyWindowHandle>,
    bar: Option<AnyWindowHandle>,
}
impl Global for Popups {}
fn slot(bar: bool, cx: &mut App) -> &mut Option<AnyWindowHandle> {
    let opened = cx.default_global::<Popups>();
    if bar {
        &mut opened.bar
    } else {
        &mut opened.menu
    }
}
fn dismiss(bar: bool, cx: &mut App) -> bool {
    if let Some(window) = slot(bar, cx).take() {
        return window.update(cx, |_, w, _| w.remove_window()).is_ok();
    }
    false
}
pub(crate) fn dismiss_all(cx: &mut App) {
    super::monitor::dismiss(cx);
    super::network::dismiss(cx);
    dismiss(true, cx);
    dismiss(false, cx);
}
fn glyph(job: &str) -> I {
    match job {
        "PrintScreen" | "Monitor" | "MonitorTest" => I::Monitor,
        "NetworkMonitor" => I::Activity,
        "PixelEditor" => I::Grid2x2,
        "PhotoEditor" => I::Layers,
        "ActiveWindow" | "WindowMenu" | "InspectWindow" => I::AppWindow,
        "AutoScrollingCapture" | "ScrollingCapture" => I::ArrowDown,
        "RectangleRegion" | "RectangleTransparent" | "LastRegion" | "CustomRegion" => I::Scan,
        "ScreenRecorder"
        | "ScreenRecorderActiveWindow"
        | "StartScreenRecorder"
        | "ScreenRecorderFollowWindow" => I::Video,
        "ScreenRecorderGIF"
        | "ScreenRecorderGIFActiveWindow"
        | "StartScreenRecorderGIF"
        | "ScreenRecorderGIFFollowWindow" => I::Play,
        "StopScreenRecording" | "StopAutoCapture" | "StopUploads" => I::Square,
        "PauseScreenRecording" => I::Pause,
        "ReframeRecording" => I::Crop,
        "FileUpload" | "FolderUpload" => I::FileUp,
        "ClipboardUpload" | "ClipboardUploadWithContentViewer" => I::Clipboard,
        "UploadText" | "ImageWatermark" => I::Type,
        "UploadURL" | "ShortenURL" | "LastUpload" => I::Link2,
        "OpenHistory" | "OpenImageHistory" => I::Clock,
        "OpenScreenshotsFolder" => I::FolderOpen,
        "ImageEditor" | "ImageEditorFromClipboard" => I::Pen,
        "BackgroundRemover" => I::Eraser,
        "AnalyzeImage" => I::MessageSquare,
        "ImageViewer" => I::Eye,
        "Metadata" => I::Info,
        "IndexFolder" => I::List,
        "ImageEffects" | "ImageBeautifier" => I::Image,
        "OCR" => I::ScanText,
        "ScanQR" | "QRCode" => I::QrCode,
        "ColorPicker" => I::Pipette,
        "Ruler" => I::Ruler,
        "MouseHighlighter" => I::Focus,
        "DisableHotkeys" => I::Keyboard,
        "ToggleActionsToolbar" => I::Grid2x2,
        "ExitShareX" => I::X,
        "Settings" => I::Settings2,
        "OpenMainWindow" => I::Camera,
        _ if job.starts_with("PinToScreen") => I::Pin,
        _ => I::Settings,
    }
}
struct Popup {
    shell: WeakEntity<Shell>,
    focus: FocusHandle,
    bar: bool,
    locked: bool,
    items: Vec<String>,
    columns: usize,
    paused: bool,
    confirm: bool,
    selected: usize,
}
fn menu(s: &Shell) -> Vec<String> {
    let mut list = vec!["OpenMainWindow", "None"];
    if let Some(recording) = &s.recording {
        list.push("PauseScreenRecording");
        if !recording.window_bound() {
            list.push("ReframeRecording");
        }
        list.push("StopScreenRecording");
    } else {
        list.extend([
            "RectangleRegion",
            "PrintScreen",
            "WindowMenu",
            "ScreenRecorder",
            "ScreenRecorderGIF",
        ]);
    }
    if s.series.is_some() {
        list.push("StopAutoCapture");
    }
    list.extend([
        "None",
        "ClipboardUploadWithContentViewer",
        "OpenHistory",
        "OpenScreenshotsFolder",
        "None",
        "ToggleActionsToolbar",
        "DisableHotkeys",
        "ExitShareX",
    ]);
    list.into_iter().map(String::from).collect()
}
fn open(
    s: &Shell,
    bar: bool,
    confirm: bool,
    cx: &mut Cx,
) -> Task<Result<(AnyWindowHandle, Entity<Popup>)>> {
    let cfg = &s.config.toolbar;
    let locked = cfg.locked;
    let top = !bar || cfg.top;
    let items = if bar {
        cfg.items.iter().take(launcher::MAX).cloned().collect()
    } else {
        menu(s)
    };
    let paused = s.config.keys_paused;
    let owner = cx.weak_entity();
    let (at, area, scale) = if cfg!(feature = "visual-tests") {
        (
            (0, 0),
            native::Rect {
                x: 0,
                y: 0,
                w: 1280,
                h: 720,
            },
            1.,
        )
    } else {
        let at = if bar {
            cfg.position.unwrap_or_else(native::cursor)
        } else {
            native::cursor()
        };
        let (work, scale) = native::popup_area(at);
        (at, work, scale)
    };
    let (columns, width, height) = if bar {
        cfg.shape(area.w as f32 / scale)
    } else {
        let height = items
            .iter()
            .map(|name| if name == "None" { 9. } else { 32. })
            .sum::<f32>()
            + 12.;
        (1, 286., if confirm { 174. } else { height })
    };
    let r = launcher::popup(
        area,
        at,
        (
            (width * scale).round() as i32,
            (height * scale).round() as i32,
        ),
    );
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(0.), px(0.)),
            size(px(width), px(height)),
        ))),
        kind: WindowKind::PopUp,
        show: false,
        focus: false,
        titlebar: None,
        is_resizable: false,
        is_minimizable: false,
        is_movable: bar && !locked,
        ..Default::default()
    };
    let opening = gpui_kit::open_window(options, cx, move |w, cx| {
        let handle = w.window_handle();
        *slot(bar, cx) = Some(handle);
        cx.new(|cx| {
            let focus = cx.focus_handle();
            w.focus(&focus, cx);
            cx.on_release(move |_: &mut Popup, cx| {
                let current = slot(bar, cx);
                if current.is_some_and(|h| h.window_id() == handle.window_id()) {
                    *current = None;
                }
            })
            .detach();
            if !bar && !cfg!(feature = "visual-tests") {
                cx.observe_window_activation(w, |_, w, _| {
                    if !w.is_window_active() {
                        w.remove_window();
                    }
                })
                .detach();
            }
            Popup {
                shell: owner,
                items,
                bar,
                focus,
                columns,
                locked,
                paused,
                confirm,
                selected: 0,
            }
        })
    });
    cx.spawn(async move |_, cx| {
        let opened = opening.await?;
        // WM_SIZE must reach GPUI after its window borrow has ended.
        let id = opened.0.update(cx, |_, w, _| native::hwnd(w))?;
        native::place_popup(id, r, top, bar);
        Ok(opened)
    })
}
impl Shell {
    pub(crate) fn popup(&mut self, job: &str, cx: &mut Cx) {
        let bar = job == "ToggleActionsToolbar";
        if dismiss(bar, cx) && job != "ExitShareX" {
            return;
        }
        let task = open(self, bar, job == "ExitShareX", cx);
        cx.spawn(async move |weak, cx| {
            if let Err(e) = task.await {
                let _ = weak.update(cx, |s, cx| s.fail(e, cx));
            }
        })
        .detach()
    }
    fn quit_requested(&mut self, cx: &mut Cx) {
        if cfg!(feature = "visual-tests") {
            return;
        }
        if self.busy
            || self.recording.is_some()
            || self.series.is_some()
            || self.auto_scroll.is_some()
            || self.inbox.sending
            || self.batch.as_ref().is_some_and(|q| q.active)
            || self.text_draft.is_some()
            || self.draft.is_some()
            || self.file_form.as_ref().is_some_and(|f| f.dirty(cx))
            || self.trim.is_some()
            || self.photos.is_some()
        {
            native::show(self.window);
            return self.message(
                tr!(
                    "Finish the current task before quitting",
                    "Завершите текущую задачу перед выходом"
                ),
                cx,
            );
        }
        self.exit_requested = native::request_close(self.window);
        if !self.exit_requested {
            native::show(self.window);
            self.fail(
                tr!("Could not close the window", "Не удалось закрыть окно"),
                cx,
            );
        }
    }
}
impl Popup {
    fn choice(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(job) = self.items.get(i).cloned() else {
            return;
        };
        if job == "None" {
            return;
        }
        if job == "ExitShareX" && !self.bar {
            self.confirm = true;
            cx.notify();
            return;
        }
        if !self.bar || job == "ToggleActionsToolbar" {
            w.remove_window();
        }
        if self.bar && job == "ToggleActionsToolbar" {
            return;
        }
        let shell = self.shell.clone();
        cx.spawn(async move |_, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(55))
                .await;
            let _ = shell.update(cx, |s, cx| s.capture(&job, None, cx));
        })
        .detach();
    }
    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let key = e.keystroke.key.as_str();
        if key == "escape" {
            return w.remove_window();
        }
        if self.confirm {
            return;
        }
        if self.items.is_empty() {
            return;
        }
        if key == "enter" {
            return self.choice(self.selected, w, cx);
        }
        let step = match key {
            "up" | "left" => -1,
            "down" | "right" => 1,
            _ => return,
        };
        for _ in 0..self.items.len() {
            self.selected =
                (self.selected as isize + step).rem_euclid(self.items.len() as isize) as usize;
            if self.items[self.selected] != "None" {
                break;
            }
        }
        cx.notify();
    }
    fn item(&self, i: usize, cx: &Context<Self>) -> AnyElement {
        let job = self.items[i].as_str();
        if job == "None" {
            return if self.bar {
                row()
                    .w(px(36.))
                    .justify_center()
                    .child(div().w(px(1.)).h(px(18.)).bg(rgb(LINE)))
                    .into_any_element()
            } else {
                div()
                    .h(px(9.))
                    .flex_shrink_0()
                    .pt(px(4.))
                    .child(div().h(px(1.)).bg(rgb(LINE)))
                    .into_any_element()
            };
        }
        let name = if job == "DisableHotkeys" {
            if self.paused {
                tr!("Resume shortcuts", "Включить клавиши")
            } else {
                tr!("Pause shortcuts", "Пауза горячих клавиш")
            }
        } else {
            label(job)
        };
        let mut b = row()
            .id(("popup-action", i))
            .tab_index(0)
            .aria_label(name)
            .h(px(32.))
            .gap_2()
            .flex_shrink_0()
            .rounded_md()
            .cursor_pointer()
            .border_1()
            .border_color(transparent_black())
            .focus(|b| b.border_color(rgb(ORANGE)))
            .hover(|b| b.bg(rgb(HOVER)).text_color(rgb(TEXT)))
            .active(|b| b.opacity(0.7))
            .when(i == self.selected, |b| {
                b.bg(rgb(0x39271d)).text_color(rgb(0xffac70))
            })
            .on_click(cx.listener(move |s, _, w, cx| s.choice(i, w, cx)))
            .on_key_down(cx.listener(move |s, e: &KeyDownEvent, w, cx| {
                if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                    cx.stop_propagation();
                    s.choice(i, w, cx);
                }
            }))
            .child(icon(glyph(job)));
        b = if self.bar {
            b.w(px(34.))
                .mx(px(1.))
                .justify_center()
                .tooltip(move |w, cx| Tooltip::new(name).build(w, cx))
        } else {
            b.px_2().child(div().truncate().child(name))
        };
        b.into_any_element()
    }
    fn toolbar(&self, cx: &Context<Self>) -> Div {
        let mut group = col();
        for (row_index, chunk) in self.items.chunks(self.columns).enumerate() {
            let mut line = row().gap_0().h(px(36.));
            for i in 0..chunk.len() {
                line = line.child(self.item(row_index * self.columns + i, cx));
            }
            group = group.child(line);
        }
        let handle = div()
            .flex()
            .h_full()
            .items_center()
            .justify_center()
            .w(px(28.))
            .text_color(rgb(MUTED))
            .child(icon(if self.locked { I::Pin } else { I::Move }));
        let handle = if self.locked {
            handle
        } else {
            handle.cursor(CursorStyle::OpenHand).on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, _, w, cx| {
                    if cfg!(feature = "visual-tests") {
                        return;
                    }
                    let id = native::hwnd(w);
                    let handle = w.window_handle();
                    native::drag_popup(id);
                    let shell = s.shell.clone();
                    cx.spawn(async move |_, cx| {
                        for _ in 0..300 {
                            cx.background_executor()
                                .timer(Duration::from_millis(100))
                                .await;
                            if !native::mouse_buttons()[0] {
                                break;
                            }
                        }
                        let _ = shell.update(cx, |s, cx| {
                            if slot(true, cx).is_none_or(|h| h.window_id() != handle.window_id()) {
                                return;
                            }
                            s.config.toolbar.position = Some(native::origin(id));
                            s.save(cx);
                        });
                    })
                    .detach();
                }),
            )
        };
        row().gap_0().size_full().child(handle).child(group).child(
            div()
                .id("close-toolbar")
                .aria_label(tr!("Close", "Закрыть"))
                .tab_index(0)
                .flex()
                .size(px(32.))
                .justify_center()
                .items_center()
                .cursor_pointer()
                .rounded_md()
                .hover(|b| b.bg(rgb(HOVER)))
                .focus(|b| b.bg(rgb(HOVER)))
                .active(|b| b.opacity(0.7))
                .tooltip(|w, cx| Tooltip::new(tr!("Close · Esc", "Закрыть · Esc")).build(w, cx))
                .on_click(|_, w, _| w.remove_window())
                .on_key_down(|e, w, cx| {
                    if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                        cx.stop_propagation();
                        w.remove_window();
                    }
                })
                .child(icon(I::X)),
        )
    }
    fn confirmation(&self, cx: &Context<Self>) -> Div {
        let mut list = col()
            .size_full()
            .justify_center()
            .px_3()
            .gap_2()
            .child(title(tr!("Quit RustX?", "Закрыть RustX?")))
            .child(muted(tr!(
                "Global shortcuts will stop.",
                "Горячие клавиши отключатся."
            )));
        for (i, name) in [
            tr!("Keep running", "Оставить открытым"),
            tr!("Quit", "Выйти"),
        ]
        .into_iter()
        .enumerate()
        {
            let action = move |p: &mut Self, w: &mut Window, cx: &mut Context<Self>| {
                w.remove_window();
                if i == 1 {
                    let _ = p.shell.update(cx, |s, cx| s.quit_requested(cx));
                }
            };
            list = list.child(
                row()
                    .id(("quit", i))
                    .aria_label(name)
                    .tab_index(0)
                    .justify_center()
                    .h(px(34.))
                    .bg(rgb(PANEL))
                    .text_color(rgb(if i == 1 { 0xff8888 } else { TEXT }))
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|b| b.bg(rgb(HOVER)))
                    .focus(|b| b.bg(rgb(HOVER)))
                    .active(|b| b.opacity(0.7))
                    .on_click(cx.listener(move |p, _, w, cx| action(p, w, cx)))
                    .on_key_down(cx.listener(move |p, e: &KeyDownEvent, w, cx| {
                        if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                            action(p, w, cx)
                        }
                    }))
                    .child(name),
            );
        }
        list
    }
}
impl Render for Popup {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = col()
            .size_full()
            .bg(rgb(BG))
            .track_focus(&self.focus)
            .text_color(rgb(TEXT))
            .font_family("Segoe UI")
            .text_size(px(13.))
            .border_1()
            .border_color(rgb(LINE))
            .p(px(5.))
            .on_key_down(cx.listener(Self::key));
        if self.confirm {
            return root.child(self.confirmation(cx));
        }
        if self.bar {
            return root.child(self.toolbar(cx));
        }
        let mut list = col().id("actions").overflow_y_scroll();
        for i in 0..self.items.len() {
            list = list.child(self.item(i, cx));
        }
        root.child(list)
    }
}

impl Shell {
    fn edit_bar(&mut self, cx: &mut Cx, edit: impl FnOnce(&mut Bar)) {
        dismiss(true, cx);
        edit(&mut self.config.toolbar);
        self.save(cx);
        self.message(
            tr!(
                "Saved · use Show to open the toolbar",
                "Сохранено · откройте панель кнопкой «Показать»"
            ),
            cx,
        );
    }
    pub(super) fn bar_header(&self, cx: &Cx) -> Div {
        row()
            .px_3()
            .py_2()
            .child(tool(
                cx,
                "bar-back",
                tr!("Back · Esc", "Назад · Esc"),
                I::Undo2,
                |s, cx| {
                    s.bar_editor = false;
                    s.message("", cx)
                },
            ))
            .child(title(label("ToggleActionsToolbar")))
            .child(div().flex_1())
            .child(muted(format!(
                "{} / {}",
                self.config.toolbar.items.len(),
                launcher::MAX
            )))
            .child(btn(
                cx,
                "show-toolbar",
                tr!("Show", "Показать"),
                I::Play,
                |s, cx| {
                    dismiss(true, cx);
                    s.popup("ToggleActionsToolbar", cx)
                },
            ))
    }
    pub(super) fn bar_body(&self, cx: &Cx) -> Div {
        let bar = &self.config.toolbar;
        let mut current = col()
            .flex_1()
            .gap_1()
            .id("current-items")
            .overflow_y_scroll();
        let sep = tr!("Separator", "Разделитель");
        for (i, key) in bar.items.iter().enumerate() {
            let name = if key == "None" { sep } else { label(key) };
            let mut item = row()
                .gap_0()
                .flex_shrink_0()
                .pl_1()
                .bg(rgb(PANEL))
                .rounded_md()
                .child(muted(name).flex_1());
            if i > 0 {
                item = item.child(tool(
                    cx,
                    ("toolbar-up", i),
                    tr!("Move up", "Выше"),
                    I::ChevronUp,
                    move |s, cx| s.edit_bar(cx, |b| b.items.swap(i, i - 1)),
                ));
            }
            if i + 1 < bar.items.len() {
                item = item.child(tool(
                    cx,
                    ("toolbar-down", i),
                    tr!("Move down", "Ниже"),
                    I::ChevronDown,
                    move |s, cx| s.edit_bar(cx, |b| b.items.swap(i, i + 1)),
                ));
            }
            if key == "None" || bar.items.iter().filter(|n| n.as_str() != "None").count() > 1 {
                item = item.child(tool(
                    cx,
                    ("toolbar-remove", i),
                    tr!("Remove", "Убрать"),
                    I::X,
                    move |s, cx| {
                        s.edit_bar(cx, |b| {
                            b.items.remove(i);
                        })
                    },
                ));
            }
            current = current.child(item);
        }
        let mut add = col().flex_1().id("available-actions").overflow_y_scroll();
        if bar.items.len() >= launcher::MAX {
            add = add.child(muted(tr!(
                "Remove an item first",
                "Сначала уберите один пункт"
            )));
        } else {
            for (i, key) in std::iter::once("None")
                .chain(
                    crate::jobs::GROUPS
                        .iter()
                        .flat_map(|group| group.iter().copied()),
                )
                .enumerate()
            {
                if key != "None" && bar.items.iter().any(|e| e == key) {
                    continue;
                }
                let name = if key == "None" { sep } else { label(key) };
                add = add.child(
                    button(cx, ("toolbar-add", i), name, move |s, cx| {
                        s.edit_bar(cx, |b| b.items.push(key.to_owned()))
                    })
                    .justify_start()
                    .child(icon(I::Plus))
                    .child(div().truncate().child(name)),
                );
            }
        }
        col()
            .flex_1()
            .gap_2()
            .child(
                row()
                    .gap_1()
                    .flex_wrap()
                    .child(chip(
                        cx,
                        "bar-start",
                        tr!("At startup", "При запуске"),
                        bar.startup,
                        |s, cx| s.edit_bar(cx, |b| b.startup = !b.startup),
                    ))
                    .child(chip(
                        cx,
                        "bar-top",
                        tr!("Always on top", "Поверх окон"),
                        bar.top,
                        |s, cx| s.edit_bar(cx, |b| b.top = !b.top),
                    ))
                    .child(chip(
                        cx,
                        "bar-lock",
                        tr!("Lock position", "Закрепить"),
                        bar.locked,
                        |s, cx| s.edit_bar(cx, |b| b.locked = !b.locked),
                    ))
                    .child(tool(
                        cx,
                        "reset-point",
                        tr!("Reset position", "Сбросить положение"),
                        I::RotateCcw,
                        |s, cx| s.edit_bar(cx, |b| b.position = None),
                    )),
            )
            .child(
                div()
                    .flex()
                    .gap_3()
                    .min_h_0()
                    .flex_1()
                    .child(
                        col()
                            .flex_1()
                            .gap_1()
                            .child(muted(tr!("On toolbar", "На панели")))
                            .child(current),
                    )
                    .child(
                        col()
                            .flex_1()
                            .gap_1()
                            .child(muted(tr!("Add action", "Добавить действие")))
                            .child(add),
                    ),
            )
    }
}
#[cfg(feature = "visual-tests")]
pub(crate) async fn exercise_popups(shell: &Entity<Shell>, cx: &mut AsyncApp) {
    for (bar, confirm, name) in [
        (true, false, "toolbar"),
        (false, false, "tray"),
        (false, true, "quit"),
    ] {
        let (handle, popup) = shell
            .update(cx, |s, cx| open(s, bar, confirm, cx))
            .await
            .unwrap();
        cx.background_executor()
            .timer(Duration::from_millis(80))
            .await;
        handle
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                let image = w.render_to_image().unwrap();
                assert!(
                    image.width() <= 500 && image.height() <= 500,
                    "{name} {}x{}",
                    image.width(),
                    image.height()
                );
                image.save(format!("target/{name}.png")).unwrap();
                if name == "tray" {
                    popup.update(cx, |p, cx| {
                        let index = p.items.iter().position(|k| k == "DisableHotkeys").unwrap();
                        p.choice(index, w, cx);
                    });
                } else {
                    w.remove_window();
                }
            })
            .unwrap();
        if name == "tray" {
            for _ in 0..40 {
                if shell.update(cx, |s, _| s.config.keys_paused) {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(20))
                    .await;
            }
            shell.update(cx, |s, cx| {
                assert!(s.config.keys_paused);
                s.capture("DisableHotkeys", None, cx);
                assert!(!s.config.keys_paused);
                assert!(s.keys.is_none());
                assert!(!s.tray_ready());
                s.pause_bindings(cx);
                s.hide_to_tray(cx);
                let old_status = (s.status.clone(), s.error);
                s.desktop_event(native::DesktopEvent::Tray(false), cx);
                assert!(s.error && !s.status.is_empty());
                s.desktop_event(native::DesktopEvent::Action("Restore"), cx);
                (s.status, s.error) = old_status;
                assert!(s.keys.is_none() && !s.exit_requested);
            });
        }
    }
}
