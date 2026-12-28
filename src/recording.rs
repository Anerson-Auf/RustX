pub(crate) mod encoding;
mod palette;
use crate::{
    Cx, Shell,
    config::Config,
    media::{self, Recording},
    native::{self, RecordingWindow, Rect},
    region::Remembered,
};
use anyhow::{Context, Result, ensure};
pub use encoding::{Encoding, Rate};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Command, Stdio},
    sync::{
        Arc,
        mpsc::{self, Receiver, RecvTimeoutError, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    Pause,
    Resume(Rect),
    Save,
    Discard,
}

enum Outcome {
    Saved(PathBuf),
    WindowLost(PathBuf),
    Discarded,
}

enum Event {
    Running,
    Tick(u64),
    Paused(u64),
    RenderingGif,
    GifProgress(u8),
    Done(Result<Outcome>),
}

pub struct Controls {
    tx: SyncSender<Action>,
    window_bound: bool,
    pub area: Rect,
    pub guides: crate::region::Guides,
    reframe: bool,
    pub paused: bool,
    pub confirm: bool,
    pub pending: bool,
    pub seconds: u64,
}

impl Controls {
    pub fn window_bound(&self) -> bool {
        self.window_bound
    }

    fn start(
        rect: Rect,
        window: Option<RecordingWindow>,
        cfg: Arc<Config>,
        gif: bool,
    ) -> Result<(Self, async_channel::Receiver<Event>)> {
        let (tx, rx) = mpsc::sync_channel(1);
        let guides = cfg.guides;
        let (events, stream) = async_channel::bounded(4);
        thread::Builder::new()
            .name("recording".into())
            .spawn(move || {
                let result = crate::clips::process::check_recorder()
                    .and_then(|()| Parts::new(&cfg, gif, rect, window.is_some()))
                    .and_then(|mut parts| {
                        parts
                            .run(
                                &rx,
                                &events,
                                cfg.record_ms,
                                !gif && cfg.audio.is_some(),
                                || window.is_none_or(RecordingWindow::available),
                                |rect| {
                                    if window.is_none() {
                                        rect.validate()?;
                                        thread::sleep(Duration::from_millis(220));
                                    }
                                    Ok(Recording::input(rect, &cfg, gif, window.map(|w| w.handle)))
                                },
                            )
                            .map_err(|error| {
                                let error = if parts.count == 0 && window.is_some_and(RecordingWindow::available) {
                                    anyhow::anyhow!(tr_format!(
                                        "Window recording requires FFmpeg 7.0+ with gdigrab. {error}",
                                        "Для записи окна нужен FFmpeg 7.0+ с gdigrab. {error}"
                                    ))
                                } else {
                                    error
                                };
                                parts.recovery(error)
                            })
                    });
                let _ = events.send_blocking(Event::Done(result));
            })?;
        Ok((
            Self {
                tx,
                window_bound: window.is_some(),
                area: rect,
                guides,
                reframe: false,
                paused: false,
                pending: true,
                confirm: false,
                seconds: 0,
            },
            stream,
        ))
    }

    pub fn send(&mut self, action: Action) -> bool {
        if self.pending
            || (action == Action::Discard && !(self.confirm && self.paused))
            || matches!(action, Action::Resume(rect) if !self.paused || self.confirm || (self.window_bound && rect != self.area))
        {
            return false;
        }
        self.pending = self.tx.try_send(action).is_ok();
        if self.pending
            && let Action::Resume(rect) = action
        {
            self.area = rect;
        }
        self.pending
    }

    #[cfg(feature = "visual-tests")]
    pub fn preview(name: &str) -> Option<Self> {
        matches!(
            name,
            "recording" | "paused" | "discard" | "follow-recording"
        )
        .then(|| Self {
            tx: mpsc::sync_channel(1).0,
            window_bound: name == "follow-recording",
            guides: Default::default(),
            area: Rect {
                x: 125,
                y: 143,
                w: 506,
                h: 259,
            },
            reframe: false,
            seconds: 83,
            paused: matches!(name, "paused" | "discard"),
            pending: false,
            confirm: name == "discard",
        })
    }
}

pub(crate) const PARTS_PREFIX: &str = "RustX-parts-";

struct Parts {
    first: Rect,
    window_bound: bool,
    encoding: Encoding,
    dir: PathBuf,
    output: PathBuf,
    extension: &'static str,
    count: usize,
    elapsed: Duration,
}

impl Parts {
    fn new(cfg: &Config, gif: bool, first: Rect, window_bound: bool) -> Result<Self> {
        let dimensions = (first.w as u32, first.h as u32);
        let extension = if gif { "gif" } else { "mp4" };
        let output = media::output(cfg, extension, Some(dimensions))?;
        // Keep completed segments recoverable on a crash or a failed remux.
        let dir = tempfile::Builder::new()
            .prefix(PARTS_PREFIX)
            .tempdir_in(&cfg.folder)?
            .keep();
        Ok(Self {
            first,
            window_bound,
            encoding: cfg.encoding,
            dir,
            output,
            extension,
            count: 0,
            elapsed: Duration::ZERO,
        })
    }

    fn name(&self, n: usize) -> String {
        let ext = if self.adaptive_gif() {
            "mkv"
        } else {
            self.extension
        };
        format!("part-{n}.{ext}")
    }

    fn recovery(&self, error: anyhow::Error) -> anyhow::Error {
        if fs::remove_dir(&self.dir).is_ok() || !self.dir.exists() {
            return error;
        }
        let path = self.dir.display();
        anyhow::anyhow!(tr_format!(
            "Check {path} for recording parts · {error}",
            "Проверьте фрагменты в {path} · {error}"
        ))
    }

    fn after_pause(
        &self,
        rx: &Receiver<Action>,
        mut available: impl FnMut() -> bool,
    ) -> Option<Action> {
        if !self.window_bound {
            return Some(rx.recv().unwrap_or(Action::Save));
        }
        loop {
            let request = rx.recv_timeout(Duration::from_millis(250));
            if matches!(request, Ok(Action::Discard)) {
                return Some(Action::Discard);
            }
            if !available() {
                return None;
            }
            match request {
                Ok(action) => return Some(action),
                Err(RecvTimeoutError::Disconnected) => return Some(Action::Save),
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
    }

    fn run(
        &mut self,
        rx: &Receiver<Action>,
        events: &async_channel::Sender<Event>,
        limit_ms: u32,
        audio: bool,
        mut available: impl FnMut() -> bool,
        mut input: impl FnMut(Rect) -> Result<Command>,
    ) -> Result<Outcome> {
        let limit = Duration::from_millis(limit_ms.min(3_600_000) as u64);
        let mut area = self.first;
        let mut interrupted = false;
        loop {
            let remaining = limit.saturating_sub(self.elapsed);
            if limit_ms > 0 && remaining < Duration::from_millis(1) {
                break;
            }
            // Validate again after countdown and on every resume. A window
            // lost during pause cannot invalidate already completed takes.
            if !available() {
                interrupted = true;
                break;
            }
            let path = self.dir.join(self.name(self.count));
            let mut part = Recording::encode(
                input(area)?,
                path,
                Recording::canvas(
                    self.first,
                    area,
                    (self.extension == "gif").then_some(self.encoding.gif_width()),
                ),
                self.encoding,
                self.extension == "gif",
                audio,
                remaining.as_millis() as u32,
            )?;
            // FFmpeg opens the handle in another process. If its identity or
            // bounds changed during startup, never publish this new take.
            if !available() {
                let _ = part.stop();
                self.remove_part(self.count)?;
                interrupted = true;
                break;
            }
            let _ = events.send_blocking(Event::Running);
            let mut seconds = self.elapsed.as_secs();
            let action = loop {
                let request = rx.recv_timeout(Duration::from_millis(250));
                // Check the window even when the encoder exited or Save arrived
                // in the same interval. A partial take must stay local.
                if !available() {
                    interrupted = true;
                    break Action::Save;
                }
                match request {
                    Ok(action) => break action,
                    Err(RecvTimeoutError::Disconnected) => break Action::Save,
                    Err(RecvTimeoutError::Timeout) => {
                        if part.finished() {
                            break Action::Save;
                        }
                        let now = (self.elapsed + part.elapsed()).as_secs();
                        if seconds != now {
                            seconds = now;
                            let _ = events.try_send(Event::Tick(now));
                        }
                    }
                }
            };
            let (_, duration) = part.stop()?;
            self.count += 1;
            self.elapsed += duration;
            if action != Action::Pause {
                break;
            }
            let _ = events.send_blocking(Event::Paused(self.elapsed.as_secs()));
            match self.after_pause(rx, &mut available) {
                Some(Action::Resume(next)) => area = next,
                Some(Action::Discard) => {
                    self.clean()?;
                    return Ok(Outcome::Discarded);
                }
                None => {
                    interrupted = true;
                    break;
                }
                _ => break,
            }
        }
        ensure!(
            self.count > 0,
            tr!(
                "Window closed, hidden or resized before recording started",
                "До начала записи окно закрыли, скрыли или изменили его размер"
            )
        );
        if self.adaptive_gif() {
            let _ = events.send_blocking(Event::RenderingGif);
        }
        if interrupted {
            // The watcher ignores RustX-* files, including when a capture
            // folder is also configured for automatic uploads.
            self.output.set_file_name(format!(
                "RustX-partial-{}.{}",
                uuid::Uuid::new_v4().simple(),
                self.extension
            ));
            self.publish(Some(events)).map(Outcome::WindowLost)
        } else {
            self.publish(Some(events)).map(Outcome::Saved)
        }
    }

    fn publish(&self, events: Option<&async_channel::Sender<Event>>) -> Result<PathBuf> {
        let path = if self.count == 1 && !self.adaptive_gif() {
            self.dir.join(self.name(0))
        } else {
            self.join(events)?
        };
        let mut file = tempfile::TempPath::try_from_path(path)?;
        file.disable_cleanup(true);
        file.persist_noclobber(&self.output)?;
        self.clean()?;
        Ok(self.output.clone())
    }

    fn remove_part(&self, n: usize) -> Result<()> {
        let file = self.dir.join(self.name(n));
        if let Err(e) = fs::remove_file(file)
            && e.kind() != std::io::ErrorKind::NotFound
        {
            return Err(e.into());
        }
        Ok(())
    }

    fn clean(&self) -> Result<()> {
        for n in 0..self.count {
            self.remove_part(n)?;
        }
        let _ = fs::remove_dir(&self.dir);
        Ok(())
    }

    fn join(&self, events: Option<&async_channel::Sender<Event>>) -> Result<PathBuf> {
        let list = self.dir.join("parts.ffconcat");
        let mut file = fs::File::create_new(&list)?;
        writeln!(file, "ffconcat version 1.0")?;
        for n in 0..self.count {
            writeln!(file, "file {}", self.name(n))?;
        }
        drop(file);
        let out = self.dir.join(format!("joined.{}", self.extension));
        if self.adaptive_gif() {
            self.render_gif(&list, &out, events)?;
        } else {
            let mut cmd = Self::concat(&list);
            cmd.args(["-map", "0:v:0", "-map", "0:a:0?"]);
            if self.extension == "gif" {
                // A stream copy would leave the first GIF trailer in the middle.
                cmd.args(["-c:v", "gif", "-loop", "0"]);
            } else {
                cmd.args(["-c", "copy"]);
                if self.encoding.hevc() {
                    cmd.args(["-tag:v", "hvc1"]);
                }
            }
            self.finish(
                cmd,
                &out,
                tr!("Could not join recording", "Не удалось соединить фрагменты"),
                None,
            )?;
        }
        fs::remove_file(list).context(tr!(
            "Cannot remove recording list",
            "Не удалось удалить список фрагментов"
        ))?;
        Ok(out)
    }

    fn concat(list: &std::path::Path) -> Command {
        let mut cmd = Command::new("ffmpeg.exe");
        cmd.creation_flags(0x08000000 | 0x4000)
            .args([
                "-nostdin",
                "-loglevel",
                "error",
                "-n",
                "-cpucount",
                "1",
                "-threads",
                "1",
                "-filter_threads",
                "1",
                "-filter_complex_threads",
                "1",
                "-protocol_whitelist",
                "file",
                "-f",
                "concat",
                "-safe",
                "1",
                "-i",
            ])
            .arg(list);
        cmd
    }

    fn finish(
        &self,
        mut cmd: Command,
        out: &std::path::Path,
        message: &'static str,
        events: Option<&async_channel::Sender<Event>>,
    ) -> Result<()> {
        let timeout =
            Duration::from_secs((self.elapsed.as_secs().saturating_mul(3)).clamp(180, 7200));
        if events.is_some() {
            cmd.args(["-nostats", "-progress", "pipe:1"])
                .stdout(Stdio::piped());
        } else {
            cmd.stdout(Stdio::null());
        }
        let mut child = cmd
            .args(["-threads", "1"])
            .arg(out)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        let progress = child
            .stdout
            .take()
            .zip(events.cloned())
            .map(|(pipe, events)| {
                let duration = self.elapsed.as_micros().max(1);
                thread::Builder::new()
                    .name("gif-progress".into())
                    .spawn(move || {
                        let mut last = 0;
                        for line in BufReader::new(pipe).lines().map_while(Result::ok) {
                            if let Some(us) = line
                                .strip_prefix("out_time_us=")
                                .and_then(|v| v.parse::<u64>().ok())
                            {
                                let percent = (u128::from(us) * 100 / duration).min(99) as u8;
                                if percent > last
                                    && events.try_send(Event::GifProgress(percent)).is_ok()
                                {
                                    last = percent;
                                }
                            }
                        }
                    })
            });
        let progress = match progress.transpose() {
            Ok(thread) => thread,
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(error.into());
            }
        };
        let started = Instant::now();
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if started.elapsed() < timeout => thread::sleep(Duration::from_millis(80)),
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    anyhow::bail!(tr!("FFmpeg is not responding", "FFmpeg не отвечает"));
                }
            }
        };
        if let Some(thread) = progress {
            let _ = thread.join();
        }
        ensure!(status.success() && out.metadata()?.len() > 0, message);
        Ok(())
    }
}

