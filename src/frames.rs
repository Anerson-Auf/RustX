use crate::native::{CaptureSource, Rect};
use anyhow::{Result, ensure};
use std::{collections::HashMap, mem::size_of, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    },
    UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Target {
    pub handle: isize,
    pub pid: u32,
    pub(crate) thread: u32,
}
#[derive(Clone)]
pub struct Info {
    pub id: Target,
    pub title: String,
    pub process: String,
    pub class: String,
    pub rect: Rect,
    pub client: Rect,
    pub dpi: u32,
    pub top: bool,
    pub borderless: bool,
}
impl Info {
    pub fn report(&self) -> String {
        let r = self.rect;
        let c = self.client;
        format!(
            "{}\r\n{} · PID {} · HWND {:#X}\r\n{}\r\n{} × {} @ {}, {} · {} DPI\r\n{} {} × {} @ {}, {}",
            self.title,
            self.process,
            self.id.pid,
            self.id.handle,
            self.class,
            r.w,
            r.h,
            r.x,
            r.y,
            self.dpi,
            tr!("Client", "Клиентская область"),
            c.w,
            c.h,
            c.x,
            c.y
        )
    }
}
#[derive(Clone, Copy)]
pub enum Change {
    Frame(bool),
    Top,
    Restore,
}

fn gone() -> &'static str {
    tr!(
        "Window no longer available. Refresh the list.",
        "Окно недоступно. Обновите список."
    )
}
fn denied() -> &'static str {
    tr!(
        "Windows or the app refused this change",
        "Windows или приложение отклонило изменение"
    )
}
fn bounds(r: RECT) -> Rect {
    Rect {
        x: r.left,
        y: r.top,
        w: r.right.saturating_sub(r.left),
        h: r.bottom.saturating_sub(r.top),
    }
}
fn text(h: HWND, class: bool) -> String {
    let mut buf = [0u16; 512];
    let len = unsafe {
        if class {
            GetClassNameW(h, buf.as_mut_ptr(), 512)
        } else {
            GetWindowTextW(h, buf.as_mut_ptr(), 512)
        }
    };
    String::from_utf16_lossy(&buf[..len.max(0) as usize])
}
fn process(pid: u32) -> String {
    let mut buf = [0u16; 1024];
    let mut n = buf.len() as u32;
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return String::new();
        }
        let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut n);
        CloseHandle(handle);
        if ok == 0 {
            return String::new();
        }
    }
    let path = String::from_utf16_lossy(&buf[..n as usize]);
    path.rsplit('\\').next().unwrap_or("").into()
}
impl Target {
    pub fn active() -> Result<Self> {
        Self::read(unsafe { GetForegroundWindow() })
    }
    pub fn under_pointer() -> Result<Self> {
        let (x, y) = crate::native::cursor();
        Self::read(unsafe { GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT) })
    }
    fn read(h: HWND) -> Result<Self> {
        let mut pid = 0;
        let thread = unsafe { GetWindowThreadProcessId(h, &mut pid) };
        ensure!(pid != 0 && thread != 0, gone());
        let target = Self {
            handle: h as isize,
            pid,
            thread,
        };
        target.checked()?;
        Ok(target)
    }
    fn valid(self) -> bool {
        let mut pid = 0;
        let tid = unsafe { GetWindowThreadProcessId(self.handle as HWND, &mut pid) };
        tid != 0 && self.thread == tid && self.pid == pid
    }
    fn checked(self) -> Result<HWND> {
        let h = self.handle as HWND;
        ensure!(self.valid(), gone());
        // Only the test fixture may manipulate a hidden window in this process.
        if cfg!(test) && self.pid == std::process::id() {
            return Ok(h);
        }
        unsafe {
            ensure!(
                self.pid != std::process::id()
                    && h != GetShellWindow()
                    && h != GetDesktopWindow()
                    && GetAncestor(h, GA_ROOT) == h
                    && GetWindowLongW(h, GWL_STYLE) as u32 & WS_CHILD == 0
                    && !matches!(
                        text(h, true).as_str(),
                        "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
                    ),
                tr!("Choose an application window", "Выберите окно приложения")
            );
            ensure!(IsWindowVisible(h) != 0 && IsIconic(h) == 0, gone());
            ensure!(
                IsHungAppWindow(h) == 0,
                tr!("Window is not responding", "Окно не отвечает")
            );
        }
        Ok(h)
    }
    pub fn source(self, title: String) -> CaptureSource {
        CaptureSource::Window {
            handle: self.handle,
            pid: self.pid,
            title,
        }
    }
}
pub fn list(own: isize) -> Vec<(Target, String)> {
    crate::native::sources(own)
        .into_iter()
        .filter_map(|src| {
            let CaptureSource::Window { handle, pid, title } = src else {
                return None;
            };
            if pid == std::process::id() {
                return None;
            }
            let target = Target::read(handle as HWND).ok()?;
            (target.pid == pid).then_some((target, title))
        })
        .take(256)
        .collect()
}

