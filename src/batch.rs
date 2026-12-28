use crate::{
    Cx, Page, Shell,
    config::{Config, Profile},
    native, upload,
};
use anyhow::{Context, Result, ensure};
use gpui_kit::ClipboardItem;
use std::{
    collections::HashSet,
    fs::{self, Metadata, OpenOptions},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Component, Path, PathBuf, Prefix},
    sync::Arc,
};

const LIMIT: usize = 100;
const SCAN_LIMIT: usize = 2048;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetDriveTypeW(root: *const u16) -> u32;
}

pub(crate) fn local(path: &Path) -> bool {
    let mut parts = path.components();
    let Some(Component::Prefix(prefix)) = parts.next() else {
        return false;
    };
    let Prefix::Disk(letter) = prefix.kind() else {
        return false;
    };
    if parts.next() != Some(Component::RootDir)
        || !parts.all(|p| matches!(p,Component::Normal(s) if !s.to_string_lossy().contains(':')))
    {
        return false;
    }
    let root = [letter as u16, 58, 92, 0];
    matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3 | 5 | 6)
}

pub(crate) fn accessible(path: &Path) -> Result<Metadata> {
    // Check each component before traversing it, including a junction above the selection.
    let mut current = PathBuf::new();
    let mut last = None;
    for part in path.components() {
        current.push(part);
        if matches!(part, Component::Normal(_)) {
            let meta = current.symlink_metadata()?;
            ensure!(
                meta.file_attributes() & (0x400 | 0x1000) == 0,
                tr!(
                    "Skip links and offline files",
                    "Ссылки и файлы вне сети не поддерживаются"
                )
            );
            last = Some(meta);
        }
    }
    last.context(tr!(
        "Select a folder inside the drive",
        "Выберите папку на диске"
    ))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    pub size: u64,
    modified: u64,
    created: u64,
}
impl Stamp {
    pub(crate) fn from(meta: &Metadata) -> Self {
        Self {
            size: meta.len(),
            modified: meta.last_write_time(),
            created: meta.creation_time(),
        }
    }
}
pub enum State {
    Ready,
    Sending,
    Sent(Arc<crate::links::Link>),
    Unconfirmed(String),
    Failed(String),
}
impl State {
    fn from_error(error: anyhow::Error) -> Self {
        if error.is::<upload::MissingLink>() {
            Self::Unconfirmed(error.to_string())
        } else {
            Self::Failed(error.to_string())
        }
    }
}
pub struct Item {
    kind: &'static str,
    pub text_server: Option<usize>,
    pub remote: Option<String>,
    masked: Option<String>,
    pub download: Option<crate::download::Download>,
    pub path: PathBuf,
    pub stamp: Stamp,
    pub server: Option<usize>,
    pub state: State,
}
impl Item {
    pub fn pending(&self) -> bool {
        matches!(self.state, State::Ready | State::Failed(_))
    }
    pub fn new(
        path: PathBuf,
        stamp: Stamp,
        download: Option<crate::download::Download>,
        cfg: &Config,
        files: &crate::file_rules::Rules,
        routes: Option<[Option<usize>; 3]>,
        server: Option<usize>,
    ) -> Self {
        let [image, file, text] = routes.unwrap_or([cfg.image, cfg.file, cfg.text]);
        let kind = files.kind(&path);
        let route = match kind {
            "img" if routes.is_some() || cfg.strict_routes[0] => image,
            "text" if routes.is_some() || cfg.strict_routes[2] => text,
            "img" => image.or(file),
            "text" => text.or(file),
            _ => file,
        };
        let mut item = Self {
            kind,
            remote: files.remote(&path),
            masked: None,
            path,
            stamp,
            download,
            state: State::Ready,
            server: None,
            text_server: text.filter(|_| text != file && server.is_none()),
        };
        item.server = server
            .or(route)
            .filter(|&i| cfg.profiles.get(i).is_some_and(|p| item.compatible(p)));
        item
    }
    pub fn kind(&self) -> &'static str {
        self.kind
    }
    pub fn outgoing(&self) -> Option<&str> {
        self.masked.as_deref().or(self.remote.as_deref())
    }
    pub fn compatible(&self, profile: &Profile) -> bool {
        if crate::cloud::Service::of(profile) == Some(crate::cloud::Service::YouTube) {
            return crate::cloud::youtube::supports(&self.path);
        }
        profile.supports(self.kind()) || profile.supports("file")
    }
    pub fn as_text(&self, plan: &Config) -> bool {
        self.kind() == "text"
            && self
                .server
                .and_then(|n| plan.profiles.get(n))
                .is_some_and(|p| {
                    p.supports("text") && (!p.supports("file") || self.server == self.text_server)
                })
    }
}
pub fn picture(path: &Path) -> bool {
    path.extension().and_then(|s| s.to_str()).is_some_and(|s| {
        matches!(
            s.to_ascii_lowercase().as_str(),
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "avif" | "tif" | "tiff"
        )
    })
}
pub(crate) fn private(path: &Path, meta: &Metadata) -> bool {
    meta.file_attributes() & 6 != 0
        || path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .starts_with('.')
        || matches!(
            path.extension()
                .unwrap_or_default()
                .to_string_lossy()
                .to_ascii_lowercase()
                .as_str(),
            "sxcu" | "sxb" | "dpapi" | "pem" | "key" | "pfx" | "lnk"
        )
        || path
            .file_name()
            .unwrap_or_default()
            .eq_ignore_ascii_case("UploadersConfig.json")
}
pub struct Queue {
    pub plan: Arc<Config>,
    pub items: Vec<Item>,
    pub skipped: usize,
    pub stopping: bool,
    pub active: bool,
    pub page: usize,
}
impl Queue {
    pub fn new(plan: Arc<Config>) -> Self {
        Self {
            plan,
            items: Vec::new(),
            skipped: 0,
            stopping: false,
            active: false,
            page: 0,
        }
    }
    pub fn downloaded(plan: Arc<Config>, files: Vec<crate::download::Download>) -> Result<Self> {
        let mut q = Self::new(plan);
        for file in files {
            let path = file.file.to_path_buf();
            ensure!(
                local(&path),
                tr!(
                    "Choose a local Windows temp folder",
                    "Нужна локальная временная папка Windows"
                )
            );
            let meta = accessible(&path)?;
            q.push_file(path, &meta, Some(file));
        }
        Ok(q)
    }
    fn push_file(
        &mut self,
        path: PathBuf,
        meta: &Metadata,
        download: Option<crate::download::Download>,
    ) {
        self.items.push(Item::new(
            path,
            Stamp::from(meta),
            download,
            &self.plan,
            &self.plan.files,
            None,
            None,
        ))
    }
    fn scan(plan: Arc<Config>, paths: Vec<PathBuf>) -> Result<Self> {
        let mut queue = Self::new(plan);
        let mut seen = HashSet::new();
        let mut stack = paths.into_iter().map(|p| (p, true)).collect::<Vec<_>>();
        let mut visited = stack.len();
        let too_many = tr!(
            "Select a smaller folder · 100 files maximum",
            "Выберите папку поменьше · до 100 файлов"
        );
        ensure!(visited <= LIMIT, too_many);
        while let Some((path, explicit)) = stack.pop() {
            if !seen.insert(path.clone()) {
                continue;
            }
            if (explicit && !local(&path)) || path.as_os_str().len() > 4096 {
                queue.skipped += 1;
                continue;
            }
            let Ok(meta) = accessible(&path) else {
                queue.skipped += 1;
                continue;
            };
            if !explicit && private(&path, &meta) {
                queue.skipped += 1;
                continue;
            }
            if meta.is_dir() {
                let Ok(entries) = fs::read_dir(&path) else {
                    queue.skipped += 1;
                    continue;
                };
                for entry in entries {
                    visited += 1;
                    ensure!(visited <= SCAN_LIMIT, too_many);
                    match entry {
                        Ok(e) => stack.push((e.path(), false)),
                        Err(_) => queue.skipped += 1,
                    }
                }
            } else if meta.is_file() {
                ensure!(queue.items.len() < LIMIT, too_many);
                queue.push_file(path, &meta, None);
            } else {
                queue.skipped += 1
            }
        }
        ensure!(
            !queue.items.is_empty(),
            tr!(
                "No readable local files. Select files on this device",
                "Нет доступных файлов. Выберите локальные файлы"
            )
        );
        queue.items.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(queue)
    }
    pub fn has_restricted_link(&self) -> bool {
        self.items
            .iter()
            .any(|item| matches!(&item.state, State::Sent(link) if link.restricted()))
    }
    pub fn links(&self) -> String {
        self.items
            .iter()
            .filter_map(|i| {
                if let State::Sent(url) = &i.state
                    && !url.restricted()
                {
                    Some(url.best())
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
            .join("\r\n")
    }
    pub fn cycle(&mut self, index: Option<usize>) {
        if self.active {
            return;
        }
        let Some(first) = index.or_else(|| self.items.iter().position(Item::pending)) else {
            return;
        };
        let Some(item) = self.items.get(first).filter(|i| i.pending()) else {
            return;
        };
        let profiles = &self.plan.profiles;
        let start = item.server.map_or(0, |i| i + 1).min(profiles.len());
        let next = (start..profiles.len()).chain(0..start).find(|&n| {
            self.items
                .iter()
                .enumerate()
                .filter(|(i, f)| f.pending() && index.is_none_or(|j| j == *i))
                .all(|(_, f)| f.compatible(&profiles[n]))
        });
        if let Some(server) = next {
            for (i, f) in self.items.iter_mut().enumerate() {
                if f.pending() && index.is_none_or(|j| j == i) {
                    f.server = Some(server);
                }
            }
        }
    }
    pub fn masking(&self) -> bool {
        self.items.iter().any(|i| i.pending() && i.masked.is_some())
    }
    pub fn toggle_names(&mut self) {
        if self.active {
            return;
        }
        let mask = !self.masking();
        let random = crate::file_rules::Rules {
            rename: Some(true),
            pattern: Some("%ra{16}".into()),
            ..Default::default()
        };
        for item in self.items.iter_mut().filter(|i| i.pending()) {
            item.masked = if mask {
                random.remote(&item.path)
            } else {
                None
            };
        }
    }
    fn validate(&self, current: &Config) -> Result<()> {
        let mut names = HashSet::new();
        for item in &self.items {
            let profile = item.server.and_then(|i| self.plan.profiles.get(i));
            if item.pending() {
                ensure!(
                    profile.is_some_and(|p| item.compatible(p)
                        && current.profiles.iter().any(|q| Arc::ptr_eq(q, p))),
                    tr!(
                        "Choose a server for each file",
                        "Выберите сервер для каждого файла"
                    )
                );
            }
            let name = item
                .outgoing()
                .map(std::borrow::Cow::Borrowed)
                .unwrap_or_else(|| item.path.file_name().unwrap_or_default().to_string_lossy())
                .to_lowercase();
            ensure!(
                names.insert((item.server, name)),
                tr!(
                    "Duplicate filename. Choose Random names or remove one file",
                    "Имена совпадают. Включите «Случайные имена» или уберите один файл"
                )
            );
        }
        Ok(())
    }
    fn start(&mut self) {
        for f in &mut self.items {
            if f.pending() {
                f.state = State::Ready
            }
        }
        self.active = true;
        self.stopping = false;
    }
    fn advance(&mut self) -> Option<usize> {
        if self.stopping {
            return None;
        }
        let i = self
            .items
            .iter()
            .position(|f| matches!(f.state, State::Ready))?;
        self.items[i].state = State::Sending;
        Some(i)
    }
}

pub(crate) fn send(
    path: &Path,
    stamp: Stamp,
    as_text: bool,
    remote: Option<&str>,
    profile: &Profile,
    session: upload::Session,
) -> Result<upload::Uploaded> {
    let changed = tr!(
        "File changed. Select it again",
        "Файл изменился. Выберите заново"
    );
    ensure!(
        local(path) && Stamp::from(&accessible(path)?) == stamp,
        changed
    );
    // Keep an open read handle without FILE_SHARE_WRITE or FILE_SHARE_DELETE during transfer.
    let guard = OpenOptions::new().read(true).share_mode(1).open(path)?;
    ensure!(Stamp::from(&guard.metadata()?) == stamp, changed);
    if as_text {
        ensure!(
            stamp.size <= 8 << 20,
            tr!("Text exceeds 8 MB", "Текст больше 8 МБ")
        );
        let body = std::io::read_to_string(&guard).context(tr!(
            "Choose a file server for non-UTF-8 text",
            "Для текста не в UTF-8 выберите файловый сервер"
        ))?;
        return session.send(profile, upload::Source::Text(&body, remote));
    }
    session.send(profile, upload::Source::File(path, remote))
}

pub const PAGE: usize = 8;
impl Shell {
    pub fn review_files(&mut self, paths: Vec<PathBuf>, plan: Arc<Config>, cx: &mut Cx) {
        if self.busy || self.batch.as_ref().is_some_and(|b| !b.items.is_empty()) {
            return;
        }
        native::show(self.window);
        self.clear_review(cx);
        self.pin_menu = None;
        self.sources = None;
        self.page = Page::Capture;
        self.run(
            tr!("Checking files…", "Проверяю файлы…"),
            cx,
            move || Queue::scan(plan, paths),
            |s, queue, cx| {
                s.page = Page::Capture;
                s.batch = Some(queue);
                s.message(
                    tr!(
                        "Check files and servers before sending",
                        "Проверьте файлы и серверы перед отправкой"
                    ),
                    cx,
                );
            },
        );
    }
    pub fn stop_batch(&mut self, cx: &mut Cx) {
        if let Some(q) = &mut self.batch
            && q.active
        {
            q.stopping = true;
            self.prompt = None;
            self.message(
                tr!(
                    "Stopping after the current file…",
                    "Остановка после текущего файла…"
                ),
                cx,
            );
        } else {
            self.message(tr!("No active file queue", "Нет активной очереди"), cx);
        }
    }
    pub fn start_batch(&mut self, cx: &mut Cx) {
        let Some(q) = &mut self.batch else { return };
        if self.busy || q.active || !q.items.iter().any(Item::pending) {
            return;
        }
        if let Err(e) = q.validate(&self.config) {
            return self.fail(e, cx);
        }
        q.start();
        self.next_file(cx);
    }
    pub(crate) fn next_file(&mut self, cx: &mut Cx) {
        let Some(q) = &mut self.batch else { return };
        let count = q.items.len();
        let Some(i) = q.advance() else {
            q.active = false;
            let sent = q
                .items
                .iter()
                .filter(|f| matches!(f.state, State::Sent(_)))
                .count();
            if sent < count {
                q.page = q
                    .items
                    .iter()
                    .position(|f| !matches!(f.state, State::Sent(_)))
                    .unwrap_or_default()
                    / PAGE;
                if q.items
                    .iter()
                    .any(|f| matches!(f.state, State::Unconfirmed(_)))
                {
                    return self.fail(
                        tr!(
                            "Missing link · check the server before resending",
                            "Нет ссылки · проверьте сервер перед повторной отправкой"
                        ),
                        cx,
                    );
                }
                return self.fail(
                    tr_format!(
                        "Uploaded {sent} of {count} · check remaining files",
                        "Отправлено {sent} из {count} · проверьте оставшиеся файлы"
                    ),
                    cx,
                );
            }
            let plan = q.plan.clone();
            let single = match &q.items[0].state {
                State::Sent(link) if count == 1 => Some(link.clone()),
                _ => None,
            };
            let issue = q
                .items
                .iter()
                .any(|f| matches!(&f.state,State::Sent(l) if l.issue));
            if q.has_restricted_link() {
                self.message(
                    tr!(
                        "Copy private links individually",
                        "Копируйте закрытые ссылки по отдельности"
                    ),
                    cx,
                )
            } else if plan.copy_url {
                let mut text = String::new();
                for item in &q.items {
                    if let State::Sent(link) = &item.state {
                        if !text.is_empty() {
                            text.push_str("\r\n")
                        }
                        text.push_str(&link.clipboard(&plan.after))
                    }
                }
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                self.message(
                    tr_format!(
                        "Uploaded {sent} · links copied",
                        "Отправлено {sent} · ссылки скопированы"
                    ),
                    cx,
                )
            } else {
                self.message(tr_format!("Uploaded {sent}", "Отправлено {sent}"), cx)
            }
            if let Some(link) = single {
                self.link_actions(link, &plan, cx)
            } else if issue {
                self.message(
                    tr!(
                        "Uploaded · some links could not be shortened",
                        "Загружено · часть ссылок не удалось сократить"
                    ),
                    cx,
                )
            }
            return;
        };
        q.page = i / PAGE;
        let f = &q.items[i];
        let stamp = f.stamp;
        let remote = f.outgoing().map(str::to_owned);
        let as_text = f.as_text(&q.plan);
        let path = f.path.clone();
        let profile = q.plan.profiles[f.server.unwrap()].clone();
        let mut task = crate::links::Pending::new(q.plan.clone(), Some(path.clone()));
        task.queue = Some(i);
        let session = self.upload_session(&profile, cx);
        self.run(
            &tr_format!("Uploading {} of {count}", "Отправка {} из {count}", i + 1),
            cx,
            move || {
                Ok(send(
                    &path,
                    stamp,
                    as_text,
                    remote.as_deref(),
                    &profile,
                    session,
                ))
            },
            move |s, result, cx| {
                let Some(q) = &mut s.batch else { return };
                let item = &mut q.items[i];
                match result {
                    Ok(uploaded) => return s.uploaded(uploaded, task, cx),
                    Err(e) => item.state = State::from_error(e),
                }
                s.next_file(cx)
            },
        );
    }
}

#[cfg(feature = "visual-tests")]
impl Queue {
    pub fn preview(mut plan: Arc<Config>, result: bool, narrow: bool) -> Self {
        if !narrow {
            Arc::make_mut(&mut plan).profiles[0] =
                Profile(serde_json::json!({"RequestURL":"https://img.example.org"})).into();
            Arc::make_mut(&mut plan).profiles[2] =
                Profile(serde_json::json!({"RequestURL":"https://files.example.org"})).into();
        }
        let mut q = Self::new(plan);
        for i in 0..if result {
            4
        } else if narrow {
            10
        } else {
            5
        } {
            let path = match i {
                0 => r"D:\Work\Launch\Capture.png".into(),
                1 => r"D:\Work\Launch\Walkthrough.mp4".into(),
                2 if !narrow => r"D:\Work\Launch\Design review.pdf".into(),
                3 if !narrow => r"D:\Work\Launch\Preview.jpg".into(),
                4 if !narrow => r"D:\Work\Launch\Frames.zip".into(),
                2 => format!(
                    r"D:\Work\Launch\{}\{}.pdf",
                    "December".repeat(12),
                    "Design review ".repeat(10)
                ),
                _ => format!(r"D:\Work\Launch\Frame-{i:02}.jpg"),
            };
            let state = if !result {
                State::Ready
            } else if i < 2 {
                State::Sent(Arc::new(crate::links::Link {
                    url: format!("https://example.org/shared/{i}"),
                    ..Default::default()
                }))
            } else {
                State::Failed(tr!("Server did not respond", "Сервер не ответил").into())
            };
            q.items.push(Item {
                kind: q.plan.files.kind(Path::new(&path)),
                remote: (i == 0).then(|| "s9Kam8tM4p.png".into()),
                masked: None,
                text_server: None,
                download: None,
                path: path.into(),
                stamp: Stamp {
                    size: [253987, 35000100, 1500020, 781650, 15388432]
                        .get(i)
                        .copied()
                        .unwrap_or(253987),
                    modified: 0,
                    created: 0,
                },
                server: Some(if matches!(i, 1 | 2 | 4) { 2 } else { 0 }),
                state,
            });
        }
        if narrow {
            q.skipped = 2;
        }
        q
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{
        io::{Read, Write},
        net::TcpListener,
        time::Duration,
    };

    fn plan() -> Config {
        Config {
            file: Some(0),
            image: Some(0),
            profiles: vec![
                Profile(json!({"RequestURL":"https://files.invalid"})).into(),
                Profile(json!({"RequestURL":"https://images.invalid"})).into(),
                Profile(
                    json!({"RequestURL":"https://short.invalid","DestinationType":"URLShortener"}),
                )
                .into(),
            ],
            ..Default::default()
        }
    }

    #[test]
    fn youtube_queue_accepts_only_video_sources_even_with_a_manual_override() {
        let cfg = Config {
            profiles: vec![Profile(json!({"RustXService":"YouTube","Privacy":"private"})).into()],
            file: Some(0),
            ..Default::default()
        };
        let stamp = Stamp {
            size: 1024,
            modified: 1,
            created: 1,
        };
        for (name, expected) in [
            ("take.MP4", Some(0)),
            ("take.webm", Some(0)),
            ("short.gif", None),
            ("notes.txt", None),
            ("frame.png", None),
            ("video.mp4.bak", None),
        ] {
            for server in [None, Some(0)] {
                let item = Item::new(name.into(), stamp, None, &cfg, &cfg.files, None, server);
                assert_eq!(item.server, expected, "{name}");
            }
        }
    }

    #[test]
    fn folders_skip_private_entries_dedup_and_reject_duplicate_remote_names() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir(root.join("sub")).unwrap();
        fs::create_dir(root.join(".git")).unwrap();
        for name in [
            ".git/config",
            ".env",
            "keys.pem",
            "custom.sxcu",
            "UploadersConfig.json",
            "sub/image.PNG",
            "IMAGE.png",
            "notes.pdf",
        ] {
            fs::write(root.join(name), "a").unwrap();
        }
        let mut cfg = plan();
        let mut q = Queue::scan(
            cfg.snapshot(None),
            vec![root.into(), root.join("notes.pdf")],
        )
        .unwrap();
        assert_eq!((q.items.len(), q.skipped), (3, 5));
        assert!(q.validate(&cfg).is_err());
        let index = q.items.iter().position(|f| f.kind() == "img").unwrap();
        q.cycle(Some(index));
        assert_eq!(q.items[index].server, Some(1));
        q.validate(&cfg).unwrap();
        cfg.profiles[1] = Profile::default().into();
        assert!(q.validate(&cfg).is_err());
        q.cycle(Some(index));
        assert_eq!(q.items[index].server, Some(0));
    }
    #[test]
    fn remote_alias_is_stable_on_retry_and_duplicate_checks_use_the_alias() {
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("private #1.svg");
        fs::write(&input, "original").unwrap();
        fs::write(dir.path().join("another.svg"), "other").unwrap();
        let mut cfg = plan();
        cfg.image = Some(1);
        cfg.files.images = Some(crate::file_rules::extensions("svg").unwrap());
        cfg.files.rename = Some(true);
        cfg.files.replace = Some(true);
        cfg.files.pattern = Some("public #1".into());
        let mut q = Queue::scan(cfg.snapshot(None), vec![dir.path().into()]).unwrap();
        assert!(q.validate(&cfg).is_err());
        assert_eq!(q.items[1].remote.as_deref(), Some("public__1.svg"));
        assert_eq!(q.items[1].server, Some(1));
        q.toggle_names();
        assert!(q.masking());
        assert_ne!(q.items[1].outgoing(), q.items[0].outgoing());
        assert!(q.items[1].outgoing().unwrap().ends_with(".svg"));
        q.validate(&cfg).unwrap();
        q.toggle_names();
        assert!(!q.masking());
        assert_eq!(q.items[1].outgoing(), Some("public__1.svg"));
        q.items.remove(0);
        q.validate(&cfg).unwrap();
        q.items[0].state = State::Failed("offline".into());
        q.start();
        assert_eq!(q.items[0].remote.as_deref(), Some("public__1.svg"));
        assert_eq!(fs::read(&input).unwrap(), b"original");
        assert_eq!(dir.path().read_dir().unwrap().count(), 2);
    }
    #[test]
    fn explicit_missing_route_never_falls_back_to_the_file_server() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("private.png");
        fs::write(&path, "pixels").unwrap();
        let mut cfg = plan();
        cfg.image = None;
        let default = Queue::scan(cfg.snapshot(None), vec![path.clone()]).unwrap();
        assert_eq!(default.items[0].server, Some(0));
        let stamp = Stamp::from(&path.metadata().unwrap());
        let watch = Item::new(
            path.clone(),
            stamp,
            None,
            &cfg,
            &cfg.files,
            Some([None, Some(0), None]),
            None,
        );
        assert_eq!(watch.server, None);
        cfg.keys[0].workflow.routes = Some([None, Some(0), None]);
        let queue = Queue::scan(cfg.snapshot(Some(&cfg.keys[0])), vec![path]).unwrap();
        assert_eq!(queue.items[0].server, None);
        assert!(queue.validate(&cfg).is_err());
    }
    #[test]
    fn by_type_keeps_the_file_route_when_sending_original_bytes() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["a.PNG", "b.txt", "c.mp4"] {
            fs::write(dir.path().join(name), "test").unwrap()
        }
        let mut cfg = plan();
        cfg.image = Some(1);
        cfg.text = Some(3);
        cfg.profiles.push(
            Profile(json!({"RustXService":"Hastebin","Server":"https://text.invalid"})).into(),
        );
        let mut queue = Queue::scan(cfg.snapshot(None), vec![dir.path().to_owned()]).unwrap();
        queue.validate(&cfg).unwrap();
        assert_eq!(
            queue.items.iter().map(|f| f.server).collect::<Vec<_>>(),
            [Some(1), Some(3), Some(0)]
        );
        assert!(queue.items[1].as_text(&cfg));
        queue.cycle(Some(1));
        assert_eq!(queue.items[1].server, Some(0));
        assert!(!queue.items[1].as_text(&cfg));
    }
    #[test]
    fn never_walk_shares_or_silently_truncate_a_folder() {
        for name in [
            r"\\example.invalid\test\a",
            r"\\?\C:\file",
            r"\\.\pipe\demo",
            r"C:\a\..\file",
            r"C:\doc.txt:alt",
            "a",
        ] {
            assert!(!local(Path::new(name)));
        }
        let dir = tempfile::tempdir().unwrap();
        for i in 0..=LIMIT {
            fs::write(dir.path().join(i.to_string()), "").unwrap()
        }
        assert!(Queue::scan(plan().snapshot(None), vec![dir.path().to_owned()]).is_err());
    }
    #[test]
    fn stop_and_retry_never_resend_successful_items() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["first.png", "second.pdf", "third.png"] {
            fs::write(dir.path().join(name), name).unwrap()
        }
        let mut q = Queue::scan(plan().snapshot(None), vec![dir.path().to_owned()]).unwrap();
        assert_eq!(q.advance(), Some(0));
        q.items[0].state = State::Sent(Arc::new(crate::links::Link {
            url: "https://example.org/1".into(),
            ..Default::default()
        }));
        assert_eq!(q.advance(), Some(1));
        q.items[1].state = State::Failed("offline".into());
        q.stopping = true;
        assert!(q.advance().is_none());
        q.cycle(None);
        assert_eq!(
            q.items.iter().map(|f| f.server).collect::<Vec<_>>(),
            [Some(0), Some(1), Some(1)]
        );
        q.start();
        assert_eq!(q.advance(), Some(1));
        q.items[1].state = State::Sent(Arc::new(crate::links::Link {
            url: "https://example.org/2".into(),
            ..Default::default()
        }));
        assert_eq!(q.advance(), Some(2));
        let no_link = upload::after_upload::<()>(|| anyhow::bail!("missing")).unwrap_err();
        assert!(no_link.is::<upload::MissingLink>());
        q.items[2].state = State::from_error(no_link);
        assert!(matches!(q.items[2].state, State::Unconfirmed(_)));
        q.start();
        assert!(q.advance().is_none());
        assert_eq!(q.links(), "https://example.org/1\r\nhttps://example.org/2");
        q.items[1].state = State::Sent(Arc::new(crate::links::Link {
            url: "https://onetimesecret.com/secret/sample".into(),
            ..Default::default()
        }));
        assert!(q.has_restricted_link());
        assert_eq!(q.links(), "https://example.org/1");
    }
    #[test]
    fn changed_input_is_refused_before_network_then_reviewed_bytes_upload() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.png");
        fs::write(&path, "before").unwrap();
        let old = Stamp::from(&accessible(&path).unwrap());
        fs::write(&path, "reviewed-body").unwrap();
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        let p = Profile(
            json!({"RequestURL":format!("http://{}/upload",socket.local_addr().unwrap()),"Body":"Binary"}),
        );
        assert!(send(&path, old, false, None, &p, Default::default()).is_err());
        let handle = std::thread::spawn(move || {
            for body in ["https://example.org/out", "no url"] {
                let (mut client, _) = socket.accept().unwrap();
                client
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut data = Vec::new();
                while !data.ends_with(b"reviewed-body") {
                    let mut buf = [0; 512];
                    let n = client.read(&mut buf).unwrap();
                    assert!(n > 0 && data.len() < 8192);
                    data.extend_from_slice(&buf[..n]);
                }
                write!(client, "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{body}").unwrap();
            }
        });
        let result = send(
            &path,
            Stamp::from(&accessible(&path).unwrap()),
            false,
            None,
            &p,
            Default::default(),
        )
        .unwrap();
        assert_eq!(result.url, "https://example.org/out");
        let error = send(
            &path,
            Stamp::from(&accessible(&path).unwrap()),
            false,
            None,
            &p,
            Default::default(),
        )
        .err()
        .unwrap();
        assert!(error.is::<upload::MissingLink>());
        handle.join().unwrap();
    }
}
