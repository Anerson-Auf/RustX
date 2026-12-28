use super::*;
use crate::batch::{Item, PAGE, Queue, State};

fn size_label(n: u64) -> String {
    if n < 1024 {
        tr_format!("{n} B", "{n} Б")
    } else if n < 1024 * 1024 {
        tr_format!("{} KB", "{} КБ", n.div_ceil(1024))
    } else {
        tr_format!("{:.1} MB", "{:.1} МБ", n as f64 / 1048576.)
    }
}

impl Queue {
    pub(super) fn view(&self, cx: &Cx, compact: bool) -> Div {
        let n = self.items.len();
        let start = self.page * PAGE;
        let done = self
            .items
            .iter()
            .filter(|i| matches!(i.state, State::Sent(_)))
            .count();
        let left = self.items.iter().filter(|f| f.pending()).count();
        let waiting = self.items.iter().any(|i| matches!(i.state, State::Ready));
        let total = size_label(self.items.iter().map(|i| i.stamp.size).sum());
        let mut header = row()
            .flex_shrink_0()
            .child(title(tr!("Upload queue", "Очередь")))
            .child(muted(format!("{done} / {n}   ·   {total}")))
            .child(div().flex_1());
        if self.skipped > 0 {
            header = header.child(muted(tr_format!(
                "Skipped {}",
                "Пропущено {}",
                self.skipped
            )));
        }
        if n > PAGE {
            header = header
                .when(start > 0, |r| {
                    r.child(tool(
                        cx,
                        "batch-prev",
                        tr!("Previous page", "Назад"),
                        I::ChevronUp,
                        |s, cx| {
                            if let Some(q) = &mut s.batch {
                                q.page = q.page.saturating_sub(1);
                                cx.notify()
                            }
                        },
                    ))
                })
                .child(muted(format!("{} / {}", self.page + 1, n.div_ceil(PAGE))))
                .when(start + PAGE < n, |r| {
                    r.child(tool(
                        cx,
                        "batch-next",
                        tr!("Next page", "Далее"),
                        I::ArrowDown,
                        |s, cx| {
                            if let Some(q) = &mut s.batch
                                && (q.page + 1) * PAGE < q.items.len()
                            {
                                q.page += 1;
                                cx.notify()
                            }
                        },
                    ))
                });
        }
        let mut list = col()
            .flex_1()
            .rounded(px(7.))
            .bg(rgb(PANEL))
            .id(("batch", self.page))
            .overflow_y_scroll();
        if n == 0 {
            list = list.child(
                col()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .size_full()
                    .child(icon(I::FileUp))
                    .child(title(tr!(
                        "Drop files or a folder here",
                        "Перетащите сюда файлы или папку"
                    )))
                    .child(muted(tr!(
                        "Review up to 100 files before uploading",
                        "Проверьте до 100 файлов перед отправкой"
                    )))
                    .child(
                        row()
                            .child(btn(
                                cx,
                                "batch-files",
                                tr!("Files", "Файлы"),
                                I::FileUp,
                                |s, cx| {
                                    if let Some(q) = &s.batch {
                                        s.pick_with("file", q.plan.clone(), cx)
                                    }
                                },
                            ))
                            .child(btn(
                                cx,
                                "batch-folder",
                                tr!("Folder", "Папка"),
                                I::FolderOpen,
                                |s, cx| {
                                    if let Some(q) = &s.batch {
                                        s.pick_with("send-folder", q.plan.clone(), cx)
                                    }
                                },
                            ))
                            .child(btn(
                                cx,
                                "batch-url",
                                tr!("From URL", "По ссылке"),
                                I::Link2,
                                |s, cx| {
                                    if let Some(q) = s.batch.take() {
                                        s.open_download(q.plan, None, cx)
                                    }
                                },
                            )),
                    ),
            );
        }
        for (i, item) in self.items.iter().enumerate().skip(start).take(PAGE) {
            list = list.child(self.file_row(i, item, compact, cx));
        }
        let mut footer = row()
            .flex_shrink_0()
            .child(btn(
                cx,
                "batch-close",
                if self.active {
                    tr!("Stop", "Стоп")
                } else {
                    tr!("Close", "Закрыть")
                },
                I::X,
                |s, cx| s.close_batch(cx),
            ))
            .child(div().flex_1());
        if done > 0 && !self.has_restricted_link() {
            footer = footer.child(btn(
                cx,
                "batch-copy",
                tr!("Copy links", "Ссылки"),
                I::Copy,
                |s, cx| {
                    if let Some(q) = &s.batch {
                        cx.write_to_clipboard(ClipboardItem::new_string(q.links()));
                        s.message(tr!("Links copied", "Ссылки скопированы"), cx);
                    }
                },
            ));
        }
        if !self.active && left > 0 {
            let label = tr!("Random names", "Случайные имена");
            let active = self.masking();
            let toggle = |s: &mut Shell, cx: &mut Cx| {
                if let Some(q) = &mut s.batch {
                    q.toggle_names();
                    let msg = if q.masking() {
                        tr!(
                            "Random names for pending files only",
                            "Случайные имена для оставшихся файлов"
                        )
                    } else {
                        tr!("Restored the previous names", "Возвращены прежние имена")
                    };
                    s.message(msg, cx)
                }
            };
            if compact {
                footer = footer.child(tool(cx, "random-names", label, I::EyeOff, toggle).when(
                    active,
                    |b| {
                        b.bg(rgb(0x3c271d))
                            .text_color(rgb(ORANGE))
                            .child(icon(I::Check))
                            .w(px(58.))
                    },
                ));
            } else {
                footer = footer.child(chip(cx, "random-names", label, active, toggle));
            }
            if !self
                .plan
                .profiles
                .iter()
                .any(|p| self.items.iter().any(|f| f.pending() && f.compatible(p)))
            {
                footer = footer.child(primary(btn(
                    cx,
                    "batch-setup",
                    tr!("Set up server", "Настроить сервер"),
                    I::Server,
                    |s, cx| {
                        s.close_batch(cx);
                        s.page = Page::Servers;
                    },
                )));
            } else {
                if left > 1 {
                    footer = footer.child(
                        btn(
                            cx,
                            "batch-all",
                            tr!("Set for all", "Для всех"),
                            I::Server,
                            |s, cx| {
                                if let Some(q) = &mut s.batch {
                                    q.cycle(None);
                                    cx.notify();
                                }
                            },
                        )
                        .tooltip(|w, cx| {
                            Tooltip::new(tr!(
                                "Switch server for all remaining files",
                                "Сменить сервер для всех оставшихся файлов"
                            ))
                            .build(w, cx)
                        }),
                    );
                }
                let action = if waiting {
                    tr_format!("Upload {left}", "Отправить {left}")
                } else {
                    tr_format!("Retry {left}", "Повторить {left}")
                };
                footer = footer.child(primary(btn(
                    cx,
                    "batch-send",
                    action,
                    I::CloudUpload,
                    |s, cx| s.start_batch(cx),
                )));
            }
        }
        col()
            .flex_1()
            .gap_2()
            .child(header)
            .child(list)
            .child(footer)
    }

