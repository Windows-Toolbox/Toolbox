//! The program's own tray icons and their menu (DESIGN.md 6): settings, autostart, update.

use super::*;
use crate::ui::frame::Autostart;

/// Menu ids of the own icon; a program's own entries follow from `MENU_PROGRAM` on.
pub(super) const MENU_SETTINGS: u32 = 1;

pub(super) const MENU_QUIT: u32 = 2;

pub(super) const MENU_AUTOSTART: u32 = 3;

pub(super) const MENU_UPDATE: u32 = 4;

pub(super) const MENU_PROGRAM: u32 = 10;

/// Opens the program's page in the Toolbox, if one runs. `false` if there is none.
pub fn open_in_toolbox(id: &str) -> bool {
    ipc::connect(ipc::TOOLBOX).is_ok_and(|c| c.send(&AgentCommand::Show { id: Some(id.to_string()) }).is_ok())
}

/// What a Toolbox started for "Settings" is told: no window of its own (the autostart argument), and why it starts.
pub(super) const FOR_SETTINGS: [&str; 3] = [crate::autostart::ARGUMENT, BY, "program"];

/// How long a Toolbox started for "Settings" may take until its pipe is there.
pub(super) const TOOLBOX_START: Duration = Duration::from_secs(10);

/// The left-to-right order of the shown live displays (indices into `tray().live`) – `None` while one of them is
/// not in the taskbar (in the overflow) or two stand on the same place: then nothing can be said.
pub(super) fn live_order(icon: &tray::Tray, shown: &[usize]) -> Option<Vec<usize>> {
    let mut places: Vec<(i32, usize)> = shown.iter().map(|&i| Some((icon.left(OWN_FIRST_LIVE + i as u32)?, i))).collect::<Option<_>>()?;
    places.sort();
    places.windows(2).all(|w| w[0].0 != w[1].0).then(|| places.into_iter().map(|(_, i)| i).collect())
}

/// Which live displays get an icon (indices into `live`): each with a text, at most `MAX_LIVE`. One without a text is left
/// out, and the ones after it keep their icons – Windows remembers by uid where the user put each.
fn shown_displays(live: &[crate::proto::Live]) -> Vec<usize> {
    live.iter().take(MAX_LIVE).enumerate().filter(|(_, d)| !d.text.trim().is_empty()).map(|(i, _)| i).collect()
}

