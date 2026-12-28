use super::*;
use crate::{config::Profile, storage::folder::Plan};
use component::input::{Input, InputState, TextareaState};
use serde_json::json;

pub(crate) enum ProfileFields {
    Json(Entity<TextareaState>),
    Folder(FolderForm),
    Cloud(super::cloud_profile::CloudForm),
    Public(super::public_profile::PublicForm),
    Hosted(super::hosted_profile::HostedForm),
}

impl ProfileFields {
    pub(super) fn new(profile: Profile, w: &mut Window, cx: &mut Cx) -> Self {
        if profile.shared_folder() {
            Self::Folder(FolderForm::new(&profile, w, cx))
        } else if let Some(host) = crate::hosted::PublicHost::of(&profile) {
            Self::Public(super::public_profile::PublicForm::new(
                host, &profile, w, cx,
            ))
        } else if let Some(provider) = crate::hosted::Hosted::of(&profile) {
            Self::Hosted(super::hosted_profile::HostedForm::new(
                provider, profile, w, cx,
            ))
        } else if let Some(service) = crate::cloud::Service::of(&profile) {
            Self::Cloud(super::cloud_profile::CloudForm::new(
                service, profile, w, cx,
            ))
        } else if let Some(kind) = crate::hosted::storage::kind(&profile) {
            Self::Hosted(super::hosted_profile::HostedForm::storage(
                kind, profile, w, cx,
            ))
        } else {
            let json = profile.json();
            Self::Json(cx.new(|cx| TextareaState::new(w, cx).rows(10).default_value(json)))
        }
    }

    pub(crate) fn read(&self, cx: &App) -> anyhow::Result<Profile> {
        match self {
            Self::Json(state) => config::parse_profile(&state.read(cx).value()),
            Self::Folder(form) => form.read(cx).map(|(profile, _)| profile),
            Self::Cloud(form) => form.read(cx),
            Self::Public(form) => form.read(cx),
            Self::Hosted(form) => form.read(cx),
        }
    }
}

pub(crate) struct FolderForm {
    pub(super) chosen: Option<PathBuf>,
    pub(super) fields: [Entity<InputState>; 5],
    protocol: usize,
    append: bool,
    hide_extension: bool,
}

const PROTOCOLS: [&str; 3] = ["file", "https", "http"];

impl FolderForm {
    #[cfg(feature = "visual-tests")]
    pub(crate) fn exercise(&mut self, w: &mut Window, cx: &mut Cx) {
        self.protocol = 1;
        for (field, value) in self.fields.iter().zip([
            "Archive",
            r"\\files.example.org\screenshots",
            "shots/%y/%mo",
            "cdn.example.org/public",
            "443",
        ]) {
            field.update(cx, |f, cx| f.set_value(value, w, cx));
        }
        let (_, plan) = self.read(cx).unwrap();
        assert!(
            plan.link
                .as_str()
                .starts_with("https://cdn.example.org/public/shots/")
        );
        assert!(
            plan.target
                .starts_with(r"\\files.example.org\screenshots\shots")
        );
    }
    fn new(profile: &Profile, w: &mut Window, cx: &mut Cx) -> Self {
        let home = profile.field("HttpHomePath");
        let port = profile.0["Port"].as_u64().unwrap_or(80).to_string();
        let fields = [
            (profile.field("Name"), tr!("Archive", "Архив")),
            (profile.field("LocalhostRoot"), r"\\server\share"),
            (profile.field("SubFolderPath"), "screens/%y/%mo"),
            (
                home.strip_prefix('@').unwrap_or(home),
                "cdn.example.org/images",
            ),
            (&port, "80"),
        ]
        .map(|(value, hint)| {
            let field = cx.new(|cx| {
                InputState::new(w, cx)
                    .default_value(value.to_owned())
                    .placeholder(hint)
            });
            cx.subscribe(
                &field,
                |s, field, event: &component::input::InputEvent, cx| {
                    if matches!(event, component::input::InputEvent::Change)
                        && let Some((_, ProfileFields::Folder(form))) = &s.draft
                        && form.fields.contains(&field)
                    {
                        cx.notify()
                    }
                },
            )
            .detach();
            field
        });
        Self {
            fields,
            chosen: None,
            protocol: PROTOCOLS
                .iter()
                .position(|v| v.eq_ignore_ascii_case(profile.field("RemoteProtocol")))
                .unwrap_or_default(),
            append: !home.starts_with('@')
                && profile.0["HttpHomePathAutoAddSubFolderPath"] != false,
            hide_extension: profile.0["HttpHomePathNoExtension"] == true,
        }
    }
    fn read(&self, cx: &App) -> anyhow::Result<(Profile, Plan)> {
        let value = |i: usize| self.fields[i].read(cx).value().trim().to_owned();
        let port = value(4)
            .parse::<u16>()
            .ok()
            .filter(|n| *n > 0)
            .ok_or_else(|| {
                anyhow::anyhow!(tr!("Use a port from 1 to 65535", "Порт от 1 до 65535"))
            })?;
        let p = Profile(
            json!({"Name":value(0),"LocalhostRoot":value(1),"SubFolderPath":value(2),
            "HttpHomePath":value(3),"RemoteProtocol":PROTOCOLS[self.protocol],"Port":port,
            "HttpHomePathAutoAddSubFolderPath":self.append,"HttpHomePathNoExtension":self.hide_extension}),
        );
        let sample = Plan::new(&p, "sample.png", &chrono::Local::now())?;
        Ok((p, sample))
    }