const FRAME: u32 = WS_CAPTION | WS_THICKFRAME;
const EDGES: u32 = WS_EX_DLGMODALFRAME | WS_EX_CLIENTEDGE | WS_EX_STATICEDGE | WS_EX_WINDOWEDGE;
const MARK: windows_sys::core::PCWSTR = windows_sys::w!("RustX.WindowState.431EDC06");
fn style(h: HWND, index: i32) -> u32 {
    unsafe { GetWindowLongW(h, index) as u32 }
}
fn replace(h: HWND, index: i32, mask: u32, bits: u32) -> Result<()> {
    let current = style(h, index);
    let next = (current & !mask) | (bits & mask);
    if current != next {
        unsafe {
            SetWindowLongW(h, index, next as i32);
        }
        ensure!(style(h, index) & mask == bits & mask, denied());
    }
    Ok(())
}
fn top(h: HWND, enabled: bool) -> Result<()> {
    let after = if enabled {
        HWND_TOPMOST
    } else {
        HWND_NOTOPMOST
    };
    ensure!(
        unsafe {
            SetWindowPos(
                h,
                after,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            )
        } != 0,
        denied()
    );
    ensure!(
        (style(h, GWL_EXSTYLE) & WS_EX_TOPMOST != 0) == enabled,
        denied()
    );
    Ok(())
}
fn place(h: HWND, r: Rect) -> Result<()> {
    ensure!(
        unsafe {
            SetWindowPos(
                h,
                null_mut(),
                r.x,
                r.y,
                r.w,
                r.h,
                SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_FRAMECHANGED,
            )
        } != 0,
        denied()
    );
    Ok(())
}
fn rect(h: HWND) -> Result<Rect> {
    let mut r = RECT::default();
    ensure!(unsafe { GetWindowRect(h, &mut r) } != 0, gone());
    Ok(bounds(r))
}
struct Prior {
    style: u32,
    edges: u32,
    rect: Rect,
    placement: WINDOWPLACEMENT,
}
impl Prior {
    fn read(h: HWND) -> Result<Self> {
        let mut placement = WINDOWPLACEMENT {
            length: size_of::<WINDOWPLACEMENT>() as u32,
            ..Default::default()
        };
        ensure!(
            unsafe { GetWindowPlacement(h, &mut placement) } != 0,
            gone()
        );
        Ok(Self {
            style: style(h, GWL_STYLE),
            edges: style(h, GWL_EXSTYLE),
            rect: rect(h)?,
            placement,
        })
    }
    fn apply(&self, h: HWND, work: bool) -> Result<()> {
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        ensure!(
            unsafe { GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut info) }
                != 0,
            gone()
        );
        if self.style & WS_MAXIMIZE != 0 {
            let mut normal = self.placement;
            normal.showCmd = SW_SHOWNOACTIVATE as u32;
            ensure!(unsafe { SetWindowPlacement(h, &normal) } != 0, denied());
        }
        replace(h, GWL_STYLE, FRAME, 0)?;
        replace(h, GWL_EXSTYLE, EDGES, 0)?;
        place(h, bounds(if work { info.rcWork } else { info.rcMonitor }))
    }
    fn restore(&self, h: HWND) -> Result<()> {
        replace(h, GWL_STYLE, FRAME, self.style)?;
        replace(h, GWL_EXSTYLE, EDGES, self.edges)?;
        if unsafe { IsIconic(h) != 0 || IsZoomed(h) != 0 } || self.style & WS_MAXIMIZE != 0 {
            let mut placement = self.placement;
            if unsafe { IsIconic(h) != 0 } {
                placement.showCmd = SW_SHOWMINNOACTIVE as u32;
            }
            if unsafe { IsWindowVisible(h) == 0 } {
                placement.showCmd = SW_HIDE as u32;
            }
            ensure!(unsafe { SetWindowPlacement(h, &placement) } != 0, denied());
            ensure!(
                unsafe {
                    SetWindowPos(
                        h,
                        null_mut(),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOSIZE | SWP_NOMOVE | SWP_FRAMECHANGED,
                    )
                } != 0,
                denied()
            );
            Ok(())
        } else {
            place(h, self.rect)
        }
    }
}

