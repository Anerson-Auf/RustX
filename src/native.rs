use crate::config::Binding;
use anyhow::{Result, ensure};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    mem::size_of,
    ptr::{null, null_mut},
    thread,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId},
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

pub fn hwnd(window: &gpui_kit::Window) -> isize {
    let RawWindowHandle::Win32(handle) = HasWindowHandle::window_handle(window).unwrap().as_raw()
    else {
        unreachable!()
    };
    handle.hwnd.get()
}
pub fn icon(id: isize) {
    unsafe {
        for (kind, size) in [(ICON_BIG, 64), (ICON_SMALL, 16)] {
            let icon = LoadImageW(
                GetModuleHandleW(null()),
                1usize as _,
                IMAGE_ICON,
                size,
                size,
                LR_SHARED,
            );
            SendMessageW(id as _, WM_SETICON, kind as usize, icon as isize);
        }
    }
}
pub fn mouse_buttons() -> [bool; 3] {
    unsafe {
        let mut down =
            [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].map(|key| GetAsyncKeyState(key as i32) < 0);
        if GetSystemMetrics(SM_SWAPBUTTON) != 0 {
            down.swap(0, 1);
        }
        down
    }
}

// Keep the surface hidden unless Windows accepts all input pass-through flags.
pub fn click_through(id: isize) -> bool {
    unsafe {
        let flags = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
        let style = GetWindowLongW(id as _, GWL_EXSTYLE) as u32;
        SetWindowLongW(id as _, GWL_EXSTYLE, (style | flags) as i32);
        GetWindowLongW(id as _, GWL_EXSTYLE) as u32 & flags == flags
            && SetLayeredWindowAttributes(id as _, 0, 255, LWA_ALPHA) != 0
    }
}
pub fn place_highlighter(id: isize, at: (i32, i32), side: i32) -> bool {
    if cfg!(feature = "visual-tests") {
        return false;
    }
    unsafe {
        SetWindowPos(
            id as _,
            HWND_TOPMOST,
            at.0 - side / 2,
            at.1 - side / 2,
            side,
            side,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        ) != 0
    }
}
pub fn escape() -> bool {
    unsafe { GetAsyncKeyState(VK_ESCAPE as i32) < 0 }
}
pub fn hide(id: isize) -> bool {
    unsafe {
        if IsIconic(id as _) != 0 {
            return false;
        }
        ShowWindow(id as _, SW_HIDE) != 0
    }
}
pub fn show(id: isize) {
    unsafe {
        ShowWindow(id as _, SW_RESTORE);
        SetForegroundWindow(id as _);
    }
}
pub fn origin(id: isize) -> (i32, i32) {
    let mut r = RECT::default();
    unsafe {
        GetWindowRect(id as _, &mut r);
    }
    (r.left, r.top)
}
pub fn minimize(id: isize) {
    unsafe {
        ShowWindow(id as _, SW_SHOWMINNOACTIVE);
    }
}
pub fn place_pin(id: isize, r: Rect, top: bool) {
    unsafe {
        SetWindowPos(
            id as _,
            if top { HWND_TOPMOST } else { HWND_NOTOPMOST },
            r.x,
            r.y,
            r.w,
            r.h,
            SWP_NOACTIVATE,
        );
    }
}
pub fn overlay(id: isize, r: Rect) {
    unsafe {
        SetWindowPos(id as _, HWND_TOPMOST, r.x, r.y, r.w, r.h, SWP_SHOWWINDOW);
        SetForegroundWindow(id as _);
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}
impl Rect {
    pub fn validate(self) -> Result<()> {
        let d = desktop();
        ensure!(
            self.w > 1
                && self.h > 1
                && self.x >= d.x
                && self.y >= d.y
                && self.x.saturating_add(self.w) <= d.x + d.w
                && self.y.saturating_add(self.h) <= d.y + d.h,
            tr!(
                "Display layout changed. Select a region again",
                "Границы экрана изменились. Выберите область заново"
            )
        );
        Ok(())
    }
    pub fn from_points(a: (i32, i32), b: (i32, i32)) -> Self {
        Self {
            x: a.0.min(b.0),
            y: a.1.min(b.1),
            w: (a.0 - b.0).abs(),
            h: (a.1 - b.1).abs(),
        }
    }
    fn clip(r: RECT) -> Self {
        let d = desktop();
        let x = r.left.max(d.x);
        let y = r.top.max(d.y);
        Self {
            x,
            y,
            w: r.right.min(d.x + d.w) - x,
            h: r.bottom.min(d.y + d.h) - y,
        }
    }
}
pub fn desktop() -> Rect {
    unsafe {
        Rect {
            x: GetSystemMetrics(SM_XVIRTUALSCREEN),
            y: GetSystemMetrics(SM_YVIRTUALSCREEN),
            w: GetSystemMetrics(SM_CXVIRTUALSCREEN),
            h: GetSystemMetrics(SM_CYVIRTUALSCREEN),
        }
    }
}
pub fn cursor() -> (i32, i32) {
    let mut p = POINT::default();
    unsafe {
        GetCursorPos(&mut p);
    }
    (p.x, p.y)
}
pub fn position_cursor((x, y): (i32, i32)) {
    unsafe {
        SetCursorPos(x, y);
    }
}
pub fn monitor() -> Rect {
    let (x, y) = cursor();
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        GetMonitorInfoW(
            MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST),
            &mut info,
        );
    }
    Rect::clip(info.rcMonitor)
}
#[derive(Clone)]
pub enum CaptureSource {
    Display(Rect),
    Window {
        handle: isize,
        pid: u32,
        title: String,
    },
}
impl CaptureSource {
    pub fn label(&self) -> String {
        match self {
            Self::Display(r) => tr_format!(
                "Display · {} × {} · ({}, {})",
                "Монитор · {} × {} · ({}, {})",
                r.w,
                r.h,
                r.x,
                r.y
            ),
            Self::Window { title, .. } => title.clone(),
        }
    }
    pub fn current(&self) -> Result<Rect> {
        match self {
            Self::Window { handle, pid, .. } => unsafe {
                let hwnd = *handle as HWND;
                let mut owner = 0;
                GetWindowThreadProcessId(hwnd, &mut owner);
                ensure!(
                    owner == *pid
                        && IsWindowVisible(hwnd) != 0
                        && IsIconic(hwnd) == 0
                        && GetForegroundWindow() == hwnd,
                    tr!(
                        "The selected window lost focus",
                        "Выбранное окно больше не активно"
                    )
                );
                active()
            },
            Self::Display(r) => {
                r.validate()?;
                Ok(*r)
            }
        }
    }
    pub fn activate(&self) -> Result<Rect> {
        match self {
            Self::Display(r) => {
                r.validate()?;
                Ok(*r)
            }
            Self::Window { handle, pid, .. } => unsafe {
                let hwnd = *handle as HWND;
                let mut owner = 0;
                GetWindowThreadProcessId(hwnd, &mut owner);
                ensure!(
                    owner == *pid && IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0,
                    tr!("Window closed or minimized", "Окно закрыто или свёрнуто")
                );
                SetForegroundWindow(hwnd);
                ensure!(
                    GetForegroundWindow() == hwnd,
                    tr!(
                        "Could not bring the window to the front",
                        "Не удалось вывести окно на передний план"
                    )
                );
                active()
            },
        }
    }
}
pub fn sources(own: isize) -> Vec<CaptureSource> {
    unsafe extern "system" fn display(_: HMONITOR, _: HDC, r: *mut RECT, data: LPARAM) -> i32 {
        unsafe {
            let out = &mut *(data as *mut Vec<CaptureSource>);
            out.push(CaptureSource::Display(Rect::clip(*r)));
        }
        1
    }
    unsafe extern "system" fn window(hwnd: HWND, data: LPARAM) -> i32 {
        unsafe {
            let (own, out) = &mut *(data as *mut (isize, Vec<CaptureSource>));
            if hwnd as isize == *own
                || IsWindowVisible(hwnd) == 0
                || IsIconic(hwnd) != 0
                || GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0
            {
                return 1;
            }
            let mut cloaked: u32 = 0;
            DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED as u32,
                (&mut cloaked as *mut u32).cast(),
                size_of::<u32>() as u32,
            );
            if cloaked != 0 {
                return 1;
            }
            let mut buf = [0u16; 512];
            let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
            if n > 0 {
                let mut pid = 0;
                GetWindowThreadProcessId(hwnd, &mut pid);
                let title = String::from_utf16_lossy(&buf[..n as usize]);
                out.push(CaptureSource::Window {
                    handle: hwnd as isize,
                    pid,
                    title,
                });
            }
        }
        1
    }
    let mut list = (own, Vec::<CaptureSource>::new());
    unsafe {
        EnumDisplayMonitors(
            null_mut(),
            null(),
            Some(display),
            (&mut list.1 as *mut Vec<CaptureSource>) as isize,
        );
        EnumWindows(
            Some(window),
            (&mut list as *mut (isize, Vec<CaptureSource>)) as isize,
        );
    }
    list.1
}

