//! Tray icons on a plain Win32 message loop (DESIGN.md 6) – no egui, no GPU, 0 % CPU while idle. An icon is
//! either the one compiled into the exe or drawn from text with GDI (the temperature numbers).

use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU32, Ordering};

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::icon::{bitmap_info, pixels};
use crate::ipc::{sandbox, wide};
use crate::notify::Notification;

const WM_TRAY: u32 = WM_APP + 1;
const WM_WAKE: u32 = WM_APP + 2;
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;

pub enum Event {
    /// A click on the icon with this uid.
    LeftClick(u32),
    /// The user wants the menu; return its entries. The chosen id comes back as `Chosen`.
    Menu,
    Chosen(u32),
    /// A click on the last notification (`Tray::notify`).
    Notified,
    /// `Waker::wake` was called from another thread – or Explorer restarted and the icons have to be set again.
    Wake,
    /// Windows ends the session (shutdown, restart, log off) – the process ends right after; what it holds must be
    /// saved now.
    EndSession,
}

pub enum Item {
    Entry { id: u32, label: String, enabled: bool },
    Sub { label: String, items: Vec<Item> },
    Separator,
}

impl Item {
    pub fn entry(id: u32, label: impl Into<String>) -> Item {
        Item::Entry { id, label: label.into(), enabled: true }
    }
    /// A line that only shows something.
    pub fn info(label: impl Into<String>) -> Item {
        Item::Entry { id: 0, label: label.into(), enabled: false }
    }
}

/// What an icon shows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Icon<'a> {
    /// The icon compiled into the exe (`kit::build::manifest()`).
    Program,
    /// 1–3 characters in a colour (0x00BBGGRR) on transparent ground, optionally with a stripe under them
    /// (0x00RRGGBB).
    Text(&'a str, u32, Option<u32>),
    /// The program's icon small, one character large beside it in a colour (0x00BBGGRR) – `logo_icon`.
    Logo(&'a str, u32),
    /// The program's icon with a mark in its corner: something waits for the user.
    Marked(Mark),
}

/// The mark in the corner of an icon. Told apart by its shape too, not only by its colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// A blue dot: there is something new.
    News,
    /// A red triangle: something is wrong.
    Problem,
}

/// Wakes the tray thread from any thread (posts a message; the loop sleeps otherwise).
#[derive(Clone, Copy)]
pub struct Waker(isize);
impl Waker {
    pub fn wake(&self) {
        unsafe { PostMessageW(self.0 as HWND, WM_WAKE, 0, 0) };
    }
}

pub struct Tray {
    hwnd: HWND,
    /// The icons Windows shows for us: uid, and what it shows (icon and tooltip, as text to compare).
    icons: Vec<(u32, String)>,
}

type Handler = Box<dyn FnMut(&mut Tray, Event) -> Vec<Item>>;
thread_local! {
    static HANDLER: std::cell::RefCell<Option<(Tray, Handler)>> = const { std::cell::RefCell::new(None) };
}

fn nid(hwnd: HWND, uid: u32) -> NOTIFYICONDATAW {
    let mut n: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    n.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    n.hWnd = hwnd;
    n.uID = uid;
    n
}

/// As much of `s` as fits, with a "…" where it is cut.
fn copy_tip(dst: &mut [u16], s: &str) {
    let mut w: Vec<u16> = s.encode_utf16().collect();
    if w.len() >= dst.len() {
        w.truncate(dst.len() - 2);
        // Not half of a character that needs two.
        if w.last().is_some_and(|c| (0xD800..0xDC00).contains(c)) {
            w.pop();
        }
        w.push('…' as u16);
    }
    dst[..w.len()].copy_from_slice(&w);
    dst[w.len()] = 0;
}

