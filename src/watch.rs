mod windows;
use crate::{
    Cx, Page, Shell,
    batch::{self, Item, Queue, Stamp, State},
    config::Config,
    links::Link,
    upload,
};
use anyhow::{Result, ensure};
use gpui_kit::AppContext;
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

pub const LIMIT: usize = 8;
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(default)]
pub struct Rule {
    pub folder: PathBuf,
    pub mask: String,
    pub recursive: bool,
    pub enabled: bool,
    pub automatic: bool,
    pub server: Option<usize>,
    pub files: crate::file_rules::Rules,
    pub routes: Option<[Option<usize>; 3]>,
}
impl Rule {
    pub fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            mask: "*.png;*.jpg;*.jpeg;*.webp;*.gif;*.mp4".into(),
            ..Default::default()
        }
    }
    pub fn pattern(&self) -> Result<regex::Regex> {
        ensure!(
            !self.mask.is_empty()
                && self.mask.len() <= 256
                && !self.mask.contains(['/', '\\', ':'])
                && !self.mask.contains(char::is_control),
            tr!(
                "Use file masks such as *.png;*.jpg",
                "Укажите маски файлов, например *.png;*.jpg"
            )
        );
        let parts = self
            .mask
            .split(';')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| {
                let s = if s == "*.*" { "*" } else { s };
                regex::escape(s).replace(r"\*", ".*").replace(r"\?", ".")
            })
            .collect::<Vec<_>>();
        ensure!(
            !parts.is_empty(),
            tr!("Enter a file mask", "Укажите маску файлов")
        );
        Ok(
            regex::RegexBuilder::new(&format!("^(?:{})$", parts.join("|")))
                .case_insensitive(true)
                .size_limit(512 << 10)
                .build()?,
        )
    }
    pub fn overlaps(&self, other: &Self) -> bool {
        let normalized = |p: &Path| {
            p.components()
                .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
                .collect::<Vec<_>>()
        };
        let a = normalized(&self.folder);
        let b = normalized(&other.folder);
        a == b || (self.recursive && b.starts_with(&a)) || (other.recursive && a.starts_with(&b))
    }
    pub fn item(&self, cfg: &Config, path: PathBuf, stamp: Stamp) -> Item {
        let mut files = cfg.files.clone();
        self.files.overlay(&mut files);
        Item::new(path, stamp, None, cfg, &files, self.routes, self.server)
    }
}

pub fn import(
    task: &serde_json::Value,
    server: Option<usize>,
    routes: Option<[Option<usize>; 3]>,
    files: crate::file_rules::Rules,
    rules: &mut Vec<Rule>,
    skipped: &mut usize,
) {
    let Some(items) = task["WatchFolderList"].as_array() else {
        return;
    };
    for raw in items {
        let Some(folder) = crate::workflow::Workflow::default_folder(&raw["FolderPath"]) else {
            *skipped += 1;
            continue;
        };
        let filter = raw["Filter"].as_str().unwrap_or("").trim();
        let rule = Rule {
            folder,
            mask: if filter.is_empty() {
                "*".to_string()
            } else {
                filter.into()
            },
            files: files.clone(),
            recursive: raw["IncludeSubdirectories"] == true,
            server,
            routes,
            ..Default::default()
        };
        if rule.folder.parent().is_none() || rule.pattern().is_err() || rules.len() >= LIMIT {
            *skipped += 1;
            continue;
        }
        if !rules.contains(&rule) {
            rules.push(rule)
        }
        if raw["MoveFilesToScreenshotsFolder"] == true {
            *skipped += 1
        }
    }
}
fn ignored(path: &Path) -> bool {
    use crate::recording::PARTS_PREFIX;
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    let ext = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    name.starts_with('~')
        || name.starts_with('.')
        || name.starts_with("rustx-")
        || path
            .ancestors()
            .skip(1)
            .filter_map(Path::file_name)
            .any(|dir| {
                dir.to_string_lossy()
                    .get(..PARTS_PREFIX.len())
                    .is_some_and(|s| s.eq_ignore_ascii_case(PARTS_PREFIX))
            })
        || matches!(
            name.as_str(),
            "applicationconfig.json"
                | "hotkeysconfig.json"
                | "uploadersconfig.json"
                | "history.json"
                | "config.dpapi"
                | "desktop.ini"
                | "thumbs.db"
        )
        || matches!(
            ext.as_str(),
            "tmp"
                | "part"
                | "crdownload"
                | "download"
                | "partial"
                | "p12"
                | "pfx"
                | "key"
                | "pem"
                | "dpapi"
                | "sxcu"
                | "sxb"
                | "lnk"
        )
}
enum Notice {
    Started,
    File(PathBuf, Stamp),
    Error(String),
}