struct Saved {
    prior: Option<Prior>,
    top: Option<bool>,
    cookie: usize,
}
impl Saved {
    fn matches(&self, id: Target) -> bool {
        id.valid() && unsafe { GetPropW(id.handle as HWND, MARK) as usize == self.cookie }
    }
    fn begin(h: HWND) -> Result<Self> {
        ensure!(
            unsafe { GetPropW(h, MARK).is_null() },
            tr!("This window is already managed", "Этим окном уже управляют")
        );
        let cookie = (uuid::Uuid::new_v4().as_u128() as usize) | 1;
        ensure!(
            unsafe { SetPropW(h, MARK, cookie as HANDLE) } != 0,
            denied()
        );
        Ok(Self {
            prior: None,
            top: None,
            cookie,
        })
    }
    fn restore_frame(&mut self, h: HWND) -> Result<()> {
        if let Some(prior) = &self.prior {
            prior.restore(h)?;
            self.prior = None;
        }
        Ok(())
    }
    fn restore_top(&mut self, h: HWND) -> Result<()> {
        if let Some(enabled) = self.top {
            top(h, enabled)?;
            self.top = None;
        }
        Ok(())
    }
    fn change(&mut self, h: HWND, op: Change) -> Result<()> {
        match op {
            Change::Frame(_) if self.prior.is_some() => self.restore_frame(h),
            Change::Frame(work) => {
                self.prior = Some(Prior::read(h)?);
                if let Err(e) = self.prior.as_ref().unwrap().apply(h, work) {
                    let _ = self.restore_frame(h);
                    return Err(e);
                }
                Ok(())
            }
            Change::Top if self.top.is_some() => self.restore_top(h),
            Change::Top => {
                let before = style(h, GWL_EXSTYLE) & WS_EX_TOPMOST != 0;
                self.top = Some(before);
                if let Err(e) = top(h, !before) {
                    let _ = self.restore_top(h);
                    return Err(e);
                }
                Ok(())
            }
            Change::Restore => {
                let frame = self.restore_frame(h);
                let top = self.restore_top(h);
                frame.and(top)
            }
        }
    }
}

#[derive(Default)]
pub struct Session(HashMap<Target, Saved>);
impl Session {
    pub fn inspect(&mut self, id: Target) -> Result<Info> {
        let h = id.checked()?;
        self.0.retain(|id, s| s.matches(*id));
        let mut r = RECT::default();
        let mut origin = POINT::default();
        ensure!(
            unsafe { GetClientRect(h, &mut r) != 0 && ClientToScreen(h, &mut origin) != 0 },
            gone()
        );
        let mut client = bounds(r);
        client.x = origin.x;
        client.y = origin.y;
        let info = Info {
            id,
            title: text(h, false),
            process: process(id.pid),
            class: text(h, true),
            rect: rect(h)?,
            client,
            dpi: unsafe { GetDpiForWindow(h) },
            top: style(h, GWL_EXSTYLE) & WS_EX_TOPMOST != 0,
            borderless: self.0.get(&id).is_some_and(|s| s.prior.is_some()),
        };
        ensure!(id.valid(), gone());
        Ok(info)
    }
    pub fn change(&mut self, id: Target, op: Change) -> Result<()> {
        let h = id.checked()?;
        self.0.retain(|id, s| s.matches(*id));
        if let std::collections::hash_map::Entry::Vacant(slot) = self.0.entry(id) {
            if matches!(op, Change::Restore) {
                return Ok(());
            }
            slot.insert(Saved::begin(h)?);
        }
        let state = self.0.get_mut(&id).unwrap();
        ensure!(state.matches(id), gone());
        let result = state.change(h, op);
        if state.prior.is_none() && state.top.is_none() {
            if state.matches(id) {
                unsafe {
                    RemovePropW(h, MARK);
                }
            }
            self.0.remove(&id);
        }
        result
    }
    pub fn restore_all(&mut self) -> Result<()> {
        self.0.retain(|id, state| {
            if !state.matches(*id) {
                return false;
            }
            let h = id.handle as HWND;
            if unsafe { IsHungAppWindow(h) != 0 } || state.change(h, Change::Restore).is_err() {
                return true;
            }
            if state.matches(*id) {
                unsafe {
                    RemovePropW(h, MARK);
                }
            }
            false
        });
        ensure!(
            self.0.is_empty(),
            tr!(
                "Some windows could not be restored",
                "Не все окна удалось восстановить"
            )
        );
        Ok(())
    }
    pub fn count(&self) -> usize {
        self.0.len()
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.restore_all();
    }
}

