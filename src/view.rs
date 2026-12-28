use super::*;
pub(crate) mod countdown;
mod desktop;
mod encoder;
pub(crate) use encoder::EncoderProbe;
mod index_panel;
pub(crate) use index_panel::IndexPanel;
#[cfg(feature = "visual-tests")]
pub(crate) use index_panel::exercise_index;
mod viewer;
pub(crate) use viewer::Viewer;
#[cfg(feature = "visual-tests")]
pub(crate) use viewer::exercise_viewer;
pub(crate) mod darkroom;
mod launcher;
mod monitor;
mod network;
pub(crate) mod pixels;
pub(crate) use launcher::dismiss_all;
#[cfg(feature = "visual-tests")]
pub(crate) use launcher::exercise_popups;
#[cfg(feature = "visual-tests")]
pub(crate) use monitor::exercise_monitor;
#[cfg(feature = "visual-tests")]
pub(crate) use network::exercise_network;
mod download_form;
pub(crate) use desktop::WindowPanel;
mod file_form;
pub(crate) use file_form::FileForm;
mod guide_settings;
pub(crate) use download_form::DownloadForm;
mod click_settings;
mod photo_tools;
mod trim;
pub(crate) use photo_tools::Photos;
#[cfg(feature = "visual-tests")]
pub(crate) use photo_tools::exercise_photos;
pub(crate) use trim::Trim;
#[cfg(feature = "visual-tests")]
pub(crate) use trim::exercise_export;
mod cloud_profile;
#[cfg(feature = "visual-tests")]
pub(crate) fn exercise_cloud_template(template: Template, w: &mut Window, cx: &mut Cx) {
    let profile = config::Profile(template.profile());
    let ProfileFields::Cloud(mut form) = ProfileFields::new(profile, w, cx) else {
        panic!("Expected cloud template")
    };
    form.exercise(w, cx);
}
mod folder_profile;
mod hosted_profile;
mod links_panel;
mod pin_settings;
mod profile_picker;
mod public_profile;
pub(crate) use folder_profile::ProfileFields;
mod prompt;
mod response_test;
pub(crate) use prompt::Prompt;
mod queue;
mod review;
mod text_draft;
pub(crate) use profile_picker::Template;
pub(crate) use response_test::ResponseTest;
pub(crate) use text_draft::Draft;
#[cfg(feature = "visual-tests")]
pub(crate) use text_draft::exercise_draft;
mod routes;
mod watch_panel;
mod workflow_panel;
use gpui_kit::{
    assets::IconName as I,
    component::{Icon, checkbox::Checkbox, tooltip::Tooltip},
    prelude::*,
};

