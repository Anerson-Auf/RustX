use super::*;
use std::sync::{
    Arc, Mutex, OnceLock,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use windows_sys::Win32::System::Threading::{CreateEventW, INFINITE, SetEvent};

#[cfg(not(test))]
const CLASS: *const u16 = windows_sys::w!("RustX.Tray.Host");
#[cfg(test)]
const CLASS: *const u16 = windows_sys::w!("RustX.Tray.TestHost");
const TRAY_EVENT: u32 = WM_APP + 37;
const TRAY_NOTICE: u32 = WM_APP + 38;
const REBIND: u32 = WM_APP + 39;
const RESTART: u32 = WM_APP + 40;

#[derive(Debug, PartialEq, Eq)]
enum Launch {
    Start,
    Restore,
    Ignore,
}

fn launch(existing: bool, background: bool) -> Launch {
    match (existing, background) {
        (false, _) => Launch::Start,
        (true, false) => Launch::Restore,
        (true, true) => Launch::Ignore,
    }
}

fn tray_job(message: u32, shift: bool) -> Option<&'static str> {
    match message {
        WM_LBUTTONUP | windows_sys::Win32::UI::Shell::NIN_BALLOONUSERCLICK => Some("Restore"),
        WM_RBUTTONUP if shift => Some("RectangleRegion"),
        WM_RBUTTONUP => Some("ToggleTrayMenu"),
        _ => None,
    }
}

// The auto-reset event also remembers a second launch before GPUI creates any windows.
pub struct Instance(isize);
impl Instance {
    pub fn claim(background: bool) -> Option<Self> {
        unsafe {
            let signal = CreateEventW(null(), 0, 0, windows_sys::w!("Local\\RustX.Activate.v1"));
            let existing = !signal.is_null() && GetLastError() == ERROR_ALREADY_EXISTS;
            let instance = Self(signal as isize);
            match launch(existing, background) {
                Launch::Start => Some(instance),
                Launch::Ignore => None,
                Launch::Restore => {
                    let host = FindWindowW(CLASS, null());
                    let mut pid = 0;
                    if !host.is_null() && GetWindowThreadProcessId(host, &mut pid) != 0 && pid != 0
                    {
                        AllowSetForegroundWindow(pid);
                    }
                    SetEvent(signal);
                    None
                }
            }
        }
    }
}
impl Drop for Instance {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe {
                CloseHandle(self.0 as HANDLE);
            }
        }
    }
}

fn taskbar_created() -> u32 {
    static MESSAGE: OnceLock<u32> = OnceLock::new();
    *MESSAGE.get_or_init(|| unsafe { RegisterWindowMessageW(windows_sys::w!("TaskbarCreated")) })
}

unsafe extern "system" fn tray_proc(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if message == taskbar_created() {
            PostThreadMessageW(GetCurrentThreadId(), RESTART, 0, 0);
            return 0;
        }
        if message == TRAY_EVENT {
            PostThreadMessageW(GetCurrentThreadId(), TRAY_EVENT, w, l);
            return 0;
        }
        if message == WM_CLOSE {
            return 0;
        }
        DefWindowProcW(hwnd, message, w, l)
    }
}

