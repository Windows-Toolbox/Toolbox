//! The window itself: how it starts out, where it stands, its icon, and what is said when it cannot be created.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use windows_sys::Win32::Graphics::Gdi::HMONITOR;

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
    out_of_sight(crate::ipc::sandbox(), std::env::var_os("TOOLBOX_OFFSCREEN").is_some())
}

fn out_of_sight(sandbox: &str, offscreen: bool) -> bool {
    offscreen || !sandbox.is_empty()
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
/// its work area (without the taskbar) – shrunk if the screen is smaller. Beside a main screen with another scale
/// eframe cannot be told every place (see `position`); then it is the nearest one it can be told.
pub fn bottom_right(size: [f32; 2]) -> ([f32; 2], [f32; 2]) {
    corner_points(size, cursor(), &screens())
}

fn corner_points(size: [f32; 2], mouse: [i32; 2], screens: &[Screen]) -> ([f32; 2], [f32; 2]) {
    let on = at(screens, mouse).unwrap_or(main_screen(screens));
    let place = corner(size, on);
    let (place, on, told) = match position(&place, on, main_screen(screens).scale) {
        Some(told) => (place, on, told),
        // No place on that screen can be told: the main screen, where every place can.
        None => {
            let on = main_screen(screens);
            let place = corner(size, on);
            (place, on, Told { points: [place.x as f32 / on.scale, place.y as f32 / on.scale], exact: true })
        }
    };
    (place.size_on(on), told.points)
}

/// The bottom right of this screen, in pixels.
fn corner(size: [f32; 2], on: Screen) -> Place {
    let [left, top, right, bottom] = on.work;
    // 12 points from the edges; the title bar and the frame (~32 points) are not part of the inner size.
    let w = size[0].min((right - left) as f32 / on.scale - 24.0);
    let h = size[1].min((bottom - top) as f32 / on.scale - 56.0);
    let px = |points: f32| (points * on.scale).round() as i32;
    Place { x: right - px(w + 12.0), y: bottom - px(h + 44.0), width: px(w), height: px(h), maximized: false }
}

/// `viewport` for a window that remembers its place: where it stood when it was closed (`file`, which is
/// `data\window.json`), if the middle of that place is still on a screen and the size fits it – else this size (points)
/// in the corner, like `viewport_in_corner`. The second value belongs to the window: `settle` once it exists, `note`
/// in every `App::logic`, `write` in `App::on_exit`. Tests and screenshots neither read nor write the file.
pub fn viewport_remembered(title: &str, size: [f32; 2], file: &Path) -> (egui::ViewportBuilder, WindowPlace) {
    if offscreen() {
        return (viewport(title).with_inner_size(size), WindowPlace::default());
    }
    remembered(viewport(title), size, file, cursor(), &screens())
}

fn remembered(viewport: egui::ViewportBuilder, size: [f32; 2], file: &Path, mouse: [i32; 2], screens: &[Screen]) -> (egui::ViewportBuilder, WindowPlace) {
    let (place, on) = saved(file, screens).unwrap_or_else(|| {
        let on = at(screens, mouse).unwrap_or(main_screen(screens));
        (corner(size, on), on)
    });
    let told = position(&place, on, main_screen(screens).scale);
    let exact = told.is_some_and(|t| t.exact);
    let mut viewport = viewport.with_inner_size(place.size_on(on));
    if let Some(told) = told {
        viewport = viewport.with_position(told.points);
    }
    if place.maximized && exact {
        viewport = viewport.with_maximized(true);
    }
    (viewport, WindowPlace { file: Some(file.to_path_buf()), wanted: Some((place, exact)), last: Some(place), ..Default::default() })
}

/// The saved place and the screen it is on – `None` if there is none, or none that can be used today.
fn saved(file: &Path, screens: &[Screen]) -> Option<(Place, Screen)> {
    let place: Place = serde_json::from_str(&crate::file::read(file).ok()?).ok()?;
    let on = at(screens, place.middle())?;
    let [left, top, right, bottom] = on.work;
    let fits = (1..=right - left).contains(&place.width) && (1..=bottom - top).contains(&place.height);
    fits.then_some((place, on))
}

/// A window's place in pixels: outer position, inner size. While it is maximised: the one it goes back to.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Place {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    #[serde(default)]
    maximized: bool,
}

