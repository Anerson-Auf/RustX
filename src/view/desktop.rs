use super::*;
use crate::frames::{self, Change, Info, Target};
use std::sync::Mutex;

pub struct WindowPanel {
    items: Vec<(Target, String)>,
    detail: Option<Info>,
    work: bool,
    close: bool,
    count: usize,
}
enum Op {
    Refresh,
    Pick,
    Inspect(Target),
    Change(Target, Change),
    Reset,
}
fn session(session: &Mutex<frames::Session>) -> std::sync::MutexGuard<'_, frames::Session> {
    session
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
impl Shell {
    pub(crate) fn desktop_action(&mut self, job: &str, plan: &Config, cx: &mut Cx) {
        if matches!(job, "ActiveWindowBorderless" | "ActiveWindowTopMost") {
            let id = match Target::active() {
                Ok(id) => id,
                Err(e) => return self.fail(e, cx),
            };
            let op = if job == "ActiveWindowBorderless" {
                Change::Frame(plan.work_area)
            } else {
                Change::Top
            };
            let state = self.frames.clone();
            self.run(
                tr!("Changing window…", "Меняю окно…"),
                cx,
                move || {
                    let mut state = session(&state);
                    anyhow::ensure!(
                        Target::active()? == id,
                        tr!("Focus changed", "Активное окно изменилось")
                    );
                    state.change(id, op)?;
                    Ok((state.inspect(id)?, state.count()))
                },
                |s, (info, count), cx| {
                    if let Some(panel) = &mut s.window_panel {
                        panel.detail = Some(info);
                        panel.count = count;
                    }
                    s.message(tr!("Window updated", "Окно изменено"), cx)
                },
            );
            return;
        }
        let initial = Target::active().ok();
        self.window_panel = Some(WindowPanel {
            items: vec![],
            detail: None,
            work: plan.work_area,
            close: plan.close_after_frame,
            count: 0,
        });
        if !cfg!(feature = "visual-tests") {
            native::show(self.window);
        }
        self.window_op(initial.map_or(Op::Refresh, Op::Inspect), cx);
    }
    pub(super) fn leave_windows(&mut self, cx: &mut Cx) {
        if !self.busy {
            self.window_panel = None;
            self.message("", cx)
        }
    }
    fn window_op(&mut self, op: Op, cx: &mut Cx) {
        let Some(panel) = &self.window_panel else {
            return;
        };
        if self.busy || cfg!(feature = "visual-tests") {
            return;
        }
        let current = panel.detail.as_ref().map(|d| d.id);
        let state = self.frames.clone();
        let own = self.window;
        let picking = matches!(op, Op::Pick);
        let close = panel.close && matches!(op, Op::Change(_, Change::Frame(_)));
        let msg = if picking {
            tr!(
                "Point at a window · 3 seconds",
                "Наведите указатель на окно · 3 с"
            )
        } else {
            tr!("Reading windows…", "Читаю сведения об окнах…")
        };
        if picking {
            native::hide(own);
        }
        self.run(
            msg,
            cx,
            move || {
                let target = match op {
                    Op::Pick => {
                        std::thread::sleep(Duration::from_secs(3));
                        let target = Target::under_pointer();
                        native::show(own);
                        Some(target?)
                    }
                    Op::Change(id, change) => {
                        session(&state).change(id, change)?;
                        Some(id)
                    }
                    Op::Inspect(id) => Some(id),
                    Op::Reset => {
                        session(&state).restore_all()?;
                        current
                    }
                    Op::Refresh => current,
                };
                let mut items = frames::list(own);
                let mut state = session(&state);
                let mut detail = target.and_then(|id| state.inspect(id).ok());
                if let Some(info) = &detail
                    && !items.iter().any(|(id, _)| id == &info.id)
                {
                    items.insert(0, (info.id, info.title.clone()));
                }
                if detail.is_none() && target.is_none() {
                    detail = items.iter().find_map(|(id, _)| state.inspect(*id).ok());
                }
                let missing = target.is_some() && detail.is_none();
                Ok((items, detail, state.count(), missing))
            },
            move |s, (items, info, count, missing), cx| {
                if let Some(p) = &mut s.window_panel {
                    p.items = items;
                    p.detail = info;
                    p.count = count;
                }
                if missing {
                    return s.fail(
                        tr!(
                            "Window unavailable · choose another",
                            "Окно недоступно · выберите другое"
                        ),
                        cx,
                    );
                }
                if close {
                    s.leave_windows(cx);
                }
                s.message("", cx)
            },
        );
    }
}
impl WindowPanel {
    pub(super) fn header(&self, cx: &Cx) -> Div {
        row()
            .px_3()
            .py_2()
            .gap_1()
            .child(tool(
                cx,
                "windows-back",
                tr!("Back · Esc", "Назад · Esc"),
                I::Undo2,
                |s, cx| s.leave_windows(cx),
            ))
            .child(title(tr!("Windows", "Окна")))
            .child(muted(format!("· {}", self.items.len())))
            .child(div().flex_1())
            .child(btn(
                cx,
                "pick-window",
                tr!("Pick in 3 s", "Выбрать через 3 с"),
                I::MousePointer2,
                |s, cx| s.window_op(Op::Pick, cx),
            ))
            .child(tool(
                cx,
                "refresh-windows",
                tr!("Refresh list", "Обновить список"),
                I::RefreshCw,
                |s, cx| s.window_op(Op::Refresh, cx),
            ))
    }
    pub(super) fn body(&self, cx: &Cx, compact: bool) -> Div {
        let mut list = col().flex_1().gap_1().id("window-list").overflow_y_scroll();
        for (i, (id, name)) in self.items.iter().enumerate() {
            let id = *id;
            let name = name.clone();
            let selected = self.detail.as_ref().is_some_and(|d| d.id == id);
            list = list.child(
                button(cx, ("inspect", i), name.clone(), move |s, cx| {
                    s.window_op(Op::Inspect(id), cx)
                })
                .justify_start()
                .w_full()
                .child(icon(if selected { I::Check } else { I::AppWindow }))
                .child(div().flex_1().truncate().child(name.clone()))
                .when(selected, |b| b.bg(rgb(0x39271d)).text_color(rgb(0xffaf70)))
                .tooltip(move |w, cx| Tooltip::new(name.clone()).build(w, cx)),
            );
        }
        if self.items.is_empty() {
            list = list.child(muted(tr!("No windows found", "Нет доступных окон")));
        }
        let mut panel = col().gap_2();
        if let Some(info) = &self.detail {
            let id = info.id;
            let work = self.work;
            let r = info.rect;
            let c = info.client;
            let data = [
                (
                    tr!("Process", "Процесс"),
                    format!("{} · {}", info.process, id.pid),
                ),
                (tr!("Window class", "Класс окна"), info.class.clone()),
                ("HWND", format!("{:#X}", id.handle)),
                (
                    tr!("Window", "Окно"),
                    format!("{} × {}   ({}, {})", r.w, r.h, r.x, r.y),
                ),
                (
                    tr!("Client", "Содержимое"),
                    format!("{} × {}   ({}, {})", c.w, c.h, c.x, c.y),
                ),
                ("DPI", format!("{} · {}%", info.dpi, info.dpi * 100 / 96)),
            ];
            panel = panel.child(
                row()
                    .child(div().flex_1().truncate().child(title(info.title.clone())))
                    .child(tool(
                        cx,
                        "copy-details",
                        tr!("Copy window details", "Копировать сведения об окне"),
                        I::Copy,
                        |s, cx| {
                            if let Some(d) = s.window_panel.as_ref().and_then(|p| p.detail.as_ref())
                            {
                                cx.write_to_clipboard(ClipboardItem::new_string(d.report()));
                                s.message(
                                    tr!("Window details copied", "Данные окна скопированы"),
                                    cx,
                                )
                            }
                        },
                    )),
            );
            let mut table = col().gap_1().rounded_md().p_2().bg(rgb(PANEL));
            for (name, value) in data {
                table = table.child(
                    row()
                        .child(muted(name).w(px(if compact { 93. } else { 115. })))
                        .child(div().flex_1().truncate().text_size(px(13.)).child(value)),
                );
            }
            panel = panel
                .child(table)
                .child(
                    row()
                        .gap_1()
                        .flex_wrap()
                        .child(chip(
                            cx,
                            "window-frame",
                            tr!("Borderless", "Без рамки"),
                            info.borderless,
                            move |s, cx| s.window_op(Op::Change(id, Change::Frame(work)), cx),
                        ))
                        .child(chip(
                            cx,
                            "window-top",
                            tr!("Always on top", "Поверх окон"),
                            info.top,
                            move |s, cx| s.window_op(Op::Change(id, Change::Top), cx),
                        )),
                )
                .child(
                    row()
                        .gap_1()
                        .flex_wrap()
                        .child(btn(
                            cx,
                            "capture-target",
                            tr!("Capture", "Снимок"),
                            I::Camera,
                            move |s, cx| {
                                if s.busy {
                                    return;
                                }
                                if let Some(info) = s.window_panel.take().and_then(|p| p.detail) {
                                    s.source_plan = None;
                                    s.capture_source(info.id.source(info.title), cx);
                                }
                            },
                        ))
                        .child(btn(
                            cx,
                            "restore-window",
                            tr!("Restore", "Вернуть"),
                            I::RotateCcw,
                            move |s, cx| s.window_op(Op::Change(id, Change::Restore), cx),
                        )),
                );
        } else {
            panel = panel.child(muted(tr!(
                "Choose an open window",
                "Выберите открытое окно"
            )));
        }
        let mut bottom = row()
            .gap_1()
            .flex_wrap()
            .child(chip(
                cx,
                "window-work",
                tr!("Keep taskbar", "Оставить панель задач"),
                self.work,
                |s, cx| {
                    if let Some(p) = &mut s.window_panel {
                        p.work = !p.work;
                        s.config.work_area = p.work;
                        s.save(cx);
                    }
                },
            ))
            .child(chip(
                cx,
                "window-close",
                tr!("Close after change", "Закрыть после смены"),
                self.close,
                |s, cx| {
                    if let Some(p) = &mut s.window_panel {
                        p.close = !p.close;
                        s.config.close_after_frame = p.close;
                        s.save(cx);
                    }
                },
            ));
        if self.count > 0 {
            bottom = bottom.child(div().flex_1()).child(btn(
                cx,
                "restore-windows",
                tr_format!("Restore all · {}", "Вернуть все · {}", self.count),
                I::RotateCcw,
                |s, cx| s.window_op(Op::Reset, cx),
            ));
        }
        col()
            .flex_1()
            .gap_2()
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .gap_3()
                    .child(
                        col()
                            .w(relative(if compact { 0.36 } else { 0.39 }))
                            .child(list),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .id("window-detail")
                            .overflow_y_scroll()
                            .child(panel),
                    ),
            )
            .child(bottom)
    }
    #[cfg(feature = "visual-tests")]
    pub(crate) fn demo() -> Self {
        let info = frames::sample();
        Self {
            items: vec![
                (info.id, info.title.clone()),
                (
                    Target {
                        handle: 0x101f1,
                        ..info.id
                    },
                    "Image viewer · long document title ".repeat(8),
                ),
            ],
            detail: Some(info),
            work: true,
            close: false,
            count: 1,
        }
    }
}
