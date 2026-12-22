//! The window itself: how it starts out, where it stands, its icon, and what is said when it cannot be created.

use crate::t;

/// How every window of ours starts out: its title; no icon from eframe (it would put egui's own over ours a frame
/// later – `use_program_icon` sets the one compiled into the exe); and, for tests and screenshots, a place far
/// off the screen, without a taskbar entry and never activated, so nothing pops up (DESIGN.md 13).
pub fn viewport(title: &str) -> egui::ViewportBuilder {
    let viewport = egui::ViewportBuilder::default().with_title(title).with_icon(std::sync::Arc::new(egui::IconData::default()));
    if offscreen() { viewport.with_position([-20000.0, -20000.0]).with_taskbar(false).with_active(false) } else { viewport }
}

/// Tests and screenshots: windows go far off the screen.
fn offscreen() -> bool {
    !crate::ipc::sandbox().is_empty() || std::env::var_os("TOOLBOX_OFFSCREEN").is_some()
}

/// `viewport` with this inner size (points), at the bottom right of the screen the mouse is on, just above the
/// taskbar – where the tray icons are that a window is usually opened from (2026-12-09; Windows' own default is the
/// top left). A window that remembers its place uses `bottom_right` only while it has none.
pub fn viewport_in_corner(title: &str, size: [f32; 2]) -> egui::ViewportBuilder {
    if offscreen() {
        return viewport(title).with_inner_size(size);
    }
    let (size, position) = bottom_right(size);
    viewport(title).with_inner_size(size).with_position(position)
}

/// Size and position (points) for a window of this size at the bottom right of the screen the mouse is on, inside
/// its work area (without the taskbar) – shrunk if the screen is smaller.
pub fn bottom_right(size: [f32; 2]) -> ([f32; 2], [f32; 2]) {
    let scale = system_scale();
    let mut cursor = windows_sys::Win32::Foundation::POINT { x: 0, y: 0 };
    unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut cursor) };
    let [left, top, right, bottom] = work_area(cursor.x, cursor.y).unwrap_or([0, 0, 1920, 1040]);
    // 12 points from the edges; the title bar and the frame (~32 points) are not part of the inner size.
    let w = size[0].min((right - left) as f32 / scale - 24.0);
    let h = size[1].min((bottom - top) as f32 / scale - 56.0);
    ([w, h], [right as f32 / scale - w - 12.0, bottom as f32 / scale - h - 44.0])
}

/// The scale of Windows (1.0 = 100 %) – pixels per point of a new window.
pub fn system_scale() -> f32 {
    (unsafe { windows_sys::Win32::UI::HiDpi::GetDpiForSystem() } as f32 / 96.0).max(1.0)
}

/// The screen area without the taskbar at a point (pixels: left, top, right, bottom) – `None` if no screen is there.
pub fn work_area(x: i32, y: i32) -> Option<[i32; 4]> {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromPoint};
    unsafe {
        let monitor = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONULL);
        if monitor.is_null() {
            return None;
        }
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return None;
        }
        let r = info.rcWork;
        Some([r.left, r.top, r.right, r.bottom])
    }
}

/// Gives this thread's windows the icon compiled into the exe. Call once the window exists (first frame); the
/// window must come from `viewport`.
pub fn use_program_icon() {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    unsafe extern "system" fn each(hwnd: HWND, _: LPARAM) -> windows_sys::core::BOOL {
        unsafe {
            let big = crate::tray::program_icon(GetSystemMetrics(SM_CXICON));
            let small = crate::tray::program_icon(GetSystemMetrics(SM_CXSMICON));
            SendMessageW(hwnd, WM_SETICON, ICON_BIG as usize, big as isize);
            SendMessageW(hwnd, WM_SETICON, ICON_SMALL as usize, small as isize);
        }
        1
    }
    unsafe { EnumThreadWindows(GetCurrentThreadId(), Some(each), 0) };
}

/// What every window of ours does when it cannot be created (DESIGN.md 7): on a PC without usable OpenGL the
/// window would simply not appear. This says why – in a plain Windows message box and in `log.txt`.
/// `error` is what `eframe::run_native` returned.
pub fn no_window(title: &str, error: &dyn std::fmt::Display) {
    crate::app::log(&format!("the window could not be created: {error}"));
    crate::app::message_box(title, &t!("kit.no_opengl", error = error), true);
}