impl Place {
    fn middle(&self) -> [i32; 2] {
        [self.x.saturating_add(self.width / 2), self.y.saturating_add(self.height / 2)]
    }

    fn size_on(&self, on: Screen) -> [f32; 2] {
        [self.width as f32 / on.scale, self.height as f32 / on.scale]
    }
}

/// Follows size and place of an open window and writes them when it closes. Made by `viewport_remembered`.
#[derive(Default)]
pub struct WindowPlace {
    /// `None`: tests and screenshots, or already written.
    file: Option<PathBuf>,
    /// Where the window is to stand at the start, and whether eframe could be told exactly that.
    wanted: Option<(Place, bool)>,
    last: Option<Place>,
    minimized: bool,
    /// Pixels per point in the frame before.
    scale: f32,
}

impl WindowPlace {
    /// Moves the new window to its place if eframe could not be told it (screens with different scales, see
    /// `position`). Call where eframe creates the app: the window exists by then and is not shown yet.
    pub fn settle(&self, ctx: &egui::Context) {
        use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
        use windows_sys::Win32::System::Threading::GetCurrentThreadId;
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        unsafe extern "system" fn each(hwnd: HWND, place: LPARAM) -> windows_sys::core::BOOL {
            unsafe {
                // Only the window itself has a frame to resize it with; winit's and Windows' helpers have none.
                if GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_THICKFRAME == 0 {
                    return 1;
                }
                let place = &*(place as *const Place);
                // Twice: on the way to a screen with another scale winit resizes the window and may shift it.
                for _ in 0..2 {
                    let mut now: RECT = std::mem::zeroed();
                    if GetWindowRect(hwnd, &mut now) == 0 || (now.left, now.top) == (place.x, place.y) {
                        break;
                    }
                    SetWindowPos(hwnd, std::ptr::null_mut(), place.x, place.y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                }
            }
            1
        }
        let Some((place, exact)) = &self.wanted else { return };
        if place.maximized && *exact {
            return;
        }
        unsafe { EnumThreadWindows(GetCurrentThreadId(), Some(each), std::ptr::from_ref(place) as LPARAM) };
        if place.maximized {
            // Only now: maximised earlier, it would fill the wrong screen.
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
        }
    }

    /// Notes where the window is. For `App::logic`, which eframe also calls while the window is minimised
    /// (`App::ui` it does not).
    pub fn note(&mut self, ctx: &egui::Context) {
        if self.file.is_none() {
            return;
        }
        let (window, scale) = ctx.input(|i| (i.viewport().clone(), i.pixels_per_point()));
        self.minimized = window.minimized == Some(true);
        if self.minimized {
            return;
        }
        if window.maximized == Some(true) {
            if let Some(last) = &mut self.last {
                last.maximized = true;
            }
            return;
        }
        // egui-winit gives the rectangles in points of the zoom before this frame: in the first frame with another
        // zoom they do not fit the scale.
        if std::mem::replace(&mut self.scale, scale) != scale {
            return;
        }
        if let (Some(inner), Some(outer)) = (window.inner_rect, window.outer_rect) {
            let px = |points: f32| (points * scale).round() as i32;
            self.last = Some(Place { x: px(outer.min.x), y: px(outer.min.y), width: px(inner.width()), height: px(inner.height()), maximized: false });
        }
    }

    /// The window closes, for whatever reason: writes the file, once. Closed while minimised, the file stays as it is.
    pub fn write(&mut self) {
        if self.minimized {
            return;
        }
        let (Some(file), Some(place)) = (self.file.take(), self.last) else { return };
        let written = serde_json::to_vec_pretty(&place).map_err(std::io::Error::from).and_then(|json| crate::file::write(&file, &json));
        if let Err(e) = written {
            crate::app::log(&format!("the window's place could not be saved in {}: {e}", file.display()));
        }
    }
}

/// What eframe is told as the position, in points. `exact`: the window then stands where it is wanted.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Told {
    points: [f32; 2],
    exact: bool,
}