impl Tray {
    /// Shows (or updates) icon `uid`. The uid is the icon's fixed identity – Windows remembers "show this icon"
    /// per exe path and uid (DESIGN.md 6). The tooltip holds at most 127 characters. Setting what the icon shows
    /// already costs nothing, so a caller may simply set everything again whenever something changed.
    pub fn set_icon(&mut self, uid: u32, icon: Icon, tip: &str) {
        if !sandbox().is_empty() {
            return; // tests show nothing
        }
        let shows = format!("{icon:?}\n{tip}");
        let known = self.icons.iter().position(|(u, _)| *u == uid);
        if known.is_some_and(|i| self.icons[i].1 == shows) {
            return;
        }
        let mut n = nid(self.hwnd, uid);
        n.uFlags = NIF_ICON | NIF_TIP | NIF_MESSAGE | NIF_SHOWTIP;
        n.uCallbackMessage = WM_TRAY;
        n.hIcon = match icon {
            Icon::Program => program_icon(unsafe { GetSystemMetrics(SM_CXSMICON) }),
            Icon::Text(text, color, stripe) => text_icon(text, color, stripe),
            Icon::Logo(text, color) => logo_icon(text, color),
            Icon::Marked(mark) => marked_icon(mark),
        };
        copy_tip(&mut n.szTip, tip);
        unsafe {
            match known {
                None => {
                    if Shell_NotifyIconW(NIM_ADD, &n) != 0 {
                        n.Anonymous.uVersion = NOTIFYICON_VERSION_4;
                        Shell_NotifyIconW(NIM_SETVERSION, &n);
                        self.icons.push((uid, shows));
                    }
                }
                Some(i) => {
                    Shell_NotifyIconW(NIM_MODIFY, &n);
                    self.icons[i].1 = shows;
                }
            }
            // Windows keeps its own copy.
            DestroyIcon(n.hIcon);
        }
    }

    /// Shows a Windows notification that comes from icon `uid` (DESIGN.md 6). It needs no entry in the registry, and a
    /// click on it comes back as `Event::Notified`. Windows itself holds it back while "Do not disturb" is on or a game
    /// fills the screen (`crate::notify::seen_now`).
    pub fn notify(&mut self, uid: u32, note: &Notification) {
        if !sandbox().is_empty() {
            crate::app::log(&format!("notification: {}: {}", note.title, note.text.replace('\n', " / ")));
            return; // tests show nothing
        }
        let mut n = nid(self.hwnd, uid);
        n.uFlags = NIF_INFO;
        copy_tip(&mut n.szInfoTitle, &note.title);
        copy_tip(&mut n.szInfo, &note.text);
        n.dwInfoFlags = NIIF_RESPECT_QUIET_TIME | if note.warning { NIIF_WARNING } else { NIIF_INFO };
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &n) };
    }

    pub fn remove_icon(&mut self, uid: u32) {
        if !self.icons.iter().any(|(u, _)| *u == uid) {
            return;
        }
        let n = nid(self.hwnd, uid);
        unsafe { Shell_NotifyIconW(NIM_DELETE, &n) };
        self.icons.retain(|(u, _)| *u != uid);
    }

    /// Where icon `uid` stands in the taskbar: its left edge on the screen. `None` when Windows does not show it
    /// there – hidden in the overflow (`^`), not set, or no taskbar. The user may drag icons around; reading their
    /// order is how a program follows that (DESIGN.md 6).
    pub fn left(&self, uid: u32) -> Option<i32> {
        if !sandbox().is_empty() || !self.icons.iter().any(|(u, _)| *u == uid) {
            return None;
        }
        let id = NOTIFYICONIDENTIFIER { cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32, hWnd: self.hwnd, uID: uid, guidItem: unsafe { std::mem::zeroed() } };
        let mut icon: RECT = unsafe { std::mem::zeroed() };
        let mut bar: RECT = unsafe { std::mem::zeroed() };
        unsafe {
            if Shell_NotifyIconGetRect(&id, &mut icon) != 0 {
                return None;
            }
            // An icon in the overflow has a place in its (closed) flyout, not in the taskbar.
            let taskbar = FindWindowW(wide("Shell_TrayWnd").as_ptr(), null());
            if taskbar.is_null() || GetWindowRect(taskbar, &mut bar) == 0 {
                return None;
            }
        }
        let inside = icon.left >= bar.left && icon.right <= bar.right && icon.top >= bar.top && icon.bottom <= bar.bottom && icon.right > icon.left;
        inside.then_some(icon.left)
    }

    /// Removes every icon and ends `run_loop`.
    pub fn quit(&mut self) {
        let uids: Vec<u32> = self.icons.iter().map(|(u, _)| *u).collect();
        for uid in uids {
            self.remove_icon(uid);
        }
        unsafe { PostQuitMessage(0) };
    }
}

/// The exe's own icon (resource 1) in the given size – for the tray and for a window's title bar.
pub fn program_icon(size: i32) -> HICON {
    unsafe {
        let icon = LoadImageW(GetModuleHandleW(null()), 1 as *const u16, IMAGE_ICON, size, size, LR_DEFAULTCOLOR);
        if icon.is_null() { LoadIconW(null_mut(), IDI_APPLICATION) } else { icon }
    }
}