    pub(super) fn panel(&self, cx: &Cx) -> Div {
        let edit = |id: &'static str, label: &'static str, selected: bool, f: fn(&mut Self)| {
            chip(cx, id, label, selected, move |s, cx| {
                if let Some((_, ProfileFields::Folder(form))) = &mut s.draft {
                    f(form);
                    cx.notify()
                }
            })
        };
        let field = |i: usize, label: &'static str| {
            col()
                .gap_1()
                .child(muted(label))
                .child(Input::new(&self.fields[i]).aria_label(label))
        };
        let picker = tool(
            cx,
            "choose-root",
            tr!("Browse folders", "Выбрать папку"),
            I::FolderOpen,
            |s, cx| s.select_shared_folder(cx),
        );
        let header = row()
            .flex_wrap()
            .child(title(tr!("Shared folder", "Общая папка")))
            .child(div().flex_1())
            .child(btn(
                cx,
                "export-folder",
                tr!("Export", "Экспорт"),
                I::Download,
                |s, cx| s.export_profile(cx),
            ))
            .child(btn(
                cx,
                "cancel-folder",
                tr!("Cancel", "Отмена"),
                I::X,
                |s, cx| {
                    s.draft = None;
                    s.message("", cx)
                },
            ))
            .child(primary(btn(
                cx,
                "save-folder",
                tr!("Save", "Сохранить"),
                I::Check,
                |s, cx| s.commit_profile(cx),
            )));
        let mode = row()
            .flex_wrap()
            .gap_1()
            .child(muted(tr!("Link", "Ссылка")))
            .child(edit("folder-local", "file://", self.protocol == 0, |f| {
                f.protocol = 0
            }))
            .child(edit("folder-https", "HTTPS", self.protocol == 1, |f| {
                f.protocol = 1
            }))
            .child(edit("folder-http", "HTTP", self.protocol == 2, |f| {
                f.protocol = 2
            }))
            .child(edit(
                "folder-sub",
                tr!("Include subfolder", "С подпапкой"),
                self.append,
                |f| f.append = !f.append,
            ))
            .child(edit(
                "folder-extension",
                tr!("Hide extension", "Без расширения"),
                self.hide_extension,
                |f| f.hide_extension = !f.hide_extension,
            ));
        let preview = match self.read(cx) {
            Ok((_, plan)) => {
                let mut lines = col().gap_1();
                for (id, symbol, value) in [
                    (
                        "folder-example",
                        I::FolderOpen,
                        plan.target.to_string_lossy().to_string(),
                    ),
                    ("folder-link", I::Link2, plan.link.to_string()),
                ] {
                    lines = lines.child(
                        row().child(icon(symbol)).child(
                            div()
                                .flex_1()
                                .truncate()
                                .child(value.clone())
                                .id(id)
                                .tooltip(move |w, cx| Tooltip::new(value.clone()).build(w, cx)),
                        ),
                    )
                }
                lines
            }
            Err(_) if self.fields[1].read(cx).value().is_empty() => muted(tr!(
                "Choose an existing folder to preview a sample path.",
                "Выберите существующую папку для просмотра пути."
            )),
            Err(e) => muted(e.to_string()).text_color(rgb(ORANGE)),
        };
        let label = if self.protocol == 0 {
            tr!("Link root · optional", "Путь ссылки · необязательно")
        } else {
            tr!("Public host and path", "Домен и путь")
        };
        let location = row()
            .items_end()
            .child(field(0, tr!("Name", "Название")).w(relative(0.3)))
            .child(field(1, tr!("Destination folder", "Папка назначения")).flex_1())
            .child(picker);
        let mapping = row()
            .items_end()
            .child(field(2, tr!("Subfolder", "Подпапка")).w(relative(0.3)))
            .child(field(3, label).flex_1())
            .when(self.protocol != 0, |b| {
                b.child(field(4, tr!("Port", "Порт")).w(px(76.)))
            });
        let note = if self.protocol == 0 || self.fields[3].read(cx).value().trim().is_empty() {
            tr!(
                "Save to allow copies. File links reveal the folder path.",
                "Сохраните для записи. Ссылка file:// раскрывает путь к папке."
            )
        } else {
            tr!(
                "Save to allow copies. The web server must serve this folder.",
                "Сохраните для записи. Веб-сервер должен отдавать файлы из этой папки."
            )
        };
        let fields = col()
            .gap_2()
            .flex_shrink_0()
            .child(location)
            .child(mapping)
            .child(mode)
            .child(
                col()
                    .p_3()
                    .gap_1()
                    .bg(rgb(PANEL))
                    .rounded_md()
                    .child(preview),
            )
            .child(div().text_size(px(13.)).text_color(rgb(MUTED)).child(note));
        col().flex_1().gap_3().child(header).child(
            col()
                .flex_1()
                .id("folder-profile")
                .overflow_y_scroll()
                .child(fields),
        )
    }
}
impl Shell {
    fn select_shared_folder(&mut self, cx: &mut Cx) {
        let Some((_, ProfileFields::Folder(form))) = &self.draft else {
            return;
        };
        let field = form.fields[1].clone();
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(tr!("Select folder", "Выбрать папку").into()),
        });
        cx.spawn(async move |weak, cx| {
            if let Ok(Ok(Some(mut paths))) = picker.await
                && let Some(path) = paths.pop()
            {
                let _ = weak.update(cx, |s, cx| {
                    if let Some((_, ProfileFields::Folder(form))) = &mut s.draft
                        && form.fields[1] == field
                    {
                        form.chosen = Some(path);
                        cx.notify();
                    }
                });
            }
        })
        .detach()
    }
}