/// The position to tell eframe (points) so that the window stands at `place` (pixels) on the screen `on`. `start` is
/// the scale of the screen Windows creates it on – the main one, unless who started the program asked for another.
///
/// With one scale everywhere this is a division. With several, eframe multiplies the same numbers twice (egui-winit
/// 0.37.0 src/lib.rs, winit 0.30.13 src/platform_impl/windows/window.rs):
/// 1. As logical values (lib.rs 2339-2341 size, 2354-2358 position) while Windows still has the window where it was
///    created: winit takes the scale of *that* screen (window.rs 1137 reads it, 1273 applies the size and 1284 the
///    position, through 238 and 188). If the window comes to a screen with another scale, winit takes over that scale
///    and keeps the logical size (event_loop.rs, WM_DPICHANGED, from 2216).
/// 2. As pixels, with the scale of the screen the window has come to by then (lib.rs `apply_viewport_builder_to_window`,
///    2504-2531): first the size, then the position. If this moves it to yet another scale, the size follows again.
///
/// So the size always ends up with the scale of the screen the window stands on. The position does only if step 1
/// already brings the window to that screen: `points` is therefore the nearest position for which it does. `None`: with
/// none of them would the window be on that screen in the end.
fn position(place: &Place, on: Screen, start: f32) -> Option<Told> {
    let size = [place.width, place.height];
    let wanted = [place.x as f32 / on.scale, place.y as f32 / on.scale];
    if on.scale == start {
        return Some(Told { points: wanted, exact: true });
    }
    let mut points = wanted;
    for axis in 0..2 {
        let half = size[axis] as f32 / on.scale / 2.0;
        let (low, high) = (on.whole[axis] as f32, on.whole[axis + 2] as f32);
        points[axis] = wanted[axis].clamp((low + 1.0) / start - half, (high - 1.0) / start - half);
        let middle = (points[axis] + half) * on.scale;
        if middle < low || middle >= high {
            return None;
        }
    }
    Some(Told { points, exact: points == wanted })
}

/// A screen, in pixels (left, top, right, bottom).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Screen {
    whole: [i32; 4],
    /// Without the taskbar.
    work: [i32; 4],
    /// Pixels per point (1.0 = 100 %).
    scale: f32,
    main: bool,
}

fn at(screens: &[Screen], [x, y]: [i32; 2]) -> Option<Screen> {
    screens.iter().find(|s| (s.whole[0]..s.whole[2]).contains(&x) && (s.whole[1]..s.whole[3]).contains(&y)).copied()
}

fn main_screen(screens: &[Screen]) -> Screen {
    let none = Screen { whole: [0, 0, 1920, 1080], work: [0, 0, 1920, 1040], scale: 1.0, main: true };
    screens.iter().find(|s| s.main).or(screens.first()).copied().unwrap_or(none)
}

fn cursor() -> [i32; 2] {
    let mut cursor = windows_sys::Win32::Foundation::POINT { x: 0, y: 0 };
    unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut cursor) };
    [cursor.x, cursor.y]
}

fn screens() -> Vec<Screen> {
    use windows_sys::Win32::Foundation::{LPARAM, RECT};
    use windows_sys::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC};
    unsafe extern "system" fn each(monitor: HMONITOR, _: HDC, _: *mut RECT, all: LPARAM) -> windows_sys::core::BOOL {
        unsafe { (*(all as *mut Vec<Screen>)).extend(screen(monitor)) };
        1
    }
    let mut all: Vec<Screen> = vec![];
    unsafe { EnumDisplayMonitors(std::ptr::null_mut(), std::ptr::null(), Some(each), &raw mut all as LPARAM) };
    all
}

fn screen(monitor: HMONITOR) -> Option<Screen> {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITORINFO};
    use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    use windows_sys::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;
    unsafe {
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return None;
        }
        let (mut dpi, mut dpi_y) = (0, 0);
        let known = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y) >= 0 && dpi > 0;
        let sides = |r: RECT| [r.left, r.top, r.right, r.bottom];
        Some(Screen {
            whole: sides(info.rcMonitor),
            work: sides(info.rcWork),
            scale: if known { dpi as f32 / 96.0 } else { system_scale() },
            main: info.dwFlags & MONITORINFOF_PRIMARY != 0,
        })
    }
}