pub struct Entry {
    pub id: u64,
    pub item: Item,
    automatic: bool,
    slot: usize,
}
#[derive(Default)]
pub struct Inbox {
    worker: Option<windows::Worker>,
    pub ready: [bool; LIMIT],
    pub errors: [Option<String>; LIMIT],
    pub entries: Vec<Entry>,
    pub page: bool,
    pub confirm: Option<(usize, bool)>,
    pub filter: Option<(
        usize,
        gpui_kit::Entity<gpui_kit::component::input::TextareaState>,
    )>,
    pub editing: Option<usize>,
    generation: u64,
    sequence: u64,
    pub sending: bool,
}
impl Inbox {
    #[cfg(feature = "visual-tests")]
    pub(crate) fn preview(&mut self, plan: Arc<Config>) {
        let q = Queue::preview(plan, false, false);
        for (id, mut item) in q.items.into_iter().take(2).enumerate() {
            item.path = Path::new(r"D:\Projects\Screenshots").join(item.path.file_name().unwrap());
            self.entries.push(Entry {
                id: id as u64,
                item,
                slot: 0,
                automatic: false,
            });
        }
    }
    pub fn pending(&self) -> usize {
        self.entries
            .iter()
            .filter(|e| e.item.pending() && !e.automatic)
            .count()
    }
    pub fn active(&self) -> bool {
        self.worker.is_some()
    }
    pub fn leave(&mut self) {
        self.page = false;
        self.confirm = None;
        self.editing = None;
        self.filter = None;
    }
}
impl Shell {
    pub(crate) fn refresh_folders(&mut self, cx: &mut Cx) {
        self.inbox.worker = None;
        self.inbox.generation += 1;
        self.inbox.confirm = None;
        self.inbox.ready.fill(false);
        self.inbox.errors.fill(None);
        for e in &mut self.inbox.entries {
            e.automatic = false;
        }
        let generation = self.inbox.generation;
        if self.config.watches.iter().any(|r| r.enabled) {
            let (tx, rx) = async_channel::bounded(100);
            match windows::Worker::start(self.config.watches.clone(), tx) {
                Ok(w) => self.inbox.worker = Some(w),
                Err(e) => return self.fail(e, cx),
            }
            cx.spawn(async move |weak, cx| {
                while let Ok((slot, event)) = rx.recv().await {
                    let proceed = weak.update(cx, |s, cx| {
                        if generation != s.inbox.generation {
                            return false;
                        }
                        match event {
                            Notice::Started => s.inbox.ready[slot] = true,
                            Notice::Error(e) if slot == LIMIT => s.fail(e, cx),
                            Notice::Error(e) => {
                                s.inbox.ready[slot] = false;
                                s.inbox.errors[slot] = Some(e);
                            }
                            Notice::File(path, stamp) => s.new_file(slot, path, stamp, cx),
                        }
                        cx.notify();
                        true
                    });
                    if !matches!(proceed, Ok(true)) {
                        break;
                    }
                }
            })
            .detach()
        }
        cx.notify()
    }
    fn new_file(&mut self, slot: usize, path: PathBuf, stamp: Stamp, cx: &mut Cx) {
        let Some(rule) = self.config.watches.get(slot).filter(|r| r.enabled) else {
            return;
        };
        if self
            .inbox
            .entries
            .iter()
            .any(|e| e.item.path == path && e.item.stamp == stamp)
        {
            return;
        }
        if self.inbox.entries.len() >= 100 {
            if let Some(i) = self
                .inbox
                .entries
                .iter()
                .position(|e| matches!(e.item.state, State::Sent(_)))
            {
                self.inbox.entries.remove(i);
            } else {
                self.inbox.errors[slot] = Some(
                    tr!(
                        "Inbox full · check the folder",
                        "Очередь заполнена · проверьте папку"
                    )
                    .into(),
                );
                return;
            }
        }
        let item = rule.item(&self.config, path, stamp);
        // A shared destination may point back into a watched tree, even via a drive alias.
        let automatic = rule.automatic
            && item.server == rule.server
            && rule
                .server
                .and_then(|i| self.config.profiles.get(i))
                .is_some_and(|p| !p.shared_folder());
        self.inbox.sequence += 1;
        let id = self.inbox.sequence;
        self.inbox.entries.push(Entry {
            id,
            item,
            automatic,
            slot,
        });
        self.send_watched(cx)
    }
    fn send_watched(&mut self, cx: &mut Cx) {
        if self.inbox.sending {
            return;
        }
        let Some(entry) = self
            .inbox
            .entries
            .iter_mut()
            .find(|e| e.automatic && matches!(e.item.state, State::Ready))
        else {
            return;
        };
        entry.automatic = false;
        let id = entry.id;
        let Some(rule) = self
            .config
            .watches
            .get(entry.slot)
            .filter(|r| r.enabled && r.automatic && r.server == entry.item.server)
        else {
            return;
        };
        let Some(profile) = rule
            .server
            .and_then(|index| self.config.profiles.get(index))
            .cloned()
        else {
            return;
        };
        let path = entry.item.path.clone();
        let stamp = entry.item.stamp;
        let remote = entry.item.remote.clone();
        let text = entry.item.as_text(&self.config);
        entry.item.state = State::Sending;
        self.inbox.sending = true;
        let worker = cx.background_spawn(async move {
            batch::send(
                &path,
                stamp,
                text,
                remote.as_deref(),
                &profile,
                upload::Session::default(),
            )
        });
        cx.spawn(async move |weak, cx| {
            let result = worker.await;
            let _ = weak.update(cx, |s, cx| {
                s.inbox.sending = false;
                if let Some(e) = s.inbox.entries.iter_mut().find(|e| e.id == id) {
                    e.item.state = match result {
                        Ok(sent) => {
                            let link = Arc::new(Link {
                                time: chrono::Local::now(),
                                url: sent.url,
                                short: sent.related.short,
                                thumb: sent.related.thumbnail,
                                path: Some(e.item.path.clone()),
                                remote: sent.related.remote,
                                ..Default::default()
                            });
                            s.last_link = Some(link.clone());
                            State::Sent(link)
                        }
                        Err(error) if error.is::<upload::MissingLink>() => {
                            State::Unconfirmed(error.to_string())
                        }
                        Err(error) => State::Failed(error.to_string()),
                    };
                }
                s.send_watched(cx);
                cx.notify()
            });
        })
        .detach()
    }
    pub(crate) fn review_inbox(&mut self, cx: &mut Cx) {
        if self.busy || self.batch.is_some() {
            return;
        }
        let mut q = Queue::new(self.config.snapshot(None));
        let mut keep = Vec::new();
        for mut entry in self.inbox.entries.drain(..) {
            if entry.item.pending() && !entry.automatic {
                entry.item.state = State::Ready;
                q.items.push(entry.item)
            } else {
                keep.push(entry)
            }
        }
        self.inbox.entries = keep;
        if !q.items.is_empty() {
            self.inbox.leave();
            self.page = Page::Capture;
            self.clear_review(cx);
            self.sheet = None;
            self.sources = None;
            self.pin_menu = None;
            self.batch = Some(q);
            self.message(
                tr!(
                    "Review each destination before uploading",
                    "Проверьте серверы перед отправкой"
                ),
                cx,
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Notice, Rule, ignored, windows::Worker};
    use std::{
        fs,
        io::Write,
        path::Path,
        thread,
        time::{Duration, Instant},
    };
    #[test]
    fn masks_overlap_and_exclusions() {
        let mut rule = Rule::new("D:/Inbox".into());
        rule.mask = "*.png;shot-?.JPG".into();
        let re = rule.pattern().unwrap();
        assert!(re.is_match("тест.PnG") && re.is_match("shot-a.jpg"));
        assert!(!re.is_match("shot-12.jpg") && !re.is_match("file.png.exe"));
        rule.mask = "..\\*".into();
        assert!(rule.pattern().is_err());
        let nested = Rule::new("d:/inbox/child".into());
        assert!(!rule.overlaps(&nested));
        rule.recursive = true;
        assert!(rule.overlaps(&nested));
        assert!(!rule.overlaps(&Rule::new("D:/Inbox2".into())));
        for n in [
            "UploadersConfig.json",
            ".env",
            "private.pem",
            "settings.sxb",
            "partial.tmp",
            "a.crdownload",
            "a.dpapi",
            "private.sxcu",
            "RustX-abcd.png",
            "D:/Inbox/RuStX-parts-abcdef/palette.png",
            "D:/Inbox/RustX-parts-123/part-0.mkv",
            "D:/Inbox/RustX-parts-123/joined.gif",
        ] {
            assert!(ignored(Path::new(n)));
        }
    }

    #[test]
    fn windows_notifications_only_emit_settled_new_files() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let sub = root.join("sub");
        fs::create_dir(&sub).unwrap();
        fs::write(root.join("existing.png"), b"before").unwrap();
        let mut rule = Rule::new(root.to_owned());
        rule.recursive = true;
        rule.enabled = true;
        rule.mask = "*.png;*.json;*.pem;*.mkv;*.gif".into();
        let (tx, rx) = async_channel::bounded(10);
        let worker = Worker::start(vec![rule], tx).unwrap();
        let recv = || {
            let start = Instant::now();
            loop {
                if let Ok((_, message)) = rx.try_recv() {
                    return message;
                }
                assert!(start.elapsed() < Duration::from_secs(8), "No event");
                thread::sleep(Duration::from_millis(25))
            }
        };
        match recv() {
            Notice::Started => (),
            Notice::Error(e) => panic!("{e}"),
            _ => panic!(),
        }
        fs::write(root.join("existing.png"), b"overwrite").unwrap();
        fs::write(root.join("unrelated.zip"), b"ignored").unwrap();
        fs::write(root.join("UploadersConfig.json"), b"ignored").unwrap();
        fs::write(sub.join("private.pem"), b"ignored").unwrap();
        let parts = sub.join("RustX-parts-example");
        fs::create_dir(&parts).unwrap();
        for name in ["part-0.mkv", "palette.png", "joined.gif"] {
            fs::write(parts.join(name), b"local only").unwrap();
        }
        let selected = sub.join("new.PNG");
        let mut writer = fs::File::create(&selected).unwrap();
        writer.write_all(b"first").unwrap();
        thread::sleep(Duration::from_millis(1250));
        assert!(rx.try_recv().is_err());
        writer.write_all(b"second").unwrap();
        drop(writer);
        let Notice::File(path, stamp) = recv() else {
            panic!()
        };
        assert_eq!(path, selected);
        assert_eq!(stamp.size, 11);
        let temp_file = root.join("partial.tmp");
        fs::write(&temp_file, b"rename").unwrap();
        fs::rename(&temp_file, root.join("completed.png")).unwrap();
        let Notice::File(path, stamp) = recv() else {
            panic!()
        };
        assert_eq!(path, root.join("completed.png"));
        assert_eq!(stamp.size, 6);
        drop(worker);
        for _ in 0..120 {
            if rx.is_closed() {
                break;
            }
            thread::sleep(Duration::from_millis(25));
        }
        assert!(rx.is_closed());
        assert!(selected.exists())
    }
}