const BG: u32 = 0x101114;
const PANEL: u32 = 0x191b1f;
const HOVER: u32 = 0x282b31;
const LINE: u32 = 0x2a2c31;
const MUTED: u32 = 0xa4a8b2;
const TEXT: u32 = 0xf2f2f3;
const ORANGE: u32 = 0xff852b;
fn row() -> Div {
    div().flex().items_center().min_w_0().gap_2()
}
fn col() -> Div {
    div().flex().flex_col().min_w_0().min_h_0()
}
fn muted(s: impl Into<SharedString>) -> Div {
    div()
        .truncate()
        .text_size(px(13.))
        .text_color(rgb(MUTED))
        .child(s.into())
}
fn title(s: impl Into<SharedString>) -> Div {
    div()
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(16.))
        .child(s.into())
}
fn icon(i: I) -> Icon {
    Icon::new(i).size(px(17.))
}
fn button(
    cx: &Cx,
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    action: impl Fn(&mut Shell, &mut Cx) + 'static,
) -> Stateful<Div> {
    let label = label.into();
    let action = std::rc::Rc::new(action);
    let press = action.clone();
    row()
        .id(id)
        .aria_label(label.clone())
        .tab_index(0)
        .h(px(32.))
        .flex_shrink_0()
        .justify_center()
        .rounded(px(7.))
        .px_2()
        .cursor_pointer()
        .border_1()
        .border_color(transparent_black())
        .text_size(px(13.))
        .text_color(rgb(MUTED))
        .hover(|b| b.bg(rgb(HOVER)).text_color(rgb(TEXT)))
        .active(|b| b.opacity(0.7))
        .focus(|b| b.border_color(rgb(ORANGE)))
        .on_click(cx.listener(move |s, _, _, cx| action(s, cx)))
        .on_key_down(cx.listener(move |s, e: &KeyDownEvent, _, cx| {
            if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                cx.stop_propagation();
                press(s, cx)
            }
        }))
}
fn btn(
    cx: &Cx,
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    i: I,
    action: impl Fn(&mut Shell, &mut Cx) + 'static,
) -> Stateful<Div> {
    let label = label.into();
    button(cx, id, label.clone(), action)
        .child(icon(i))
        .child(label)
}
fn tool(
    cx: &Cx,
    id: impl Into<ElementId>,
    name: &'static str,
    i: I,
    action: impl Fn(&mut Shell, &mut Cx) + 'static,
) -> Stateful<Div> {
    button(cx, id, name, action)
        .w(px(32.))
        .child(icon(i))
        .tooltip(move |w, cx| Tooltip::new(name).build(w, cx))
}
fn primary(b: Stateful<Div>) -> Stateful<Div> {
    b.bg(rgb(ORANGE))
        .text_color(rgb(0x201102))
        .font_weight(FontWeight::SEMIBOLD)
        .hover(|b| b.bg(rgb(0xffa45d)).text_color(rgb(BG)))
}
fn chip(
    cx: &Cx,
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    active: bool,
    action: impl Fn(&mut Shell, &mut Cx) + 'static,
) -> Stateful<Div> {
    let label = name.into();
    button(cx, id, label.clone(), action)
        .when(active, |b| {
            b.bg(rgb(0x3c271d))
                .text_color(rgb(0xffac70))
                .child(icon(I::Check))
        })
        .child(label)
}
fn label(job: &str) -> &'static str {
    match job {
        "PrintScreen" => tr!("Full screen", "Весь экран"),
        "RectangleRegion" => tr!("Region", "Область"),
        "RectangleTransparent" => tr!("Live region", "Область без паузы"),
        "ActiveWindow" => tr!("Window", "Окно"),
        "ScreenRecorderGIF" => tr!("Record GIF", "Запись GIF"),
        "ScrollingCapture" => tr!("Scrolling capture", "Длинный снимок"),
        "AutoScrollingCapture" => tr!("Auto-scroll capture", "Снимок с автопрокруткой"),
        "AutoCapture" => tr!("Timed captures", "Серия"),
        "StartAutoCapture" => tr!("Start timed captures", "Начать серию снимков"),
        "StopAutoCapture" => tr!("Stop timed captures", "Остановить серию"),
        "OCR" => tr!("Text recognition", "Распознавание текста"),
        "PinToScreenMenu" => tr!("Choose image to pin", "Выбрать, что закрепить"),
        "PinToScreen" => tr!("Pin screen region", "Закрепить область экрана"),
        "ScreenRecorder" => tr!("Record MP4", "Запись MP4"),
        "ScreenRecorderActiveWindow" => tr!("MP4 · active window", "MP4 · активное окно"),
        "ScreenRecorderGIFActiveWindow" => tr!("GIF · active window", "GIF · активное окно"),
        "ScreenRecorderFollowWindow" => tr!("MP4 · follow window", "MP4 · следить за окном"),
        "ScreenRecorderGIFFollowWindow" => tr!("GIF · follow window", "GIF · следить за окном"),
        "ScreenRecorderCustomRegion" => tr!("MP4 · saved region", "MP4 · сохранённая область"),
        "ScreenRecorderGIFCustomRegion" => tr!("GIF · saved region", "GIF · сохранённая область"),
        "StartScreenRecorder" => tr!("Start MP4", "Начать MP4"),
        "StartScreenRecorderGIF" => tr!("Start GIF", "Начать GIF"),
        "StopScreenRecording" => tr!("Stop recording", "Остановить запись"),
        "PauseScreenRecording" => tr!("Pause / resume recording", "Пауза / продолжение записи"),
        "ReframeRecording" => tr!("Change recording area", "Изменить область записи"),
        "AbortScreenRecording" => tr!("Discard recording…", "Удалить запись…"),
        "PinToScreenFromClipboard" => tr!("Pin clipboard image", "Закрепить из буфера"),
        "PinToScreenFromFile" => tr!("Pin image file", "Закрепить из файла"),
        "PinToScreenCloseAll" => tr!("Close all pins", "Закрыть закреплённые"),
        "ImageComparer" => tr!("Compare images", "Сравнить изображения"),
        "ImageCombiner" => tr!("Stack images", "Склеить вертикально"),
        "ImageConverter" => tr!("Convert", "Конвертация"),
        "ImageResizer" => tr!("Resize", "Размер"),
        "ImageSplitter" => tr!("Split grid", "Нарезка"),
        "ImageWatermark" => tr!("Watermark", "Водяной знак"),
        "IconConverter" => tr!("Create ICO", "Создать ICO"),
        "ImageThumbnailer" => tr!("Create thumbnail", "Создать миниатюру"),
        "VideoThumbnailer" => tr!("Contact sheet", "Лист кадров"),
        "VideoTrimmer" => tr!("Trim video", "Обрезать видео"),
        "AnimatedGifTrimmer" => tr!("Trim GIF", "Обрезать GIF"),
        "VideoConverter" => tr!("Convert to MP4", "Конвертировать в MP4"),
        "GifConverter" => tr!("Convert to GIF", "Конвертировать в GIF"),
        "StripMetadata" => tr!("Strip metadata", "Убрать метаданные"),
        "Metadata" => tr!("Metadata", "Метаданные"),
        "BackgroundRemover" => tr!("Remove background", "Удалить фон"),
        "AnalyzeImage" => tr!("Analyze image", "Анализ изображения"),
        "PhotoEditor" => tr!("Photo editor", "Фоторедактор"),
        "PixelEditor" => tr!("Pixel editor", "Пиксельный редактор"),
        "ImageViewer" => tr!("Image viewer", "Просмотр изображений"),
        "HashCheck" => tr!("File SHA-256", "SHA-256 файла"),
        "FileUpload" => tr!("Upload files", "Отправить файлы"),
        "FolderUpload" => tr!("Upload folder", "Отправить папку"),
        "DragDropUpload" => tr!("Drop files to upload", "Открыть очередь отправки"),
        "StopUploads" => tr!("Stop upload queue", "Остановить очередь"),
        "UploadText" => tr!("Upload text", "Отправить текст"),
        "IndexFolder" => tr!("Index folder", "Список файлов"),
        "ClipboardUpload" => tr!("Upload clipboard", "Отправить из буфера"),
        "UploadURL" => tr!("Upload from URL", "Загрузка по ссылке"),
        "ClipboardUploadWithContentViewer" => {
            tr!("Review clipboard upload", "Проверить и отправить из буфера")
        }
        "ShortenURL" => tr!("Shorten clipboard URL", "Сократить ссылку из буфера"),
        "LastUpload" => tr!("Last upload", "Последняя загрузка"),
        "FormatClipboardURL" => tr!("Format clipboard URL", "Оформить ссылку из буфера"),
        "MonitorTest" => tr!("Monitor test", "Проверка монитора"),
        "NetworkMonitor" => tr!("Network monitor", "Монитор сети"),
        "InspectWindow" => tr!("Inspect window", "Сведения об окне"),
        "BorderlessWindow" => tr!("Borderless window", "Окно без рамки"),
        "ActiveWindowBorderless" => tr!("Active window · borderless", "Активное окно без рамки"),
        "ActiveWindowTopMost" => tr!("Active window · on top", "Активное окно поверх других"),
        "DisableHotkeys" => tr!("Pause or resume shortcuts", "Пауза горячих клавиш"),
        "ToggleActionsToolbar" => tr!("Actions toolbar", "Панель действий"),
        "ToggleTrayMenu" => tr!("Tray menu", "Меню в трее"),
        "ExitShareX" => tr!("Quit RustX", "Выйти из RustX"),
        "OpenMainWindow" => tr!("Show RustX", "Показать RustX"),
        "OpenHistory" => tr!("History", "История"),
        "OpenImageHistory" => tr!("Image history", "История снимков"),
        "OpenScreenshotsFolder" => tr!("Capture folder", "Папка снимков"),
        "Monitor" => tr!("Display", "Монитор"),
        "CustomRegion" => tr!("Saved region", "Сохранённая область"),
        "WindowMenu" => tr!("Windows and displays", "Окна и мониторы"),
        "ScanQR" => tr!("Scan QR code", "Прочитать QR"),
        "ColorPicker" => tr!("Color picker", "Пипетка"),
        "MouseHighlighter" => tr!("Click highlights", "Подсветка кликов"),
        "Ruler" => tr!("Ruler", "Линейка"),
        "QRCode" => tr!("Create QR code", "Создать QR"),
        "ImageEditor" => tr!("Editor", "Редактор"),
        "ImageEffects" => tr!("Image effects", "Эффекты изображения"),
        "ImageBeautifier" => tr!("Frame image", "Оформить снимок"),
        "ImageEditorFromClipboard" => tr!("Edit clipboard image", "Изображение из буфера"),
        _ => tr!("Last region", "Повтор области"),
    }
}
fn line() -> Div {
    row()
        .py_2()
        .border_b_1()
        .border_color(rgb(LINE))
        .justify_between()
        .flex_shrink_0()
}
fn toggle(cx: &Cx, label: &'static str, value: bool, f: impl Fn(&mut Config) + 'static) -> Div {
    line().child(label).child(
        chip(
            cx,
            label,
            if value {
                tr!("On", "Вкл.")
            } else {
                tr!("Off", "Выкл.")
            },
            value,
            move |s, cx| {
                f(&mut s.config);
                s.save(cx)
            },
        )
        .bg(rgb(PANEL)),
    )
}
impl Shell {
    fn home(&self, cx: &Cx, compact: bool) -> Div {
        if let Some(form) = &self.download {
            return form.panel(cx);
        }
        if let Some(sheet) = &self.sheet {
            return self.links_panel(sheet, cx);
        }
        if let Some(q) = &self.batch {
            return q.view(cx, compact);
        }
        if let Some(review) = &self.review {
            return review.view(cx);
        }
        if self.pin_menu.is_some() {
            return self.pin_menu_view(cx);
        }
        if let Some((sources, plan)) = &self.sources {
            let plan = plan.clone();
            let mut list = col().flex_1().id("targets").overflow_y_scroll();
            for (i, target) in sources.iter().enumerate() {
                let name = target.label();
                let target = target.clone();
                let glyph = match &target {
                    native::CaptureSource::Window { .. } => I::AppWindow,
                    _ => I::Monitor,
                };
                list = list.child(
                    button(cx, ("source", i), name.clone(), move |s, cx| {
                        s.capture_source(target.clone(), cx)
                    })
                    .justify_start()
                    .child(icon(glyph))
                    .child(div().truncate().child(name)),
                );
            }
            return col()
                .flex_1()
                .gap_2()
                .child(
                    row()
                        .child(title(tr!("Windows and displays", "Окна и мониторы")))
                        .child(div().flex_1())
                        .child(tool(
                            cx,
                            "refresh-targets",
                            tr!("Refresh list", "Обновить список"),
                            I::RefreshCw,
                            move |s, cx| s.choose_source(plan.clone(), cx),
                        ))
                        .child(tool(
                            cx,
                            "close-targets",
                            tr!("Close list", "Закрыть список"),
                            I::X,
                            |s, cx| {
                                s.sources = None;
                                s.message("", cx)
                            },
                        )),
                )
                .child(list);
        }
        let mut actions = row().gap_2().flex_wrap();
        for (job, i) in [
            ("RectangleRegion", I::Scan),
            ("PrintScreen", I::Monitor),
            ("ActiveWindow", I::AppWindow),
            ("ScreenRecorder", I::Video),
        ] {
            if job == "ScreenRecorder" && self.recording.is_some() {
                continue;
            }
            let text = label(job);
            let keys = self
                .config
                .keys
                .iter()
                .enumerate()
                .find(|(n, b)| b.job == job && !self.failed.contains(n))
                .map(|(_, b)| b.keys.replace("Control", "Ctrl").replace(", ", " + "))
                .unwrap_or_else(|| tr!("Unassigned", "Без сочетания").into());
            let b = button(cx, job, text, move |s, cx| s.capture(job, None, cx))
                .h(px(68.))
                .flex_1()
                .min_w(px(121.))
                .flex_col()
                .gap_1()
                .bg(rgb(PANEL))
                .text_color(rgb(TEXT))
                .child(row().child(icon(i)).child(text))
                .child(div().text_size(px(12.)).truncate().opacity(0.8).child(keys));
            actions = actions.child(if job == "RectangleRegion" {
                primary(b)
            } else {
                b
            })
        }
        let action = |id: &'static str, name: &'static str, icon, f: fn(&mut Shell, &mut Cx)| {
            if compact {
                tool(cx, id, name, icon, f)
            } else {
                btn(cx, id, name, icon, f)
            }
        };
        let extras = row()
            .flex_wrap()
            .gap_1()
            .child(tool(
                cx,
                "live-region",
                tr!(
                    "Live region · select without freezing",
                    "Выбор области без остановки экрана"
                ),
                I::Focus,
                |s, cx| s.capture("RectangleTransparent", None, cx),
            ))
            .child(action(
                "monitor",
                tr!("Display", "Монитор"),
                I::Monitor,
                |s, cx| s.capture("Monitor", None, cx),
            ))
            .child(tool(
                cx,
                "choose-target",
                tr!("Choose a window or display", "Выбрать окно или монитор"),
                I::Ellipsis,
                |s, cx| s.choose_source(s.config.snapshot(None), cx),
            ))
            .when(self.recording.is_none(), |row| {
                row.child(btn(cx, "gif", "GIF", I::Video, |s, cx| {
                    s.capture("ScreenRecorderGIF", None, cx)
                }))
            })
            .child(tool(
                cx,
                "scroll",
                tr!("Scrolling screenshot", "Длинный снимок с прокруткой"),
                I::ArrowDown,
                |s, cx| s.capture("ScrollingCapture", None, cx),
            ))
            .child(tool(
                cx,
                "series",
                tr!("Timed screenshots", "Серия снимков"),
                I::Timer,
                |s, cx| s.capture("AutoCapture", None, cx),
            ))
            .when(self.last.is_some(), |b| {
                b.child(action(
                    "last",
                    tr!("Repeat", "Повторить"),
                    I::RotateCcw,
                    |s, cx| s.capture("LastRegion", None, cx),
                ))
            })
            .child(div().flex_1())
            .child(tool(
                cx,
                "pin-source",
                tr!("Pin to screen", "Закрепить на экране"),
                I::Pin,
                |s, cx| s.capture("PinToScreenMenu", None, cx),
            ))
            .child(tool(
                cx,
                "paste",
                tr!(
                    "Edit clipboard image · Ctrl+V",
                    "Изображение из буфера · Ctrl+V"
                ),
                I::Image,
                |s, cx| s.paste_image(cx),
            ))
            .child(tool(
                cx,
                "edit",
                tr!(
                    "Open an image in the editor",
                    "Открыть изображение в редакторе"
                ),
                I::Pen,
                |s, cx| s.pick("edit", cx),
            ))
            .child(tool(
                cx,
                "qr",
                tr!(
                    "Create QR code from clipboard text",
                    "QR-код из текста в буфере"
                ),
                I::QrCode,
                |s, cx| s.qr(cx),
            ))
            .child(tool(
                cx,
                "compose",
                label("UploadText"),
                I::Type,
                |s, cx| s.capture("UploadText", None, cx),
            ))
            .child(action(
                "send-file",
                tr!("Files", "Файлы"),
                I::FileUp,
                |s, cx| s.capture("DragDropUpload", None, cx),
            ))
            .child(if compact {
                tool(
                    cx,
                    "send-text",
                    tr!("Review clipboard upload", "Проверить и отправить из буфера"),
                    I::Clipboard,
                    |s, cx| s.capture("ClipboardUpload", None, cx),
                )
            } else {
                btn(
                    cx,
                    "send-text",
                    tr!("Clipboard", "Из буфера"),
                    I::Clipboard,
                    |s, cx| s.capture("ClipboardUpload", None, cx),
                )
            });
        let mut list = col().flex_1().id("history").overflow_y_scroll();
        let mut visible = false;
        for (i, item) in self.config.history.iter().enumerate() {
            let video = item
                .path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("mp4") || s.eq_ignore_ascii_case("gif"));
            if !self.history_filter.matches(video, item.url.is_some()) {
                continue;
            }
            visible = true;
            let file = item
                .path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            let mut r = line()
                .gap_1()
                .child(div().mr_2().text_color(rgb(MUTED)).child(icon(if video {
                    I::Video
                } else {
                    I::Image
                })))
                .child(
                    col()
                        .flex_1()
                        .child(
                            div()
                                .truncate()
                                .id(("history-name", i))
                                .aria_label(if video {
                                    label("Metadata")
                                } else {
                                    label("ImageViewer")
                                })
                                .cursor_pointer()
                                .tab_index(0)
                                .hover(|n| n.text_color(rgb(ORANGE)))
                                .active(|n| n.opacity(0.7))
                                .focus(|n| n.text_color(rgb(ORANGE)))
                                .tooltip(move |w, cx| {
                                    Tooltip::new(if video {
                                        label("Metadata")
                                    } else {
                                        label("ImageViewer")
                                    })
                                    .build(w, cx)
                                })
                                .on_click(cx.listener(move |s, _, _, cx| s.view_history(i, cx)))
                                .on_key_down(cx.listener(move |s, e: &KeyDownEvent, _, cx| {
                                    if e.keystroke.key == "enter" {
                                        cx.stop_propagation();
                                        s.view_history(i, cx);
                                    }
                                }))
                                .child(file),
                        )
                        .child(muted(item.when.clone())),
                );
            if let Some(url) = item.url.clone() {
                let info = Arc::new(links::Link::from(item));
                r = r.child(tool(
                    cx,
                    ("link-formats", i),
                    tr!("Link formats", "Форматы ссылки"),
                    I::Ellipsis,
                    move |s, cx| s.show_link(info.clone(), cx),
                ));
                for (kind, name, link, glyph) in [
                    (
                        "thumbnail-url",
                        tr!("Copy thumbnail link", "Копировать ссылку на миниатюру"),
                        &item.related.thumbnail,
                        I::Image,
                    ),
                    (
                        "delete-url",
                        tr!(
                            "Copy private deletion link",
                            "Копировать приватную ссылку на удаление"
                        ),
                        &item.related.deletion,
                        I::KeyRound,
                    ),
                ] {
                    if let Some(link) = link.clone() {
                        r = r.child(
                            tool(cx, (kind, i), name, glyph, move |s, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(link.clone()));
                                s.message(
                                    if kind == "delete-url" {
                                        tr!(
                                            "Private deletion link copied · do not share",
                                            "Приватная ссылка на удаление в буфере · не публикуйте"
                                        )
                                    } else {
                                        tr!("Thumbnail link copied", "Ссылка на миниатюру в буфере")
                                    },
                                    cx,
                                )
                            })
                            .text_color(rgb(
                                if kind == "delete-url" {
                                    0xff8585
                                } else {
                                    MUTED
                                },
                            )),
                        )
                    }
                }
                r = r.child(
                    tool(
                        cx,
                        ("link", i),
                        tr!("Copy link", "Копировать ссылку"),
                        I::Link2,
                        move |s, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(url.clone()));
                            s.message(tr!("Link copied", "Ссылка скопирована"), cx)
                        },
                    )
                    .text_color(rgb(ORANGE)),
                )
            }
            if video {
                let path = item.path.clone();
                r = r.child(tool(
                    cx,
                    ("trim-history", i),
                    tr!("Trim or crop a copy", "Обрезать копию"),
                    I::Scissors,
                    move |s, cx| {
                        let gif = path
                            .extension()
                            .is_some_and(|e| e.eq_ignore_ascii_case("gif"));
                        s.load_trim(
                            path.clone(),
                            if gif {
                                clips::timeline::Action::Gif
                            } else {
                                clips::timeline::Action::Video
                            },
                            s.config.snapshot(None),
                            cx,
                        );
                    },
                ));
            } else {
                r = r.child(tool(
                    cx,
                    ("pin-history", i),
                    tr!("Pin original", "Закрепить оригинал"),
                    I::Pin,
                    move |s, cx| {
                        s.pin_input(
                            region::Input::File(s.config.history[i].path.clone()),
                            s.config.pin_options,
                            cx,
                        )
                    },
                ));
                r = r.child(tool(
                    cx,
                    ("edit", i),
                    tr!("Edit a copy", "Изменить копию"),
                    I::Pen,
                    move |s, cx| s.edit(s.config.history[i].path.clone(), cx),
                ));
                r = r.child(tool(
                    cx,
                    ("copy", i),
                    tr!("Copy screenshot", "Копировать снимок"),
                    I::Copy,
                    move |s, cx| s.copy(s.config.history[i].path.clone(), cx),
                ));
            }
            r = r
                .child(tool(
                    cx,
                    ("upload", i),
                    tr!("Upload to server", "Загрузить на сервер"),
                    I::CloudUpload,
                    move |s, cx| {
                        s.upload(
                            s.config.history[i].path.clone(),
                            if video { s.config.file } else { s.config.image },
                            cx,
                        )
                    },
                ))
                .child(tool(
                    cx,
                    ("show", i),
                    tr!("Show in folder", "Показать в папке"),
                    I::FolderOpen,
                    move |s, cx| cx.reveal_path(&s.config.history[i].path),
                ))
                .child(tool(
                    cx,
                    ("remove", i),
                    tr!(
                        "Remove from history and keep the file",
                        "Убрать из истории, оставить файл"
                    ),
                    I::X,
                    move |s, cx| {
                        s.config.history.remove(i);
                        s.save(cx)
                    },
                ));
            list = list.child(r)
        }
        if !visible && !self.config.history.is_empty() {
            list = list.child(
                col()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .child(muted(tr!("No matches", "Нет совпадений")))
                    .child(btn(
                        cx,
                        "show-all",
                        tr!("Show all", "Показать все"),
                        I::List,
                        |s, cx| {
                            s.history_filter = history::Filter::All;
                            cx.notify()
                        },
                    )),
            );
        } else if self.config.history.is_empty() {
            list = list.child(
                col()
                    .flex_1()
                    .min_h(px(124.))
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .child(Icon::new(I::Image).size(px(30.)).text_color(rgb(0x707784)))
                    .child(tr!(
                        "Your captures will appear here",
                        "Здесь появятся снимки и записи"
                    ))
                    .child(muted(tr!(
                        "Select a region or capture the full screen.",
                        "Выберите область или снимите весь экран."
                    ))),
            )
        }
        col()
            .flex_1()
            .gap_2()
            .child(actions)
            .child(extras)
            .child(
                row()
                    .mt_2()
                    .child(title(tr!("History", "История")))
                    .when_some(self.last_link.clone(), |r, link| {
                        r.child(tool(
                            cx,
                            "last-link",
                            tr!("Last upload", "Последняя загрузка"),
                            I::Link2,
                            move |s, cx| s.show_link(link.clone(), cx),
                        ))
                    })
                    .when(!self.config.history.is_empty(), |r| {
                        r.child(btn(
                            cx,
                            "filter",
                            self.history_filter.label(),
                            I::ListFilter,
                            |s, cx| {
                                s.history_filter = s.history_filter.next();
                                cx.notify()
                            },
                        ))
                    })
                    .child(div().flex_1())
                    .child(tool(
                        cx,
                        "history-import",
                        tr!(
                            "Import ShareX History.json",
                            "Импортировать History.json из ShareX"
                        ),
                        I::Download,
                        |s, cx| s.pick("history", cx),
                    ))
                    .child(btn(
                        cx,
                        "folder",
                        tr!("Capture folder", "Папка снимков"),
                        I::FolderOpen,
                        |s, cx| match std::fs::create_dir_all(&s.config.folder) {
                            Ok(()) => cx.reveal_path(&s.config.folder),
                            Err(e) => s.fail(e, cx),
                        },
                    )),
            )
            .child(list)
    }
    fn servers(&self, cx: &Cx) -> Div {
        if self.new_server {
            return profile_picker::picker(cx);
        }
        if let Some((_, ProfileFields::Folder(form))) = &self.draft {
            return form.panel(cx);
        }
        if let Some((_, ProfileFields::Cloud(form))) = &self.draft {
            return form.panel(cx);
        }
        if let Some((_, ProfileFields::Public(form))) = &self.draft {
            return form.panel(cx);
        }
        if let Some((_, ProfileFields::Hosted(form))) = &self.draft {
            return form.panel(cx);
        }
        if let Some((index, ProfileFields::Json(state))) = &self.draft {
            if let Some(test) = &self.response_test {
                return test.panel(cx);
            }
            return col()
                .flex_1()
                .gap_2()
                .child(
                    row()
                        .child(title(if *index >= self.config.profiles.len() {
                            tr!("New server", "Новый сервер")
                        } else {
                            tr!("Edit server", "Изменить сервер")
                        }))
                        .child(div().flex_1())
                        .child(tool(
                            cx,
                            "try-response",
                            tr!("Test response offline", "Проверить ответ локально"),
                            I::Play,
                            |s, cx| {
                                s.response_test = Some(ResponseTest::default());
                                s.message(
                                    tr!(
                                        "Local test · No request sent",
                                        "Локальная проверка · Данные не отправлялись"
                                    ),
                                    cx,
                                )
                            },
                        ))
                        .child(btn(
                            cx,
                            "export",
                            tr!("Export", "Экспорт"),
                            I::Download,
                            |s, cx| s.export_profile(cx),
                        ))
                        .child(btn(
                            cx,
                            "cancel-edit",
                            tr!("Cancel", "Отмена"),
                            I::X,
                            |s, cx| {
                                s.draft = None;
                                s.message("", cx)
                            },
                        ))
                        .child(primary(btn(
                            cx,
                            "save-edit",
                            tr!("Save", "Сохранить"),
                            I::Check,
                            |s, cx| s.commit_profile(cx),
                        ))),
                )
                .child(muted(tr!(
                    "Credentials appear here and are exported as plain text",
                    "Ключи видны в редакторе и сохранятся при экспорте открытым текстом"
                )))
                .child(
                    div().flex_1().min_h_0().child(
                        component::input::Textarea::new(state)
                            .aria_label(tr!(
                                "ShareX server configuration",
                                "Настройки сервера в формате ShareX"
                            ))
                            .h_full(),
                    ),
                );
        }
        let mut list = col().id("profiles").overflow_y_scroll().flex_1();
        for (i, p) in self.config.profiles.iter().enumerate() {
            let mut controls = row().gap_0().flex_wrap();
            for (kind, name, active) in [
                ("img", tr!("Images", "Снимки"), self.config.image),
                ("file", tr!("Files", "Файлы"), self.config.file),
                ("text", tr!("Text", "Текст"), self.config.text),
                ("shorten", tr!("Links", "Ссылки"), self.config.shortener),
                (
                    "share",
                    tr!("Share URL", "Отправка URL"),
                    self.config.sharer.and_then(crate::links::ShareVia::index),
                ),
            ] {
                if !p.supports(kind) {
                    continue;
                }
                controls = controls.child(chip(
                    cx,
                    (kind, i),
                    name,
                    active == Some(i),
                    move |s, cx| {
                        if kind == "share" {
                            let target = crate::links::ShareVia::Profile(i);
                            s.config.sharer = (s.config.sharer != Some(target)).then_some(target);
                            s.save(cx);
                            return;
                        }
                        let slot = match kind {
                            "img" => &mut s.config.image,
                            "file" => &mut s.config.file,
                            "shorten" => &mut s.config.shortener,
                            _ => &mut s.config.text,
                        };
                        *slot = if *slot == Some(i) { None } else { Some(i) };
                        s.config.pause_folders();
                        s.refresh_folders(cx);
                        s.config.auto = false;
                        s.config.trust_shortener = false;
                        s.save(cx);
                        s.message(
                            tr!(
                                "Destinations updated · automatic uploads off",
                                "Назначения обновлены · автоотправка выключена"
                            ),
                            cx,
                        )
                    },
                ))
            }
            if p.shortens_urls() && self.config.shortener == Some(i) {
                controls = controls.child(btn(
                    cx,
                    "shorten-url",
                    tr!("Shorten clipboard URL", "Сократить ссылку из буфера"),
                    I::Link2,
                    |s, cx| s.capture("ShortenURL", None, cx),
                ));
            }
            let remove = if self.confirm == Some(i) {
                btn(
                    cx,
                    ("yes", i),
                    tr!("Delete", "Удалить"),
                    I::X,
                    move |s, cx| {
                        s.config.profiles.remove(i);
                        let shift = |idx: &mut Option<usize>| {
                            *idx = idx.and_then(|n| {
                                if n == i {
                                    None
                                } else {
                                    Some(n - usize::from(n > i))
                                }
                            })
                        };
                        shift(&mut s.config.image);
                        shift(&mut s.config.file);
                        shift(&mut s.config.text);
                        shift(&mut s.config.shortener);
                        s.config.sharer = s.config.sharer.and_then(|via| via.removed(i));
                        for rule in &mut s.config.watches {
                            shift(&mut rule.server);
                            if let Some(routes) = &mut rule.routes {
                                for slot in routes {
                                    shift(slot)
                                }
                            }
                        }
                        for entry in &mut s.inbox.entries {
                            shift(&mut entry.item.server);
                            shift(&mut entry.item.text_server)
                        }
                        s.config.pause_folders();
                        s.refresh_folders(cx);
                        s.workflow_key = None;
                        s.edit_route = None;
                        s.config.remove_shortcut_profile(i);
                        s.config.auto = false;
                        s.config.trust_shortener = false;
                        s.confirm = None;
                        s.listen(cx);
                        s.save(cx)
                    },
                )
                .text_color(rgb(0xff8888))
            } else {
                tool(
                    cx,
                    ("del", i),
                    tr!("Delete profile", "Удалить профиль"),
                    I::X,
                    move |s, cx| {
                        s.confirm = Some(i);
                        cx.notify()
                    },
                )
            };
            list = list.child(
                line()
                    .flex_wrap()
                    .child(
                        col()
                            .flex_1()
                            .min_w(px(145.))
                            .child(div().truncate().child(format!("{}. {}", i + 1, p.name())))
                            .child(muted(if p.shared_folder() {
                                format!("{}  ·  {}", p.label(), p.host())
                            } else {
                                format!("{}  ·  {}", p.host(), p.label())
                            })),
                    )
                    .child(
                        controls
                            .child(tool(
                                cx,
                                ("profile", i),
                                if p.shared_folder() {
                                    tr!("Review shared folder", "Проверить общую папку")
                                } else {
                                    tr!(
                                        "Edit JSON including credentials",
                                        "Изменить JSON с ключами"
                                    )
                                },
                                I::Pen,
                                move |s, cx| {
                                    s.open_profile = Some(i);
                                    cx.notify()
                                },
                            ))
                            .child(remove),
                    ),
            )
        }
        if self.config.profiles.is_empty() {
            list = list.child(
                col()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .child(title(tr!("No servers selected", "Серверы не выбраны")))
                    .child(muted(tr!(
                        "Captures are saved on this computer only.",
                        "Снимки сохраняются только на компьютере."
                    ))),
            )
        }
        col().flex_1().gap_3()
            .child(row().flex_wrap().child(title(tr!("Profiles", "Профили"))).child(div().flex_1())
                .child(btn(cx,"new",tr!("New", "Создать"),I::Plus,|s,cx|{s.new_server=true;s.confirm=None;cx.notify()}))
                .child(btn(cx,"local",tr!("From ShareX", "Из ShareX"),I::Download,|s,cx|{
                    if let Some(dir)=dirs::document_dir(){s.import(dir.join("ShareX"),cx)}
                }).bg(rgb(PANEL)))
                .child(primary(btn(cx,"import",tr!("Import file", "Импорт файла"),I::FileUp,|s,cx|s.pick("import",cx)))))
            .child(muted(tr!("Import .sxcu, .sxb or JSON. Settings files can also change capture options and shortcuts.", "Поддерживаются .sxcu, .sxb и JSON. Импорт также меняет параметры захвата и сочетания.")))
            .child(list)
            .child(toggle(cx,tr!("Upload screenshots and recordings automatically", "Отправлять снимки и записи автоматически"),self.config.auto,|c|c.auto = !c.auto))
    }
    fn utilities(&self, cx: &Cx) -> Div {
        use utilities::Operation::*;
        let mut content = col()
            .gap_3()
            .child(
                row()
                    .flex_wrap()
                    .child(title(tr!("Tools", "Инструменты")))
                    .child(div().flex_1())
                    .child(
                        btn(
                            cx,
                            "click-tool",
                            label("MouseHighlighter"),
                            I::Focus,
                            |s, cx| s.capture("MouseHighlighter", None, cx),
                        )
                        .when(self.highlights.on(), primary),
                    )
                    .child(btn(
                        cx,
                        "image-effects",
                        label("ImageEffects"),
                        I::Settings2,
                        |s, cx| s.pick("effects", cx),
                    ))
                    .child(btn(
                        cx,
                        "image-frame",
                        label("ImageBeautifier"),
                        I::Radius,
                        |s, cx| s.pick("beautify", cx),
                    )),
            )
            .child(
                row()
                    .gap_1()
                    .flex_wrap()
                    .child(
                        btn(
                            cx,
                            "photo-editor",
                            label("PhotoEditor"),
                            I::Layers,
                            |s, cx| s.capture("PhotoEditor", None, cx),
                        )
                        .bg(rgb(PANEL)),
                    )
                    .child(
                        btn(
                            cx,
                            "pixel-editor",
                            label("PixelEditor"),
                            I::Grid2x2,
                            |s, cx| s.capture("PixelEditor", None, cx),
                        )
                        .bg(rgb(PANEL)),
                    )
                    .child(
                        btn(cx, "viewer", label("ImageViewer"), I::Eye, |s, cx| {
                            s.capture("ImageViewer", None, cx)
                        })
                        .bg(rgb(PANEL)),
                    )
                    .child(
                        btn(
                            cx,
                            "background",
                            label("BackgroundRemover"),
                            I::Eraser,
                            |s, cx| s.capture("BackgroundRemover", None, cx),
                        )
                        .bg(rgb(PANEL)),
                    )
                    .child(
                        btn(
                            cx,
                            "analyze",
                            label("AnalyzeImage"),
                            I::MessageSquare,
                            |s, cx| s.capture("AnalyzeImage", None, cx),
                        )
                        .bg(rgb(PANEL)),
                    )
                    .child(
                        btn(cx, "metadata", label("Metadata"), I::Info, |s, cx| {
                            s.capture("Metadata", None, cx)
                        })
                        .bg(rgb(PANEL)),
                    )
                    .child(
                        btn(cx, "index", label("IndexFolder"), I::List, |s, cx| {
                            s.capture("IndexFolder", None, cx)
                        })
                        .bg(rgb(PANEL)),
                    ),
            );
        content = content.child(
            row()
                .gap_1()
                .flex_wrap()
                .child(
                    btn(
                        cx,
                        "inspect",
                        label("InspectWindow"),
                        I::AppWindow,
                        |s, cx| s.capture("InspectWindow", None, cx),
                    )
                    .bg(rgb(PANEL)),
                )
                .child(
                    btn(
                        cx,
                        "actions-menu",
                        label("ToggleActionsToolbar"),
                        I::Grid2x2,
                        |s, cx| s.capture("ToggleActionsToolbar", None, cx),
                    )
                    .bg(rgb(PANEL)),
                )
                .child(tool(
                    cx,
                    "edit-toolbar",
                    tr!("Customize toolbar", "Настроить панель"),
                    I::Settings2,
                    |s, cx| {
                        s.bar_editor = true;
                        s.message("", cx)
                    },
                ))
                .child(
                    btn(
                        cx,
                        "tray-menu",
                        label("ToggleTrayMenu"),
                        I::List,
                        |s, cx| s.popup("ToggleTrayMenu", cx),
                    )
                    .bg(rgb(PANEL)),
                )
                .child(
                    btn(
                        cx,
                        "monitor-test",
                        label("MonitorTest"),
                        I::Monitor,
                        |s, cx| s.capture("MonitorTest", None, cx),
                    )
                    .bg(rgb(PANEL)),
                )
                .child(
                    btn(
                        cx,
                        "network-monitor",
                        label("NetworkMonitor"),
                        I::Activity,
                        |s, cx| s.capture("NetworkMonitor", None, cx),
                    )
                    .bg(rgb(PANEL)),
                ),
        );
        let mut photos = row().flex_wrap().gap_1();
        for (job, i) in [
            ("ImageResizer", I::Maximize2),
            ("ImageSplitter", I::Grid2x2),
            ("ImageWatermark", I::Type),
            ("IconConverter", I::AppWindow),
            ("ImageConverter", I::Image),
        ] {
            photos = photos.child(
                btn(cx, job, label(job), i, move |s, cx| {
                    s.capture(job, None, cx)
                })
                .bg(rgb(PANEL))
                .text_color(rgb(TEXT)),
            );
        }
        content = content.child(
            col()
                .gap_1()
                .child(muted(tr!("Batch images", "Пакетная обработка")))
                .child(photos),
        );
        let mut tools = row().flex_wrap().gap_1();
        for (job, icon) in [
            ("VideoTrimmer", I::Scissors),
            ("AnimatedGifTrimmer", I::Image),
            ("VideoThumbnailer", I::Grid2x2),
        ] {
            tools = tools.child(
                btn(cx, job, label(job), icon, move |s, cx| {
                    s.capture(job, None, cx)
                })
                .bg(rgb(PANEL))
                .text_color(rgb(TEXT)),
            );
        }
        content = content.child(
            col()
                .gap_1()
                .child(muted(tr!("Video and GIF", "Видео и GIF")))
                .child(tools),
        );
        for (group, ops) in [
            (
                tr!("Size and format", "Размер и формат"),
                vec![
                    (
                        Convert,
                        tr!("Convert to capture format", "В формат снимков"),
                        I::Image,
                    ),
                    (Half, tr!("Half size", "Уменьшить вдвое"), I::Minimize2),
                    (Small, tr!("512 px thumbnail", "Миниатюра 512 px"), I::Crop),
                    (
                        Strip,
                        tr!("Copy without tags", "Копия без тегов"),
                        I::EyeOff,
                    ),
                ],
            ),
            (
                tr!("Transform", "Преобразования"),
                vec![
                    (Rotate, tr!("Rotate 90°", "Повернуть на 90°"), I::RotateCcw),
                    (Flip, tr!("Flip", "Отразить"), I::Move),
                    (Gray, tr!("Grayscale", "Оттенки серого"), I::Circle),
                    (Invert, tr!("Invert", "Инверсия"), I::Focus),
                ],
            ),
            (
                tr!("Multiple images", "Несколько изображений"),
                vec![
                    (
                        JoinV,
                        tr!("Stack vertically", "Склеить вертикально"),
                        I::ArrowDown,
                    ),
                    (
                        JoinH,
                        tr!("Join horizontally", "Склеить в ряд"),
                        I::RectangleHorizontal,
                    ),
                    (
                        Diff,
                        tr!("Show differences", "Показать отличия"),
                        I::Grid2x2,
                    ),
                ],
            ),
            (
                tr!("Copy result", "Скопировать результат"),
                vec![
                    (Palette, tr!("HEX palette", "Палитра HEX"), I::Pipette),
                    (Digest, tr!("File SHA-256", "SHA-256 файла"), I::File),
                ],
            ),
        ] {
            let mut buttons = row().flex_wrap().gap_1();
            for (op, name, i) in ops {
                buttons = buttons.child(
                    btn(cx, name, name, i, move |s, cx| s.utility(op, cx))
                        .bg(rgb(PANEL))
                        .text_color(rgb(TEXT)),
                )
            }
            content = content.child(col().gap_1().child(muted(group)).child(buttons))
        }
        content = content.child(
            col().gap_1().child(muted(tr!("Links", "Ссылки"))).child(
                row()
                    .flex_wrap()
                    .child(
                        btn(
                            cx,
                            "format-url",
                            label("FormatClipboardURL"),
                            I::Link2,
                            |s, cx| s.capture("FormatClipboardURL", None, cx),
                        )
                        .bg(rgb(PANEL))
                        .text_color(rgb(TEXT)),
                    )
                    .child(
                        btn(
                            cx,
                            "upload-url",
                            label("UploadURL"),
                            I::Download,
                            |s, cx| s.capture("UploadURL", None, cx),
                        )
                        .bg(rgb(PANEL))
                        .text_color(rgb(TEXT)),
                    ),
            ),
        );
        if let Some([start, duration]) = &self.clip_inputs {
            use component::input::Input;
            let from = tr!("Start (s)", "Начало (с)");
            let length = tr!("Length (s)", "Длина (с)");
            let fields = row()
                .flex_wrap()
                .gap_1()
                .child(muted(from))
                .child(div().w(px(76.)).child(Input::new(start).aria_label(from)))
                .child(muted(length))
                .child(
                    div()
                        .w(px(76.))
                        .child(Input::new(duration).aria_label(length)),
                )
                .child(
                    btn(cx, "to-mp4", "MP4", I::Video, |s, cx| {
                        s.clip(clips::Format::Mp4, cx)
                    })
                    .bg(rgb(PANEL)),
                )
                .child(
                    btn(cx, "to-gif", "GIF", I::Image, |s, cx| {
                        s.clip(clips::Format::Gif, cx)
                    })
                    .bg(rgb(PANEL)),
                )
                .child(
                    btn(cx, "frame", tr!("Frame", "Кадр"), I::Camera, |s, cx| {
                        s.clip(clips::Format::Frame, cx)
                    })
                    .bg(rgb(PANEL)),
                );
            content = content.child(
                col()
                    .gap_1()
                    .child(muted(tr!(
                        "Video and GIF · blank length runs to the end · Esc to stop",
                        "Видео и GIF · пустая длина — до конца · Esc для остановки"
                    )))
                    .child(fields),
            );
        }
        col()
            .flex_1()
            .child(div().id("utilities").overflow_y_scroll().child(content))
    }
    fn recording_settings(&self, cx: &Cx) -> Div {
        let cfg = &self.config;
        let mut block = col()
            .mt_3()
            .gap_1()
            .child(title(tr!("Recording", "Запись")));
        for (gif, label, current, rates) in [
            (false, "MP4", cfg.video_fps, [15, 24, 30, 60]),
            (true, "GIF", cfg.gif_fps, [5, 10, 15, 20]),
        ] {
            let mut options = row().gap_1().flex_wrap();
            for fps in rates {
                options = options.child(chip(
                    cx,
                    (label, fps as usize),
                    fps.to_string(),
                    current == fps,
                    move |s, cx| {
                        if gif {
                            s.config.gif_fps = fps
                        } else {
                            s.config.video_fps = fps
                        }
                        s.save(cx)
                    },
                ));
            }
            block = block.child(
                line()
                    .flex_wrap()
                    .child(format!("{label} · {current} FPS"))
                    .child(options),
            );
        }
        let mut delays = row().gap_1().flex_wrap();
        for seconds in [0, 1, 2, 3, 5, 10] {
            let name = if seconds == 0 {
                tr!("Off", "Выкл.").to_owned()
            } else {
                tr_format!("{seconds} s", "{seconds} с")
            };
            delays = delays.child(chip(
                cx,
                ("record-delay", seconds as usize),
                name,
                cfg.record_delay_ms == seconds * 1000,
                move |s, cx| {
                    s.config.record_delay_ms = seconds * 1000;
                    s.save(cx)
                },
            ));
        }
        let start = cfg.record_delay_ms as f64 / 1000.;
        let label = if start == 0. {
            tr!("Countdown", "Обратный отсчёт").to_owned()
        } else {
            tr_format!("Start in {start} s", "Старт через {start} с")
        };
        block = block.child(line().flex_wrap().child(label).child(delays));
        let mut options = row().gap_1().flex_wrap();
        for seconds in [0, 3, 5, 10, 30, 60] {
            let name = if seconds == 0 {
                tr!("Manual", "Вручную").to_owned()
            } else {
                tr_format!("{seconds} s", "{seconds} с")
            };
            options = options.child(chip(
                cx,
                ("limit", seconds as usize),
                name,
                cfg.record_ms == seconds * 1000,
                move |s, cx| {
                    s.config.record_ms = seconds * 1000;
                    s.save(cx)
                },
            ));
        }
        let label = if cfg.record_ms == 0 {
            tr!("Stop", "Остановка").to_owned()
        } else {
            tr_format!(
                "Stop after {} s",
                "Остановка через {} с",
                cfg.record_ms as f64 / 1000.
            )
        };
        block
            .child(line().flex_wrap().child(label).child(options))
            .child(self.encoder_settings(cx, None, cfg.encoding, false))
            .child(self.encoder_settings(cx, None, cfg.encoding, true))
    }
    fn audio_settings(&self, cx: &Cx) -> Div {
        let c = &self.config;
        let mut inputs = col().gap_1().child(
            line()
                .child(tr!("MP4 audio", "Звук MP4"))
                .child(
                    div().truncate().flex_1().child(
                        c.audio
                            .clone()
                            .unwrap_or_else(|| tr!("Off", "Выкл.").into()),
                    ),
                )
                .when(c.audio.is_some(), |b| {
                    b.child(btn(
                        cx,
                        "mute",
                        tr!("Disable", "Отключить"),
                        I::X,
                        |s, cx| {
                            s.config.audio = None;
                            s.save(cx)
                        },
                    ))
                })
                .child(btn(
                    cx,
                    "devices",
                    tr!("Choose input", "Выбрать вход"),
                    I::Settings,
                    |s, cx| {
                        if !s.inputs.is_empty() {
                            s.inputs.clear();
                            cx.notify();
                            return;
                        }
                        s.run(
                            tr!("Finding audio inputs…", "Ищу аудиовходы…"),
                            cx,
                            media::devices,
                            |s, list, cx| {
                                s.inputs = list;
                                s.message(
                                    tr!(
                                        "Choose an input for MP4 recordings",
                                        "Выберите вход для записи MP4"
                                    ),
                                    cx,
                                )
                            },
                        )
                    },
                )),
        );
        for (i, name) in self.inputs.iter().enumerate() {
            let name = name.clone();
            let device = name.clone();
            inputs = inputs.child(
                button(cx, ("audio", i), name.clone(), move |s, cx| {
                    s.config.audio = Some(device.clone());
                    s.inputs.clear();
                    s.save(cx);
                    s.message(tr!("MP4 audio enabled", "Звук MP4 включён"), cx)
                })
                .justify_start()
                .child(div().truncate().child(name)),
            );
        }
        inputs
    }
    fn task_settings(&self, cx: &Cx) -> Div {
        use post::Clipboard;
        let c = &self.config;
        use workflow::Output;
        let mut modes = row().gap_1().flex_wrap();
        for (idx, mode) in [
            Output::Save,
            Output::SaveAs,
            Output::Choose,
            Output::Copy,
            Output::Pin,
            Output::PinAndCopy,
            Output::PhotoEditor,
            Output::Ocr,
            Output::Qr,
        ]
        .into_iter()
        .enumerate()
        {
            modes = modes.child(chip(
                cx,
                ("mode", idx),
                mode.label(),
                c.output == mode,
                move |s, cx| {
                    s.config.output = mode;
                    s.save(cx)
                },
            ));
        }
        let mut block = col()
            .mt_3()
            .gap_1()
            .child(title(tr!("After capture", "После захвата")))
            .child(
                line()
                    .flex_wrap()
                    .child(tr!("Result", "Результат"))
                    .child(modes),
            )
            .child(toggle(
                cx,
                tr!("Review in editor", "Проверить в редакторе"),
                c.review,
                |c| c.review = !c.review,
            ));
        block = block.child(toggle(
            cx,
            tr!(
                "Preview effects after capture",
                "Показать эффекты после захвата"
            ),
            c.effects,
            |c| c.effects = !c.effects,
        ));
        if c.effects || !c.preset.is_empty() {
            let n = c.preset.len();
            block = block.child(
                line()
                    .flex_wrap()
                    .child(tr_format!(
                        "Effect preset · {n} steps",
                        "Пресет эффектов · шагов {n}"
                    ))
                    .child(
                        row()
                            .child(btn(
                                cx,
                                "load-fx",
                                tr!("Import .sxie", "Импорт .sxie"),
                                I::Download,
                                |s, cx| s.pick("effect-preset", cx),
                            ))
                            .when(n > 0, |b| {
                                b.child(btn(
                                    cx,
                                    "clear-fx",
                                    tr!("Clear", "Очистить"),
                                    I::RotateCcw,
                                    |s, cx| {
                                        s.config.preset.clear();
                                        s.save(cx)
                                    },
                                ))
                            }),
                    ),
            );
        }
        if c.output == Output::Choose {
            block=block.child(muted(tr!("Choose Upload to send a screenshot. Save keeps it local.","Снимок отправится только по команде «Отправить». Сохранение оставляет его на диске.")));
        }
        if !matches!(c.output, Output::Save | Output::SaveAs | Output::Choose) {
            return block.child(muted(tr!(
                "Screenshots stay in memory. Ctrl+S in the editor saves a file.",
                "Снимки остаются в памяти. Ctrl+S в редакторе сохранит файл."
            )));
        }
        let mut choices = row().gap_1().flex_wrap();
        for (kind, name) in [
            (None, tr!("Off", "Выкл.")),
            (Some(Clipboard::Image), tr!("Image", "Снимок")),
            (Some(Clipboard::Attachment), tr!("File", "Файл")),
            (Some(Clipboard::File), tr!("File path", "Путь к файлу")),
            (Some(Clipboard::Folder), tr!("Folder path", "Путь к папке")),
            (Some(Clipboard::Ocr), "OCR"),
            (Some(Clipboard::Qr), "QR"),
        ] {
            choices = choices.child(chip(
                cx,
                name,
                name,
                c.copy.then_some(c.tasks.clipboard) == kind,
                move |s, cx| {
                    s.config.copy = kind.is_some();
                    if let Some(kind) = kind {
                        s.config.tasks.clipboard = kind
                    }
                    s.save(cx)
                },
            ))
        }
        block
            .child(
                line()
                    .flex_wrap()
                    .child(tr!("Clipboard", "Буфер обмена"))
                    .child(choices),
            )
            .child(toggle(
                cx,
                tr!("Pin screenshot", "Закрепить снимок"),
                c.tasks.pin,
                |c| c.tasks.pin = !c.tasks.pin,
            ))
            .child(toggle(
                cx,
                tr!("Save a thumbnail", "Сохранить миниатюру"),
                c.tasks.thumbnail,
                |c| c.tasks.thumbnail = !c.tasks.thumbnail,
            ))
            .child(toggle(
                cx,
                tr!("Show in folder", "Показать в папке"),
                c.tasks.reveal,
                |c| c.tasks.reveal = !c.tasks.reveal,
            ))
    }
    pub(super) fn set_startup(&mut self, enable: bool, cx: &mut Cx) {
        match startup::set_enabled(enable) {
            Ok(actual) => {
                self.start_with_windows = actual;
                self.message("", cx);
            }
            Err(error) => self.fail(error, cx),
        }
    }

    fn desktop_preferences(&self, cx: &Cx) -> Div {
        line().flex_wrap().child(
            Checkbox::new("start-with-windows")
                .label(tr!("Start with Windows", "Запускать с Windows"))
                .checked(self.start_with_windows)
                .tooltip(tr!(
                    "Start in the tray at sign-in. Windows can block startup apps.",
                    "При входе RustX откроется в трее. Windows может ограничить автозапуск."
                ))
                .on_change(cx.listener(|s, enable: &bool, _, cx| s.set_startup(*enable, cx))),
        ).child(
            Checkbox::new("close-to-tray")
                .label(tr!("Close to tray", "При закрытии сворачивать в трей"))
                .checked(self.config.close_to_tray)
                .tooltip(tr!(
                    "Keep shortcuts active after closing the window. Choose Quit RustX in the tray menu to exit.",
                    "Горячие клавиши останутся активны. Для выхода выберите «Выйти из RustX» в меню трея."
                ))
                .on_change(cx.listener(|s, enable: &bool, _, cx| {
                    s.config.close_to_tray = *enable;
                    s.save(cx)
                })),
        )
    }

    fn settings(&self, cx: &Cx, narrow: bool) -> Div {
        if let Some(form) = &self.file_form {
            return form.panel(&self.config, cx);
        }
        if self.inbox.page {
            return self.folder_panel(cx);
        }
        if self.link_settings {
            return self.link_settings_view(cx);
        }
        if self.guide_settings {
            return self.guide_settings_view(cx, narrow);
        }
        if self.click_settings {
            return self.click_settings_view(cx);
        }
        if self.pin_settings {
            return self.pin_settings_view(cx);
        }
        if let Some(group) = self.job_group {
            return self.shortcut_choices(group, cx);
        }
        let c = &self.config;
        if let Some(i) = self.workflow_key
            && i < c.keys.len()
        {
            if let Some(selected) = self.edit_route {
                return self.route_panel(i, selected, cx);
            }
            return self.workflow_panel(i, cx);
        }
        let mut formats = row().gap_1().flex_wrap();
        for f in ["PNG", "JPEG", "WebP", "BMP"] {
            formats = formats.child(chip(cx, f, f, f == c.format, move |s, cx| {
                s.config.format = f.into();
                s.save(cx)
            }))
        }
        let mut delays = row().gap_1().flex_wrap();
        for d in crate::workflow::CaptureDelay::presets() {
            delays = delays.child(chip(
                cx,
                ("delay", d.millis() as usize),
                tr_format!("{} s", "{} с", d.seconds()),
                d == c.delay,
                move |s, cx| {
                    s.config.delay = d;
                    s.save(cx)
                },
            ))
        }
        use crate::i18n::Language;
        let mut languages = row().gap_1().flex_wrap();
        for (choice, name) in [
            (Language::System, tr!("System", "Системный")),
            (Language::English, "English"),
            (Language::Russian, "Русский"),
        ] {
            languages =
                languages.child(chip(cx, name, name, c.language == choice, move |s, cx| {
                    s.config.language = choice;
                    choice.apply();
                    s.editing = None;
                    s.new_binding = None;
                    s.message("", cx);
                    if !cfg!(feature = "visual-tests") {
                        s.listen(cx)
                    }
                    s.save(cx)
                }));
        }
        let mut content = col()
            .gap_1()
            .child(
                line()
                    .flex_wrap()
                    .child(tr!("Language", "Язык"))
                    .child(languages),
            )
            .child(self.desktop_preferences(cx))
            .child(title(tr!("Images", "Снимки")).mt_2())
            .child(
                line()
                    .child(muted(c.folder.to_string_lossy().to_string()))
                    .child(btn(
                        cx,
                        "choose",
                        tr!("Change", "Изменить"),
                        I::FolderOpen,
                        |s, cx| s.pick("folder", cx),
                    )),
            )
            .child(line().child(tr!("Format", "Формат")).child(formats))
            .child(
                line()
                    .flex_wrap()
                    .child(tr!("Saved region", "Сохранённая область"))
                    .child(
                        row()
                            .gap_1()
                            .when_some(self.config.region.as_ref(), |b, saved| {
                                let r = saved.rect;
                                b.child(btn(
                                    cx,
                                    "region",
                                    format!("{} × {} ({}, {})", r.w, r.h, r.x, r.y),
                                    I::Scan,
                                    |s, cx| s.capture("CustomRegion", None, cx),
                                ))
                            })
                            .child(btn(
                                cx,
                                "set-region",
                                tr!("Use last selection", "Из последнего выделения"),
                                I::Pin,
                                |s, cx| {
                                    if let Some(r) = s.last.clone() {
                                        s.config.region = Some(r);
                                        s.save(cx);
                                        s.message(tr!("Selection saved", "Выделение сохранено"), cx)
                                    } else {
                                        s.fail(
                                            tr!(
                                                "Select a screen region first",
                                                "Сначала выделите область экрана"
                                            ),
                                            cx,
                                        )
                                    }
                                },
                            )),
                    ),
            )
            .child(
                line()
                    .child(tr!("Timed screenshots", "Серия снимков"))
                    .child(
                        row()
                            .child(btn(
                                cx,
                                "count",
                                tr_format!("{} frames", "{} кадров", c.count),
                                I::Camera,
                                |s, cx| {
                                    s.config.count = match s.config.count {
                                        5 => 10,
                                        10 => 20,
                                        _ => 5,
                                    };
                                    s.save(cx)
                                },
                            ))
                            .child(btn(
                                cx,
                                "interval",
                                tr_format!("Every {} s", "Каждые {} с", c.interval),
                                I::Timer,
                                |s, cx| {
                                    s.config.interval = match s.config.interval {
                                        1.0 => 3.0,
                                        3.0 => 5.0,
                                        5.0 => 10.0,
                                        10.0 => 30.0,
                                        30.0 => 60.0,
                                        _ => 1.0,
                                    };
                                    s.save(cx)
                                },
                            )),
                    ),
            )
            .when_some(c.series_region, |body, rect| {
                body.child(
                    line()
                        .flex_wrap()
                        .child(tr!("Timed capture area", "Область серии"))
                        .child(muted(format!(
                            "{} × {}  ·  {}, {}",
                            rect.w, rect.h, rect.x, rect.y
                        )))
                        .child(btn(
                            cx,
                            "clear-series",
                            tr!("Clear", "Сбросить"),
                            I::X,
                            |s, cx| {
                                s.config.series_region = None;
                                s.save(cx)
                            },
                        )),
                )
            })
            .child(toggle(
                cx,
                tr!("Save selection on release", "Сразу сохранять выделение"),
                c.quick,
                |c| c.quick = !c.quick,
            ))
            .child(toggle(
                cx,
                tr!(
                    "Detect windows in region capture",
                    "Распознавать окна при выделении"
                ),
                c.detect_windows,
                |c| c.detect_windows = !c.detect_windows,
            ))
            .when(c.detect_windows, |b| {
                b.child(toggle(
                    cx,
                    tr!(
                        "Detect controls inside windows",
                        "Распознавать элементы внутри окон"
                    ),
                    c.detect_controls,
                    |c| c.detect_controls = !c.detect_controls,
                ))
            })
            .child(
                line()
                    .child(tr!("Region capture", "Захват области"))
                    .child(btn(
                        cx,
                        "guides",
                        tr!("Options", "Параметры"),
                        I::Settings2,
                        |s, cx| {
                            s.guide_settings = true;
                            s.guide_button = None;
                            s.guide_tool = None;
                            cx.notify()
                        },
                    )),
            )
            .child(
                line()
                    .child(tr!("Pinned images", "Закреплённые снимки"))
                    .child(btn(
                        cx,
                        "pin-defaults",
                        tr!("Options", "Параметры"),
                        I::Settings2,
                        |s, cx| {
                            s.pin_settings = true;
                            cx.notify()
                        },
                    )),
            )
            .child(
                line()
                    .child(tr_format!(
                        "Delay · {} s",
                        "Задержка · {} с",
                        c.delay.seconds()
                    ))
                    .child(delays),
            )
            .child(toggle(
                cx,
                tr!("Show cursor", "Показывать курсор"),
                c.cursor,
                |c| c.cursor = !c.cursor,
            ))
            .child(self.recording_settings(cx))
            .child(toggle(
                cx,
                tr!("Show pointer in recordings", "Курсор при записи"),
                c.record_cursor.unwrap_or(c.cursor),
                |c| c.record_cursor = Some(!c.record_cursor.unwrap_or(c.cursor)),
            ))
            .child(
                line()
                    .flex_wrap()
                    .child(label("MouseHighlighter"))
                    .child(btn(
                        cx,
                        "click-options-btn",
                        if c.record_highlight {
                            tr!("On · Adjust", "Вкл. · Настроить")
                        } else {
                            tr!("Off · Adjust", "Выкл. · Настроить")
                        },
                        I::Settings2,
                        |s, cx| {
                            s.click_settings = true;
                            cx.notify()
                        },
                    )),
            )
            .child(self.audio_settings(cx))
            .child(self.task_settings(cx))
            .child(self.clipboard_url_options(cx, None))
            .child(toggle(
                cx,
                tr!(
                    "List copied folders instead of sending files",
                    "Создавать список файлов для папок из буфера"
                ),
                self.config.clipboard_index,
                |c| c.clipboard_index = !c.clipboard_index,
            ))
            .child(self.files_button(file_form::Scope::Global, cx))
            .child(
                line()
                    .child(tr!("Watch folders", "Отслеживаемые папки"))
                    .child(btn(
                        cx,
                        "watch-settings",
                        tr!("Manage folders", "Управление папками"),
                        I::FolderOpen,
                        |s, cx| s.open_inbox(cx),
                    )),
            )
            .child(
                line()
                    .child(tr!("After upload", "После загрузки"))
                    .child(btn(
                        cx,
                        "link-settings",
                        tr!("Link formats and actions", "Форматы ссылок и действия"),
                        I::Link2,
                        |s, cx| {
                            s.link_settings = true;
                            cx.notify()
                        },
                    )),
            )
            .child(
                row()
                    .mt_4()
                    .justify_between()
                    .child(title(tr!("Shortcuts", "Горячие клавиши")))
                    .child(div().flex_1())
                    .child(btn(
                        cx,
                        "new-shortcut",
                        tr!("Add shortcut", "Добавить"),
                        I::Plus,
                        |s, cx| {
                            s.job_group = Some(0);
                            if s.editing.take().is_some() {
                                s.listen(cx)
                            }
                            s.message("", cx)
                        },
                    ))
                    .child(btn(
                        cx,
                        "reset",
                        tr!("Default", "По умолчанию"),
                        I::RotateCcw,
                        |s, cx| {
                            s.editing = None;
                            s.new_binding = None;
                            s.config.keys = Config::default().keys;
                            s.listen(cx);
                            s.save(cx)
                        },
                    )),
            );
        content = content.child(
            row()
                .gap_1()
                .flex_wrap()
                .child(chip(
                    cx,
                    "pause-keys",
                    if c.keys_paused {
                        tr!("Resume shortcuts", "Включить клавиши")
                    } else {
                        tr!("Pause shortcuts", "Пауза клавиш")
                    },
                    c.keys_paused,
                    |s, cx| s.capture("DisableHotkeys", None, cx),
                ))
                .child(chip(
                    cx,
                    "pause-full",
                    tr!("Pause in fullscreen", "Пауза в полноэкранном режиме"),
                    c.pause_fullscreen,
                    |s, cx| {
                        s.config.pause_fullscreen = !s.config.pause_fullscreen;
                        s.save(cx)
                    },
                )),
        );
        for (i, key) in c.keys.iter().enumerate() {
            let name = if self.editing == Some(i) {
                tr!("Press keys…", "Нажмите клавиши…").to_string()
            } else {
                format!(
                    "{}{}",
                    if self.failed.contains(&i) {
                        tr!("In use · ", "Занято · ")
                    } else {
                        ""
                    },
                    key.keys.replace(", ", " + ")
                )
            };
            let mut item = line().flex_wrap().child(
                col()
                    .flex_1()
                    .min_w(px(120.))
                    .child(label(&key.job))
                    .when(!key.workflow.name.is_empty(), |d| {
                        d.child(muted(key.workflow.name.clone()))
                    }),
            );
            if !c.profiles.is_empty()
                && (workflow_panel::configurable(&key.job)
                    || matches!(
                        key.job.as_str(),
                        "FileUpload"
                            | "FolderUpload"
                            | "DragDropUpload"
                            | "ShortenURL"
                            | "ClipboardUpload"
                            | "ClipboardUploadWithContentViewer"
                    ))
                && !matches!(
                    key.job.as_str(),
                    "AutoCapture"
                        | "StartAutoCapture"
                        | "ScrollingCapture"
                        | "AutoScrollingCapture"
                )
            {
                let profile = key
                    .profile
                    .and_then(|n| {
                        c.profiles
                            .get(n)
                            .map(|p| format!("{} · {}", n + 1, p.name()))
                    })
                    .unwrap_or_else(|| {
                        if key.workflow.routes.is_some() {
                            tr!("By type", "По типу").into()
                        } else {
                            tr!("Default", "По умолчанию").into()
                        }
                    });
                item = item.child(
                    button(cx, ("key-server", i), profile.clone(), move |s, cx| {
                        let binding = &mut s.config.keys[i];
                        let n = binding.profile.map_or(0, |n| n + 1);
                        let kind = if matches!(binding.job.as_str(), "UploadText" | "IndexFolder") {
                            "text"
                        } else if binding.job == "ShortenURL" {
                            "shorten"
                        } else if matches!(
                            binding.job.as_str(),
                            "ClipboardUpload" | "ClipboardUploadWithContentViewer" | "UploadURL"
                        ) {
                            "clipboard"
                        } else if jobs::file_upload(&binding.job)
                            || jobs::Recorder::from_job(&binding.job).is_some()
                        {
                            "file"
                        } else {
                            "img"
                        };
                        binding.profile = (n..s.config.profiles.len()).find(|&index| {
                            let profile = &s.config.profiles[index];
                            if kind == "clipboard" {
                                !profile.links_only()
                            } else {
                                profile.supports(kind)
                            }
                        });
                        s.routes_changed(cx)
                    })
                    .max_w(px(155.))
                    .child(icon(I::Server))
                    .child(div().truncate().child(profile)),
                );
            }
            content = content.child(
                item.child(
                    row()
                        .gap_1()
                        .when(workflow_panel::configurable(&key.job), |b| {
                            b.child(tool(
                                cx,
                                ("workflow", i),
                                tr!("Shortcut settings", "Параметры сочетания"),
                                I::Settings2,
                                move |s, cx| {
                                    s.workflow_key = Some(i);
                                    s.edit_route = None;
                                    if s.editing.take().is_some() {
                                        s.new_binding = None;
                                        s.listen(cx)
                                    }
                                    cx.notify()
                                },
                            ))
                        })
                        .child(btn(cx, ("key", i), name, I::Keyboard, move |s, cx| {
                            s.pause_bindings(cx);
                            s.new_binding = None;
                            s.editing = Some(i);
                            s.message(
                                tr!(
                                    "Press a new shortcut or Esc to cancel",
                                    "Нажмите новое сочетание или Esc для отмены"
                                ),
                                cx,
                            )
                        }))
                        .child(tool(
                            cx,
                            ("remove-key", i),
                            tr!("Remove shortcut", "Убрать сочетание"),
                            I::X,
                            move |s, cx| {
                                s.editing = None;
                                s.new_binding = None;
                                s.config.keys.remove(i);
                                s.listen(cx);
                                s.save(cx);
                            },
                        )),
                ),
            );
        }
        content = content
            .child(
                row()
                    .mt_4()
                    .justify_between()
                    .child(title(format!("RustX {}", updates::CURRENT)))
                    .child(btn(
                        cx,
                        "check",
                        tr!("Check for updates", "Проверить обновления"),
                        I::RefreshCw,
                        |s, cx| s.check(true, cx),
                    )),
            )
            .child(toggle(
                cx,
                tr!("Check at startup", "Проверять при запуске"),
                c.updates,
                |c| c.updates = !c.updates,
            ));
        col()
            .flex_1()
            .child(div().id("prefs").overflow_y_scroll().child(content))
    }
    fn shortcut_choices(&self, group: usize, cx: &Cx) -> Div {
        let mut groups = row().flex_wrap().gap_1();
        for (index, name) in [
            tr!("Capture", "Захват"),
            tr!("Record", "Запись"),
            tr!("Editor", "Редактор"),
            tr!("Tools", "Инструменты"),
            tr!("App", "Приложение"),
        ]
        .into_iter()
        .enumerate()
        {
            groups = groups.child(chip(
                cx,
                ("job-group", index),
                name,
                index == group,
                move |s, cx| {
                    s.job_group = Some(index);
                    if s.editing.take().is_some() {
                        s.new_binding = None;
                        s.listen(cx)
                    }
                    s.message("", cx)
                },
            ));
        }
        let mut jobs = row().flex_wrap().gap_1();
        for &job in crate::jobs::GROUPS[group] {
            jobs = jobs.child(
                btn(cx, job, label(job), I::Plus, move |s, cx| {
                    s.pause_bindings(cx);
                    s.editing = Some(s.config.keys.len());
                    s.new_binding = Some(job);
                    s.message(
                        tr_format!(
                            "{} · press a shortcut or Esc to cancel",
                            "{} · нажмите сочетание или Esc для отмены",
                            label(job)
                        ),
                        cx,
                    )
                })
                .when(self.new_binding == Some(job), |b| {
                    b.bg(rgb(HOVER)).text_color(rgb(ORANGE))
                }),
            );
        }

        let content = col()
            .gap_3()
            .child(
                row()
                    .child(btn(
                        cx,
                        "back-shortcuts",
                        tr!("Back", "Назад"),
                        I::ChevronUp,
                        |s, cx| {
                            s.job_group = None;
                            s.new_binding = None;
                            if s.editing.take().is_some() {
                                s.listen(cx)
                            }
                            s.message("", cx)
                        },
                    ))
                    .child(title(tr!("Add shortcut", "Добавить сочетание"))),
            )
            .child(muted(tr!(
                "Choose an action and press the keys you want to use.",
                "Выберите действие и нажмите нужное сочетание клавиш."
            )))
            .child(groups)
            .child(jobs);
        col()
            .flex_1()
            .child(div().id("choose-job").overflow_y_scroll().child(content))
    }
}
impl Render for Shell {
    fn render(&mut self, w: &mut Window, cx: &mut Cx) -> impl IntoElement {
        self.prepare_filter(w, cx);
        if self.page == Page::Tools && self.clip_inputs.is_none() {
            self.clip_inputs = Some(std::array::from_fn(|_| {
                cx.new(|cx| component::input::InputState::new(w, cx))
            }));
        }
        if let Some(i) = self.open_profile.take() {
            self.response_test = None;
            let template = self.new_template.take().unwrap_or(Template::Custom);
            let value = self
                .config
                .profiles
                .get(i)
                .map(|p| p.0.clone())
                .unwrap_or_else(|| template.profile());
            self.draft = Some((i, ProfileFields::new(config::Profile(value), w, cx)));
        }
        if let Some((_, ProfileFields::Folder(form))) = &mut self.draft
            && let Some(path) = form.chosen.take()
        {
            form.fields[1].update(cx, |field, cx| {
                field.set_value(path.to_string_lossy().to_string(), w, cx)
            });
        }
        if self.page != Page::Servers || self.draft.is_none() {
            self.response_test = None;
            if let Some((_, ProfileFields::Hosted(form))) = &mut self.draft {
                form.set_export_options(false);
            }
        }
        if let Some(test) = &mut self.response_test {
            test.prepare(w, cx)
        }
        if let Some(form) = &mut self.download {
            form.prepare(w, cx)
        }
        if let Some(v) = &mut self.viewer {
            v.prepare(w, cx);
        }
        if let Some(p) = &mut self.photos
            && p.prepare(w, cx)
        {
            self.preview_photo(cx);
        }
        if let Some(t) = &mut self.text_draft {
            t.prepare(w, cx);
        }
        if let Some(form) = &mut self.file_form {
            form.prepare(w, cx)
        }
        let compact =
            w.viewport_size().width < px(if self.recording.is_some() { 860. } else { 705. });
        let mut nav = row().px_3().py_2().gap_1();
        for (page, name, i) in [
            (Page::Capture, tr!("Capture", "Захват"), I::Camera),
            (Page::Servers, tr!("Servers", "Серверы"), I::Server),
            (Page::Tools, tr!("Tools", "Инструменты"), I::Grid2x2),
            (Page::Settings, tr!("Settings", "Настройки"), I::Settings2),
        ] {
            nav = nav.child(
                {
                    let click = move |s: &mut Shell, cx: &mut Cx| {
                        if s.file_form.as_ref().is_some_and(|f| f.dirty(cx)) {
                            return s.message(
                                tr!(
                                    "Save file rules or press Esc first",
                                    "Сохраните правила или нажмите Esc"
                                ),
                                cx,
                            );
                        }
                        if s.download.as_ref().is_some_and(|d| d.active()) {
                            return s.message(
                                tr!(
                                    "Stop the download before leaving",
                                    "Сначала остановите скачивание"
                                ),
                                cx,
                            );
                        }
                        s.download = None;
                        if s.batch.as_ref().is_some_and(|q| q.active) {
                            return s.message(
                                tr!(
                                    "Stop the queue before leaving",
                                    "Сначала остановите очередь"
                                ),
                                cx,
                            );
                        }
                        s.batch = None;
                        s.file_form = None;
                        s.inbox.leave();
                        s.guide_settings = false;
                        s.link_settings = false;
                        s.sheet = None;
                        s.pin_settings = false;
                        s.click_settings = false;
                        s.pin_menu = None;
                        s.new_binding = None;
                        s.new_server = false;
                        s.clear_review(cx);
                        s.job_group = None;
                        s.workflow_key = None;
                        s.edit_route = None;
                        if s.editing.take().is_some() {
                            s.listen(cx)
                        }
                        s.sources = None;
                        s.inputs.clear();
                        s.page = page;
                        s.confirm = None;
                        if page == Page::Settings {
                            match startup::enabled() {
                                Ok(actual) => s.start_with_windows = actual,
                                Err(error) => return s.fail(error, cx),
                            }
                        }
                        s.message("", cx)
                    };
                    if compact
                        && (self.recording.is_some()
                            || matches!(page, Page::Tools | Page::Settings))
                    {
                        tool(cx, name, name, i, click)
                    } else {
                        btn(cx, name, name, i, click)
                    }
                }
                .when(self.page == page, |b| {
                    b.bg(rgb(HOVER))
                        .text_color(rgb(TEXT))
                        .font_weight(FontWeight::SEMIBOLD)
                }),
            )
        }
        nav = nav.child(div().flex_1());
        if self.highlights.on() && !self.recording.as_ref().is_some_and(|r| r.confirm) {
            nav = nav.child(
                tool(
                    cx,
                    "click-stop",
                    tr!("Stop click highlights", "Отключить подсветку кликов"),
                    I::Focus,
                    |s, cx| s.capture("MouseHighlighter", None, cx),
                )
                .text_color(rgb(ORANGE)),
            );
        }
        if self.auto_scroll.is_some() {
            nav = nav.child(
                btn(
                    cx,
                    "save-scroll",
                    tr!("Finish scroll", "Завершить снимок"),
                    I::Square,
                    |s, cx| s.capture("AutoScrollingCapture", None, cx),
                )
                .text_color(rgb(ORANGE)),
            );
        } else if self.series.is_some() && self.recording.is_none() {
            nav = nav.child(
                btn(
                    cx,
                    "stop-series",
                    tr!("Stop timer", "Стоп"),
                    I::Square,
                    |s, cx| s.capture("StopAutoCapture", None, cx),
                )
                .text_color(rgb(0xff7777)),
            );
        } else if let Some(v) = self.update.clone().filter(|_| self.recording.is_none()) {
            nav = nav
                .child(primary(btn(
                    cx,
                    "upgrade",
                    tr_format!("Get {v}", "До {v}"),
                    I::Download,
                    |s, cx| s.upgrade(cx),
                )))
                .child(tool(
                    cx,
                    "postpone",
                    tr!("Remind me in a day", "Отложить на сутки"),
                    I::Clock,
                    move |s, cx| {
                        let version = v.clone();
                        s.run(
                            tr!("Postponing…", "Откладываю…"),
                            cx,
                            move || {
                                tokio::runtime::Builder::new_current_thread()
                                    .build()?
                                    .block_on(updates::postpone(version))
                                    .map_err(anyhow::Error::msg)
                            },
                            |s, _, cx| {
                                s.update = None;
                                s.message(tr!("Will check tomorrow", "Проверю завтра"), cx)
                            },
                        )
                    },
                ))
        } else if let Some(recording) = &self.recording {
            let seconds = recording.seconds;
            let timer = format!("{:02}:{:02}", seconds / 60, seconds % 60);
            if recording.pending {
                nav = nav.child(icon(I::Clock)).child(muted(timer));
            } else if recording.confirm {
                nav = nav
                    .child(muted(tr!("Discard recording?", "Удалить запись?")))
                    .child(btn(
                        cx,
                        "keep",
                        tr!("Keep", "Оставить"),
                        I::Undo2,
                        |s, cx| s.recording_action("KeepRecording", cx),
                    ))
                    .child(
                        btn(
                            cx,
                            "discard",
                            tr!("Delete", "Удалить"),
                            I::Trash,
                            |s, cx| s.recording_action("ConfirmDiscard", cx),
                        )
                        .text_color(rgb(0xff7777)),
                    );
            } else {
                let (name, i) = if recording.paused {
                    (tr!("Resume", "Продолжить"), I::Play)
                } else {
                    (tr!("Pause", "Пауза"), I::Pause)
                };
                nav = nav
                    .child(
                        btn(cx, "pause", name, i, |s, cx| {
                            s.capture("PauseScreenRecording", None, cx)
                        })
                        .when(recording.paused, |b| b.text_color(rgb(ORANGE))),
                    )
                    .when(recording.window_bound(), |bar| {
                        bar.child(icon(I::AppWindow))
                    })
                    .when(!recording.window_bound(), |bar| {
                        bar.child(tool(
                            cx,
                            "change-area",
                            label("ReframeRecording"),
                            I::Crop,
                            |s, cx| s.capture("ReframeRecording", None, cx),
                        ))
                    })
                    .child(
                        btn(
                            cx,
                            "stop",
                            tr_format!("Save · {timer}", "Сохранить · {timer}"),
                            I::Square,
                            |s, cx| s.capture("StopScreenRecording", None, cx),
                        )
                        .text_color(rgb(0xff7777)),
                    )
                    .child(tool(
                        cx,
                        "abort",
                        label("AbortScreenRecording"),
                        I::Trash,
                        |s, cx| s.capture("AbortScreenRecording", None, cx),
                    ));
            }
        } else if self.inbox.active() || !self.inbox.entries.is_empty() {
            let n = self.inbox.pending();
            let text = if compact {
                format!("{n}")
            } else {
                tr_format!("Folder inbox · {n}", "Из папок · {n}")
            };
            nav = nav.child(
                btn(cx, "watch-inbox", text, I::FolderOpen, |s, cx| {
                    s.open_inbox(cx)
                })
                .aria_label(tr!("Watch folders", "Отслеживаемые папки"))
                .text_color(rgb(
                    if self.inbox.errors.iter().any(Option::is_some) {
                        0xff9990
                    } else if n > 0 {
                        ORANGE
                    } else {
                        MUTED
                    },
                )),
            )
        } else {
            nav = nav.child(muted(tr_format!(
                "{}   ·   {} s",
                "{}   ·   {} с",
                self.config.format,
                self.config.delay.seconds()
            )))
        }
        if self.tray_ready() {
            nav = nav.child(tool(
                cx,
                "tray",
                tr!("Minimize to tray", "Свернуть в область уведомлений"),
                I::Minimize,
                |s, cx| s.hide_to_tray(cx),
            ));
        }
        let body = if let Some(panel) = &self.index_panel {
            nav = panel.header(cx, self.busy);
            panel.body(cx)
        } else if let Some(v) = &self.viewer {
            nav = v.header(cx);
            v.body(cx, self.busy)
        } else if self.bar_editor {
            nav = self.bar_header(cx);
            self.bar_body(cx)
        } else if let Some(p) = &self.window_panel {
            nav = p.header(cx);
            p.body(cx, compact)
        } else if let Some(p) = &self.photos {
            nav = p.header(cx);
            p.body(w, cx, self.busy)
        } else if let Some(t) = &self.trim {
            nav = t.header(cx);
            t.body(w, cx)
        } else if let Some(prompt) = &mut self.prompt {
            nav = row()
                .px_5()
                .py_2()
                .child(icon(I::Server))
                .child(muted(tr!("Custom uploader", "Пользовательский загрузчик")));
            prompt.panel(w, cx)
        } else if let Some(t) = &self.text_draft {
            nav = t.header(cx);
            t.panel(self.busy, cx)
        } else {
            match self.page {
                Page::Capture => self.home(cx, compact),
                Page::Servers => self.servers(cx),
                Page::Settings => self.settings(cx, w.viewport_size().width < px(770.)),
                Page::Tools => self.utilities(cx),
            }
        };
        let automatic_folders = self
            .config
            .watches
            .iter()
            .filter(|r| r.enabled && r.automatic)
            .count();
        let status = if self.status.is_empty() {
            if self.index_panel.is_some() {
                tr!(
                    "Names and sizes only · check the list before sending",
                    "Только имена и размеры · проверьте список перед отправкой"
                )
                .into()
            } else if let Some(v) = &self.viewer {
                v.hint()
            } else if self.window_panel.is_some() {
                tr!(
                    "Changes last until RustX closes",
                    "Изменения действуют до выхода из RustX"
                )
                .into()
            } else if self.config.keys_paused
                && self.text_draft.is_none()
                && self.trim.is_none()
                && self.photos.is_none()
            {
                tr!(
                    "Shortcuts paused · resume in Settings",
                    "Горячие клавиши отключены · включить в настройках"
                )
                .into()
            } else if self.photos.is_some() {
                tr!(
                    "Drop images to add · Ctrl + S saves local copies",
                    "Добавить перетаскиванием · Ctrl + S для сохранения копий"
                )
                .into()
            } else if let Some(d) = &self.text_draft {
                d.hint().into()
            } else if let Some(t) = &self.trim {
                t.hint().into()
            } else if self.inbox.sending {
                tr!(
                    "Uploading a new file from a watched folder",
                    "Отправка файла из отслеживаемой папки"
                )
                .into()
            } else if automatic_folders > 0 {
                tr_format!(
                    "Folder auto-upload on · {automatic_folders}",
                    "Автоотправка из папок включена · {automatic_folders}"
                )
            } else if self.inbox.page {
                tr!("Folder auto-upload off", "Автоотправка из папок выключена").into()
            } else if self.config.auto {
                tr!("Automatic uploads on", "Автоотправка включена").to_owned()
            } else {
                tr!("Saving locally", "Локальное сохранение").to_owned()
            }
        } else {
            self.status.clone()
        };
        let destination = self
            .config
            .image
            .and_then(|i| self.config.profiles.get(i))
            .map(|p| p.host())
            .unwrap_or_default();
        col()
            .size_full()
            .track_focus(&self.focus)
            .text_size(px(14.))
            .font_family("Segoe UI")
            .text_color(rgb(TEXT))
            .bg(rgb(BG))
            .on_drop(cx.listener(|s, files: &ExternalPaths, _, cx| {
                if let Some(p) = &s.index_panel {
                    if let [folder] = files.paths() {
                        s.open_index(folder.clone(), p.plan.clone(), cx);
                    }
                    return;
                }
                if let Some(v) = &s.viewer {
                    return s.open_viewer(files.paths().to_vec(), v.meta, v.plan.clone(), cx);
                }
                if s.photos.is_some() {
                    return s.add_photos(files.paths(), cx);
                }
                if s.text_draft.is_some()
                    || s.bar_editor
                    || s.window_panel.is_some()
                    || s.trim.is_some()
                    || s.prompt.is_some()
                    || s.sheet.is_some()
                    || s.download.is_some()
                    || s.inbox.page
                    || s.file_form.is_some()
                {
                    return;
                }
                if s.editing.is_some() {
                    return s.fail(
                        tr!(
                            "Finish setting the shortcut or press Esc",
                            "Завершите настройку сочетания или нажмите Esc"
                        ),
                        cx,
                    );
                }
                if s.review.is_some() {
                    s.message(
                        tr!(
                            "Finish or cancel the clipboard review first",
                            "Сначала подтвердите или отмените отправку из буфера"
                        ),
                        cx,
                    );
                    return;
                }
                if s.draft.is_some() {
                    s.fail(
                        tr!(
                            "Save or discard profile changes first",
                            "Сохраните изменения профиля или отмените правку"
                        ),
                        cx,
                    );
                    return;
                }
                if let Some(q) = &s.batch {
                    if q.items.is_empty() {
                        s.review_files(files.paths().to_vec(), q.plan.clone(), cx);
                    } else {
                        s.fail(
                            tr!(
                                "Close the current queue first",
                                "Сначала закройте текущую очередь"
                            ),
                            cx,
                        );
                    }
                    return;
                }
                if files.paths().len() != 1 {
                    s.review_files(files.paths().to_vec(), s.config.snapshot(None), cx);
                    return;
                }
                let p = files.paths()[0].clone();
                match p
                    .extension()
                    .and_then(|v| v.to_str())
                    .unwrap_or_default()
                    .to_ascii_lowercase()
                    .as_str()
                {
                    "sxcu" | "sxb" | "json" => s.import(p, cx),
                    "mp4" | "gif" | "mkv" | "webm" | "avi" | "mov" if s.page == Page::Tools => {
                        let gif = p.extension().is_some_and(|v| v.eq_ignore_ascii_case("gif"));
                        s.load_trim(
                            p,
                            if gif {
                                clips::timeline::Action::Gif
                            } else {
                                clips::timeline::Action::Video
                            },
                            s.config.snapshot(None),
                            cx,
                        );
                    }
                    _ if batch::picture(&p) => s.edit(p, cx),
                    _ => s.review_files(vec![p], s.config.snapshot(None), cx),
                }
            }))
            .capture_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                if s.page == Page::Servers
                    && let Some((_, ProfileFields::Hosted(form))) = &mut s.draft
                {
                    if e.keystroke.key == "escape" && form.dismiss_export() {
                        cx.stop_propagation();
                        cx.notify();
                        return;
                    }
                    if e.keystroke.key == "s" && e.keystroke.modifiers.control {
                        s.commit_profile(cx);
                        cx.stop_propagation();
                        return;
                    }
                }
                if s.viewer.is_some() && e.keystroke.key == "escape" {
                    return s.viewer_key(e, w, cx);
                }
                if s.photos.is_some() {
                    match e.keystroke.key.as_str() {
                        "escape" => {
                            s.close_photos(cx);
                            if s.photos.is_none() {
                                w.focus(&s.focus, cx);
                            }
                        }
                        "s" if e.keystroke.modifiers.control => s.export_photos(cx),
                        _ => return,
                    }
                    return cx.stop_propagation();
                }
                if s.text_draft.is_none() || s.prompt.is_some() {
                    return;
                }
                let key = e.keystroke.key.as_str();
                match key {
                    "escape" => {
                        s.leave_text(cx);
                        if s.text_draft.is_none() {
                            w.focus(&s.focus, cx);
                        }
                    }
                    "s" | "enter" if e.keystroke.modifiers.control => s.submit_text(key == "s", cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .on_key_down(cx.listener(
                |s, e: &KeyDownEvent, w, cx| match e.keystroke.key.as_str() {
                    _ if s.viewer.is_some() && e.keystroke.key != "tab" => s.viewer_key(e, w, cx),
                    "escape" if s.index_panel.is_some() => {
                        s.leave_index(cx);
                        w.focus(&s.focus, cx);
                    }
                    "enter" if s.index_panel.is_some() => s.generate_index(cx),
                    _ if s.index_panel.is_some() && e.keystroke.key != "tab" => {}
                    "escape" if s.bar_editor => {
                        s.bar_editor = false;
                        s.message("", cx);
                        w.focus(&s.focus, cx);
                    }
                    _ if s.bar_editor && e.keystroke.key != "tab" => {}
                    "escape" if s.window_panel.is_some() => {
                        s.leave_windows(cx);
                        w.focus(&s.focus, cx);
                    }
                    _ if s.window_panel.is_some() && e.keystroke.key != "tab" => {}
                    _ if s.photos.is_some() && e.keystroke.key != "tab" => {}
                    _ if s.text_draft.is_some()
                        && s.prompt.is_none()
                        && e.keystroke.key != "tab" => {}
                    key if s.trim.is_some() && key != "tab" => {
                        s.trim_key(key, e.keystroke.modifiers.shift, cx);
                        if s.trim.is_none() {
                            w.focus(&s.focus, cx);
                        }
                    }
                    "escape" if s.prompt.is_some() => {
                        s.cancel_prompt(cx);
                        w.focus(&s.focus, cx);
                        cx.notify()
                    }
                    _ if s.prompt.is_some() && e.keystroke.key != "tab" => {}
                    "escape" if s.edit_route.is_some() && s.page == Page::Settings => {
                        s.edit_route = None;
                        s.message("", cx);
                        w.focus(&s.focus, cx)
                    }
                    "escape" if s.file_form.is_some() => {
                        s.file_form = None;
                        w.focus(&s.focus, cx);
                        s.message("", cx)
                    }
                    "s" if s.file_form.is_some() && e.keystroke.modifiers.control => {
                        s.apply_files(cx)
                    }
                    _ if s.file_form.is_some() && e.keystroke.key != "tab" => {}
                    "escape" if s.inbox.page && s.page == Page::Settings => {
                        if s.inbox.filter.take().is_none() && s.inbox.confirm.take().is_none() {
                            s.inbox.leave()
                        }
                        w.focus(&s.focus, cx);
                        s.message("", cx)
                    }
                    "escape" if s.download.is_some() => {
                        s.close_download(cx);
                        w.focus(&s.focus, cx)
                    }
                    _ if s.download.is_some() && e.keystroke.key != "tab" => {}
                    "escape" if s.sheet.is_some() => {
                        if let Some(sheet) = &mut s.sheet
                            && sheet.choose_service
                        {
                            sheet.choose_service = false;
                            cx.notify();
                            return;
                        }
                        s.sheet = None;
                        w.focus(&s.focus, cx);
                        s.message("", cx)
                    }
                    "c" if s.sheet.is_some() && e.keystroke.modifiers.control => s.copy_result(cx),
                    "escape" if s.batch.is_some() => {
                        s.close_batch(cx);
                        w.focus(&s.focus, cx)
                    }
                    _ if s.editing.is_some() => s.bind(&e.keystroke, cx),
                    "v" if e.keystroke.modifiers.control
                        && s.page == Page::Capture
                        && s.review.is_none()
                        && s.sheet.is_none()
                        && s.batch.is_none() =>
                    {
                        s.paste_image(cx)
                    }
                    "tab" => {
                        if e.keystroke.modifiers.shift {
                            w.focus_prev(cx)
                        } else {
                            w.focus_next(cx)
                        }
                    }
                    "escape" => {
                        s.pin_menu = None;
                        s.guide_settings = false;
                        s.link_settings = false;
                        s.sheet = None;
                        s.pin_settings = false;
                        s.click_settings = false;
                        s.response_test = None;
                        s.clear_review(cx);
                        s.new_server = false;
                        if let Some(rec) = &mut s.recording {
                            rec.confirm = false;
                        }
                        s.job_group = None;
                        s.confirm = None;
                        s.workflow_key = None;
                        s.sources = None;
                        s.inputs.clear();
                        s.message("", cx);
                        w.focus(&s.focus, cx)
                    }
                    _ => {}
                },
            ))
            .child(
                TitleBar::new().bg(rgb(BG)).child(
                    row()
                        .pl_3()
                        .child(Icon::new(I::Scan).size(px(19.)).text_color(rgb(ORANGE)))
                        .child(title("RustX")),
                ),
            )
            .child(nav)
            .child(body.px_5().pt_2().pb_3())
            .child(
                row()
                    .h(px(36.))
                    .px_5()
                    .flex_shrink_0()
                    .bg(rgb(PANEL))
                    .text_size(px(12.))
                    .text_color(rgb(if self.error { 0xff9990 } else { MUTED }))
                    .child(icon(if self.busy || self.inbox.sending {
                        I::Clock
                    } else if self.error {
                        I::X
                    } else {
                        I::CircleCheck
                    }))
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .id("status")
                            .child(status.clone())
                            .tooltip(move |w, cx| Tooltip::new(status.clone()).build(w, cx)),
                    )
                    .when(
                        self.text_draft.is_none()
                            && !self.bar_editor
                            && self.window_panel.is_none()
                            && self.viewer.is_none()
                            && self.index_panel.is_none()
                            && self.photos.is_none()
                            && self.trim.is_none()
                            && !self.inbox.page
                            && self.sheet.is_none()
                            && self.download.is_none()
                            && self.batch.is_none()
                            && self.review.is_none()
                            && !(self.page == Page::Servers && self.draft.is_some())
                            && !destination.is_empty(),
                        |r| r.child(div().max_w(px(200.)).truncate().child(destination)),
                    ),
            )
    }
}
