use super::*;
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, RECT},
    Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
    UI::WindowsAndMessaging::*,
};

#[derive(Default)]
pub(crate) struct Targets(Vec<Target>);
struct Target {
    frame: Rect,
    controls: Vec<Rect>,
}
fn clip(raw: RECT, frame: Rect, desktop: Rect) -> Option<Rect> {
    let x = raw.left.max(frame.x);
    let y = raw.top.max(frame.y);
    let right = raw.right.min(frame.x + frame.w);
    let bottom = raw.bottom.min(frame.y + frame.h);
    if right.saturating_sub(x) < 4 || bottom.saturating_sub(y) < 4 {
        return None;
    }
    Some(Rect {
        x: x - desktop.x,
        y: y - desktop.y,
        w: right - x,
        h: bottom - y,
    })
}
impl Targets {
    pub(super) fn at(&self, p: Pt, parent: bool) -> Option<Rect> {
        let contains = |r: Rect| (r.x..r.x + r.w).contains(&p.0) && (r.y..r.y + r.h).contains(&p.1);
        let win = self.0.iter().find(|win| contains(win.frame))?;
        if parent {
            return Some(win.frame);
        }
        Some(
            win.controls
                .iter()
                .copied()
                .filter(|&r| contains(r))
                .min_by_key(|r| i64::from(r.w) * i64::from(r.h))
                .unwrap_or(win.frame),
        )
    }
    // Snapshot bounds before the capture overlay exists. No window names,
    // handles or accessibility data are retained in the editor.
    pub(super) fn snapshot(desktop: Rect, controls: bool) -> Self {
        struct Collector {
            desktop: Rect,
            targets: Targets,
            remaining: usize,
        }
        unsafe extern "system" fn child(hwnd: HWND, data: LPARAM) -> i32 {
            unsafe {
                let c = &mut *(data as *mut Collector);
                if c.remaining == 0 {
                    return 0;
                }
                c.remaining -= 1;
                let Some(win) = c.targets.0.last_mut() else {
                    return 0;
                };
                let mut raw = RECT::default();
                if IsWindowVisible(hwnd) != 0 && GetWindowRect(hwnd, &mut raw) != 0 {
                    let frame = Rect {
                        x: win.frame.x + c.desktop.x,
                        y: win.frame.y + c.desktop.y,
                        ..win.frame
                    };
                    if let Some(rect) = clip(raw, frame, c.desktop)
                        && rect != win.frame
                    {
                        win.controls.push(rect)
                    }
                }
                1
            }
        }
        unsafe extern "system" fn window(hwnd: HWND, data: LPARAM) -> i32 {
            unsafe {
                if hwnd == GetShellWindow()
                    || hwnd == GetDesktopWindow()
                    || IsWindowVisible(hwnd) == 0
                    || IsIconic(hwnd) != 0
                    || GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT != 0
                {
                    return 1;
                }
                let mut cloaked = 0u32;
                let mut class = [0u16; 64];
                let count = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32);
                let class = &class[..count.max(0) as usize];
                if class.iter().copied().eq("WorkerW".encode_utf16())
                    || class.iter().copied().eq("Progman".encode_utf16())
                {
                    return 1;
                }
                DwmGetWindowAttribute(
                    hwnd,
                    DWMWA_CLOAKED as u32,
                    (&mut cloaked as *mut u32).cast(),
                    size_of::<u32>() as u32,
                );
                if cloaked != 0 {
                    return 1;
                }
                let mut raw = RECT::default();
                if DwmGetWindowAttribute(
                    hwnd,
                    DWMWA_EXTENDED_FRAME_BOUNDS as u32,
                    (&mut raw as *mut RECT).cast(),
                    size_of::<RECT>() as u32,
                ) != 0
                    && GetWindowRect(hwnd, &mut raw) == 0
                {
                    return 1;
                }
                let c = &mut *(data as *mut Collector);
                if c.targets.0.len() >= 256 {
                    return 0;
                }
                if let Some(frame) = clip(raw, c.desktop, c.desktop) {
                    c.targets.0.push(Target {
                        frame,
                        controls: vec![],
                    });
                    if c.remaining > 0 {
                        EnumChildWindows(hwnd, Some(child), data);
                    }
                }
                1
            }
        }
        let mut c = Collector {
            desktop,
            targets: Targets::default(),
            remaining: if controls { 1024 } else { 0 },
        };
        unsafe {
            EnumWindows(Some(window), (&mut c as *mut Collector) as LPARAM);
        }
        c.targets
    }
}
pub(super) fn clicked(r: Rect, hit: Option<Rect>) -> Option<Rect> {
    hit.filter(|_| r.w <= 3 && r.h <= 3)
}
#[cfg(test)]
mod tests {
    use super::{RECT, Rect, Target, Targets, clicked, clip};
    #[test]
    fn front_window_wins_and_alt_skips_child_controls() {
        let frame = Rect {
            x: 40,
            y: 20,
            w: 380,
            h: 380,
        };
        let group = Rect {
            x: 60,
            y: 40,
            w: 100,
            h: 200,
        };
        let button = Rect {
            x: 70,
            y: 50,
            w: 60,
            h: 35,
        };
        let behind = Rect {
            x: 10,
            y: 50,
            w: 110,
            h: 200,
        };
        let list = Targets(vec![
            Target {
                frame,
                controls: vec![group, button],
            },
            Target {
                frame: behind,
                controls: vec![],
            },
        ]);
        assert_eq!(list.at((70, 50), false), Some(button));
        assert_eq!(list.at((70, 50), true), Some(frame));
        assert_eq!(list.at((130, 50), false), Some(group));
        assert_eq!(list.at((39, 50), false), Some(behind));
        assert_eq!(list.at((420, 50), false), None);
        assert_eq!(
            clicked(
                Rect {
                    w: 2,
                    h: 1,
                    ..frame
                },
                Some(frame)
            ),
            Some(frame)
        );
        assert_eq!(
            clicked(
                Rect {
                    w: 2,
                    h: 12,
                    ..frame
                },
                Some(frame)
            ),
            None
        );
    }
    #[test]
    fn negative_desktop_origin_and_clipped_children() {
        let d = Rect {
            x: -1920,
            y: -250,
            w: 4480,
            h: 1690,
        };
        let raw = RECT {
            left: -2100,
            top: -305,
            right: 60,
            bottom: 400,
        };
        assert_eq!(
            clip(raw, d, d),
            Some(Rect {
                x: 0,
                y: 0,
                w: 1980,
                h: 650
            })
        );
        let f = Rect {
            x: -100,
            y: 120,
            w: 200,
            h: 400,
        };
        assert_eq!(
            clip(raw, f, d),
            Some(Rect {
                x: 1820,
                y: 370,
                w: 160,
                h: 280
            })
        );
    }
}
