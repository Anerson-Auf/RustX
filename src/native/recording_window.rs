use super::*;
use crate::frames::Target;
use std::num::NonZeroUsize;

/// Bound to the initial client, never to its title or desktop coordinates.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct RecordingWindow {
    pub handle: NonZeroUsize,
    pid: u32,
    thread: u32,
    pub client: Rect,
}

impl RecordingWindow {
    pub fn active() -> Result<Self> {
        let target = Target::active()?;
        let Some(window) = NonZeroUsize::new(target.handle as usize).and_then(Self::read) else {
            anyhow::bail!(unavailable());
        };
        ensure!(
            window.pid == target.pid && window.thread == target.thread,
            unavailable()
        );
        Ok(window)
    }

    fn read(handle: NonZeroUsize) -> Option<Self> {
        let hwnd = handle.get() as HWND;
        let mut pid = 0;
        let mut bounds = RECT::default();
        let mut origin = POINT::default();
        let mut cloaked = 0u32;
        unsafe {
            let thread = GetWindowThreadProcessId(hwnd, &mut pid);
            if thread == 0
                || pid == 0
                || pid == std::process::id()
                || IsWindowVisible(hwnd) == 0
                || IsIconic(hwnd) != 0
                || DwmGetWindowAttribute(
                    hwnd,
                    DWMWA_CLOAKED as u32,
                    (&mut cloaked as *mut u32).cast(),
                    size_of::<u32>() as u32,
                ) != 0
                || cloaked != 0
                || GetClientRect(hwnd, &mut bounds) == 0
                || ClientToScreen(hwnd, &mut origin) == 0
            {
                return None;
            }
            let client = Rect {
                x: origin.x,
                y: origin.y,
                w: bounds.right - bounds.left,
                h: bounds.bottom - bounds.top,
            };
            if client.w < 2
                || client.h < 2
                || i64::from(client.w) * i64::from(client.h) > 40_000_000
            {
                return None;
            }
            let mut owner = 0;
            if GetWindowThreadProcessId(hwnd, &mut owner) != thread || owner != pid {
                return None;
            }
            Some(Self {
                handle,
                pid,
                thread,
                client,
            })
        }
    }

    fn accepts(self, next: Option<Self>) -> bool {
        next.is_some_and(|other| {
            self.handle == other.handle
                && self.pid == other.pid
                && self.thread == other.thread
                && self.client.w == other.client.w
                && self.client.h == other.client.h
        })
    }

    pub fn available(self) -> bool {
        self.accepts(Self::read(self.handle))
    }
}

fn unavailable() -> &'static str {
    tr!(
        "The window is hidden, closed or resized. Select a visible window and try again.",
        "Окно скрыто, закрыто или изменило размер. Выберите видимое окно и повторите запись."
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accepts_only_same_client_even_if_it_moved_to_another_monitor() {
        let original = RecordingWindow {
            handle: NonZeroUsize::new(0x5678).unwrap(),
            pid: 345,
            thread: 789,
            client: Rect {
                x: 0,
                y: 20,
                w: 801,
                h: 601,
            },
        };
        let moved = RecordingWindow {
            client: Rect {
                x: -2175,
                y: 84,
                ..original.client
            },
            ..original
        };
        assert!(original.accepts(Some(moved)));
        assert!(!original.accepts(None));
        for changed in [
            RecordingWindow { pid: 346, ..moved },
            RecordingWindow {
                thread: 790,
                ..moved
            },
            RecordingWindow {
                handle: NonZeroUsize::new(0x6789).unwrap(),
                ..moved
            },
            RecordingWindow {
                client: Rect {
                    w: 800,
                    ..moved.client
                },
                ..moved
            },
            RecordingWindow {
                client: Rect {
                    h: 600,
                    ..moved.client
                },
                ..moved
            },
        ] {
            assert!(!original.accepts(Some(changed)));
        }
    }
}
