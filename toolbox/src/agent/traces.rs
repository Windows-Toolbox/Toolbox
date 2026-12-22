//! What the Toolbox itself has in Windows; Clean up and Uninstall all.

use super::*;

/// Reads again what the Toolbox has in Windows (the shortcut through COM – only after it may have changed).
pub(super) fn read_own(a: &mut Agent) {
    a.own = system::own(&own_exe());
}

/// "Start the Toolbox with Windows" and "Show in the Start menu" (DESIGN.md 8). Off removes only what starts this
/// copy – another copy's entry or shortcut is left alone.
pub(super) fn set_own(shared: &Shared, autostart_on: Option<bool>, start_menu_on: Option<bool>) {
    let mut a = lock(shared);
    let exe = own_exe();
    let result = match (autostart_on, start_menu_on) {
        (Some(true), _) => autostart::set(crate::PIPE, Some(&exe)).map_err(|e| e.to_string()),
        (Some(false), _) if a.own.autostart_is_mine() => autostart::set(crate::PIPE, None).map_err(|e| e.to_string()),
        (_, Some(true)) => system::write_shortcut(&system::shortcut_path(), &exe),
        (_, Some(false)) if a.own.shortcut_is_mine() => system::remove(&Trace::Shortcut { path: system::shortcut_path(), target: None }),
        _ => Ok(()),
    };
    if let Err(why) = result {
        a.toast(t!("toast.own_failed", why = why), true);
    }
    read_own(&mut a);
    // Also after a refusal: the window then shows what holds.
    a.last_sent.clear();
    a.changed();
}

/// What still names an exe that is gone after a move is pointed at the new place: the Toolbox's own entries, and
/// "Start with Windows" of every program on the list. Before Clean up looks, so a moved program is not "left over".
pub(super) fn repair_all(a: &Agent) {
    system::repair_own(&own_exe());
    for e in a.programs.iter().filter(|e| e.has_autostart()) {
        if let Some(exe) = e.exe().filter(|exe| exe.is_file()) {
            autostart::repair(e.id(), &exe);
        }
    }
}

/// Clean up and Uninstall all: what there is, for the window to list before anything is removed.
pub(super) fn find_traces(shared: &Shared, everything: bool) {
    if refused(shared) {
        return;
    }
    let shared = shared.clone();
    std::thread::spawn(move || {
        let listed = {
            let a = lock(&shared);
            repair_all(&a);
            listed_ids(&a)
        };
        let traces = system::traces(everything, &listed);
        lock(&shared).tell(&Tell::Traces { everything, traces });
    });
}

/// The ids of the programs on the list – a setup of one of them is not "left over".
pub(super) fn listed_ids(a: &Agent) -> Vec<String> {
    a.programs.iter().map(|e| e.id().to_string()).collect()
}

/// Clean up: removes what the window listed – as far as it still belongs to no program.
pub(super) fn clean_up(shared: &Shared, chosen: Vec<Trace>) {
    if refused(shared) {
        return;
    }
    let listed = listed_ids(&lock(shared));
    let now = system::traces(false, &listed);
    let chosen: Vec<Trace> = chosen.into_iter().filter(|t| now.contains(t)).collect();
    let (removed, failed) = system::remove_all(&chosen);
    let mut a = lock(shared);
    read_own(&mut a);
    for e in &mut a.programs {
        e.read_autostart();
    }
    match failed.first() {
        Some(why) => a.toast(t!("toast.clean_failed", why = why), true),
        None => a.toast(t!("toast.cleaned", count = removed), false),
    }
    a.last_sent.clear();
    a.changed();
}

/// Uninstall all (DESIGN.md 9): every trace out of Windows, every program and the Toolbox ended, and the Toolbox's
/// folder opened – deleting it is left to the user.
pub(super) fn uninstall(shared: &Shared) {
    if refused(shared) {
        return;
    }
    let (_, failed) = system::remove_all(&system::traces(true, &[]));
    for why in failed {
        app::log(&format!("uninstall: not everything could be removed: {why}"));
    }
    let mut a = lock(shared);
    app::log("uninstalled: every entry in Windows removed, the Toolbox and all programs end");
    // The Toolbox's folder and every program's that does not lie in it – what is left to delete by hand.
    let mut folders = vec![a.base.clone()];
    for entry in &a.programs {
        if !folders.iter().any(|f| entry.folder.starts_with(f)) {
            folders.push(entry.folder.clone());
        }
    }
    a.uninstalled = Some(folders);
    a.quit = Some(true);
    if let Some(waker) = a.waker {
        waker.wake();
    }
}

/// The preview (`Agent::next`) leaves Clean up and Uninstall all to the Toolbox in daily use: what they would remove
/// belongs to that one.
fn refused(shared: &Shared) -> bool {
    let a = lock(shared);
    if a.next {
        a.toast(t!("toast.next.not_here"), false);
    }
    a.next
}