/// The colour of a live display's number (0x00BBGGRR) – made for the taskbar, not the colours of `kit::ui`. The
/// same in the Toolbox's icons and in a program's own (section 6).
pub fn health_color(state: crate::proto::Health) -> u32 {
    use crate::proto::Health;
    match state {
        Health::Warn => 0x0051_c4f5,
        Health::Bad => 0x0064_64ff,
        _ => 0x0097_dc3d,
    }
}

/// An icon showing `text` (1–3 characters) in `color` (0x00BBGGRR) on transparent ground, in the size the taskbar
/// shows it (20 px at 125 %): drawn at 32 px and shrunk by Windows, the digits filled the whole icon and went soft.
pub fn text_icon(text: &str, color: u32, stripe: Option<u32>) -> HICON {
    let size = icon_size();
    // Bahnschrift (in Windows since 10 1709): narrow, tall digits like a display – the user's choice
    // (2026-11-27). 16 px in a 20 px icon, smaller for three characters.
    let height = size * if text.chars().count() <= 2 { 4 } else { 3 } / 5;
    // The stripe: 2 rows at 16–20 px, a pixel of room on each side per 7 px of width.
    let rows = (size / 10).max(2);
    let inset = (size * 3 / 20).max(2);
    // With a stripe the number moves up to make room for it, with a row of air between them.
    let r = RECT { left: 0, top: 0, right: size, bottom: if stripe.is_some() { size - rows - 1 } else { size } };
    let alpha = text_alpha(size, text, height, r);
    let (cr, cg, cb) = (color & 0xff, (color >> 8) & 0xff, (color >> 16) & 0xff);
    let mut px: Vec<u32> = alpha.iter().map(|&a| (a << 24) | ((cr * a / 255) << 16) | ((cg * a / 255) << 8) | (cb * a / 255)).collect();
    // The stripe in the bottom rows, from 3 rows on with rounded ends (BGRA in memory).
    if let Some(rgb) = stripe {
        for y in size - rows..size {
            let edge = rows >= 3 && (y == size - rows || y == size - 1);
            let inset = inset + edge as i32;
            for x in inset..size - inset {
                px[(y * size + x) as usize] = 0xff00_0000 | (rgb & 0x00ff_ffff);
            }
        }
    }
    icon_from(size, &px)
}

/// The program's icon small in the top left corner and `text` (one character) large beside it in `color`
/// (0x00BBGGRR) – Multiclaude: its logo with the active account's number (`Live::logo`). The logo takes 17/20 of
/// the icon (7/10 until 2026-12-20: the user wanted the logo larger), the text 7/10 of its height in the bottom right;
/// where the text covers the logo, a gap of a pixel (two from 28 px on) keeps them apart. For a sharp logo the exe's
/// icon should hold that size too (17 px for a 20 px icon), else Windows shrinks the next bigger one.
pub fn logo_icon(text: &str, color: u32) -> HICON {
    let size = icon_size();
    let logo = size * 17 / 20;
    let under = logo_pixels(logo);
    // The text smaller than in `text_icon`, its middle at 3/4 across and 13/20 down.
    let alpha = text_alpha(size, text, size * 7 / 10, RECT { left: size / 2, top: size * 3 / 10, right: size, bottom: size });
    let gap = (size / 14).max(1);
    let (cr, cg, cb) = (color & 0xff, (color >> 8) & 0xff, (color >> 16) & 0xff);
    let mut px = vec![0u32; (size * size) as usize];
    for y in 0..size {
        for x in 0..size {
            let i = (y * size + x) as usize;
            let a = alpha[i];
            let mut p = if x < logo && y < logo { under[(y * logo + x) as usize] } else { 0 };
            // The gap: the logo fades out wherever the text is within `gap` pixels.
            let near = (y - gap..=y + gap)
                .flat_map(|ny| (x - gap..=x + gap).map(move |nx| (nx, ny)))
                .filter(|&(nx, ny)| nx >= 0 && ny >= 0 && nx < size && ny < size)
                .map(|(nx, ny)| alpha[(ny * size + nx) as usize])
                .max()
                .unwrap_or(0);
            let ua = (p >> 24) * (255 - near) / 255;
            p = (ua << 24) | (p & 0x00ff_ffff);
            // The text over what is left of the logo (BGRA, straight alpha).
            let out_a = a + ua * (255 - a) / 255;
            if out_a == 0 {
                continue;
            }
            let mix = |text: u32, shift: u32| (text * a + ((p >> shift) & 0xff) * ua * (255 - a) / 255) / out_a;
            px[i] = (out_a << 24) | (mix(cr, 16) << 16) | (mix(cg, 8) << 8) | mix(cb, 0);
        }
    }
    icon_from(size, &px)
}