#[cfg(feature = "visual-tests")]
pub fn sample() -> Info {
    Info {
        id: Target {
            handle: 0x101f0,
            pid: 7312,
            thread: 301,
        },
        title: "Example · Quarterly report and notes — Presentation".into(),
        process: "Slides.exe".into(),
        class: "PresentationWindow".into(),
        rect: Rect {
            x: -1300,
            y: 52,
            w: 1280,
            h: 864,
        },
        client: Rect {
            x: -1292,
            y: 84,
            w: 1264,
            h: 824,
        },
        dpi: 144,
        top: true,
        borderless: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Fixture(HWND);
    impl Fixture {
        fn new() -> Self {
            let h = unsafe {
                CreateWindowExW(
                    WS_EX_CLIENTEDGE,
                    windows_sys::w!("STATIC"),
                    windows_sys::w!("Hidden test surface"),
                    WS_OVERLAPPEDWINDOW,
                    72,
                    81,
                    542,
                    419,
                    null_mut(),
                    null_mut(),
                    windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(null_mut()),
                    null_mut(),
                )
            };
            assert!(!h.is_null());
            assert_eq!(unsafe { IsWindowVisible(h) }, 0);
            Self(h)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            unsafe {
                DestroyWindow(self.0);
            }
        }
    }
    #[test]
    fn border_and_top_changes_are_independent_and_reversible() {
        let Fixture(h) = &Fixture::new();
        let h = *h;
        let id = Target::read(h).unwrap();
        let initial = Prior::read(h).unwrap();
        {
            let mut session = Session::default();
            let info = session.inspect(id).unwrap();
            assert!(info.report().contains("Hidden test surface"));
            assert!(info.client.w > 0 && info.client.h > 0);
            session.change(id, Change::Frame(true)).unwrap();
            assert_eq!(style(h, GWL_STYLE) & FRAME, 0);
            assert!(session.inspect(id).unwrap().borderless);
            session.change(id, Change::Top).unwrap();
            assert_ne!(session.inspect(id).unwrap().top, info.top);
            session.change(id, Change::Frame(false)).unwrap();
            assert_eq!(rect(h).unwrap(), initial.rect);
            assert_eq!(style(h, GWL_STYLE) & FRAME, initial.style & FRAME);
            assert_eq!(style(h, GWL_EXSTYLE) & EDGES, initial.edges & EDGES);
            assert_eq!(session.count(), 1);
            session.change(id, Change::Restore).unwrap();
            assert_eq!(session.count(), 0);
            assert!(unsafe { GetPropW(h, MARK).is_null() });
            session.change(id, Change::Frame(false)).unwrap();
        }
        assert_eq!(rect(h).unwrap(), initial.rect);
        assert_eq!(style(h, GWL_STYLE) & FRAME, initial.style & FRAME);
        assert_eq!(
            style(h, GWL_EXSTYLE) & WS_EX_TOPMOST,
            initial.edges & WS_EX_TOPMOST
        );
        assert_eq!(unsafe { IsWindowVisible(h) }, 0);
    }
    #[test]
    fn stale_identity_or_lost_marker_cannot_restore_another_window() {
        let win = Fixture::new();
        let id = Target::read(win.0).unwrap();
        let mut session = Session::default();
        assert!(
            session
                .change(
                    Target {
                        pid: id.pid + 1,
                        ..id
                    },
                    Change::Top
                )
                .is_err()
        );
        session.change(id, Change::Frame(true)).unwrap();
        unsafe {
            RemovePropW(win.0, MARK);
        }
        session.restore_all().unwrap();
        assert_eq!(style(win.0, GWL_STYLE) & FRAME, 0);
        assert_eq!(session.count(), 0);
        drop(win);
        assert!(session.inspect(id).is_err());
    }
}
