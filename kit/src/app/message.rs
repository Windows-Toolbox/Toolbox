//! Messages and questions outside of any window of ours.

use super::*;

/// A plain Windows message box – for the few things that must be said when no window can be shown.
pub fn message_box(title: &str, text: &str, error: bool) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_ICONINFORMATION, MB_OK, MessageBoxW};
    if !ipc::sandbox().is_empty() {
        log(&format!("message box: {title}: {text}"));
        return; // tests show nothing
    }
    let (title, text) = (ipc::wide(title), ipc::wide(text));
    unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), MB_OK | if error { MB_ICONERROR } else { MB_ICONINFORMATION }) };
}

/// A message box on a thread of its own – the caller (the tray's message loop, a worker) goes on meanwhile.
pub fn tell(title: &str, text: &str, error: bool) {
    let (title, text) = (title.to_string(), text.to_string());
    std::thread::spawn(move || message_box(&title, &text, error));
}

/// A question with Yes and No; `true` for Yes. Tests show nothing and answer No.
pub fn confirm(title: &str, text: &str) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{IDYES, MB_ICONQUESTION, MB_YESNO, MessageBoxW};
    if !ipc::sandbox().is_empty() {
        log(&format!("question: {title}: {text}"));
        return false;
    }
    let (title, text) = (ipc::wide(title), ipc::wide(text));
    unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), MB_YESNO | MB_ICONQUESTION) == IDYES }
}