/// The program's icon with a mark in the bottom right corner.
fn marked_icon(mark: Mark) -> HICON {
    let size = icon_size();
    icon_from(size, &marked(size, &logo_pixels(size), mark))
}

/// `under` (BGRA, straight alpha) with the mark over it, a gap of a pixel around it so that it stands out on any icon.
/// Smooth edges: each pixel is looked at in 4×4 places.
fn marked(size: i32, under: &[u32], mark: Mark) -> Vec<u32> {
    const FINE: i32 = 4;
    let side = size as f32 * 0.56;
    let (left, top) = (size as f32 - side, size as f32 - side);
    let gap = (size as f32 / 16.0).max(1.0);
    // Is this place in the mark, made larger by `more` all around?
    let within = |x: f32, y: f32, more: f32| match mark {
        Mark::News => {
            let r = side * 0.42;
            let (cx, cy) = (left + side / 2.0, top + side / 2.0);
            (x - cx).hypot(y - cy) <= r + more
        }
        Mark::Problem => {
            let (y, bottom) = (y - top, side);
            let half = (y + 2.2 * more) / side * side / 2.0;
            y >= -2.2 * more && y <= bottom + more && (x - (left + side / 2.0)).abs() <= half
        }
    };
    let cover = |px: i32, py: i32, more: f32| {
        let hits = (0..FINE * FINE).filter(|i| within(px as f32 + ((i % FINE) as f32 + 0.5) / FINE as f32, py as f32 + ((i / FINE) as f32 + 0.5) / FINE as f32, more)).count();
        hits as u32 * 255 / (FINE * FINE) as u32
    };
    let rgb = match mark {
        Mark::News => 0x4aa3f0,
        Mark::Problem => 0xf0483e,
    };
    let mut out = under.to_vec();
    for y in 0..size {
        for x in 0..size {
            let p = &mut out[(y * size + x) as usize];
            let (a, near) = (cover(x, y, 0.0), cover(x, y, gap));
            let ua = (*p >> 24) * (255 - near) / 255;
            let all = a + ua * (255 - a) / 255;
            let mix = |shift: u32| if all == 0 { 0 } else { ((rgb >> shift & 0xff) * a + (*p >> shift & 0xff) * ua * (255 - a) / 255) / all };
            *p = (all << 24) | (mix(16) << 16) | (mix(8) << 8) | mix(0);
        }
    }
    out
}

/// The size the taskbar shows icons in: 16 px at 100 %, 20 at 125 %, 32 at 200 %.
fn icon_size() -> i32 {
    unsafe { GetSystemMetrics(SM_CXSMICON).max(16) }
}

/// `text` drawn in Bahnschrift SemiBold, `height` pixels high, centred in `r` of a `size`×`size` square: how much
/// each pixel is covered (0–255), row by row. Drawn white and the brightness taken as cover: smooth edges without
/// ClearType fringes.
fn text_alpha(size: i32, text: &str, height: i32, mut r: RECT) -> Vec<u32> {
    unsafe {
        let screen = GetDC(null_mut());
        let dc = CreateCompatibleDC(screen);
        let bi = bitmap_info(size);
        let mut bits: *mut core::ffi::c_void = null_mut();
        let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let old = SelectObject(dc, bmp);
        let px = std::slice::from_raw_parts_mut(bits as *mut u32, (size * size) as usize);
        px.fill(0);
        let face = wide("Bahnschrift SemiBold");
        let font = CreateFontW(-height, 0, 0, 0, FW_NORMAL as i32, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, ANTIALIASED_QUALITY as u32, 0, face.as_ptr());
        let oldf = SelectObject(dc, font);
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, 0x00FFFFFF);
        let w: Vec<u16> = text.encode_utf16().collect();
        DrawTextW(dc, w.as_ptr(), w.len() as i32, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOCLIP);
        GdiFlush();
        let alpha = px.iter().map(|p| (p & 0xff).max((p >> 8) & 0xff).max((p >> 16) & 0xff)).collect();
        SelectObject(dc, oldf);
        DeleteObject(font);
        SelectObject(dc, old);
        DeleteObject(bmp);
        DeleteDC(dc);
        ReleaseDC(null_mut(), screen);
        alpha
    }
}