/// The thread of the program's tray icons (section 6): its live displays, or its symbol if it names none – each
/// with the program's line and menu, plus Settings and Quit. They exist while the workers run, with and without
/// a Toolbox, so that Windows keeps them where the user put them – none of them if he has switched them off
/// (`icon_wanted`). It sleeps in the Windows message loop.
pub(super) fn own_icon<P: Program>(rt: Runtime<P>) {
    let manifest = crate::manifest::Manifest::parse(P::META.manifest).ok();
    let name = manifest.as_ref().map(|m| m.name.clone()).unwrap_or_default();
    // What the Toolbox would offer on the program's page, where the program can do it alone (section 6).
    let background = manifest.as_ref().is_some_and(|m| m.background);
    let updatable = manifest.as_ref().is_some_and(|m| m.repository.is_some() && m.update_key.is_some());
    let waker = tray::create({
        let rt = rt.clone();
        // The actions of the program's entries in the menu as it was last shown.
        let mut actions: Vec<String> = vec![];
        // Their order in the taskbar as last told to the program.
        let mut told: Option<Vec<usize>> = None;
        move |icon, event| {
            let name = name.get(&i18n::language()).to_string();
            match event {
                tray::Event::Wake => {
                    let g = rt.lock();
                    let (tray, own) = (g.program.tray(), g.own_icon);
                    drop(g);
                    let tip = if tray.line.is_empty() { name } else { format!("{name}: {}", tray.line) };
                    let shown = if own { shown_displays(&tray.live) } else { vec![] };
                    // The program says which symbols it shows: its live displays (the Hardware Monitor: its two
                    // numbers). Only if it names none, the program's own symbol – it must stay reachable.
                    if own && shown.is_empty() {
                        icon.set_icon(OWN_ICON, tray::Icon::Program, &tip);
                    } else {
                        icon.remove_icon(OWN_ICON);
                    }
                    // The numbers, as the Toolbox shows them; each carries the whole menu.
                    for &i in &shown {
                        let display = &tray.live[i];
                        let text: String = display.text.chars().take(3).collect();
                        let color = tray::health_color(display.state);
                        let shows = if display.logo { tray::Icon::Logo(&text, color) } else { tray::Icon::Text(&text, color, display.stripe) };
                        icon.set_icon(OWN_FIRST_LIVE + i as u32, shows, &tip);
                    }
                    for i in (0..MAX_LIVE).filter(|i| !shown.contains(i)) {
                        icon.remove_icon(OWN_FIRST_LIVE + i as u32);
                    }
                    // The user may have dragged them around: the program learns the order (and keeps it). Read at
                    // every update of the icons – no polling of its own; Windows tells nobody about a drag.
                    if shown.len() > 1
                        && let Some(order) = live_order(icon, &shown)
                        && told.as_ref() != Some(&order)
                    {
                        let mut g = rt.lock();
                        arrange(&mut g, &order);
                        push(&mut g, false, None);
                        told = Some(order);
                    }
                }
                // A live display shows its program (the Hardware Monitor's detail window), as in the Toolbox – or
                // does what the program named for its click (Multiclaude: the next account).
                tray::Event::LeftClick(uid) if uid >= OWN_FIRST_LIVE => {
                    let mut g = rt.lock();
                    let click = g.program.tray().live.into_iter().nth((uid - OWN_FIRST_LIVE) as usize).and_then(|d| d.click);
                    match click {
                        Some(action) => run_action(&rt, g, &action, &name),
                        None => g.program.show(),
                    }
                }
                tray::Event::LeftClick(_) | tray::Event::Notified => settings(&rt, &name),
                tray::Event::Menu => {
                    let tray = rt.lock().program.tray();
                    let mut items = vec![];
                    if !tray.line.is_empty() {
                        items.push(tray::Item::info(tray.line));
                        items.push(tray::Item::Separator);
                    }
                    actions = tray.menu.iter().map(|m| m.action.clone()).collect();
                    items.extend(tray.menu.iter().enumerate().map(|(i, m)| tray::Item::entry(MENU_PROGRAM + i as u32, m.label.clone())));
                    items.push(tray::Item::entry(MENU_SETTINGS, crate::t!("kit.tray.settings")));
                    if background {
                        items.push(tray::Item::entry(MENU_AUTOSTART, autostart_label(&P::META)));
                    }
                    if updatable {
                        items.push(tray::Item::entry(MENU_UPDATE, crate::t!("kit.tray.update")));
                    }
                    items.push(tray::Item::Separator);
                    items.push(tray::Item::entry(MENU_QUIT, crate::t!("kit.tray.quit")));
                    return items;
                }
                tray::Event::Chosen(MENU_SETTINGS) => settings(&rt, &name),
                tray::Event::Chosen(MENU_AUTOSTART) => toggle_autostart(&P::META, &name),
                tray::Event::Chosen(MENU_UPDATE) => update_alone(&rt, &name),
                tray::Event::Chosen(MENU_QUIT) => finish(&rt, None, "Quit in its own menu"),
                // Windows shuts down or logs off: like Quit, so that the worker saves what it holds.
                tray::Event::EndSession => finish(&rt, None, "Windows shuts down"),
                tray::Event::Chosen(n) => {
                    if let Some(action) = actions.get((n - MENU_PROGRAM) as usize) {
                        run_action(&rt, rt.lock(), action, &name);
                    }
                }
            }
            vec![]
        }
    });
    rt.lock().waker = Some(waker);
    tray::run_loop();
}

