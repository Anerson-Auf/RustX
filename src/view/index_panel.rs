use super::*;
use crate::indexer::{self, Format, Options};
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(feature = "visual-tests")]
pub(crate) async fn exercise_index(
    window: &AnyWindowHandle,
    shell: &Entity<Shell>,
    cx: &mut AsyncApp,
) {
    let temp = tempfile::tempdir_in(std::env::current_dir().unwrap().join("target")).unwrap();
    let folder = temp.path().join("Collection");
    let sub = folder.join("Screenshots");
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::write(sub.join("notes.txt"), "file contents").unwrap();
    std::fs::write(folder.join("example.png"), "example").unwrap();
    shell.update(cx, |s, cx| {
        s.sheet = None;
        s.inbox.leave();
        let mut plan = s.config.snapshot(None);
        Arc::make_mut(&mut plan).auto = true;
        Arc::make_mut(&mut plan).indexer.output = Format::Json;
        s.open_index(r"D:\Pictures\Collection".into(), plan, cx);
        assert!(s.index_panel.is_some());
    });
    for name in ["index-folder", "index-review"] {
        window
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                w.render_to_image()
                    .unwrap()
                    .save(format!("target/{name}.png"))
                    .unwrap();
            })
            .unwrap();
        if name == "index-folder" {
            shell.update(cx, |s, cx| {
                s.index_panel.as_mut().unwrap().folder = folder.clone();
                s.generate_index(cx);
            });
            for _ in 0..100 {
                if !shell.update(cx, |s, _| s.busy) {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(20))
                    .await;
            }
        }
    }
    shell.update(cx, |s, cx| {
        assert!(s.index_panel.is_none() && !s.busy, "{}", s.status);
        s.text_draft.as_ref().unwrap().check_index(cx);
        assert_eq!(
            std::fs::read_to_string(sub.join("notes.txt")).unwrap(),
            "file contents"
        );
        s.text_draft = None;
    });
}