#[cfg(test)]
mod tests;

enum Source {
    Region(Remembered),
    Window(RecordingWindow),
}

impl Source {
    fn rect(&self) -> Rect {
        match self {
            Self::Region(r) => r.rect,
            Self::Window(w) => w.client,
        }
    }

    fn window(&self) -> Option<RecordingWindow> {
        match self {
            Self::Region(_) => None,
            Self::Window(w) => Some(*w),
        }
    }
}

impl Shell {
    pub fn recording_action(&mut self, job: &str, cx: &mut Cx) {
        let Some(rec) = &mut self.recording else {
            return self.message(tr!("No recording in progress", "Сейчас нет записи"), cx);
        };
        if rec.pending {
            return;
        }
        let action = match job {
            "ReframeRecording" if rec.window_bound() => return self.message(
                tr!(
                    "Recording follows the window. Start a region recording to change the area.",
                    "Запись привязана к окну. Чтобы менять границы, выберите запись области."
                ),
                cx,
            ),
            "ReframeRecording" if rec.confirm => return,
            "ReframeRecording" if rec.paused => return self.reframe_recording(cx),
            "ReframeRecording" => {
                rec.reframe = true;
                Action::Pause
            }
            "AbortScreenRecording" => {
                rec.confirm = true;
                if rec.paused {
                    native::show(self.window);
                    cx.notify();
                    return;
                }
                Action::Pause
            }
            "PauseScreenRecording" if rec.confirm => return,
            "PauseScreenRecording" if rec.paused => Action::Resume(rec.area),
            "PauseScreenRecording" => Action::Pause,
            "ConfirmDiscard" => Action::Discard,
            "KeepRecording" => {
                rec.confirm = false;
                self.message(tr!("Recording paused", "Запись приостановлена"), cx);
                return;
            }
            _ => Action::Save,
        };
        self.dispatch_recording(action, cx);
    }

