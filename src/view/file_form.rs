use super::*;
use crate::file_rules::{self, Rules};
use component::input::{Textarea, TextareaState};

#[derive(Clone, Copy)]
pub(super) enum Scope {
    Global,
    Shortcut(usize),
    Folder(usize),
}
impl Scope {
    fn get(self, c: &Config) -> Option<&Rules> {
        Some(match self {
            Self::Global => &c.files,
            Self::Shortcut(i) => &c.keys.get(i)?.workflow.files,
            Self::Folder(i) => &c.watches.get(i)?.files,
        })
    }
    fn get_mut(self, c: &mut Config) -> Option<&mut Rules> {
        Some(match self {
            Self::Global => &mut c.files,
            Self::Shortcut(i) => &mut c.keys.get_mut(i)?.workflow.files,
            Self::Folder(i) => &mut c.watches.get_mut(i)?.files,
        })
    }
}

pub(crate) struct FileForm {
    scope: Scope,
    original: Rules,
    draft: Rules,
    base: Rules,
    fields: Option<[Entity<TextareaState>; 3]>,
    sample: Result<String, String>,
}
impl FileForm {
    fn new(c: &Config, scope: Scope, reset: bool) -> Self {
        let original = scope.get(c).cloned().unwrap_or_default();
        let draft = if reset {
            Rules::default()
        } else {
            original.clone()
        };
        let base = if matches!(scope, Scope::Global) {
            Rules::default()
        } else {
            c.files.clone()
        };
        Self {
            scope,
            original,
            draft,
            base,
            fields: None,
            sample: Ok(String::new()),
        }
    }
    #[cfg(feature = "visual-tests")]
    pub(crate) fn demo(c: &Config) -> Self {
        let mut f = Self::new(c, Scope::Shortcut(3), false);
        f.draft.pattern = Some("Launch_%y%mo%d_%ra{8}".into());
        f.draft.rename = Some(true);
        f.draft.text =
            file_rules::extensions("txt log md csv rs py json xml yaml toml ini c cpp").ok();
        f
    }
    fn effective(&self) -> Rules {
        let mut rules = self.base.clone();
        self.draft.overlay(&mut rules);
        rules
    }
    #[cfg(feature = "visual-tests")]
    pub(crate) fn check_inputs(&self, w: &mut Window, cx: &mut Cx) {
        let [name, images, text] = self.fields.as_ref().unwrap();
        let original = self.read(cx).unwrap();
        assert_eq!(original.rename, Some(true));
        assert!(original.images.is_none());
        assert!(self.sample.as_ref().unwrap().starts_with("Launch_"));
        name.update(cx, |state, cx| state.set_value("../unsafe", w, cx));
        assert!(self.read(cx).is_err());
        name.update(cx, |state, cx| state.set_value("photo_%ra{10}", w, cx));
        images.update(cx, |state, cx| state.set_value("ico, *.svg", w, cx));
        text.update(cx, |state, cx| state.set_value("", w, cx));
        let edited = self.read(cx).unwrap();
        assert_eq!(edited.kind(std::path::Path::new("test.SVG")), "img");
        assert_eq!(edited.kind(std::path::Path::new("test.txt")), "file");
        assert_eq!(edited.pattern.as_deref(), Some("photo_%ra{10}"));
    }
    fn preview(&mut self, s: &str) {
        self.sample = file_rules::expand(s, Some((1920, 1080)))
            .map(|n| format!("{n}.png"))
            .map_err(|e| e.to_string());
    }
    pub(super) fn prepare(&mut self, w: &mut Window, cx: &mut Cx) {
        if self.fields.is_some() {
            return;
        }
        let e = self.effective();
        let pattern = e.pattern.as_deref().unwrap_or(file_rules::PATTERN);
        self.preview(pattern);
        let seeds = [
            pattern.to_string(),
            e.images
                .map(|v| v.join(" "))
                .unwrap_or_else(|| file_rules::IMAGES.into()),
            e.text
                .map(|v| v.join(" "))
                .unwrap_or_else(|| file_rules::TEXT.into()),
        ];
        let fields = seeds.map(|s| cx.new(|cx| TextareaState::new(w, cx).rows(1).default_value(s)));
        cx.subscribe(
            &fields[0],
            |s, source, event: &component::input::InputEvent, cx| {
                if matches!(event, component::input::InputEvent::Change)
                    && let Some(form) = &mut s.file_form
                    && form.fields.as_ref().is_some_and(|f| f[0] == source)
                {
                    form.preview(&source.read(cx).value());
                    cx.notify();
                }
            },
        )
        .detach();
        self.fields = Some(fields);
    }
    pub(crate) fn dirty(&self, cx: &Cx) -> bool {
        !self.read(cx).is_ok_and(|r| r == self.original)
    }
    fn read(&self, cx: &Cx) -> anyhow::Result<Rules> {
        let mut out = self.draft.clone();
        if let Some([name, images, text]) = &self.fields {
            let pattern = name.read(cx).value();
            file_rules::expand(&pattern, Some((1920, 1080)))?;
            if pattern.as_ref() != self.base.pattern.as_deref().unwrap_or(file_rules::PATTERN)
                || out.pattern.is_some()
            {
                out.pattern = Some(pattern.to_string().into());
            }
            for (slot, input, parent, defaults) in [
                (
                    &mut out.images,
                    images,
                    &self.base.images,
                    file_rules::IMAGES,
                ),
                (&mut out.text, text, &self.base.text, file_rules::TEXT),
            ] {
                let parsed = file_rules::extensions(&input.read(cx).value())?;
                if slot.is_some()
                    || !parent.as_ref().map_or_else(
                        || file_rules::extensions(defaults).is_ok_and(|d| d == parsed),
                        |d| *d == parsed,
                    )
                {
                    *slot = Some(parsed)
                }
            }
        }
        Ok(out)
    }
    pub(super) fn panel(&self, c: &Config, cx: &Cx) -> Div {
        let Some(fields) = &self.fields else {
            return col();
        };
        let heading = tr!("File rules", "Правила файлов");
        let description = match self.scope {
            Scope::Global => tr!("All tasks", "Все задачи").to_string(),
            Scope::Shortcut(i) => c
                .keys
                .get(i)
                .map(|b| b.keys.replace(", ", " + "))
                .unwrap_or_default(),
            Scope::Folder(i) => c
                .watches
                .get(i)
                .map(|r| r.folder.display().to_string())
                .unwrap_or_default(),
        };
        let top = row()
            .child(tool(
                cx,
                "exit-files",
                tr!("Cancel · Esc", "Отмена · Esc"),
                I::Undo2,
                |s, cx| {
                    s.file_form = None;
                    s.message("", cx)
                },
            ))
            .child(title(heading))
            .child(muted(description).flex_1())
            .child(btn(
                cx,
                "reset-files",
                if matches!(self.scope, Scope::Global) {
                    tr!("Reset", "Сбросить")
                } else {
                    tr!("Use defaults", "По умолчанию")
                },
                I::RefreshCw,
                |s, cx| {
                    if let Some(form) = &s.file_form {
                        s.file_form = Some(Self::new(&s.config, form.scope, true));
                        s.message("", cx)
                    }
                },
            ))
            .child(primary(btn(
                cx,
                "apply-files",
                tr!("Save", "Сохранить"),
                I::Check,
                |s, cx| s.apply_files(cx),
            )));
        let field = |i: usize, label: &'static str, h: f32| {
            col()
                .gap_1()
                .flex_shrink_0()
                .child(div().font_weight(FontWeight::SEMIBOLD).child(label))
                .child(Textarea::new(&fields[i]).aria_label(label).h(px(h)))
        };
        let sample = match &self.sample {
            Ok(name) => row().child(icon(I::Image).text_color(rgb(ORANGE))).child(
                muted(name.clone())
                    .text_color(rgb(TEXT))
                    .id("name-preview")
                    .tooltip({
                        let full = name.clone();
                        move |w, cx| Tooltip::new(full.clone()).build(w, cx)
                    }),
            ),
            Err(msg) => row().child(muted(msg.clone()).text_color(rgb(0xff9990))),
        };
        let e = self.effective();
        let filename = tr!("Filename pattern", "Шаблон имени");
        let tip = tr!(
            "Date  %y-%mo-%d     Time  %h-%mi-%s.%ms     Size  %width×%height     Random  %ra{8}",
            "Дата  %y-%mo-%d     Время  %h-%mi-%s.%ms     Размер  %width×%height     Код  %ra{8}"
        );
        let mut body = col()
            .gap_2()
            .flex_1()
            .child(
                row()
                    .flex_shrink_0()
                    .justify_between()
                    .child(
                        div()
                            .flex_shrink_0()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(filename),
                    )
                    .child(sample),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .child(Textarea::new(&fields[0]).aria_label(filename).h(px(40.))),
            )
            .child(muted(tip).flex_shrink_0());
        for (i, (label, on)) in [
            (
                tr!("Rename files on upload", "Менять имена при отправке"),
                e.rename,
            ),
            (
                tr!(
                    "Replace spaces and URL symbols",
                    "Заменять пробелы и символы URL"
                ),
                e.replace,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let on = on.unwrap_or(false);
            body = body.child(line().py_0().child(label).child(chip(
                cx,
                ("files-toggle", i),
                if on {
                    tr!("On", "Вкл.")
                } else {
                    tr!("Off", "Выкл.")
                },
                on,
                move |s, cx| {
                    if let Some(f) = &mut s.file_form {
                        if i == 0 {
                            f.draft.rename = Some(!on)
                        } else {
                            f.draft.replace = Some(!on)
                        }
                        cx.notify()
                    }
                },
            )))
        }
        let images = tr!(
            "Image server · extensions",
            "Сервер изображений · расширения"
        );
        let text = tr!("Text server · extensions", "Текстовый сервер · расширения");
        let tip = tr!(
            "Images take priority. Other extensions use the file server. Original files keep their names.",
            "При совпадении выбирается сервер изображений. Остальные файлы идут на файловый сервер. Имена на диске не меняются."
        );
        body = body
            .child(
                row()
                    .flex_shrink_0()
                    .gap_3()
                    .child(field(1, images, 64.).flex_1())
                    .child(field(2, text, 64.).flex_1()),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .text_color(rgb(MUTED))
                    .text_size(px(13.))
                    .child(tip),
            );
        if c.watches.iter().any(|r| r.automatic) && !matches!(self.scope, Scope::Shortcut(_)) {
            body = body.child(div().flex_shrink_0().text_color(rgb(ORANGE)).child(tr!(
                "Saving switches affected automatic folders to review.",
                "После сохранения для затронутых папок включится проверка."
            )))
        }
        col()
            .flex_1()
            .gap_2()
            .child(top)
            .child(body.id("file-body").overflow_y_scroll())
    }
}
impl Shell {
    pub(super) fn open_files(&mut self, scope: Scope, cx: &mut Cx) {
        self.inbox.confirm = None;
        self.inbox.filter = None;
        self.file_form = Some(FileForm::new(&self.config, scope, false));
        self.message("", cx)
    }
    pub(super) fn files_button(&self, scope: Scope, cx: &Cx) -> Div {
        let custom = scope
            .get(&self.config)
            .is_some_and(|r| r != &Rules::default());
        line()
            .flex_wrap()
            .child(tr!("File rules", "Правила файлов"))
            .child(btn(
                cx,
                "file-options",
                if custom {
                    tr!("Edit rules", "Изменить правила")
                } else {
                    tr!("Names and extensions", "Имена и расширения")
                },
                I::Pen,
                move |s, cx| s.open_files(scope, cx),
            ))
    }
    pub(super) fn apply_files(&mut self, cx: &mut Cx) {
        let Some(form) = &self.file_form else { return };
        let scope = form.scope;
        if self.locked || scope.get(&self.config) != Some(&form.original) {
            return self.fail(
                tr!(
                    "Cannot save. Reopen settings.",
                    "Не удалось сохранить. Откройте настройки заново."
                ),
                cx,
            );
        }
        let next = match form.read(cx) {
            Ok(r) => r,
            Err(e) => return self.fail(e, cx),
        };
        if next != form.original {
            let mut cfg = self.config.clone();
            let Some(slot) = scope.get_mut(&mut cfg) else {
                return;
            };
            *slot = next;
            match scope {
                Scope::Global => cfg.pause_folders(),
                Scope::Folder(i) => cfg.watches[i].automatic = false,
                Scope::Shortcut(_) => {}
            }
            if let Err(e) = cfg.save() {
                return self.fail(e, cx);
            }
            self.config = cfg;
            if !matches!(scope, Scope::Shortcut(_)) {
                self.refresh_folders(cx)
            }
        }
        self.file_form = None;
        self.message(tr!("File rules saved", "Правила сохранены"), cx)
    }
}
