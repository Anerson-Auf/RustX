use super::*;
use std::num::NonZeroUsize;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct ScrollWindow {
    root: RecordingWindow,
    target: NonZeroUsize,
    thread: u32,
    pid: u32,
    area: Rect,
    point: (i16, i16),
}

fn center(client: Rect, area: Rect) -> Option<(i16, i16)> {
    if area.w <= 1
        || area.h <= 1
        || area.x < client.x
        || area.y < client.y
        || area.x.checked_add(area.w)? > client.x.checked_add(client.w)?
        || area.y.checked_add(area.h)? > client.y.checked_add(client.h)?
    {
        return None;
    }
    Some((
        (area.x + area.w / 2).try_into().ok()?,
        (area.y + area.h / 2).try_into().ok()?,
    ))
}

fn pack((x, y): (i16, i16)) -> LPARAM {
    ((u32::from(y as u16) << 16) | u32::from(x as u16)) as LPARAM
}

fn intersects(area: Rect, bounds: RECT) -> bool {
    bounds.left < area.x.saturating_add(area.w)
        && bounds.right > area.x
        && bounds.top < area.y.saturating_add(area.h)
        && bounds.bottom > area.y
}

// A desktop grab includes overlapping tool windows, even click-through ones.
// Stop on an uncertain Z order instead of capturing a different application.
fn uncovered(root: HWND, area: Rect) -> bool {
    let mut above = root;
    for _ in 0..512 {
        unsafe {
            above = GetWindow(above, GW_HWNDPREV);
            if above.is_null() {
                return IsWindow(root) != 0;
            }
            if IsWindowVisible(above) == 0 || IsIconic(above) != 0 {
                continue;
            }
            let mut r = RECT::default();
            if GetWindowRect(above, &mut r) == 0 {
                return false;
            }
            if !intersects(area, r) {
                continue;
            }
            let mut hidden = 0u32;
            if DwmGetWindowAttribute(
                above,
                DWMWA_CLOAKED as u32,
                (&mut hidden as *mut u32).cast(),
                size_of::<u32>() as u32,
            ) != 0
                || hidden == 0
            {
                return false;
            }
        }
    }
    false
}

impl ScrollWindow {
    pub fn bind(root: RecordingWindow, area: Rect) -> Option<Self> {
        if cfg!(any(test, feature = "visual-tests")) || RecordingWindow::active().ok()? != root {
            return None;
        }
        area.validate().ok()?;
        let point = center(root.client, area)?;
        let hwnd = root.handle.get() as HWND;
        unsafe {
            let at = POINT {
                x: point.0.into(),
                y: point.1.into(),
            };
            let child = WindowFromPoint(at);
            let target = NonZeroUsize::new(child as usize)?;
            let mut pid = 0;
            let thread = GetWindowThreadProcessId(child, &mut pid);
            if pid == 0
                || pid == std::process::id()
                || thread == 0
                || GetAncestor(child, GA_ROOT) != hwnd
                || IsWindowVisible(child) == 0
                || IsWindowEnabled(child) == 0
                || IsWindowEnabled(hwnd) == 0
                || IsHungAppWindow(child) != 0
                || !uncovered(hwnd, area)
                || GetForegroundWindow() != hwnd
            {
                return None;
            }
            Some(Self {
                root,
                target,
                pid,
                thread,
                area,
                point,
            })
        }
    }

    pub fn valid(self) -> bool {
        Self::bind(self.root, self.area) == Some(self)
    }

    pub fn interacting() -> bool {
        [
            VK_CONTROL,
            VK_SHIFT,
            VK_MENU,
            VK_LWIN,
            VK_RWIN,
            VK_LBUTTON,
            VK_RBUTTON,
            VK_MBUTTON,
            VK_XBUTTON1,
            VK_XBUTTON2,
        ]
        .iter()
        .any(|key| unsafe { GetAsyncKeyState(*key as i32) < 0 })
    }

    pub fn down(self) -> bool {
        if !self.valid() || Self::interacting() || escape() {
            return false;
        }
        // One detent, no modifiers. Never move the pointer or inject global input.
        let delta = (-(WHEEL_DELTA as i16) as u16 as usize) << 16;
        unsafe {
            SendMessageTimeoutW(
                self.target.get() as HWND,
                WM_MOUSEWHEEL,
                delta,
                pack(self.point),
                SMTO_ABORTIFHUNG | SMTO_BLOCK | SMTO_ERRORONEXIT,
                180,
                null_mut(),
            ) != 0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wheel_center_is_signed_and_the_whole_selection_must_fit() {
        let client = Rect {
            x: -1920,
            y: -800,
            w: 1080,
            h: 800,
        };
        let area = Rect {
            x: -1800,
            y: -700,
            w: 800,
            h: 600,
        };
        let point = center(client, area).unwrap();
        assert_eq!(point, (-1400, -400));
        let raw = pack(point);
        assert_eq!((raw as i16, (raw >> 16) as i16), point);
        assert!(center(client, Rect { x: -1950, ..area }).is_none());
        assert!(center(client, Rect { h: 701, ..area }).is_none());
        for x in [i32::MAX, -50_000, 40_000] {
            let outside = Rect { x, ..area };
            assert!(center(outside, outside).is_none());
        }
    }
    #[test]
    fn even_a_small_overlay_inside_the_selection_blocks_scroll() {
        let area = Rect {
            x: -200,
            y: 40,
            w: 450,
            h: 500,
        };
        let mut overlay = RECT {
            left: 100,
            top: 60,
            right: 101,
            bottom: 63,
        };
        assert!(intersects(area, overlay));
        overlay.left = 250;
        overlay.right = 265;
        assert!(!intersects(area, overlay));
    }
}