    pub(crate) fn dispatch_recording(&mut self, action: Action, cx: &mut Cx) {
        if self.recording.as_mut().is_some_and(|rec| rec.send(action)) {
            let msg = match action {
                Action::Pause => tr!("Pausing…", "Приостанавливаю…"),
                Action::Resume(_) => {
                    if native::hide(self.window) {
                        native::minimize(self.window);
                    }
                    tr!("Resuming…", "Продолжаю запись…")
                }
                Action::Discard => tr!("Discarding…", "Удаляю запись…"),
                Action::Save => tr!("Finishing recording…", "Завершаю запись…"),
            };
            self.message(msg, cx);
        }
    }

    pub fn begin_recording(
        &mut self,
        area: Remembered,
        plan: Arc<Config>,
        gif: bool,
        restore: bool,
        cx: &mut Cx,
    ) {
        self.queue_recording(Source::Region(area), plan, gif, restore, cx);
    }

    pub fn begin_window_recording(&mut self, plan: Arc<Config>, gif: bool, cx: &mut Cx) {
        // Resolve once, before minimizing RustX or presenting the countdown.
        // Neither the foreground window nor its title is consulted again.
        let window = match RecordingWindow::active() {
            Ok(window) => window,
            Err(error) => return self.fail(error, cx),
        };
        let restore = native::hide(self.window);
        if restore {
            native::minimize(self.window);
        }
        self.queue_recording(Source::Window(window), plan, gif, restore, cx);
    }