struct Tray(windows_sys::Win32::UI::Shell::NOTIFYICONDATAW);
impl Tray {
    fn notice(&self, text: &str) {
        use windows_sys::Win32::UI::Shell::*;
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.0.hWnd,
            uID: self.0.uID,
            uFlags: NIF_INFO,
            dwInfoFlags: NIIF_INFO | NIIF_NOSOUND | NIIF_RESPECT_QUIET_TIME,
            ..Default::default()
        };
        for (dst, c) in data.szInfoTitle.iter_mut().zip("RustX".encode_utf16()) {
            *dst = c;
        }
        for (dst, c) in data.szInfo.iter_mut().take(255).zip(text.encode_utf16()) {
            *dst = c;
        }
        unsafe {
            Shell_NotifyIconW(NIM_MODIFY, &data);
        }
    }

    fn new() -> Option<Self> {
        use windows_sys::Win32::UI::Shell::*;
        // The window belongs to the worker. Its class belongs to the process.
        static CLASS_ATOM: OnceLock<u16> = OnceLock::new();
        unsafe {
            let module = GetModuleHandleW(null());
            if taskbar_created() == 0
                || *CLASS_ATOM.get_or_init(|| {
                    RegisterClassW(&WNDCLASSW {
                        lpfnWndProc: Some(tray_proc),
                        hInstance: module,
                        lpszClassName: CLASS,
                        ..Default::default()
                    })
                }) == 0
            {
                return None;
            }
            // Message-only windows do not receive Explorer's TaskbarCreated broadcast.
            let window = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                CLASS,
                windows_sys::w!("RustX.Tray"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                module,
                null(),
            );
            if window.is_null() {
                return None;
            }
            let icon = LoadImageW(module, 1usize as _, IMAGE_ICON, 16, 16, LR_SHARED);
            let mut data = NOTIFYICONDATAW {
                cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: window,
                uID: 1,
                uFlags: NIF_ICON | NIF_TIP | NIF_MESSAGE,
                uCallbackMessage: TRAY_EVENT,
                hIcon: icon,
                ..Default::default()
            };
            for (dst, c) in data.szTip.iter_mut().zip(
                tr!(
                    "RustX · click to open · right-click for actions · Shift + right-click for region",
                    "RustX · открыть окно · ПКМ — действия · Shift + ПКМ — область"
                )
                .encode_utf16(),
            ) {
                *dst = c
            }
            if icon.is_null() {
                DestroyWindow(window);
                return None;
            }
            #[cfg(test)]
            {
                data.uFlags &= !NIF_TIP;
                tests::HOST.store(window as isize, Ordering::Release);
            }
            Some(Self(data))
        }
    }
}
impl Drop for Tray {
    fn drop(&mut self) {
        use windows_sys::Win32::UI::Shell::*;
        unsafe {
            let _removed = Shell_NotifyIconW(NIM_DELETE, &self.0);
            let _closed = DestroyWindow(self.0.hWnd);
            #[cfg(test)]
            if _removed != 0 && _closed != 0 {
                tests::HOST.store(0, Ordering::Release);
            }
        }
    }
}