/// The exe's icon in `size`×`size` as BGRA pixels with straight alpha, row by row – transparent if it cannot be read.
fn logo_pixels(size: i32) -> Vec<u32> {
    let icon = program_icon(size);
    let px = pixels(icon, size, false);
    unsafe { DestroyIcon(icon) };
    px.unwrap_or_else(|| vec![0; (size * size) as usize])
}

/// An icon from BGRA pixels (with alpha), row by row.
fn icon_from(size: i32, px: &[u32]) -> HICON {
    unsafe {
        let screen = GetDC(null_mut());
        let bi = bitmap_info(size);
        let mut bits: *mut core::ffi::c_void = null_mut();
        let color_bmp = CreateDIBSection(screen, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        std::slice::from_raw_parts_mut(bits as *mut u32, px.len()).copy_from_slice(px);
        let mask = CreateBitmap(size, size, 1, 1, null());
        let info = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color_bmp };
        let icon = CreateIconIndirect(&info);
        DeleteObject(mask);
        DeleteObject(color_bmp);
        ReleaseDC(null_mut(), screen);
        icon
    }
}

fn build_menu(items: &[Item]) -> HMENU {
    unsafe {
        let m = CreatePopupMenu();
        for it in items {
            match it {
                Item::Entry { id, label, enabled } => {
                    let w = wide(label);
                    let flags = MF_STRING | if *enabled { 0 } else { MF_GRAYED };
                    AppendMenuW(m, flags, *id as usize, w.as_ptr());
                }
                Item::Sub { label, items } => {
                    let w = wide(label);
                    AppendMenuW(m, MF_POPUP, build_menu(items) as usize, w.as_ptr());
                }
                Item::Separator => {
                    AppendMenuW(m, MF_SEPARATOR, 0, null());
                }
            }
        }
        m
    }
}

fn dispatch(ev: Event) -> Vec<Item> {
    HANDLER.with(|h| match h.try_borrow_mut() {
        Ok(mut h) => match h.as_mut() {
            Some((tray, f)) => f(tray, ev),
            None => vec![],
        },
        // The handler is busy (a message arrived while it showed something modal): this one is dropped.
        Err(_) => vec![],
    })
}

static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TRAY => {
            // With NOTIFYICON_VERSION_4 the low word of lParam is the event.
            match (lp & 0xffff) as u32 {
                // A click with the mouse, or Enter on the icon when it was reached with the keyboard.
                WM_LBUTTONUP | NIN_KEYSELECT => {
                    // …and the high word the icon's uid.
                    dispatch(Event::LeftClick(((lp >> 16) & 0xffff) as u32));
                }
                NIN_BALLOONUSERCLICK => {
                    dispatch(Event::Notified);
                }
                WM_CONTEXTMENU => {
                    let items = dispatch(Event::Menu);
                    let menu = build_menu(&items);
                    let mut pt = POINT { x: 0, y: 0 };
                    unsafe {
                        GetCursorPos(&mut pt);
                        // Without this the menu would not close on a click beside it.
                        SetForegroundWindow(hwnd);
                        let id = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY, pt.x, pt.y, 0, hwnd, null());
                        DestroyMenu(menu);
                        if id > 0 {
                            dispatch(Event::Chosen(id as u32));
                        }
                    }
                }
                _ => {}
            }
            0
        }
        WM_WAKE => {
            dispatch(Event::Wake);
            0
        }
        // Yes, the session may end – nothing here asks the user.
        WM_QUERYENDSESSION => 1,
        WM_ENDSESSION => {
            if wp != 0 {
                dispatch(Event::EndSession);
            }
            0
        }
        m if m != 0 && m == TASKBAR_CREATED.load(Ordering::Relaxed) => {
            // Explorer restarted: every icon has to be added again.
            HANDLER.with(|h| {
                if let Ok(mut h) = h.try_borrow_mut() {
                    if let Some((tray, _)) = h.as_mut() {
                        tray.icons.clear();
                    }
                }
            });
            dispatch(Event::Wake);
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

/// The hidden window of this process' tray thread, for `forget`.
static WINDOW: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

/// Removes icon `uid` at once, from any thread – for a process that is about to end: an icon that is not removed
/// stays in the taskbar until the mouse moves over it.
pub fn forget(uid: u32) {
    let hwnd = WINDOW.load(Ordering::Relaxed);
    if hwnd != 0 {
        let n = nid(hwnd as HWND, uid);
        unsafe { Shell_NotifyIconW(NIM_DELETE, &n) };
    }
}

/// Creates the hidden window and returns a waker; then call `run_loop` on the same thread. Split in two so the
/// caller can hand the waker to other threads before the loop starts.
pub fn create(handler: impl FnMut(&mut Tray, Event) -> Vec<Item> + 'static) -> Waker {
    unsafe {
        let inst = GetModuleHandleW(null());
        let class = wide("WindowsToolboxTray");
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: inst, lpszClassName: class.as_ptr(), ..std::mem::zeroed() };
        RegisterClassW(&wc);
        TASKBAR_CREATED.store(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()), Ordering::Relaxed);
        // A normal (never shown) top-level window, not a message-only one: only those receive TaskbarCreated.
        let hwnd = CreateWindowExW(0, class.as_ptr(), class.as_ptr(), 0, 0, 0, 0, 0, null_mut(), null_mut(), inst, null());
        WINDOW.store(hwnd as isize, Ordering::Relaxed);
        HANDLER.with(|h| *h.borrow_mut() = Some((Tray { hwnd, icons: vec![] }, Box::new(handler))));
        Waker(hwnd as isize)
    }
}