pub fn active() -> Result<Rect> {
    let mut rect = RECT::default();
    unsafe {
        let win = GetForegroundWindow();
        ensure!(
            !win.is_null(),
            tr!("No active window", "Нет активного окна")
        );
        if DwmGetWindowAttribute(
            win,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            (&mut rect as *mut RECT).cast(),
            size_of::<RECT>() as u32,
        ) != 0
        {
            ensure!(
                GetWindowRect(win, &mut rect) != 0,
                tr!(
                    "Could not get window bounds",
                    "Не удалось определить границы окна"
                )
            );
        }
    }
    Ok(Rect::clip(rect))
}

pub fn grab(r: Rect, cursor: bool) -> Result<image::RgbImage> {
    ensure!(
        r.w > 0 && r.h > 0 && i64::from(r.w) * i64::from(r.h) <= 40_000_000,
        tr!("Select a smaller region", "Выберите меньшую область")
    );
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: r.w,
            biHeight: -r.h,
            biPlanes: 1,
            biBitCount: 24,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    let stride = ((r.w as usize * 3) + 3) & !3;
    let mut pixels = vec![0u8; stride * r.h as usize];
    unsafe {
        DwmFlush();
        let screen = GetDC(null_mut());
        ensure!(
            !screen.is_null(),
            tr!("Screen access unavailable", "Нет доступа к экрану")
        );
        let dc = CreateCompatibleDC(screen);
        let bitmap = CreateCompatibleBitmap(screen, r.w, r.h);
        let old = SelectObject(dc, bitmap);
        let ok = !old.is_null()
            && BitBlt(dc, 0, 0, r.w, r.h, screen, r.x, r.y, SRCCOPY | CAPTUREBLT) != 0;
        if ok && cursor {
            let mut ci = CURSORINFO {
                cbSize: size_of::<CURSORINFO>() as u32,
                ..Default::default()
            };
            let mut icon = ICONINFO::default();
            if GetCursorInfo(&mut ci) != 0
                && ci.flags == CURSOR_SHOWING
                && GetIconInfo(ci.hCursor, &mut icon) != 0
            {
                DrawIconEx(
                    dc,
                    ci.ptScreenPos.x - r.x - icon.xHotspot as i32,
                    ci.ptScreenPos.y - r.y - icon.yHotspot as i32,
                    ci.hCursor,
                    0,
                    0,
                    0,
                    null_mut(),
                    DI_NORMAL,
                );
                DeleteObject(icon.hbmMask);
                if !icon.hbmColor.is_null() {
                    DeleteObject(icon.hbmColor);
                }
            }
        }
        SelectObject(dc, old);
        let read = ok
            && GetDIBits(
                dc,
                bitmap,
                0,
                r.h as u32,
                pixels.as_mut_ptr().cast(),
                &mut info,
                DIB_RGB_COLORS,
            ) == r.h;
        DeleteObject(bitmap);
        DeleteDC(dc);
        ReleaseDC(null_mut(), screen);
        ensure!(
            read,
            tr!("Could not capture screen", "Не удалось захватить экран")
        );
    }
    let width = r.w as usize * 3;
    if width != stride {
        for row in 1..r.h as usize {
            pixels.copy_within(row * stride..row * stride + width, row * width)
        }
        pixels.truncate(width * r.h as usize);
    }
    for pixel in pixels.as_chunks_mut::<3>().0 {
        pixel.swap(0, 2)
    }
    Ok(image::RgbImage::from_raw(r.w as u32, r.h as u32, pixels).unwrap())
}