/// The scale of Windows (1.0 = 100 %), which is that of the main screen; every screen can have its own.
pub fn system_scale() -> f32 {
    (unsafe { windows_sys::Win32::UI::HiDpi::GetDpiForSystem() } as f32 / 96.0).max(1.0)
}

/// The screen area without the taskbar at a point (pixels: left, top, right, bottom) – `None` if no screen is there.
pub fn work_area(x: i32, y: i32) -> Option<[i32; 4]> {
    at(&screens(), [x, y]).map(|s| s.work)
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

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: [f32; 2] = [560.0, 640.0];

    fn full_hd(left: i32, scale: f32, main: bool) -> Screen {
        Screen { whole: [left, 0, left + 1920, 1080], work: [left, 0, left + 1920, 1040], scale, main }
    }

    fn uhd(left: i32, scale: f32, main: bool) -> Screen {
        Screen { whole: [left, 0, left + 3840, 2160], work: [left, 0, left + 3840, 2100], scale, main }
    }

    fn place(x: i32, y: i32, width: i32, height: i32) -> Place {
        Place { x, y, width, height, maximized: false }
    }

    /// What egui-winit and winit make of size and position (the two steps described at `position`): the place in
    /// pixels. `None`: the window has left every screen.
    fn opened(size: [f32; 2], points: [f32; 2], screens: &[Screen]) -> Option<Place> {
        let mut scale = main_screen(screens).scale;
        let mut end = None;
        for _step in 0..2 {
            let px = |points: f32| (points as f64 * scale as f64).round() as i32;
            let mut now = place(px(points[0]), px(points[1]), px(size[0]), px(size[1]));
            scale = at(screens, now.middle())?.scale;
            // The size follows the scale of the screen the window has come to.
            (now.width, now.height) = ((size[0] as f64 * scale as f64).round() as i32, (size[1] as f64 * scale as f64).round() as i32);
            end = Some(now);
        }
        end
    }

    /// The place as eframe opens it, and whether `position` calls it exact.
    fn open(wanted: Place, screens: &[Screen]) -> (Option<Place>, bool) {
        let on = at(screens, wanted.middle()).unwrap();
        let told = position(&wanted, on, main_screen(screens).scale).unwrap();
        (opened(wanted.size_on(on), told.points, screens), told.exact)
    }

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("kit-window-place-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn start(file: &Path, screens: &[Screen]) -> (egui::ViewportBuilder, WindowPlace) {
        remembered(egui::ViewportBuilder::default(), SIZE, file, [100, 100], screens)
    }

    /// A frame as eframe calls it: `window` in pixels, `native` the scale of its screen.
    fn frame(ctx: &egui::Context, remember: &mut WindowPlace, window: Place, native: f32, minimized: bool) {
        // eframe computes the rectangles before the frame, so with the zoom that was in use until then.
        let scale = native * ctx.zoom_factor();
        let rect = |frame: f32| {
            let min = egui::pos2(window.x as f32 + frame, window.y as f32 + frame);
            egui::Rect::from_min_size(min, egui::vec2(window.width as f32, window.height as f32)) / scale
        };
        let info = egui::ViewportInfo {
            native_pixels_per_point: Some(native),
            inner_rect: (!minimized).then(|| rect(8.0)),
            outer_rect: (!minimized).then(|| rect(0.0)),
            minimized: Some(minimized),
            maximized: Some(window.maximized),
            ..Default::default()
        };
        let input = egui::RawInput { viewports: [(egui::ViewportId::ROOT, info)].into_iter().collect(), ..Default::default() };
        if minimized {
            let _ = ctx.run_logic(&input, |ctx| remember.note(ctx));
        } else {
            ctx.run_ui(input, |ui| remember.note(ui.ctx())).textures_delta.clear();
        }
    }

    fn read(file: &Path) -> Place {
        serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap()
    }

    #[test]
    fn one_scale_everywhere_is_a_division() {
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
            let two = [uhd(0, scale, true), uhd(-3840, scale, false)];
            for wanted in [place(301, 207, 1001, 777), place(-3001, 13, 999, 901), place(-7, 0, 1920, 1031)] {
                assert_eq!(open(wanted, &two), (Some(wanted), true), "{scale}");
            }
        }
        let on = uhd(0, 1.5, true);
        assert_eq!(position(&place(300, 150, 900, 600), on, 1.5), Some(Told { points: [200.0, 100.0], exact: true }));
        assert_eq!(place(300, 150, 900, 600).size_on(on), [600.0, 400.0]);
    }

    #[test]
    fn a_screen_with_another_scale() {
        // On the right, larger scale: the position is multiplied by 1.0 first and by 1.5 in the end.
        let right = [full_hd(0, 1.0, true), uhd(1920, 1.5, false)];
        assert_eq!(open(place(4000, 300, 900, 750), &right), (Some(place(4000, 300, 900, 750)), true));
        // On the left, negative.
        let left = [full_hd(0, 1.0, true), uhd(-3840, 1.5, false)];
        assert_eq!(open(place(-3000, 300, 900, 750), &left), (Some(place(-3000, 300, 900, 750)), true));
        // The main screen is the larger one.
        let laptop = [uhd(0, 1.5, true), full_hd(-1920, 1.0, false)];
        assert_eq!(open(place(-1200, 90, 600, 500), &laptop), (Some(place(-1200, 90, 600, 500)), true));
        // On the main screen everything is exact, whatever stands beside it.
        assert_eq!(open(place(1500, 900, 900, 750), &laptop), (Some(place(1500, 900, 900, 750)), true));
    }

    /// Places eframe cannot be told: it says so (`settle` moves the window then), and until then the window is on the
    /// right screen, in the right size.
    #[test]
    fn a_place_eframe_cannot_be_told() {
        let right = [full_hd(0, 1.0, true), uhd(1920, 1.5, false)];
        let laptop = [uhd(0, 1.5, true), full_hd(-1920, 1.0, false)];
        for (wanted, screens) in [(place(2000, 300, 900, 750), right), (place(-1900, 300, 600, 500), laptop)] {
            let (got, exact) = open(wanted, &screens);
            let got = got.unwrap();
            assert!(!exact && got != wanted);
            assert_eq!(at(&screens, got.middle()), at(&screens, wanted.middle()));
            assert_eq!((got.width, got.height), (wanted.width, wanted.height));
        }
        // Far away and small: no position ends on that screen.
        let far = [uhd(0, 1.0, true), Screen { whole: [3840, 0, 5120, 800], work: [3840, 0, 5120, 760], scale: 2.0, main: false }];
        let wanted = place(4000, 100, 800, 600);
        assert_eq!(position(&wanted, far[1], 1.0), None);
        let file = folder("far").join("window.json");
        std::fs::write(&file, serde_json::to_vec(&Place { maximized: true, ..wanted }).unwrap()).unwrap();
        let (viewport, remember) = start(&file, &far);
        assert_eq!((viewport.position, viewport.inner_size, viewport.maximized), (None, Some(egui::vec2(400.0, 300.0)), None));
        assert_eq!(remember.wanted, Some((Place { maximized: true, ..wanted }, false)), "moved and maximised by settle");
        let ctx = egui::Context::default();
        remember.settle(&ctx);
        let out = ctx.run_ui(Default::default(), |_| {});
        assert!(out.viewport_output[&egui::ViewportId::ROOT].commands.contains(&egui::ViewportCommand::Maximized(true)));
        out.drop_without_applying_deltas();
    }

    #[test]
    fn the_corner_has_the_scale_of_its_screen() {
        // As before with one screen: 12 points from the right, 44 from the bottom.
        for scale in [1.0, 1.5] {
            assert_eq!(corner_points(SIZE, [5, 5], &[uhd(0, scale, true)]), (SIZE, [3840.0 / scale - 572.0, 2100.0 / scale - 684.0]));
        }
        assert_eq!(corner_points([3000.0, 3000.0], [5, 5], &[full_hd(0, 1.0, true)]), ([1896.0, 984.0], [12.0, 12.0]), "shrunk");
        assert_eq!(corner_points(SIZE, [5, 5], &[]), (SIZE, [1920.0 - 572.0, 1040.0 - 684.0]), "no screen known");

        for screens in [
            [full_hd(0, 1.0, true), uhd(1920, 1.5, false)],
            [full_hd(0, 1.0, true), uhd(-3840, 1.5, false)],
            [uhd(0, 1.5, true), full_hd(3840, 1.0, false)],
            [uhd(0, 1.5, true), full_hd(-1920, 1.0, false)],
            [uhd(0, 1.0, true), Screen { whole: [3840, 0, 5120, 800], work: [3840, 0, 5120, 760], scale: 2.0, main: false }],
        ] {
            for on in screens {
                let mouse = [on.whole[0] + 5, on.whole[1] + 5];
                let (size, points) = corner_points(SIZE, mouse, &screens);
                let got = opened(size, points, &screens).expect("never out of sight");
                let wanted = corner(SIZE, on);
                if position(&wanted, on, main_screen(&screens).scale).is_some_and(|t| t.exact) {
                    assert_eq!(got, wanted);
                }
            }
        }
    }

    #[test]
    fn a_saved_place_comes_back() {
        let file = folder("saved").join("window.json");
        let screens = [full_hd(0, 1.0, true), uhd(1920, 1.5, false)];
        let was = place(3900, 300, 900, 750);
        std::fs::write(&file, serde_json::to_vec(&was).unwrap()).unwrap();
        let (viewport, _) = start(&file, &screens);
        assert_eq!((viewport.position, viewport.inner_size, viewport.maximized), (Some(egui::pos2(2600.0, 200.0)), Some(egui::vec2(600.0, 500.0)), None));
    }

    #[test]
    fn a_place_that_cannot_be_used_gives_the_corner() {
        let dir = folder("unusable");
        let file = dir.join("window.json");
        let screens = [full_hd(0, 1.0, true)];
        let (size, position) = corner_points(SIZE, [100, 100], &screens);
        let corner = (Some(egui::Pos2::from(position)), Some(egui::Vec2::from(size)), None);
        let look = |why: &str| {
            let (v, _) = start(&file, &screens);
            assert_eq!((v.position, v.inner_size, v.maximized), corner, "{why}");
        };
        look("no file");
        for (why, content) in [
            ("no longer on any screen", r#"{"x":-1900,"y":100,"width":800,"height":600,"maximized":true}"#),
            ("wider than the screen", r#"{"x":-100,"y":0,"width":2000,"height":600}"#),
            ("higher than the screen", r#"{"x":0,"y":0,"width":800,"height":1050}"#),
            ("no size", r#"{"x":10,"y":10,"width":0,"height":-5}"#),
            ("numbers beyond everything", r#"{"x":2147483647,"y":2147483647,"width":2147483647,"height":2147483647}"#),
            ("half a file", r#"{"x":10,"y":1"#),
            ("something else", "[]"),
            ("empty", ""),
        ] {
            std::fs::write(&file, content).unwrap();
            look(why);
        }
        std::fs::write(&file, [0xff, 0xfe, 0x00]).unwrap();
        look("not a text");
    }

    #[test]
    fn the_window_writes_its_place_once() {
        let dir = folder("write");
        let file = dir.join("data").join("window.json");
        std::fs::create_dir_all(dir.join("data")).unwrap();
        std::fs::write(dir.join("data").join("settings.json"), "mine").unwrap();
        let ctx = egui::Context::default();
        let (_, mut remember) = start(&file, &[uhd(0, 1.5, true)]);
        // The zoom set before the first frame, and changed later: the rectangles of that frame are not taken.
        ctx.set_zoom_factor(1.3);
        frame(&ctx, &mut remember, place(300, 150, 901, 601), 1.5, false);
        assert_eq!(remember.last, Some(corner(SIZE, uhd(0, 1.5, true))));
        frame(&ctx, &mut remember, place(300, 150, 901, 601), 1.5, false);
        assert_eq!(remember.last, Some(place(300, 150, 901, 601)));
        ctx.set_zoom_factor(0.8);
        frame(&ctx, &mut remember, place(300, 150, 901, 601), 1.5, false);
        assert_eq!(remember.last, Some(place(300, 150, 901, 601)));
        frame(&ctx, &mut remember, place(-311, 157, 902, 603), 1.5, false);
        assert!(!file.exists(), "only when it closes");
        remember.write();
        assert_eq!(read(&file), place(-311, 157, 902, 603));
        std::fs::remove_file(&file).unwrap();
        remember.write();
        assert!(!file.exists(), "once");
        assert_eq!(std::fs::read_to_string(dir.join("data").join("settings.json")).unwrap(), "mine");
        assert_eq!(std::fs::read_dir(dir.join("data")).unwrap().count(), 1, "nothing else is left behind");
    }

    #[test]
    fn maximised_comes_back_maximised_and_keeps_the_normal_size() {
        let file = folder("maximised").join("window.json");
        let screens = [uhd(0, 1.5, true)];
        let normal = place(300, 150, 900, 600);
        let full = Place { maximized: true, ..place(-12, -12, 3840, 2050) };
        let ctx = egui::Context::default();
        let (_, mut remember) = start(&file, &screens);
        frame(&ctx, &mut remember, normal, 1.5, false);
        frame(&ctx, &mut remember, normal, 1.5, false);
        frame(&ctx, &mut remember, full, 1.5, false);
        remember.write();
        assert_eq!(read(&file), Place { maximized: true, ..normal });

        // Opened again, and closed as it is: the normal size is still known.
        let (viewport, mut remember) = start(&file, &screens);
        assert_eq!((viewport.maximized, viewport.position, viewport.inner_size), (Some(true), Some(egui::pos2(200.0, 100.0)), Some(egui::vec2(600.0, 400.0))));
        frame(&ctx, &mut remember, full, 1.5, false);
        frame(&ctx, &mut remember, full, 1.5, false);
        remember.write();
        assert_eq!(read(&file), Place { maximized: true, ..normal });

        // Restored: no longer maximised.
        let (_, mut remember) = start(&file, &screens);
        frame(&ctx, &mut remember, full, 1.5, false);
        frame(&ctx, &mut remember, normal, 1.5, false);
        frame(&ctx, &mut remember, normal, 1.5, false);
        remember.write();
        assert_eq!(read(&file), normal);
    }

    #[test]
    fn nothing_is_written_while_minimised() {
        let file = folder("minimised").join("window.json");
        let ctx = egui::Context::default();
        let (_, mut remember) = start(&file, &[uhd(0, 1.0, true)]);
        let normal = place(300, 150, 900, 600);
        frame(&ctx, &mut remember, normal, 1.0, false);
        frame(&ctx, &mut remember, normal, 1.0, false);
        frame(&ctx, &mut remember, normal, 1.0, true);
        remember.write();
        assert!(!file.exists());
        // Shown again and closed.
        frame(&ctx, &mut remember, normal, 1.0, false);
        remember.write();
        assert_eq!(read(&file), normal);
    }

    /// The kit's own tests run in a sandbox: the file is neither read nor written.
    #[test]
    fn nothing_is_read_or_written_out_of_sight() {
        assert!(out_of_sight(".x", false) && out_of_sight("", true) && !out_of_sight("", false));
        let file = folder("sandbox").join("window.json");
        let content = r#"{"x":10,"y":10,"width":300,"height":200,"maximized":true}"#;
        std::fs::write(&file, content).unwrap();
        let (viewport, mut remember) = viewport_remembered("Test", SIZE, &file);
        assert_eq!((viewport.position, viewport.inner_size, viewport.maximized), (Some(egui::pos2(-20000.0, -20000.0)), Some(SIZE.into()), None));
        let ctx = egui::Context::default();
        remember.settle(&ctx);
        for _ in 0..2 {
            frame(&ctx, &mut remember, place(300, 150, 900, 600), 1.0, false);
        }
        remember.write();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), content);
    }

    /// The real screens of this PC, whatever they are.
    #[test]
    fn the_screens_of_this_pc() {
        let all = screens();
        for s in &all {
            assert!(s.scale >= 1.0 && s.whole[0] < s.whole[2] && s.work[1] < s.work[3], "{s:?}");
            assert_eq!(work_area(s.whole[0], s.whole[1]), Some(s.work));
        }
        assert!(all.is_empty() || all.iter().filter(|s| s.main).count() == 1);
        assert_eq!(work_area(-1_000_000, 0), None);
    }
}