    fn file_row(&self, i: usize, f: &Item, compact: bool, cx: &Cx) -> Div {
        let name = f
            .path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let source = f.download.as_ref().map(|d| d.origin.clone());
        let full = source
            .clone()
            .unwrap_or_else(|| f.path.display().to_string());
        let server = f
            .server
            .and_then(|n| self.plan.profiles.get(n))
            .map(|p| {
                let host = p.host();
                if p.name() == host {
                    host
                } else {
                    format!("{} · {}", host, p.name())
                }
            })
            .unwrap_or_else(|| tr!("Choose server", "Выберите сервер").into());
        let detail = match &f.state {
            State::Sent(url) if url.restricted() => {
                tr!("Private link ready", "Закрытая ссылка готова").into()
            }
            State::Sent(url) => url.best().to_owned(),
            State::Unconfirmed(reason) => {
                tr_format!("Check server · {reason}", "Проверьте сервер · {reason}")
            }
            State::Failed(reason) => reason.clone(),
            State::Sending => tr!("Uploading…", "Отправка…").into(),
            State::Ready => format!(
                "{}{}   ·   {}",
                if f.as_text(&self.plan) {
                    tr!("Text · ", "Текст · ")
                } else {
                    ""
                },
                size_label(f.stamp.size),
                f.outgoing()
                    .map(|n| format!("→ {n}"))
                    .or(source)
                    .unwrap_or_else(|| f.path.parent().unwrap_or(&f.path).display().to_string())
            ),
        };
        let glyph = match &f.state {
            State::Failed(_) | State::Unconfirmed(_) => I::X,
            State::Sent(_) => I::CircleCheck,
            State::Sending => I::Clock,
            State::Ready if f.kind() == "img" => I::Image,
            _ => I::FileUp,
        };
        let failed = matches!(f.state, State::Failed(_) | State::Unconfirmed(_));
        let mut line = row()
            .px_3()
            .py_2()
            .border_b_1()
            .border_color(rgb(LINE))
            .flex_shrink_0()
            .child(icon(glyph).text_color(rgb(if failed {
                0xff9990
            } else if matches!(f.state, State::Sending) {
                ORANGE
            } else {
                MUTED
            })))
            .child(
                col()
                    .flex_1()
                    .child(
                        div()
                            .id(("batch-name", i))
                            .truncate()
                            .child(name)
                            .tooltip(move |w, cx| Tooltip::new(full.clone()).build(w, cx)),
                    )
                    .child(
                        muted(detail.clone())
                            .id(("batch-detail", i))
                            .when(failed, |r| r.text_color(rgb(0xff9990)))
                            .tooltip(move |w, cx| Tooltip::new(detail.clone()).build(w, cx)),
                    ),
            );
        let width = px(if compact { 173. } else { 245. });
        if !self.active && f.pending() {
            line = line
                .child(
                    button(cx, ("batch-server", i), server.clone(), move |s, cx| {
                        if let Some(q) = &mut s.batch {
                            q.cycle(Some(i));
                            cx.notify()
                        }
                    })
                    .max_w(width)
                    .child(icon(I::Server))
                    .child(div().truncate().child(server.clone()))
                    .child(icon(I::RefreshCw))
                    .tooltip(move |w, cx| Tooltip::new(server.clone()).build(w, cx)),
                )
                .child(tool(
                    cx,
                    ("batch-remove", i),
                    tr!("Remove from queue", "Убрать из очереди"),
                    I::X,
                    move |s, cx| {
                        if let Some(q) = &mut s.batch
                            && !q.active
                            && q.items.get(i).is_some_and(Item::pending)
                        {
                            q.items.remove(i);
                            q.page = q.page.min(q.items.len().saturating_sub(1) / PAGE);
                            s.message(tr!("Removed from queue", "Файл убран из очереди"), cx);
                        }
                    },
                ));
        } else {
            line = line.child(muted(server).max_w(width));
        }
        if let State::Sent(link) = &f.state {
            if !self.active {
                let details = link.clone();
                line = line.child(tool(
                    cx,
                    ("batch-formats", i),
                    tr!("Link formats", "Форматы ссылки"),
                    I::Ellipsis,
                    move |s, cx| s.show_link(details.clone(), cx),
                ));
            }
            let link = link.best().to_owned();
            line = line.child(tool(
                cx,
                ("batch-link", i),
                tr!("Copy link", "Копировать ссылку"),
                I::Link2,
                move |s, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(link.clone()));
                    s.message(tr!("Link copied", "Ссылка скопирована"), cx)
                },
            ));
        }
        line
    }
}
impl Shell {
    pub(crate) fn close_batch(&mut self, cx: &mut Cx) {
        if self.batch.as_ref().is_some_and(|q| q.active) {
            return self.stop_batch(cx);
        }
        self.batch = None;
        self.message("", cx)
    }
}