    fn queue_recording(
        &mut self,
        area: Source,
        plan: Arc<Config>,
        gif: bool,
        restore: bool,
        cx: &mut Cx,
    ) {
        if plan.record_delay_ms == 0 {
            return self.start_recording(area, plan, gif, restore, cx);
        }
        let (tx, rx) = async_channel::bounded(1);
        self.countdown = Some(tx.clone());
        self.busy = true;
        self.message(tr!("Waiting to record…", "До начала записи…"), cx);
        let countdown =
            crate::view::countdown::wait(cx, area.rect(), gif, plan.record_delay_ms, tx, rx);
        cx.spawn(async move |weak, cx| {
            let result = countdown.await;
            let _ = weak.update(cx, move |s, cx| {
                s.busy = false;
                s.countdown = None;
                if matches!(result, Ok(true)) {
                    if native::hide(s.window) {
                        native::minimize(s.window);
                    }
                    return s.start_recording(area, plan, gif, restore, cx);
                }
                if restore || result.is_err() {
                    native::show(s.window);
                }
                match result {
                    Err(error) => s.fail(error, cx),
                    _ => s.message(tr!("Recording cancelled", "Запись отменена"), cx),
                }
            });
        })
        .detach();
    }

    fn start_recording(
        &mut self,
        area: Source,
        plan: Arc<Config>,
        gif: bool,
        restore: bool,
        cx: &mut Cx,
    ) {
        let (controls, events) =
            match Controls::start(area.rect(), area.window(), plan.clone(), gif) {
                Ok(session) => session,
                Err(error) => {
                    if restore {
                        native::show(self.window);
                    }
                    return self.fail(error, cx);
                }
            };
        self.recording = Some(controls);
        self.message(tr!("Starting recording…", "Запускаю запись…"), cx);
        cx.spawn(async move |weak, cx| {
            let result = loop {
                let event = match events.recv().await {
                    Ok(Event::Done(result)) => break result,
                    Ok(event) => event,
                    Err(_) => {
                        break Err(anyhow::anyhow!(tr!(
                            "Recorder stopped unexpectedly",
                            "Запись прервалась"
                        )));
                    }
                };
                if weak
                    .update(cx, |s, cx| {
                        let Some(rec) = &mut s.recording else {
                            return;
                        };
                        match event {
                            Event::Running => {
                                rec.paused = false;
                                rec.pending = false;
                                if let Source::Region(original) = &area {
                                    s.last = Some(if original.rect == rec.area {
                                        original.clone()
                                    } else {
                                        Remembered::live(rec.area)
                                    });
                                    s.recording_highlights(
                                        plan.record_highlight.then_some(plan.highlighter),
                                        cx,
                                    );
                                    s.message(tr!("Recording in progress", "Идёт запись"), cx)
                                } else {
                                    s.message(
                                        tr!(
                                            "Recording window · keep it visible and at the same size",
                                            "Идёт запись окна · не сворачивайте и не меняйте размер"
                                        ),
                                        cx,
                                    )
                                }
                            }
                            Event::Tick(seconds) => {
                                rec.seconds = seconds;
                                cx.notify();
                            }
                            Event::RenderingGif => {
                                rec.pending = true;
                                s.recording_highlights(None, cx);
                                if restore {
                                    native::show(s.window);
                                }
                                s.message(
                                    tr!(
                                        "Building GIF palette and saving…",
                                        "Подбор палитры и сохранение GIF…"
                                    ),
                                    cx,
                                );
                            }
                            Event::GifProgress(percent) => s.message(
                                tr_format!(
                                    "Saving GIF · {percent}%",
                                    "Сохранение GIF · {percent}%"
                                ),
                                cx,
                            ),
                            Event::Paused(seconds) => {
                                rec.seconds = seconds;
                                rec.paused = true;
                                rec.pending = false;
                                if rec.confirm {
                                    native::show(s.window);
                                }
                                let reframe = std::mem::take(&mut rec.reframe);
                                s.recording_highlights(None, cx);
                                if reframe {
                                    s.reframe_recording(cx)
                                } else {
                                    s.message(tr!("Recording paused", "Запись приостановлена"), cx)
                                }
                            }
                            Event::Done(_) => unreachable!(),
                        }
                    })
                    .is_err()
                {
                    return;
                }
            };
            let _ = weak.update(cx, |s, cx| s.recording_highlights(None, cx));
            // Serialize post-capture tasks with other background transfers.
            while weak
                .update(cx, |s, cx| {
                    if let Some(rec) = &mut s.recording
                        && !rec.pending
                    {
                        rec.pending = true;
                        cx.notify();
                    }
                    s.busy
                })
                .unwrap_or(false)
            {
                cx.background_executor()
                    .timer(Duration::from_millis(150))
                    .await;
            }
            let _ = weak.update(cx, move |s, cx| {
                s.recording = None;
                match result {
                    Ok(Outcome::Saved(path)) => s.add(path, plan, true, false, cx),
                    Ok(Outcome::WindowLost(path)) => {
                        s.local_files(vec![path], cx);
                        let warning = tr!(
                            "Window closed, hidden or resized. Partial recording saved locally.",
                            "Окно закрыто, скрыто или изменило размер. Фрагмент сохранён локально."
                        );
                        if s.error {
                            s.fail(format!("{warning} · {}", s.status), cx);
                        } else {
                            s.fail(warning, cx);
                        }
                        if let Some(keys) = &s.keys {
                            keys.notice(warning);
                        }
                        if restore {
                            native::show_inactive(s.window);
                        }
                    }
                    Ok(Outcome::Discarded) => s.message(tr!("Recording discarded", "Запись удалена"), cx),
                    Err(error) => {
                        native::show(s.window);
                        s.fail(error, cx);
                    }
                }
            });
        })
        .detach();
    }
}
