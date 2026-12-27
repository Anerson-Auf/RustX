use super::{LIMIT, Notice, Rule};
use crate::batch::{self, Stamp};
use anyhow::{Result, ensure};
use notify::{
    EventKind, RecursiveMode, Watcher,
    event::{ModifyKind, RenameMode},
};
use std::{
    collections::HashMap,
    fs::OpenOptions,
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, RecvTimeoutError},
    },
    time::{Duration, Instant},
};

type Tx = async_channel::Sender<(usize, Notice)>;
pub struct Worker {
    stop: Arc<AtomicBool>,
    wake: mpsc::SyncSender<Option<notify::Result<notify::Event>>>,
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = self.wake.try_send(None);
    }
}
impl Worker {
    pub fn start(rules: Vec<Rule>, tx: Tx) -> Result<Self> {
        let (wake, rx) = mpsc::sync_channel(200);
        let stop = Arc::new(AtomicBool::new(false));
        let handle = Self {
            stop: stop.clone(),
            wake: wake.clone(),
        };
        std::thread::Builder::new()
            .name("folder-events".into())
            .stack_size(512 << 10)
            .spawn(move || observe(rules, tx, stop, wake, rx))?;
        Ok(handle)
    }
}

type Message = Option<notify::Result<notify::Event>>;
fn observe(
    rules: Vec<Rule>,
    tx: Tx,
    stop: Arc<AtomicBool>,
    wake: mpsc::SyncSender<Message>,
    rx: mpsc::Receiver<Message>,
) {
    let full = Arc::new(AtomicBool::new(false));
    let overflow = full.clone();
    let mut watcher =
        match notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
            if let Ok(e) = &event
                && !e.need_rescan()
                && !matches!(
                    e.kind,
                    EventKind::Create(_)
                        | EventKind::Modify(ModifyKind::Name(RenameMode::To | RenameMode::Both))
                )
            {
                return;
            }
            if wake.try_send(Some(event)).is_err() {
                overflow.store(true, Ordering::Release)
            }
        }) {
            Ok(w) => w,
            Err(e) => {
                let _ = tx.send_blocking((LIMIT, Notice::Error(e.to_string())));
                return;
            }
        };
    let mut targets = Vec::new();
    for (i, rule) in rules.iter().take(LIMIT).enumerate() {
        if !rule.enabled {
            continue;
        }
        let msg = match register(&mut watcher, rule) {
            Ok(pattern) => {
                targets.push((i, rule, pattern));
                Notice::Started
            }
            Err(err) => Notice::Error(err.to_string()),
        };
        if tx.send_blocking((i, msg)).is_err() {
            return;
        }
    }
    if targets.is_empty() {
        return;
    }
    let mut files = HashMap::new();
    let mut tick = Instant::now();
    let interval = Duration::from_millis(250);
    let mut warning = false;
    while !stop.load(Ordering::Acquire) {
        // An idle directory never needs a timer. Sample only paths reported by Windows.
        let msg = if files.is_empty() {
            rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
        } else {
            rx.recv_timeout(interval.saturating_sub(tick.elapsed()))
        };
        match msg {
            Ok(None) | Err(RecvTimeoutError::Disconnected) => break,
            Ok(Some(Ok(event))) if !event.need_rescan() => {
                if let Some(path) = event.paths.last()
                    && path.as_os_str().len() <= 4096
                    && !super::ignored(path)
                {
                    for (slot, rule, pattern) in &targets {
                        let inside = if rule.recursive {
                            path.starts_with(&rule.folder)
                        } else {
                            path.parent() == Some(rule.folder.as_path())
                        };
                        if !inside
                            || !path
                                .file_name()
                                .is_some_and(|n| pattern.is_match(&n.to_string_lossy()))
                        {
                            continue;
                        }
                        if files.len() >= 100 {
                            warning = true;
                            break;
                        }
                        files.insert(
                            (*slot, path.clone()),
                            Candidate {
                                since: Instant::now(),
                                observed: None,
                            },
                        );
                        break;
                    }
                }
            }
            Ok(Some(_)) => warning = true,
            Err(RecvTimeoutError::Timeout) => {}
        }
        if !files.is_empty() && tick.elapsed() >= interval {
            files.retain(|(slot, path), entry| {
                if entry.since.elapsed() > Duration::from_secs(90) {
                    return false;
                }
                let Some(stamp) = ready(&rules[*slot].folder, path) else {
                    entry.observed = None;
                    return true;
                };
                if let Some((old, time)) = entry.observed
                    && old == stamp
                {
                    if time.elapsed() >= Duration::from_millis(750) {
                        if tx
                            .try_send((*slot, Notice::File(path.clone(), stamp)))
                            .is_err()
                        {
                            warning = true
                        }
                        return false;
                    }
                } else {
                    entry.observed = Some((stamp, Instant::now()))
                }
                true
            });
            tick = Instant::now();
        }
        if warning || full.swap(false, Ordering::AcqRel) {
            if tx
                .send_blocking((
                    LIMIT,
                    Notice::Error(
                        tr!(
                            "Some events were missed · check the folder",
                            "Часть событий пропущена · проверьте папку"
                        )
                        .into(),
                    ),
                ))
                .is_err()
            {
                return;
            }
            warning = false
        }
    }
}
fn register(watcher: &mut notify::RecommendedWatcher, rule: &Rule) -> Result<regex::Regex> {
    let pattern = rule.pattern()?;
    ensure!(
        batch::local(&rule.folder) && batch::accessible(&rule.folder)?.is_dir(),
        tr!("Select a local folder", "Выберите локальную папку")
    );
    watcher.watch(
        &rule.folder,
        if rule.recursive {
            RecursiveMode::Recursive
        } else {
            RecursiveMode::NonRecursive
        },
    )?;
    Ok(pattern)
}

fn ready(root: &Path, path: &Path) -> Option<Stamp> {
    if !batch::local(path) || !batch::accessible(root).ok()?.is_dir() {
        return None;
    }
    let mut current = root.to_owned();
    for part in path.strip_prefix(root).ok()?.components() {
        current.push(part);
        let meta = current.symlink_metadata().ok()?;
        if meta.file_attributes() & (0x400 | 0x1000 | 6) != 0 || batch::private(&current, &meta) {
            return None;
        }
    }
    let file = OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(path)
        .ok()?;
    let meta = file.metadata().ok()?;
    (meta.is_file() && meta.len() > 0 && meta.file_attributes() & (0x400 | 0x1000 | 6) == 0)
        .then(|| Stamp::from(&meta))
}

struct Candidate {
    since: Instant,
    observed: Option<(Stamp, Instant)>,
}