/// A program's action from its own tray icons (a menu entry, a click on a live display), as the Toolbox would run it.
pub(super) fn run_action<P: Program>(rt: &Runtime<P>, mut g: MutexGuard<'_, Inner<P>>, action: &str, name: &str) {
    let toast = act(&mut g, action);
    nudge(&mut g, rt);
    push(&mut g, false, None);
    drop(g);
    // What would be a toast in the Toolbox: here a message, so the click is answered.
    if let Some(text) = toast {
        tell(name, &text, false);
    }
}

/// "Settings" in the program's own tray menu: its page in the running Toolbox. If none runs, the page opens in a
/// window of the program's own (feature `window`, `kit::window`) – no Toolbox is started for it (the user's choice,
/// 2026-12-11). Only a program without that feature starts the Toolbox that last said `hello` (without its window,
/// then on this page), and without one it names its settings file in a message.
pub(super) fn settings<P: Program>(rt: &Runtime<P>, name: &str) {
    let id = P::META.id;
    if open_in_toolbox(id) || page_window() {
        return;
    }
    let exe = rt.lock().settings.extra(TOOLBOX_EXE_KEY).and_then(|v| v.as_str()).map(PathBuf::from).filter(|p| p.is_file());
    let name = name.to_string();
    // Waiting for the Toolbox takes a moment – not on the tray's thread.
    std::thread::spawn(move || {
        if let Some(exe) = exe {
            let started = crate::process::spawn(&exe, &FOR_SETTINGS);
            if started.is_ok() && ipc::connect_wait(ipc::TOOLBOX, TOOLBOX_START).is_ok() && open_in_toolbox(id) {
                return;
            }
            log(&format!("the Toolbox could not be started for the settings ({}): {started:?}", exe.display()));
        }
        let text = crate::t!("kit.tray.no_toolbox", file = data_dir().join("settings.json").display());
        message_box(&name, &text, false);
    });
}

/// The settings window's process while it may be open.
pub(super) static PAGE_WINDOW_PID: Mutex<Option<u32>> = Mutex::new(None);

/// Opens the program's page in a window of its own – or brings the one already open to the front. `false` if the
/// program has no such window (built without the feature `window`) or it could not be started.
pub(super) fn page_window() -> bool {
    if !cfg!(feature = "window") {
        return false;
    }
    let mut pid = PAGE_WINDOW_PID.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(open) = *pid
        && !crate::process::wait_exit(open, Duration::ZERO)
    {
        to_front(open);
        return true;
    }
    match std::env::current_exe().and_then(|exe| crate::process::spawn(&exe, &[PAGE_WINDOW])) {
        Ok(started) => {
            *pid = Some(started);
            true
        }
        Err(e) => {
            log(&format!("the settings window could not be started: {e}"));
            false
        }
    }
}

/// Brings the visible window of process `pid` to the front (restored if it was minimised). winit has a second one, a tiny tool
/// window without a title that counts as visible and comes first once the real one is minimised: skipped.
pub(super) fn to_front(pid: u32) {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    unsafe extern "system" fn each(hwnd: HWND, wanted: LPARAM) -> windows_sys::core::BOOL {
        let mut of = 0u32;
        unsafe {
            GetWindowThreadProcessId(hwnd, &mut of);
            if of == wanted as u32 && IsWindowVisible(hwnd) != 0 && GetWindow(hwnd, GW_OWNER).is_null() && GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW == 0 {
                if IsIconic(hwnd) != 0 {
                    ShowWindow(hwnd, SW_RESTORE);
                }
                SetForegroundWindow(hwnd);
                return 0;
            }
        }
        1
    }
    unsafe { EnumWindows(Some(each), pid as LPARAM) };
}

/// The program's exe by the name in its manifest – not necessarily the running file: `build.ps1` and an update
/// rename a running exe aside and put the new one under the name. What autostart and a restart are meant to start.
pub(crate) fn installed_exe(meta: &Meta) -> PathBuf {
    let running = std::env::current_exe().unwrap_or_default();
    let named = crate::manifest::Manifest::parse(meta.manifest).ok().and_then(|m| m.exe).map(|exe| program_dir().join(exe));
    named.filter(|p| p.is_file()).unwrap_or(running)
}