pub struct IndexPanel {
    folder: PathBuf,
    pub(super) plan: Arc<Config>,
    opts: Options,
    binary: bool,
    stop: Arc<AtomicBool>,
}
impl IndexPanel {
    fn new(folder: PathBuf, plan: Arc<Config>) -> Self {
        Self {
            folder,
            opts: plan.indexer.clone(),
            binary: plan.binary_units,
            plan,
            stop: Default::default(),
        }
    }
    pub(super) fn header(&self, cx: &Cx, busy: bool) -> Div {
        let mut h = row()
            .px_3()
            .py_2()
            .child(tool(
                cx,
                "index-back",
                tr!("Back · Esc", "Назад · Esc"),
                I::Undo2,
                |s, cx| s.leave_index(cx),
            ))
            .child(title(label("IndexFolder")))
            .child(div().flex_1());
        if busy {
            h = h.child(btn(
                cx,
                "cancel-index",
                tr!("Cancel", "Отменить"),
                I::X,
                |s, cx| s.leave_index(cx),
            ))
        } else {
            h = h.child(primary(btn(
                cx,
                "build-index",
                tr!("Review list", "Проверить список"),
                I::List,
                |s, cx| s.generate_index(cx),
            )))
        }
        h
    }
    pub(super) fn body(&self, cx: &Cx) -> Div {
        let mut formats = row().flex_wrap().gap_1();
        for f in [Format::Txt, Format::Html, Format::Xml, Format::Json] {
            let ext = f.extension();
            formats = formats.child(chip(
                cx,
                ext,
                ext.to_ascii_uppercase(),
                self.opts.output == f,
                move |s, cx| s.configure_index(cx, |v| v.opts.output = f),
            ));
        }
        let folder = self.folder.display().to_string();
        let mut body = col()
            .flex_1()
            .gap_3()
            .child(
                row()
                    .child(tool(
                        cx,
                        "index-folder",
                        tr!("Change folder", "Выбрать папку"),
                        I::FolderOpen,
                        |s, cx| {
                            if let Some(v) = &s.index_panel {
                                s.pick_index(v.plan.clone(), cx);
                            }
                        },
                    ))
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .id("index-path")
                            .child(folder.clone())
                            .tooltip(move |w, cx| Tooltip::new(folder.clone()).build(w, cx)),
                    ),
            )
            .child(formats);
        let max = self.opts.max_depth_level;
        let depth = if max == 0 {
            tr!("All levels", "Все уровни").into()
        } else {
            max.to_string()
        };
        let mut depth_row = row()
            .gap_1()
            .flex_wrap()
            .child(muted(tr!("Depth", "Глубина")))
            .child(tool(
                cx,
                "depth-less",
                tr!("One level less", "На уровень меньше"),
                I::Minus,
                |s, cx| {
                    s.configure_index(cx, |v| {
                        v.opts.max_depth_level = v.opts.max_depth_level.saturating_sub(1);
                    })
                },
            ))
            .child(div().min_w(px(75.)).text_center().child(depth))
            .child(tool(
                cx,
                "depth-more",
                tr!("One level more", "На уровень больше"),
                I::Plus,
                |s, cx| {
                    s.configure_index(cx, |v| {
                        v.opts.max_depth_level = v.opts.max_depth_level.saturating_add(1).min(48);
                    })
                },
            ));
        if max != 0 {
            depth_row = depth_row.child(tool(
                cx,
                "depth-reset",
                tr!("All levels", "Все уровни"),
                I::RotateCcw,
                |s, cx| s.configure_index(cx, |v| v.opts.max_depth_level = 0),
            ));
        }
        body = body.child(depth_row);
        let mut flags = row().gap_1().flex_wrap();
        macro_rules! flag {
            ($field:ident,$label:expr) => {
                flags = flags.child(chip(
                    cx,
                    stringify!($field),
                    $label,
                    self.opts.$field,
                    |s, cx| s.configure_index(cx, |v| v.opts.$field = !v.opts.$field),
                ));
            };
        }
        flag!(skip_files, tr!("Folders only", "Только папки"));
        flag!(
            skip_hidden_folders,
            tr!("Skip hidden folders", "Без скрытых папок")
        );
        if !self.opts.skip_files {
            flag!(
                skip_hidden_files,
                tr!("Skip hidden files", "Без скрытых файлов")
            );
        }
        if self.opts.output != Format::Json || self.opts.create_parseable_json {
            flag!(show_size_info, tr!("Sizes", "Размеры"));
            if self.opts.show_size_info {
                flags = flags.child(chip(
                    cx,
                    "binary",
                    tr!("Binary units", "Двоичные единицы"),
                    self.binary,
                    |s, cx| s.configure_index(cx, |v| v.binary = !v.binary),
                ))
            }
        }
        if matches!(self.opts.output, Format::Txt | Format::Html) {
            flag!(add_footer, tr!("Timestamp", "Дата создания"));
        }
        match self.opts.output {
            Format::Txt => {
                flag!(
                    add_empty_line_after_folders,
                    tr!("Blank lines", "Пустые строки")
                );
            }
            Format::Html => {
                flag!(display_path, tr!("Relative paths", "Относительные пути"));
            }
            Format::Xml => {
                flag!(use_attribute, tr!("XML attributes", "Атрибуты XML"));
            }
            Format::Json => {
                flag!(
                    create_parseable_json,
                    tr!("Structured JSON", "Структурный JSON")
                );
            }
        }
        body = body.child(flags).child(
            row()
                .gap_1()
                .flex_wrap()
                .child(btn(
                    cx,
                    "default-index",
                    tr!("Save defaults", "Сохранить настройки"),
                    I::Save,
                    |s, cx| {
                        if let Some(v) = &s.index_panel
                            && !s.busy
                        {
                            s.config.indexer = v.opts.clone();
                            s.config.binary_units = v.binary;
                            s.message(
                                tr!("Folder settings saved", "Настройки списка сохранены"),
                                cx,
                            );
                            s.save(cx)
                        }
                    },
                ))
                .child(btn(
                    cx,
                    "reset-index",
                    tr!("Reset", "Сбросить"),
                    I::RotateCcw,
                    |s, cx| {
                        s.configure_index(cx, |v| {
                            v.opts = Options::default();
                            v.binary = false;
                        })
                    },
                )),
        );
        col()
            .flex_1()
            .child(body.id("index-options").overflow_y_scroll())
    }
}
impl Shell {
    pub(crate) fn pick_index(&mut self, plan: Arc<Config>, cx: &mut Cx) {
        if self.busy {
            return;
        }
        let pick = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(label("IndexFolder").into()),
        });
        cx.spawn(async move |weak, cx| {
            if let Ok(Ok(Some(mut paths))) = pick.await
                && let Some(path) = paths.pop()
            {
                let _ = weak.update(cx, |s, cx| s.open_index(path, plan, cx));
            }
        })
        .detach()
    }
    pub(crate) fn open_index(&mut self, folder: PathBuf, plan: Arc<Config>, cx: &mut Cx) {
        if self.busy
            || self.prompt.is_some()
            || self.text_draft.is_some()
            || self.batch.is_some()
            || self.trim.is_some()
            || self.viewer.is_some()
            || self.photos.is_some()
            || self.file_form.is_some()
        {
            return;
        }
        self.bar_editor = false;
        self.window_panel = None;
        self.clear_review(cx);
        if !cfg!(feature = "visual-tests") {
            native::show(self.window);
        }
        if let Some(panel) = &mut self.index_panel {
            panel.folder = folder;
        } else {
            self.index_panel = Some(IndexPanel::new(folder, plan));
        }
        self.message("", cx)
    }
    fn configure_index(&mut self, cx: &mut Cx, edit: impl FnOnce(&mut IndexPanel)) {
        if !self.busy
            && let Some(v) = &mut self.index_panel
        {
            edit(v);
            self.message("", cx);
        }
    }
    pub(super) fn leave_index(&mut self, cx: &mut Cx) {
        if self.busy {
            if let Some(v) = &self.index_panel {
                v.stop.store(true, Ordering::Relaxed);
            }
            self.message(tr!("Cancelling…", "Отменяю…"), cx)
        } else {
            self.index_panel = None;
            self.message("", cx)
        }
    }
    pub(super) fn generate_index(&mut self, cx: &mut Cx) {
        let Some(v) = &mut self.index_panel else {
            return;
        };
        if self.busy {
            return;
        }
        let (path, opts, binary, plan) =
            (v.folder.clone(), v.opts.clone(), v.binary, v.plan.clone());
        v.stop = Default::default();
        let stop = v.stop.clone();
        self.run(
            tr!("Reading filenames…", "Читаю имена файлов…"),
            cx,
            move || indexer::build(&path, &opts, binary, &stop),
            move |s, out, cx| {
                if s.index_panel.take().is_none() {
                    return;
                }
                let n = out.count;
                let skipped = out.skipped;
                s.text_draft = Some(Draft::listing(out, plan));
                s.message(
                    tr_format!(
                        "{n} entries · {skipped} skipped · review names before uploading",
                        "Записей {n} · пропущено {skipped} · проверьте имена перед отправкой"
                    ),
                    cx,
                )
            },
        )
    }
}