pub enum DesktopEvent {
    Shortcut(Shortcut),
    Action(&'static str),
    Bindings(Vec<usize>),
    Tray(bool),
}

#[derive(Default)]
struct Bindings {
    items: Vec<Shortcut>,
    paused: bool,
}
impl Bindings {
    fn new(bindings: &[Binding], paused: bool) -> Self {
        Self {
            items: bindings.iter().map(Shortcut::from).collect(),
            paused,
        }
    }
    fn install(&self) -> Vec<usize> {
        self.register(|i, m, k| unsafe { RegisterHotKey(null_mut(), i as i32, m, k) != 0 })
    }
    fn register(&self, mut register: impl FnMut(usize, u32, u32) -> bool) -> Vec<usize> {
        let mut failed = vec![];
        for (i, key) in self.items.iter().enumerate() {
            if self.paused && key.job != "DisableHotkeys" {
                continue;
            }
            if !combo(&key.keys).is_some_and(|(m, k)| register(i, m, k)) {
                failed.push(i)
            }
        }
        failed
    }
    fn clear(&self) {
        for i in 0..self.items.len() {
            unsafe {
                UnregisterHotKey(null_mut(), i as i32);
            }
        }
    }
}

pub struct Hotkeys {
    tid: u32,
    worker: Option<thread::JoinHandle<()>>,
    notices: mpsc::SyncSender<String>,
    events: async_channel::Sender<DesktopEvent>,
    pending: Arc<Mutex<Option<Bindings>>>,
    ready: Arc<AtomicBool>,
}

impl Hotkeys {
    pub fn tray_ready(&self) -> bool {
        self.ready.load(Ordering::Acquire) && self.worker.as_ref().is_some_and(|w| !w.is_finished())
    }
    pub fn notice(&self, text: &str) {
        if self.tray_ready() && self.notices.try_send(text.to_owned()).is_ok() {
            unsafe {
                PostThreadMessageW(self.tid, TRAY_NOTICE, 0, 0);
            }
        }
    }
    pub fn bind(&self, bindings: &[Binding], paused: bool) {
        *self.pending.lock().unwrap() = Some(Bindings::new(bindings, paused));
        unsafe {
            PostThreadMessageW(self.tid, REBIND, 0, 0);
        }
    }
    pub fn start(
        instance: Instance,
        events: async_channel::Sender<DesktopEvent>,
        bindings: &[Binding],
        paused: bool,
    ) -> Result<Self> {
        let (notices, inbox) = mpsc::sync_channel::<String>(2);
        let (tx, rx) = mpsc::channel();
        let pending = Arc::new(Mutex::new(None::<Bindings>));
        let ready = Arc::new(AtomicBool::new(false));
        let state = Worker {
            instance,
            inbox,
            pending: pending.clone(),
            ready: ready.clone(),
            events: events.clone(),
        };
        let keys = Bindings::new(bindings, paused);
        let worker = thread::Builder::new()
            .name("RustX shortcuts".into())
            .spawn(move || state.run(tx, keys))?;
        let tid = rx.recv()?;
        Ok(Self {
            tid,
            worker: Some(worker),
            notices,
            events,
            pending,
            ready,
        })
    }
}
impl Drop for Hotkeys {
    fn drop(&mut self) {
        self.events.close();
        unsafe {
            PostThreadMessageW(self.tid, WM_QUIT, 0, 0);
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

struct Worker {
    instance: Instance,
    inbox: mpsc::Receiver<String>,
    events: async_channel::Sender<DesktopEvent>,
    pending: Arc<Mutex<Option<Bindings>>>,
    ready: Arc<AtomicBool>,
}

const RETRIES: u8 = 8;
fn retry(remaining: &mut u8, added: bool) -> bool {
    if added || *remaining == 0 {
        return false;
    }
    *remaining -= 1;
    true
}

impl Worker {
    fn report(&self, event: DesktopEvent) {
        let _ = self.events.send_blocking(event);
    }
    fn refresh(&self, tray: &Tray, remaining: &mut u8) {
        use windows_sys::Win32::UI::Shell::*;
        self.ready.store(false, Ordering::Release);
        unsafe {
            KillTimer(tray.0.hWnd, 1);
            // Explorer may announce a new taskbar while reloading a still-live icon.
            let added = Shell_NotifyIconW(NIM_ADD, &tray.0) != 0
                || Shell_NotifyIconW(NIM_MODIFY, &tray.0) != 0;
            if retry(remaining, added) && SetTimer(tray.0.hWnd, 1, 1000, None) != 0 {
                return;
            }
            self.ready.store(added, Ordering::Release);
            self.report(DesktopEvent::Tray(added));
        }
    }
    fn run(self, started: mpsc::Sender<u32>, mut keys: Bindings) {
        unsafe {
            let mut msg = MSG::default();
            PeekMessageW(&mut msg, null_mut(), 0, 0, PM_NOREMOVE);
            if started.send(GetCurrentThreadId()).is_err() {
                return;
            }
            self.report(DesktopEvent::Bindings(keys.install()));
            let tray = Tray::new();
            let mut remaining = RETRIES;
            if let Some(icon) = &tray {
                self.refresh(icon, &mut remaining);
            } else {
                self.report(DesktopEvent::Tray(false));
            }
            let signal = self.instance.0 as HANDLE;
            let count = u32::from(!signal.is_null());
            'pump: loop {
                // Idle residents sleep until an activation, a hotkey or a shell message.
                let wait = MsgWaitForMultipleObjectsEx(
                    count,
                    &signal,
                    INFINITE,
                    QS_ALLINPUT,
                    MWMO_INPUTAVAILABLE,
                );
                if wait == WAIT_FAILED {
                    self.ready.store(false, Ordering::Release);
                    self.report(DesktopEvent::Tray(false));
                    break;
                }
                if count != 0 && wait == WAIT_OBJECT_0 {
                    self.report(DesktopEvent::Action("Restore"));
                }
                while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    match msg.message {
                        WM_QUIT => break 'pump,
                        REBIND => {
                            let next = self.pending.lock().unwrap().take();
                            if let Some(next) = next {
                                keys.clear();
                                keys = next;
                                self.report(DesktopEvent::Bindings(keys.install()));
                            }
                        }
                        WM_HOTKEY => {
                            if let Some(key) = keys.items.get(msg.wParam)
                                && self.events.len() < 2
                            {
                                let _ = self.events.try_send(DesktopEvent::Shortcut(key.clone()));
                            }
                        }
                        TRAY_NOTICE => {
                            if let (Some(icon), Ok(text)) = (&tray, self.inbox.try_recv()) {
                                icon.notice(&text);
                            }
                        }
                        TRAY_EVENT if msg.hwnd.is_null() => {
                            let message = msg.lParam as u32;
                            let shift =
                                message == WM_RBUTTONUP && GetAsyncKeyState(VK_SHIFT as i32) < 0;
                            if let Some(job) = tray_job(message, shift) {
                                self.report(DesktopEvent::Action(job));
                            }
                        }
                        RESTART | WM_TIMER => {
                            if let Some(icon) = &tray
                                && (msg.message == RESTART
                                    || (msg.hwnd == icon.0.hWnd && msg.wParam == 1))
                            {
                                if msg.message == RESTART {
                                    remaining = RETRIES;
                                }
                                self.refresh(icon, &mut remaining);
                            }
                        }
                        _ => {
                            DispatchMessageW(&msg);
                        }
                    }
                }
            }
            keys.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Bindings, Launch, RETRIES, Shortcut, launch, retry, tray_job};
    use std::sync::atomic::{AtomicIsize, Ordering};
    use windows_sys::Win32::UI::WindowsAndMessaging::{WM_LBUTTONUP, WM_MOUSEMOVE, WM_RBUTTONUP};

    // Cleared by Drop only after the shell and the hidden window acknowledge removal.
    pub(super) static HOST: AtomicIsize = AtomicIsize::new(0);

    #[test]
    #[ignore = "Windows desktop only: briefly registers a private tray icon twice"]
    fn isolated_tray_worker_lifecycle() {
        use super::{DesktopEvent, Hotkeys, Instance, TRAY_EVENT, taskbar_created};
        use std::{ptr::null, sync::mpsc, thread, time::Duration};
        use windows_sys::Win32::{
            Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HWND},
            System::Threading::{CreateEventW, SetEvent},
            UI::WindowsAndMessaging::{GetWindowThreadProcessId, IsWindowVisible, PostMessageW},
        };
        let (done, finished) = mpsc::channel();
        let test = thread::spawn(move || {
            for _ in 0..2 {
                let name: Vec<_> = format!("Local\\RustX.TrayTest.{}\0", uuid::Uuid::new_v4())
                    .encode_utf16()
                    .collect();
                let signal = unsafe { CreateEventW(null(), 0, 0, name.as_ptr()) };
                let instance = Instance(signal as isize);
                assert!(!signal.is_null());
                assert_ne!(unsafe { GetLastError() }, ERROR_ALREADY_EXISTS);
                let (tx, rx) = async_channel::bounded(8);
                let keys = Hotkeys::start(instance, tx, &[], false).unwrap();
                let next = || rx.recv_blocking().expect("tray worker quit unexpectedly");
                assert!(matches!(next(), DesktopEvent::Bindings(errors) if errors.is_empty()));
                assert!(matches!(next(), DesktopEvent::Tray(true)));
                assert!(keys.tray_ready());
                let hwnd = HOST.load(Ordering::Acquire) as HWND;
                let mut pid = 0;
                assert!(!hwnd.is_null());
                assert_eq!(
                    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) },
                    keys.tid
                );
                assert_eq!(pid, std::process::id());
                assert_eq!(unsafe { IsWindowVisible(hwnd) }, 0);

                // Send only to this worker. No system broadcast or activation of a real instance.
                assert_ne!(unsafe { SetEvent(signal) }, 0);
                assert!(matches!(next(), DesktopEvent::Action("Restore")));
                assert_ne!(
                    unsafe { PostMessageW(hwnd, TRAY_EVENT, 1, WM_LBUTTONUP as isize) },
                    0
                );
                assert!(matches!(next(), DesktopEvent::Action("Restore")));
                keys.bind(&[], true);
                assert!(matches!(next(), DesktopEvent::Bindings(errors) if errors.is_empty()));
                assert_ne!(unsafe { PostMessageW(hwnd, taskbar_created(), 0, 0) }, 0);
                assert!(matches!(next(), DesktopEvent::Tray(true)));
                assert_eq!(unsafe { IsWindowVisible(hwnd) }, 0);
                drop(keys); // WM_QUIT, worker join and NIM_DELETE
                assert_eq!(HOST.load(Ordering::Acquire), 0);
                assert!(rx.is_closed() && rx.is_empty());
            }
            done.send(()).unwrap();
        });
        if matches!(
            finished.recv_timeout(Duration::from_secs(22)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ) {
            panic!("tray worker did not finish in 22 seconds");
        }
        test.join().unwrap();
    }