pub(super) fn same_file(a: &Path, b: &Path) -> bool {
    matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

/// Whether the autostart entry is this copy's: it names this exe, or an exe that is gone (a moved folder, which
/// the next start repairs). Another copy's entry is left alone (DESIGN.md 2).
pub(super) fn autostart_mine(entry: &crate::autostart::Entry, exe: &Path) -> bool {
    entry.target.as_ref().is_some_and(|t| !t.exists() || same_file(t, exe))
}

/// What Windows does with this copy when it starts.
pub(crate) fn autostart_now(meta: &Meta) -> Autostart {
    use crate::autostart::State;
    let entry = crate::autostart::read(meta.id);
    let mine = autostart_mine(&entry, &installed_exe(meta));
    match (entry.state, entry.target) {
        (State::On, _) if mine => Autostart::On,
        (State::DisabledByWindows, _) if mine => Autostart::OffByWindows,
        (State::On | State::DisabledByWindows, Some(other)) => Autostart::OtherCopy(other.display().to_string()),
        _ => Autostart::Off,
    }
}

/// The same as the switch on the program's page in the Toolbox: on writes the entry for this exe (and switches on
/// one Windows had switched off), off removes it – only if it is this copy's.
pub(crate) fn set_autostart(meta: &Meta, on: bool) -> std::io::Result<()> {
    if on {
        return crate::autostart::set(meta.id, Some(&installed_exe(meta)));
    }
    match autostart_now(meta) {
        Autostart::On | Autostart::OffByWindows => crate::autostart::set(meta.id, None),
        Autostart::Off | Autostart::OtherCopy(_) => Ok(()),
    }
}

/// "Start with Windows" in the own menu – with a check mark when on, as the Toolbox's switch would show it.
pub(super) fn autostart_label(meta: &Meta) -> String {
    match autostart_now(meta) {
        Autostart::On => format!("✓ {}", crate::t!("kit.tray.autostart")),
        Autostart::OffByWindows => crate::t!("kit.tray.autostart_disabled"),
        Autostart::Off | Autostart::OtherCopy(_) => crate::t!("kit.tray.autostart"),
    }
}

/// A click on it.
pub(super) fn toggle_autostart(meta: &Meta, name: &str) {
    if let Err(e) = set_autostart(meta, autostart_now(meta) != Autostart::On) {
        tell(name, &crate::t!("kit.tray.autostart_failed", why = e), true);
    }
}

/// "Check for updates" in the own menu (DESIGN.md 9): the same steps as "Update" in the Toolbox – ask GitHub, load
/// a newer release, check its signature against the key of the installed version, swap the files – and then the
/// new version starts and this one ends. Asks before it installs. On a thread of its own: it waits for GitHub.
pub(super) fn update_alone<P: Program>(rt: &Runtime<P>, name: &str) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    let (rt, name) = (rt.clone(), name.to_string());
    std::thread::spawn(move || {
        let result = (|| -> Result<Option<String>, String> {
            let manifest = crate::manifest::Manifest::parse(P::META.manifest)?;
            let (Some(repository), Some(key)) = (&manifest.repository, &manifest.update_key) else { return Err(crate::t!("kit.update.not_possible")) };
            let home = program_dir();
            // A copy the developer builds himself gets its new version from build.ps1.
            if crate::update::developer_copy(&home) {
                return Ok(Some(crate::t!("kit.update.built")));
            }
            let Some(release) = crate::update::latest(repository, P::META.id)? else { return Ok(Some(crate::t!("kit.update.no_release"))) };
            if crate::update::compare_versions(&release.version, P::META.version) != std::cmp::Ordering::Greater {
                return Ok(Some(crate::t!("kit.update.up_to_date", version = P::META.version)));
            }
            // A message box does not scroll: only as much as fits on a small screen.
            const ROOM: usize = 700;
            let notes = if release.notes.is_empty() { String::new() } else { format!("{}\n\n", crate::update::shortened(&release.notes, ROOM)) };
            if !confirm(&name, &crate::t!("kit.update.ask", version = release.version, installed = P::META.version, name = name, notes = notes)) {
                return Ok(None);
            }
            let zip = crate::update::download(&release, key)?;
            crate::update::install(&zip, &home, P::META.id, Some(P::META.version))?;
            log(&format!("updated to {} – the new version starts", release.version));
            let pid = std::process::id().to_string();
            crate::process::spawn(&installed_exe(&P::META), &[AFTER, &pid]).map_err(|e| e.to_string())?;
            finish(&rt, None, "update")
        })();
        BUSY.store(false, Ordering::SeqCst);
        match result {
            Ok(Some(text)) => message_box(&name, &text, false),
            Ok(None) => {}
            Err(why) => message_box(&name, &crate::t!("kit.update.failed", why = why), true),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::autostart::tests::{forget, note, sandboxed};
    use crate::autostart::{Entry, State, read, set};

    const META: Meta = Meta { id: "kit_icon_test", version: "1.0.0", dist: "", manifest: r#"{"id":"kit_icon_test","name":"Icon Test","exe":"IconTest.exe","protocol":1,"background":true}"# };

    #[test]
    fn a_display_without_a_text_keeps_the_places_of_the_others() {
        let live = |texts: &[&str]| texts.iter().map(|t| crate::proto::Live { text: t.to_string(), ..Default::default() }).collect::<Vec<_>>();
        assert_eq!(shown_displays(&live(&["52", "47"])), [0, 1]);
        assert_eq!(shown_displays(&live(&["", "47"])), [1], "the second one stays the second icon");
        assert_eq!(shown_displays(&live(&["1", "2", "3", "4"])), [0, 1, 2]);
        assert!(shown_displays(&live(&["", " "])).is_empty() && shown_displays(&[]).is_empty(), "then the program's symbol");
    }

    /// The entry of the own menu through all it can meet – and the switch in the own window, which says on or off
    /// rather than "the other one".
    #[test]
    fn autostart_in_the_menu_and_as_a_switch() {
        let _guard = sandboxed();
        forget();
        let (plain, off_by_windows) = (crate::t!("kit.tray.autostart"), crate::t!("kit.tray.autostart_disabled"));
        let ticked = format!("✓ {plain}");
        let me = std::env::current_exe().unwrap();
        assert_eq!(installed_exe(&META), me, "no IconTest.exe beside the test: the running file");
        let click = || toggle_autostart(&META, "Icon Test");
        let shown = || (autostart_now(&META), autostart_label(&META));
        let mine = || Entry { state: State::On, target: Some(me.clone()) };

        assert_eq!(shown(), (Autostart::Off, plain.clone()));
        click();
        assert_eq!((shown(), read(META.id)), ((Autostart::On, ticked.clone()), mine()));
        click();
        assert_eq!((shown(), read(META.id)), ((Autostart::Off, plain.clone()), Entry::default()));

        // Switched off in Task Manager: a click allows it again.
        click();
        note(META.id, 3);
        assert_eq!(shown(), (Autostart::OffByWindows, off_by_windows));
        click();
        assert_eq!(shown(), (Autostart::On, ticked.clone()));
        note(META.id, 3);
        set_autostart(&META, false).unwrap();
        assert_eq!(shown().0, Autostart::Off);

        // Another copy's entry: off leaves it alone, on takes it over.
        let other = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32").join("ping.exe");
        set(META.id, Some(&other)).unwrap();
        assert_eq!(shown(), (Autostart::OtherCopy(other.display().to_string()), plain));
        set_autostart(&META, false).unwrap();
        assert_eq!(read(META.id).target, Some(other));
        click();
        assert_eq!((shown().0, read(META.id)), (Autostart::On, mine()));

        // An exe that is gone: this copy's, in a folder that was moved.
        set(META.id, Some(Path::new(r"C:\No Such Folder\IconTest.exe"))).unwrap();
        assert_eq!(shown(), (Autostart::On, ticked));
        // Said twice, it stays what was said.
        for on in [true, true, false, false] {
            set_autostart(&META, on).unwrap();
            assert_eq!(shown().0, if on { Autostart::On } else { Autostart::Off });
        }
        forget();
    }
}