pub fn combo(s: &str) -> Option<(u32, u32)> {
    let mut mods = MOD_NOREPEAT;
    let mut key = None;
    for part in s.split([',', '+']) {
        match part.trim().to_ascii_uppercase().as_str() {
            "CONTROL" | "CTRL" => mods |= MOD_CONTROL,
            "SHIFT" => mods |= MOD_SHIFT,
            "ALT" => mods |= MOD_ALT,
            "WIN" => mods |= MOD_WIN,
            s if key.is_none() => {
                key = Some(match s {
                    "PRINTSCREEN" | "SNAPSHOT" => VK_SNAPSHOT as u32,
                    "INSERT" => VK_INSERT as u32,
                    "PAUSE" => VK_PAUSE as u32,
                    s if s.len() == 1 && s.as_bytes()[0].is_ascii_alphanumeric() => {
                        s.as_bytes()[0] as u32
                    }
                    s if s.starts_with('F') => {
                        VK_F1 as u32
                            + s[1..]
                                .parse::<u32>()
                                .ok()
                                .filter(|n| (1..=24).contains(n))?
                            - 1
                    }
                    s if s.len() == 2 && s.starts_with('D') && s.as_bytes()[1].is_ascii_digit() => {
                        s.as_bytes()[1] as u32
                    }
                    _ => return None,
                })
            }
            _ => return None,
        }
    }
    let key = key?;
    if key <= 90 && mods == MOD_NOREPEAT && key != VK_SNAPSHOT as u32 {
        return None;
    }
    Some((mods, key))
}
const TRAY_EVENT: u32 = WM_APP + 37;
struct Tray(windows_sys::Win32::UI::Shell::NOTIFYICONDATAW);
impl Tray {
    fn new() -> Option<Self> {
        use windows_sys::Win32::UI::Shell::*;
        unsafe {
            let module = GetModuleHandleW(null());
            let window = CreateWindowExW(
                0,
                windows_sys::w!("STATIC"),
                windows_sys::w!("RustX.Tray"),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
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
                    "RustX · click to open · right-click to capture a region",
                    "RustX · открыть окно · ПКМ — выделить область"
                )
                .encode_utf16(),
            ) {
                *dst = c
            }
            if Shell_NotifyIconW(NIM_ADD, &data) == 0 {
                DestroyWindow(window);
                return None;
            }
            Some(Self(data))
        }
    }
}
impl Drop for Tray {
    fn drop(&mut self) {
        use windows_sys::Win32::UI::Shell::*;
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &self.0);
            DestroyWindow(self.0.hWnd);
        }
    }
}
pub struct Hotkeys {
    pub tray: bool,
    tid: u32,
    worker: Option<thread::JoinHandle<()>>,
}
impl Drop for Hotkeys {
    fn drop(&mut self) {
        unsafe {
            PostThreadMessageW(self.tid, WM_QUIT, 0, 0);
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
#[derive(Clone)]
pub struct Shortcut {
    pub keys: String,
    pub job: String,
}
impl From<&Binding> for Shortcut {
    fn from(source: &Binding) -> Self {
        Self {
            keys: source.keys.clone(),
            job: source.job.clone(),
        }
    }
}
pub fn register(
    bindings: &[Binding],
    sender: async_channel::Sender<Shortcut>,
) -> (Hotkeys, Vec<usize>) {
    let keys: Vec<_> = bindings.iter().map(Shortcut::from).collect();
    let (tx, rx) = std::sync::mpsc::channel();
    let worker = thread::spawn(move || unsafe {
        let mut msg = MSG::default();
        PeekMessageW(&mut msg, null_mut(), 0, 0, PM_NOREMOVE);
        let mut failed = vec![];
        for (i, key) in keys.iter().enumerate() {
            if !combo(&key.keys)
                .is_some_and(|(m, k)| RegisterHotKey(null_mut(), i as i32, m, k) != 0)
            {
                failed.push(i)
            }
        }
        let tray = Tray::new();
        if tx
            .send((GetCurrentThreadId(), failed, tray.is_some()))
            .is_err()
        {
            return;
        }
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if msg.message == TRAY_EVENT {
                let job = match msg.lParam as u32 {
                    WM_LBUTTONUP => "Restore",
                    WM_RBUTTONUP => "RectangleRegion",
                    _ => continue,
                };
                let _ = sender.try_send(Shortcut {
                    keys: String::new(),
                    job: job.into(),
                });
            }
            if msg.message == WM_HOTKEY
                && let Some(key) = keys.get(msg.wParam)
            {
                let _ = sender.try_send(key.clone());
            }
        }
        for i in 0..keys.len() {
            UnregisterHotKey(null_mut(), i as i32);
        }
    });
    let (tid, failed, tray) = rx.recv().unwrap();
    (
        Hotkeys {
            tid,
            tray,
            worker: Some(worker),
        },
        failed,
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hotkey_worker_retains_only_the_dispatch_pair() {
        let binding = Binding {
            keys: "Control, F8".into(),
            job: "RectangleRegion".into(),
            profile: Some(3),
            workflow: Default::default(),
        };
        let event = Shortcut::from(&binding);
        assert_eq!(event.keys, binding.keys);
        assert_eq!(event.job, binding.job);
        assert!(std::mem::size_of::<Shortcut>() < std::mem::size_of::<Binding>());
    }
    #[test]
    fn hotkey_names() {
        assert_eq!(
            combo("PrintScreen, Control"),
            Some((MOD_CONTROL | MOD_NOREPEAT, VK_SNAPSHOT as u32))
        );
        assert_eq!(combo("Ctrl+Shift+4"), combo("D4, Shift, Control"));
        assert_eq!(combo("A"), None);
    }
    #[test]
    fn reverse_drag() {
        assert_eq!(
            Rect::from_points((30, 200), (-51, 50)),
            Rect {
                x: -51,
                y: 50,
                w: 81,
                h: 150
            }
        );
    }
}
