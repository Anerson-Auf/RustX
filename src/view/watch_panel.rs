use super::*;
use crate::{
    batch::State,
    watch::{self, Rule},
};
use component::input::{Textarea, TextareaState};
impl Shell {
    pub(crate) fn add_folder(&mut self, path: PathBuf, cx: &mut Cx) {
        if self.config.watches.len() >= watch::LIMIT {
            return self.fail(tr!("Up to 8 folders", "Можно добавить до 8 папок"), cx);
        }
        if !batch::local(&path) || path.parent().is_none() {
            return self.fail(
                tr!(
                    "Choose a folder on a local drive",
                    "Выберите папку на локальном диске"
                ),
                cx,
            );
        }
        let rule = Rule::new(path);
        if self.config.watches.contains(&rule) {
            return self.message(tr!("Folder already listed", "Папка уже в списке"), cx);
        }
        self.config.watches.push(rule);
        if self.locked || self.config.save().is_err() {
            self.config.watches.pop();
            return self.fail(
                tr!(
                    "Cannot save folder settings",
                    "Не удалось сохранить настройки папки"
                ),
                cx,
            );
        }
        self.message(
            tr!(
                "Choose a filter and enable review",
                "Задайте маску и включите проверку"
            ),
            cx,
        );
    }
    fn change_rule(&mut self, i: usize, cx: &mut Cx, edit: impl FnOnce(&mut Rule)) {
        let Some(mut rule) = self.config.watches.get(i).cloned() else {
            return;
        };
        rule.automatic = false;
        edit(&mut rule);
        if let Err(e) = rule.pattern() {
            return self.fail(e, cx);
        }
        if rule.enabled
            && self
                .config
                .watches
                .iter()
                .enumerate()
                .any(|(j, other)| j != i && other.enabled && rule.overlaps(other))
        {
            return self.fail(
                tr!(
                    "This path overlaps an active folder",
                    "Путь пересекается с активной папкой"
                ),
                cx,
            );
        }
        let old = std::mem::replace(&mut self.config.watches[i], rule);
        if self.locked || self.config.save().is_err() {
            self.config.watches[i] = old;
            return self.fail(
                tr!(
                    "Cannot save folder settings",
                    "Не удалось сохранить настройки папки"
                ),
                cx,
            );
        }
        self.inbox.filter = None;
        self.inbox.editing = None;
        self.refresh_folders(cx);
        self.message("", cx)
    }
    pub(super) fn prepare_filter(&mut self, w: &mut Window, cx: &mut Cx) {
        if let Some(i) = self.inbox.editing.take()
            && let Some(r) = self.config.watches.get(i)
        {
            self.inbox.filter = Some((
                i,
                cx.new(|cx| {
                    TextareaState::new(w, cx)
                        .rows(1)
                        .default_value(r.mask.clone())
                }),
            ));
        }
    }
    pub(super) fn open_inbox(&mut self, cx: &mut Cx) {
        if self.batch.is_some()
            || self.download.is_some()
            || self.review.is_some()
            || self.editing.is_some()
            || self.draft.is_some()
        {
            return self.message(
                tr!(
                    "Finish the current task first",
                    "Сначала завершите текущую задачу"
                ),
                cx,
            );
        }
        self.page = Page::Settings;
        self.inbox.page = true;
        self.message("", cx)
    }
    fn folder_row(&self, i: usize, r: &Rule, cx: &Cx) -> Div {
        let path = r.folder.display().to_string();
        let mask = r.mask.clone();
        let ready = self.inbox.ready[i];
        let status = if !r.enabled {
            tr!("Start review", "Включить проверку")
        } else if self.inbox.errors[i].is_some() {
            tr!("Check folder", "Ошибка")
        } else if !ready {
            tr!("Starting…", "Запуск…")
        } else if r.automatic {
            tr!("Auto-upload", "Автоотправка")
        } else {
            tr!("Review", "Проверка")
        };
        let mut block = col()
            .flex_shrink_0()
            .gap_1()
            .py_2()
            .border_b_1()
            .border_color(rgb(LINE))
            .child(
                row()
                    .child(icon(I::FolderOpen))
                    .child(
                        div()
                            .flex_1()
                            .id(("watch-path", i))
                            .truncate()
                            .child(path.clone())
                            .tooltip(move |w, cx| Tooltip::new(path.clone()).build(w, cx)),
                    )
                    .child(chip(
                        cx,
                        ("watch-enabled", i),
                        status,
                        r.enabled,
                        move |s, cx| s.change_rule(i, cx, |r| r.enabled = !r.enabled),
                    ))
                    .child(tool(
                        cx,
                        ("forget-folder", i),
                        tr!("Remove rule", "Удалить правило"),
                        I::Trash,
                        move |s, cx| {
                            s.inbox.confirm = Some((i, false));
                            cx.notify()
                        },
                    )),
            );
        if let Some(reason) = &self.inbox.errors[i] {
            block = block.child(muted(reason.clone()).text_color(rgb(0xff9990)))
        }
        if let Some((n, edit)) = &self.inbox.filter
            && *n == i
        {
            return block
                .child(muted(tr!(
                    "Use * and ? in file names. Separate filters with a semicolon.",
                    "Маски имён с * и ? разделяйте точкой с запятой."
                )))
                .child(
                    row()
                        .child(
                            div().flex_1().child(
                                Textarea::new(edit)
                                    .aria_label(tr!("File masks", "Маски файлов"))
                                    .h(px(42.)),
                            ),
                        )
                        .child(btn(
                            cx,
                            ("save-mask", i),
                            tr!("Save", "Сохранить"),
                            I::Check,
                            move |s, cx| {
                                if let Some((_, state)) = &s.inbox.filter {
                                    let mask = state.read(cx).value().trim().to_string();
                                    s.change_rule(i, cx, |r| r.mask = mask)
                                }
                            },
                        ))
                        .child(tool(
                            cx,
                            ("cancel-filter", i),
                            tr!("Cancel", "Отмена"),
                            I::X,
                            |s, cx| {
                                s.inbox.filter = None;
                                cx.notify()
                            },
                        )),
                );
        }
        let server = r
            .server
            .and_then(|n| {
                self.config
                    .profiles
                    .get(n)
                    .map(|p| format!("{} · {}", n + 1, p.host()))
            })
            .unwrap_or_else(|| {
                if r.routes.is_some() {
                    tr!("ShareX routes", "Из ShareX").into()
                } else {
                    tr!("By type", "По типу").into()
                }
            });
        let actions = row()
            .gap_1()
            .flex_wrap()
            .child(
                button(
                    cx,
                    ("watch-mask", i),
                    tr!("File masks", "Маски файлов"),
                    move |s, cx| {
                        s.inbox.confirm = None;
                        s.inbox.editing = Some(i);
                        cx.notify()
                    },
                )
                .max_w(px(275.))
                .tooltip(move |w, cx| Tooltip::new(mask.clone()).build(w, cx))
                .child(icon(I::Pen))
                .child(div().truncate().child(r.mask.clone())),
            )
            .child(chip(
                cx,
                ("watch-tree", i),
                tr!("Subfolders", "Подпапки"),
                r.recursive,
                move |s, cx| s.change_rule(i, cx, |r| r.recursive = !r.recursive),
            ))
            .child(
                button(cx, ("watch-server", i), server.clone(), move |s, cx| {
                    if s.config.profiles.iter().all(|p| p.links_only()) {
                        return s.message(
                            tr!(
                                "Add an upload profile in Servers first",
                                "Сначала добавьте профиль в разделе «Серверы»"
                            ),
                            cx,
                        );
                    }
                    let start = s.config.watches[i].server.map_or(0, |n| n + 1);
                    let next = (start..s.config.profiles.len())
                        .find(|&n| !s.config.profiles[n].links_only());
                    s.change_rule(i, cx, |r| {
                        r.server = next;
                        r.routes = None
                    })
                })
                .max_w(px(235.))
                .child(icon(I::Server))
                .child(div().truncate().child(server.clone())),
            )
            .child(tool(
                cx,
                ("watch-files", i),
                tr!("File rules", "Правила файлов"),
                I::Settings2,
                move |s, cx| s.open_files(file_form::Scope::Folder(i), cx),
            ))
            .when(
                r.server
                    .and_then(|n| self.config.profiles.get(n))
                    .is_some_and(|p| !p.shared_folder()),
                |row| {
                    row.child(btn(
                        cx,
                        ("watch-auto", i),
                        if r.automatic {
                            tr!("Review first", "Проверять")
                        } else {
                            tr!("Auto-upload", "Автоотправка")
                        },
                        I::CloudUpload,
                        move |s, cx| {
                            if s.config.watches[i].automatic {
                                s.change_rule(i, cx, |_| {})
                            } else {
                                s.inbox.confirm = Some((i, true));
                                cx.notify()
                            }
                        },
                    ))
                },
            );
        block = block.child(actions);
        if let Some((index, enable)) = self.inbox.confirm
            && index == i
        {
            let msg = if enable {
                let mask = &r.mask;
                tr_format!(
                    "Send new files matching {mask} to {server} automatically? Matching names can overwrite remote files.",
                    "Отправлять файлы по маске {mask} на {server} автоматически? При совпадении имён возможна перезапись."
                )
            } else {
                tr!(
                    "Remove this rule? Files will stay on disk.",
                    "Убрать правило? Файлы останутся на диске."
                )
                .to_string()
            };
            block = block.child(div().text_color(rgb(ORANGE)).child(msg)).child(
                row()
                    .child(primary(btn(
                        cx,
                        ("watch-ok", i),
                        if enable {
                            tr!("Enable", "Включить")
                        } else {
                            tr!("Remove rule", "Убрать правило")
                        },
                        I::Check,
                        move |s, cx| {
                            if enable {
                                s.change_rule(i, cx, |r| {
                                    r.enabled = true;
                                    r.automatic = true
                                })
                            } else {
                                let old = s.config.watches.remove(i);
                                if s.locked || s.config.save().is_err() {
                                    s.config.watches.insert(i, old);
                                    return s.fail(
                                        tr!(
                                            "Cannot save folder settings",
                                            "Не удалось сохранить настройки папки"
                                        ),
                                        cx,
                                    );
                                }
                                s.inbox.filter = None;
                                s.refresh_folders(cx);
                                s.message("", cx)
                            }
                        },
                    )))
                    .child(btn(
                        cx,
                        ("watch-no", i),
                        tr!("Cancel", "Отмена"),
                        I::X,
                        |s, cx| {
                            s.inbox.confirm = None;
                            cx.notify()
                        },
                    )),
            )
        }
        block
    }
    pub(super) fn folder_panel(&self, cx: &Cx) -> Div {
        let titlebar = row()
            .flex_shrink_0()
            .child(tool(
                cx,
                "folders-back",
                tr!("Back · Esc", "Назад · Esc"),
                I::Undo2,
                |s, cx| {
                    s.inbox.leave();
                    s.message("", cx)
                },
            ))
            .child(title(tr!("Watch folders", "Отслеживаемые папки")))
            .child(div().flex_1())
            .when(self.config.watches.len() < watch::LIMIT, |r| {
                r.child(
                    btn(
                        cx,
                        "watch-add",
                        tr!("Add folder", "Добавить"),
                        I::Plus,
                        |s, cx| s.pick("watch", cx),
                    )
                    .bg(rgb(PANEL)),
                )
            });
        let mut body = col()
            .gap_1()
            .child(div().text_size(px(13.)).text_color(rgb(MUTED)).child(tr!(
                "Only new files appear here. Choose a server to enable automatic uploads.",
                "Здесь появятся новые файлы. Для автоотправки выберите сервер."
            )));
        for (i, r) in self.config.watches.iter().take(watch::LIMIT).enumerate() {
            body = body.child(self.folder_row(i, r, cx))
        }
        let n = self.inbox.pending();
        if !self.inbox.entries.is_empty() {
            body = body.child(
                row()
                    .mt_3()
                    .child(title(tr!("Recent files", "Новые файлы")))
                    .child(div().flex_1())
                    .when(n > 0, |r| {
                        r.child(primary(btn(
                            cx,
                            "watch-review",
                            tr_format!("Review {n}", "Проверить {n}"),
                            I::ListFilter,
                            |s, cx| s.review_inbox(cx),
                        )))
                    }),
            );
        }
        for e in self.inbox.entries.iter().rev() {
            let id = e.id;
            let name = e
                .item
                .path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            let detail = match &e.item.state {
                State::Ready => e.item.path.display().to_string(),
                State::Sending => tr!("Uploading…", "Отправляю…").into(),
                State::Sent(l) if l.one_time() => {
                    tr!("One-time link ready", "Одноразовая ссылка готова").into()
                }
                State::Sent(l) => l.best().to_owned(),
                State::Failed(error) => error.clone(),
                State::Unconfirmed(error) => {
                    tr_format!("Check server · {error}", "Проверьте сервер · {error}")
                }
            };
            let mut item = line().child(
                col()
                    .flex_1()
                    .child(div().truncate().child(name))
                    .child(muted(detail)),
            );
            if let State::Sent(link) = &e.item.state {
                let link = link.clone();
                item = item.child(tool(
                    cx,
                    ("watch-link", id as usize),
                    tr!("Link formats", "Форматы ссылки"),
                    I::Link2,
                    move |s, cx| {
                        s.inbox.leave();
                        s.page = Page::Capture;
                        s.show_link(link.clone(), cx)
                    },
                ));
            }
            if !matches!(e.item.state, State::Sending) {
                item = item.child(tool(
                    cx,
                    ("watch-clear", id as usize),
                    tr!("Dismiss", "Скрыть"),
                    I::X,
                    move |s, cx| {
                        s.inbox.entries.retain(|e| e.id != id);
                        cx.notify()
                    },
                ))
            }
            body = body.child(item);
        }
        col()
            .gap_2()
            .flex_1()
            .child(titlebar)
            .child(body.id("folder-body").flex_1().overflow_y_scroll())
    }
}