    #[test]
    fn second_start_and_tray_clicks_restore_without_registering_twice() {
        assert_eq!(launch(false, true), Launch::Start);
        assert_eq!(launch(false, false), Launch::Start);
        assert_eq!(launch(true, true), Launch::Ignore);
        assert_eq!(launch(true, false), Launch::Restore);
        assert_eq!(tray_job(WM_LBUTTONUP, false), Some("Restore"));
        assert_eq!(
            tray_job(windows_sys::Win32::UI::Shell::NIN_BALLOONUSERCLICK, false),
            Some("Restore")
        );
        assert_eq!(tray_job(WM_RBUTTONUP, false), Some("ToggleTrayMenu"));
        assert_eq!(tray_job(WM_RBUTTONUP, true), Some("RectangleRegion"));
        assert_eq!(tray_job(WM_MOUSEMOVE, false), None);
    }

    #[test]
    fn resident_bindings_identify_conflicts_and_pause_independently() {
        let mut keys = Bindings {
            items: vec![
                Shortcut {
                    keys: "Control, F6".into(),
                    job: "RectangleRegion".into(),
                },
                Shortcut {
                    keys: "Control, F7".into(),
                    job: "DisableHotkeys".into(),
                },
            ],
            paused: false,
        };
        assert_eq!(keys.register(|i, _, _| i != 0), vec![0]);
        keys.paused = true;
        assert_eq!(keys.register(|_, _, _| false), vec![1]);
        assert!(
            Bindings::new(&[], true)
                .register(|_, _, _| unreachable!())
                .is_empty()
        );
    }

    #[test]
    fn explorer_restart_retries_are_finite_and_stop_on_success() {
        let mut remaining = RETRIES;
        for _ in 0..RETRIES {
            assert!(retry(&mut remaining, false));
        }
        assert!(!retry(&mut remaining, false));
        remaining = RETRIES;
        assert!(retry(&mut remaining, false));
        assert!(!retry(&mut remaining, true));
    }
}