/// Sleeps in the Windows message loop until `Tray::quit`.
pub fn run_loop() {
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How the logo's pixels were read until 2026-12-22, before `kit::icon` shared it: the reference.
    fn as_before(icon: HICON, size: i32) -> Vec<u32> {
        let mut px = vec![0u32; (size * size) as usize];
        unsafe {
            let mut info: ICONINFO = std::mem::zeroed();
            if GetIconInfo(icon, &mut info) != 0 {
                let screen = GetDC(null_mut());
                let mut bi = bitmap_info(size);
                let read = !info.hbmColor.is_null() && GetDIBits(screen, info.hbmColor, 0, size as u32, px.as_mut_ptr().cast(), &mut bi, DIB_RGB_COLORS) == size;
                if !read {
                    px.fill(0);
                } else if px.iter().all(|p| p >> 24 == 0) {
                    px.iter_mut().for_each(|p| *p |= 0xff00_0000);
                }
                ReleaseDC(null_mut(), screen);
                DeleteObject(info.hbmColor);
                DeleteObject(info.hbmMask);
            }
        }
        px
    }

    #[test]
    fn a_mark_stands_in_the_corner() {
        for size in [16, 20, 24, 32] {
            let at = |px: &[u32], x: i32, y: i32| px[(y * size + x) as usize];
            let under = vec![0xff_80_80_80u32; (size * size) as usize];
            for (mark, rgb) in [(Mark::News, 0x4aa3f0), (Mark::Problem, 0xf0483e)] {
                let px = marked(size, &under, mark);
                let middle = size - (size as f32 * 0.25) as i32;
                assert_eq!(at(&px, middle, middle), 0xff00_0000 | rgb, "{size} px, {mark:?}: its own colour in the middle");
                assert_eq!(at(&px, 2, 2), 0xff_80_80_80, "{size} px: the rest of the icon stays");
                assert!(px.iter().any(|p| p >> 24 < 60), "{size} px, {mark:?}: a gap around it");
            }
            assert_ne!(marked(size, &under, Mark::News), marked(size, &under, Mark::Problem));
        }
    }

    #[test]
    fn a_text_that_is_too_long_is_cut() {
        let cut = |text: &str| {
            let mut room = [7u16; 6];
            copy_tip(&mut room, text);
            String::from_utf16(room.split(|c| *c == 0).next().unwrap()).unwrap()
        };
        assert_eq!([cut(""), cut("12345"), cut("123456"), cut("123😀5")], ["", "12345", "1234…", "123…"]);
    }

    #[test]
    fn the_logo_is_read_as_before() {
        for size in [13, 17, 20, 27, 32, 48] {
            let icon = program_icon(size);
            assert!(logo_pixels(size) == as_before(icon, size), "{size} px");
            unsafe { DestroyIcon(icon) };
            // With alpha, and without any (counts as opaque).
            for pattern in [0x80_10_20_30u32, 0x00_10_20_30] {
                let px: Vec<u32> = (0..(size * size) as u32).map(|i| pattern.wrapping_add(i % 7)).collect();
                let icon = icon_from(size, &px);
                let got = pixels(icon, size, false).unwrap();
                assert!(got == as_before(icon, size), "{size} px, {pattern:x}");
                assert_eq!(got[0] >> 24, if pattern >> 24 == 0 { 0xff } else { 0x80 });
                unsafe { DestroyIcon(icon) };
            }
        }
    }
}
