use super::*;
use crate::workflow::{AudioInput, Output, Workflow};

fn upload_only(job: &str) -> bool {
    crate::jobs::file_upload(job)
        || matches!(
            job,
            "UploadText" | "IndexFolder" | "ClipboardUpload" | "ClipboardUploadWithContentViewer"
        )
}
pub(super) fn configurable(job: &str) -> bool {
    upload_only(job)
        || crate::jobs::Recorder::from_job(job).is_some()
        || matches!(
            job,
            "RectangleRegion"
                | "RectangleTransparent"
                | "PrintScreen"
                | "ActiveWindow"
                | "Monitor"
                | "CustomRegion"
                | "WindowMenu"
                | "LastRegion"
                | "ImageEditor"
                | "ImageEffects"
                | "ImageBeautifier"
                | "ImageEditorFromClipboard"
                | "ScrollingCapture"
                | "AutoScrollingCapture"
                | "AutoCapture"
                | "StartAutoCapture"
        )
}
impl Shell {
    fn change_flow(&mut self, i: usize, cx: &mut Cx, edit: impl FnOnce(&mut Workflow)) {
        if let Some(key) = self.config.keys.get_mut(i) {
            edit(&mut key.workflow);
            self.save(cx)
        }
    }

    fn shortcut_audio(&self, i: usize, effective: Option<&str>, cx: &Cx) -> Div {
        let current = &self.config.keys[i].workflow.audio;
        let mut options = line().flex_wrap().child(tr!("MP4 audio", "Звук MP4"));
        for (index, (choice, label)) in [
            (None, tr!("Default", "Общее")),
            (Some(AudioInput::Off), tr!("Off", "Выкл.")),
        ]
        .into_iter()
        .enumerate()
        {
            options = options.child(chip(
                cx,
                ("shortcut-audio", index),
                label,
                *current == choice,
                move |s, cx| {
                    s.inputs.clear();
                    s.change_flow(i, cx, |f| f.audio = choice.clone());
                },
            ));
        }
        options = options.child(btn(
            cx,
            "shortcut-inputs",
            if self.inputs.is_empty() {
                tr!("Choose input", "Выбрать вход")
            } else {
                tr!("Hide inputs", "Скрыть входы")
            },
            I::Settings,
            move |s, cx| {
                if !s.inputs.is_empty() {
                    s.inputs.clear();
                    cx.notify();
                    return;
                }
                if cfg!(feature = "visual-tests") {
                    return;
                }
                s.run(
                    tr!("Finding audio inputs…", "Ищу аудиовходы…"),
                    cx,
                    media::devices,
                    move |s, list, cx| {
                        if s.workflow_key == Some(i) {
                            s.inputs = list;
                            s.message(
                                tr!(
                                    "Choose an input for this shortcut",
                                    "Выберите вход для сочетания"
                                ),
                                cx,
                            );
                        } else {
                            s.message("", cx);
                        }
                    },
                )
            },
        ));
        let mut panel = col().flex_shrink_0().gap_1().child(options);
        if let Some(name) = effective {
            let label = if current.is_none() {
                tr_format!("Default · {name}", "Общее · {name}")
            } else {
                format!("DirectShow · {name}")
            };
            panel = panel.child(
                muted(label.clone())
                    .id("shortcut-audio-name")
                    .tooltip(move |w, cx| Tooltip::new(label.clone()).build(w, cx)),
            );
        } else if current.is_none() {
            panel = panel.child(muted(tr!("Default · Off", "Общее · Выкл.")));
        }
        for (index, name) in self.inputs.iter().enumerate() {
            let device = name.clone();
            let hint = name.clone();
            panel = panel.child(
                button(cx, ("shortcut-input", index), name.clone(), move |s, cx| {
                    s.inputs.clear();
                    s.change_flow(i, cx, |f| {
                        f.audio = Some(AudioInput::DirectShow(device.clone()))
                    });
                })
                .justify_start()
                .when(
                    matches!(current,Some(AudioInput::DirectShow(n)) if n == name),
                    |b| b.child(icon(I::Check)).text_color(rgb(ORANGE)),
                )
                .child(div().min_w_0().truncate().child(name.clone()))
                .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx)),
            );
        }
        panel
    }

    pub(super) fn workflow_panel(&self, i: usize, cx: &Cx) -> Div {
        let key = &self.config.keys[i];
        let flow = &key.workflow;
        let applied = self.config.snapshot(Some(key));
        let common = tr!("Default", "Общее");
        let recorder = crate::jobs::Recorder::from_job(&key.job);
        let video = recorder.is_some();
        let follow = recorder.is_some_and(|r| r.area == crate::jobs::Area::FollowWindow);
        let sequence = matches!(
            key.job.as_str(),
            "ScrollingCapture" | "AutoScrollingCapture" | "AutoCapture" | "StartAutoCapture"
        );
        let editor = matches!(
            key.job.as_str(),
            "ImageEditor" | "ImageEditorFromClipboard" | "ImageEffects" | "ImageBeautifier"
        );
        let header = row()
            .child(btn(
                cx,
                "back-prefs",
                tr!("Back", "Назад"),
                I::ChevronUp,
                |s, cx| {
                    s.workflow_key = None;
                    s.inputs.clear();
                    cx.notify()
                },
            ))
            .child(div().flex_1().truncate().child(title(label(&key.job))))
            .when(
                !sequence && !matches!(key.job.as_str(), "UploadText" | "IndexFolder"),
                |b| {
                    b.child(btn(
                        cx,
                        "by-type",
                        tr!("Destinations", "Назначения"),
                        I::Server,
                        move |s, cx| {
                            s.edit_route = Some(usize::from(video));
                            cx.notify()
                        },
                    ))
                },
            )
            .child(muted(key.keys.replace(", ", " + ")).max_w(px(155.)));
        let mut body = col().gap_1();
        if key.job == "WindowMenu"
            && let Some(title) = flow.window_title.as_ref()
        {
            body = body.child(
                line()
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .child(tr_format!("Window · {title}", "Окно · {title}")),
                    )
                    .child(btn(
                        cx,
                        "clear-target-title",
                        tr!("Ask each time", "Выбирать вручную"),
                        I::List,
                        move |s, cx| s.change_flow(i, cx, |f| f.window_title = None),
                    )),
            );
        }
        if !flow.name.is_empty() {
            body = body.child(
                div()
                    .truncate()
                    .text_color(rgb(ORANGE))
                    .child(flow.name.clone()),
            )
        }
        body = body.child(muted(tr!(
            "Changes apply only to this shortcut. Default follows Settings.",
            "Изменения действуют только для этой клавиши. «Общее» берётся из настроек."
        )));
        let choices =
            |name: &'static str, buttons: Div| line().flex_wrap().child(name).child(buttons);
        macro_rules! toggle_flow {
            ($($field:ident).+,$title:expr) => {{
                let label = $title;
                let mut buttons = row().gap_1().flex_wrap();
                for (id, (choice, text)) in [
                    (None, common),
                    (Some(true), tr!("On", "Вкл.")),
                    (Some(false), tr!("Off", "Выкл.")),
                ]
                .into_iter()
                .enumerate()
                {
                    buttons = buttons.child(chip(
                        cx,
                        (label, id),
                        text,
                        flow.$($field).+ == choice,
                        move |s, cx| s.change_flow(i, cx, |f| f.$($field).+ = choice),
                    ));
                }
                body = body.child(choices(label, buttons));
            }};
        }
        macro_rules! numbers {
            ($field:ident,$title:expr,$values:expr,$scale:expr,$suffix:expr) => {{
                let label = $title;
                let mut buttons = row().gap_1().flex_wrap();
                for (index, choice) in std::iter::once(None)
                    .chain($values.into_iter().map(Some))
                    .enumerate()
                {
                    let text = choice
                        .map(|n| {
                            if stringify!($field) == "record_ms" && n == 0 {
                                tr!("Manual", "Вручную").to_owned()
                            } else {
                                format!("{}{}", n / $scale, $suffix)
                            }
                        })
                        .unwrap_or_else(|| common.to_owned());
                    buttons = buttons.child(chip(
                        cx,
                        (label, index),
                        text,
                        flow.$field == choice,
                        move |s, cx| s.change_flow(i, cx, |f| f.$field = choice),
                    ));
                }
                body = body.child(choices(label, buttons));
            }};
        }
        if video {
            if follow {
                body = body.child(div().flex_shrink_0().text_size(px(13.)).text_color(rgb(MUTED)).child(tr!(
                    "Focus the window, then press this shortcut. Recording follows its contents as it moves. Resizing, minimizing or closing ends the recording.",
                    "Перейдите в нужное окно и нажмите сочетание. Запись следит за содержимым окна при перемещении и завершается при изменении размера, сворачивании или закрытии."
                )));
            }
            if recorder.is_some_and(|r| !r.gif) {
                numbers!(video_fps, "MP4 · FPS", [15, 24, 30, 60], 1, "");
                body = body.child(self.shortcut_audio(i, applied.audio.as_deref(), cx));
                body = body.child(self.encoder_settings(cx, Some(i), applied.encoding, false));
            } else {
                numbers!(gif_fps, "GIF · FPS", [5, 10, 15, 20], 1, "");
                body = body.child(self.encoder_settings(cx, Some(i), applied.encoding, true));
            }
            numbers!(
                record_delay_ms,
                tr!("Start delay", "До начала записи"),
                [0, 1000, 2000, 3000, 5000, 10000],
                1000,
                tr!(" s", " с")
            );
            numbers!(
                record_ms,
                tr!("Stop after", "Остановить через"),
                [0, 3000, 5000, 10000, 30000],
                1000,
                tr!(" s", " с")
            );
            let fps = if recorder.is_some_and(|r| !r.gif) {
                applied.video_fps
            } else {
                applied.gif_fps
            };
            let stop = if applied.record_ms == 0 {
                tr!("manual stop", "вручную").into()
            } else {
                tr_format!("{} s", "{} с", applied.record_ms as f64 / 1000.)
            };
            let start = applied.record_delay_ms as f64 / 1000.;
            body = body.child(muted(tr_format!(
                "{fps} FPS · Start in {start} s · {stop}",
                "{fps} FPS · Старт через {start} с · {stop}"
            )));
        } else if !upload_only(&key.job) {
            if !sequence {
                let mut buttons = row().flex_wrap().gap_1();
                for (index, choice) in [
                    None,
                    Some(Output::Save),
                    Some(Output::SaveAs),
                    Some(Output::Choose),
                    Some(Output::Copy),
                    Some(Output::Pin),
                    Some(Output::PinAndCopy),
                    Some(Output::PhotoEditor),
                    Some(Output::Ocr),
                    Some(Output::Qr),
                ]
                .into_iter()
                .enumerate()
                {
                    buttons = buttons.child(chip(
                        cx,
                        ("action", index),
                        choice.map_or(common, Output::label),
                        flow.output == choice,
                        move |s, cx| s.change_flow(i, cx, |f| f.output = choice),
                    ));
                }
                body = body.child(choices(tr!("Result", "Результат"), buttons));
                if !editor {
                    toggle_flow!(review, tr!("Review in editor", "Проверить в редакторе"));
                    toggle_flow!(effects, tr!("Preview effects", "Показать эффекты"));
                    if flow.preset.is_some() {
                        body = body.child(
                            line()
                                .child(tr!("Shortcut preset", "Пресет сочетания"))
                                .child(btn(
                                    cx,
                                    "clear-fx",
                                    tr!("Use default", "Использовать общий"),
                                    I::RotateCcw,
                                    move |s, cx| s.change_flow(i, cx, |f| f.preset = None),
                                )),
                        );
                    }
                }
            }
            let mut formats = row().gap_1().flex_wrap();
            for (idx, fmt) in [None, Some("PNG"), Some("JPEG"), Some("WebP"), Some("BMP")]
                .into_iter()
                .enumerate()
            {
                formats = formats.child(chip(
                    cx,
                    ("format-task", idx),
                    fmt.unwrap_or(common),
                    flow.image_format.as_deref() == fmt,
                    move |s, cx| s.change_flow(i, cx, |f| f.image_format = fmt.map(String::from)),
                ));
            }
            body = body.child(choices(tr!("Format", "Формат"), formats));
            if applied.format == "JPEG" {
                numbers!(
                    quality,
                    tr!("JPEG quality", "Качество JPEG"),
                    [70, 80, 90, 95, 100],
                    1,
                    "%"
                );
            }
        }
        if !editor && !upload_only(&key.job) {
            if video {
                toggle_flow!(
                    record_cursor,
                    tr!("Show pointer in recordings", "Курсор при записи")
                );
                if !follow {
                    toggle_flow!(
                        record_highlight,
                        tr!("Click highlights", "Подсветка кликов")
                    );
                }
            } else {
                let presets = crate::workflow::CaptureDelay::presets();
                let imported = flow.delay.filter(|d| !presets.contains(d));
                let mut delays = row().gap_1().flex_wrap();
                for (id, value) in std::iter::once(None)
                    .chain(presets.into_iter().chain(imported).map(Some))
                    .enumerate()
                {
                    let label = value.map_or_else(
                        || common.to_owned(),
                        |d| tr_format!("{} s", "{} с", d.seconds()),
                    );
                    delays = delays.child(chip(
                        cx,
                        ("flow-delay", id),
                        label,
                        flow.delay == value,
                        move |s, cx| s.change_flow(i, cx, |f| f.delay = value),
                    ));
                }
                body = body.child(choices(tr!("Delay", "Задержка"), delays));
                toggle_flow!(cursor, tr!("Show cursor", "Показывать курсор"));
            }
            if key.job == "RectangleTransparent" {
                toggle_flow!(
                    guides.monitor_only,
                    tr!("Active monitor only", "Только активный монитор")
                );
                toggle_flow!(guides.crosshair, tr!("Screen crosshair", "Перекрестие"));
            }
            if sequence || video || key.job == "RectangleRegion" {
                if key.job == "AutoScrollingCapture" {
                    body=body.child(div().flex_shrink_0().text_size(px(13.)).text_color(rgb(MUTED)).child(tr!(
                        "Focus the page and press this shortcut. Select the scrolling content and press Enter. Press the shortcut again to save, or Esc to cancel.",
                        "Откройте страницу и нажмите сочетание. Выделите прокручиваемую часть и нажмите Enter. Повторите сочетание для сохранения, Esc — отмена."
                    )));
                } else {
                    toggle_flow!(quick, tr!("Finish on release", "Завершать при отпускании"));
                }
                toggle_flow!(detect_windows, tr!("Detect windows", "Распознавать окна"));
                toggle_flow!(
                    detect_controls,
                    tr!("Detect controls", "Распознавать элементы")
                );
                toggle_flow!(guides.magnifier, tr!("Magnifier", "Лупа"));
                toggle_flow!(
                    guides.info,
                    tr!("Coordinates and color", "Координаты и цвет")
                );
                toggle_flow!(guides.crosshair, tr!("Screen crosshair", "Перекрестие"));
                toggle_flow!(
                    guides.monitor_only,
                    tr!("Active monitor only", "Только активный монитор")
                );
                if key.job == "RectangleRegion" {
                    toggle_flow!(guides.multi, tr!("Multiple regions", "Несколько областей"));
                }
                toggle_flow!(guides.compact, tr!("Compact toolbar", "Компактная панель"));
                if applied.guides.toolbar_position.is_some_and(|p| p != (0, 0)) {
                    toggle_flow!(
                        guides.use_position,
                        tr!("Use ShareX position", "Позиция из ShareX")
                    );
                }
                if applied
                    .tool_layout
                    .as_ref()
                    .is_some_and(|layout| layout.has_keys())
                {
                    toggle_flow!(guides.tool_keys, tr!("ShareX tool keys", "Клавиши ShareX"));
                }
            }
        }
        if key.job == "CustomRegion" || recorder.is_some_and(|r| r.area == crate::jobs::Area::Fixed)
        {
            if let Some(saved) = &applied.region {
                let r = saved.rect;
                body = body.child(muted(format!("{} × {} px  ·  {}, {}", r.w, r.h, r.x, r.y)));
            }
            let mut areas = row().gap_1().child(chip(
                cx,
                "default-area",
                common,
                flow.region.is_none(),
                move |s, cx| s.change_flow(i, cx, |f| f.region = None),
            ));
            if let Some(last) = self
                .last
                .clone()
                .filter(|last| key.job == "CustomRegion" || !last.shaped())
            {
                areas = areas.child(btn(
                    cx,
                    "assign-area",
                    tr!("Last selection", "Из выделения"),
                    I::Crop,
                    move |s, cx| s.change_flow(i, cx, |f| f.region = Some(last.clone())),
                ));
            }
            body = body.child(choices(tr!("Area", "Область"), areas))
        }
        if !upload_only(&key.job) {
            body = body.child(
                line()
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .child(applied.folder.display().to_string()),
                    )
                    .when(flow.folder.is_some(), |b| {
                        b.child(btn(
                            cx,
                            "reset-folder",
                            common,
                            I::RotateCcw,
                            move |s, cx| s.change_flow(i, cx, |f| f.folder = None),
                        ))
                    })
                    .child(btn(
                        cx,
                        "flow-folder",
                        tr!("Folder", "Папка"),
                        I::FolderOpen,
                        |s, cx| s.pick("flow-folder", cx),
                    )),
            );
        }
        if !upload_only(&key.job)
            && !sequence
            && (video
                || matches!(
                    applied.output,
                    Output::Save | Output::SaveAs | Output::Choose
                ))
        {
            body = body.child(title(tr!("After saving", "После сохранения")));
            let mut buttons = row().gap_1().flex_wrap();
            use post::Clipboard;
            for (idx, (v, name)) in [
                (None, common),
                (Some(None), tr!("Off", "Выкл.")),
                (
                    Some(Some(Clipboard::File)),
                    tr!("File path", "Путь к файлу"),
                ),
                (Some(Some(Clipboard::Folder)), tr!("Folder", "Папка")),
                (Some(Some(Clipboard::Attachment)), tr!("File", "Файл")),
                (Some(Some(Clipboard::Image)), tr!("Image", "Снимок")),
                (Some(Some(Clipboard::Ocr)), "OCR"),
                (Some(Some(Clipboard::Qr)), "QR"),
            ]
            .into_iter()
            .enumerate()
            {
                if video && idx > 4 {
                    continue;
                }
                let selected = flow
                    .copy
                    .map(|enabled| if enabled { flow.clipboard } else { None })
                    == v;
                buttons = buttons.child(chip(
                    cx,
                    ("flow-clipboard", idx),
                    name,
                    selected,
                    move |s, cx| {
                        s.change_flow(i, cx, |f| {
                            f.copy = v.map(|c| c.is_some());
                            f.clipboard = v.flatten();
                        })
                    },
                ));
            }
            body = body.child(choices(tr!("Clipboard", "Буфер обмена"), buttons));
            if !video {
                toggle_flow!(thumbnail, tr!("Save thumbnail", "Миниатюра"));
                toggle_flow!(pin, tr!("Pin to screen", "Закрепить на экране"));
            }
            toggle_flow!(reveal, tr!("Show in folder", "Показать в папке"));
            if !self.config.profiles.is_empty() {
                toggle_flow!(upload, tr!("Allow auto-upload", "Разрешить автоотправку"));
                if video {
                    let mut choices_row = row().gap_1().flex_wrap();
                    for (id, (value, label)) in [
                        (None, common),
                        (Some(Output::Choose), tr!("Ask first", "Спрашивать")),
                        (Some(Output::Save), tr!("Don't ask", "Без запроса")),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        choices_row = choices_row.child(chip(
                            cx,
                            ("confirm-recording", id),
                            label,
                            flow.output == value,
                            move |s, cx| s.change_flow(i, cx, |f| f.output = value),
                        ));
                    }
                    body = body.child(choices(
                        tr!("Before upload", "Перед отправкой"),
                        choices_row,
                    ));
                }
                if !self.config.auto {
                    body = body.child(muted(tr!(
                        "Automatic uploads are off in Servers.",
                        "Автоотправка отключена в разделе «Серверы»."
                    )));
                }
            }
        }
        if matches!(
            key.job.as_str(),
            "ClipboardUpload" | "ClipboardUploadWithContentViewer"
        ) {
            body = body.child(self.clipboard_url_options(cx, Some(i)));
            toggle_flow!(
                clipboard_index,
                tr!(
                    "List copied folders instead of sending files",
                    "Создавать список файлов для папок из буфера"
                )
            );
        }
        body = body.child(self.files_button(file_form::Scope::Shortcut(i), cx));
        if !editor && !sequence {
            body = body.child(title(tr!("After upload", "После загрузки")).mt_3());
            toggle_flow!(copy_url, tr!("Copy uploaded link", "Копировать ссылку"));
            toggle_flow!(link_qr, tr!("Show link QR", "Показать QR ссылки"));
            toggle_flow!(after.panel, tr!("Show result", "Показать результат"));
            body = body.child(self.share_options(cx, links_panel::Target::Shortcut(i)));
            toggle_flow!(
                after.shorten,
                tr!("Shorten every link", "Сокращать все ссылки")
            );
            if !applied.after.shorten.unwrap_or_default() {
                let mut options = row().flex_wrap();
                let mut limits = vec![None, Some(0), Some(50), Some(100), Some(200)];
                if !limits.contains(&flow.after.threshold) {
                    limits.push(flow.after.threshold)
                }
                for (id, limit) in limits.into_iter().enumerate() {
                    let name = match limit {
                        None => common.into(),
                        Some(0) => tr!("Off", "Выкл.").into(),
                        Some(n) => format!("> {n}"),
                    };
                    options = options.child(chip(
                        cx,
                        ("key-length", id),
                        name,
                        flow.after.threshold == limit,
                        move |s, cx| s.change_flow(i, cx, |f| f.after.threshold = limit),
                    ))
                }
                body = body.child(choices(
                    tr!("Shorten by length", "Сокращать по длине"),
                    options,
                ));
            }
            if flow.shortener != crate::workflow::LinkRoute::Inherit {
                let target = crate::links::shortener(&applied)
                    .map(|p| p.host())
                    .unwrap_or_else(|| tr!("Unavailable", "Недоступен").into());
                body = body.child(
                    line()
                        .flex_wrap()
                        .child(tr!("Shortcut shortener", "Сокращатель для сочетания"))
                        .child(div().flex_1().truncate().child(target))
                        .child(btn(
                            cx,
                            "reset-shortener",
                            common,
                            I::RotateCcw,
                            move |s, cx| {
                                s.change_flow(i, cx, |f| {
                                    f.shortener = crate::workflow::LinkRoute::Inherit
                                })
                            },
                        )),
                );
                if applied.shortener != self.config.shortener {
                    body = body.child(muted(tr!(
                        "Automatic shortening requires the same server in Settings.",
                        "Для автосокращения нужен тот же сервер в настройках."
                    )));
                }
            }
            if !self.config.trust_shortener {
                body = body.child(muted(tr!(
                    "Automatic shortening is locked in Settings → After upload.",
                    "Автосокращение отключено в настройках после загрузки."
                )))
            }
            body = body
                .child(muted(tr!("Clipboard format", "Формат для буфера обмена")).mt_2())
                .child(self.formats(
                    cx,
                    flow.after.format.as_deref(),
                    links_panel::Target::Shortcut(i),
                ))
        }
        col().gap_2().flex_1().child(header).child(
            div()
                .flex_1()
                .min_h_0()
                .id(("workflow-scroll", i))
                .overflow_y_scroll()
                .child(body),
        )
    }
}
