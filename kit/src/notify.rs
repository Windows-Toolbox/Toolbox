//! Windows notifications (DESIGN.md 6) – the plain ones of a tray icon (`tray::Tray::notify`), which leave nothing in the
//! registry. Only for what the user has switched on. And the one thing that may reach him in a game: an alarm (`insist`).

use std::sync::atomic::{AtomicBool, Ordering};

use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::{app, ipc};

/// What a notification says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notification {
    /// At most 63 characters …
    pub title: String,
    /// … and 255; more is cut.
    pub text: String,
    /// Windows' yellow triangle instead of the blue "i".
    pub warning: bool,
}

/// Would a notification come up now? Not while a game or a presentation fills the screen, or the PC is locked: Windows
/// then puts it into the notification centre at best, without a word.
pub fn seen_now() -> bool {
    let mut state = 0;
    let known = unsafe { SHQueryUserNotificationState(&mut state) } >= 0;
    !known || !hidden(state)
}

fn hidden(state: i32) -> bool {
    matches!(state, QUNS_NOT_PRESENT | QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE)
}

/// A message box above all windows, also above a game without a frame, with Windows' sound for errors. It does not take
/// the keyboard away: whoever plays goes on, and no key pressed in the game answers it. Comes back once it is closed, so
/// call it on a thread of its own. One at a time; `false`: another one is still open.
pub fn insist(title: &str, text: &str) -> bool {
    static OPEN: AtomicBool = AtomicBool::new(false);
    if OPEN.swap(true, Ordering::SeqCst) {
        return false;
    }
    if ipc::sandbox().is_empty() {
        let (title, text) = (ipc::wide(title), ipc::wide(text));
        unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), MB_OK | MB_ICONERROR | MB_TOPMOST) };
    } else {
        app::log(&format!("alarm: {title}: {text}")); // tests show nothing
    }
    OPEN.store(false, Ordering::SeqCst);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn when_a_notification_is_not_seen() {
        assert!([QUNS_NOT_PRESENT, QUNS_BUSY, QUNS_RUNNING_D3D_FULL_SCREEN, QUNS_PRESENTATION_MODE].into_iter().all(hidden));
        assert!(![QUNS_ACCEPTS_NOTIFICATIONS, QUNS_QUIET_TIME, QUNS_APP].into_iter().any(hidden));
    }
}
