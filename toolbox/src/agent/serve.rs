//! The pipe: windows and programs that connect, and what each message does.

use super::*;

/// `show` to a running program – it opens its own window, or asks for its page. It may come to the front for it:
/// the click happened here.
pub(super) fn show_program(a: &mut Agent, id: &str) {
    unsafe { AllowSetForegroundWindow(ANY_PROCESS) };
    match a.links.get(id) {
        Some(link) => {
            let _ = link.conn.send(&Command::Show);
        }
        None => open_window(a, Some(id.to_string())),
    }
}

/// Opens the window – or brings the open one to the front – on this program's page if given.
pub(super) fn open_window(a: &mut Agent, id: Option<String>) {
    // The click happened here (tray) or in a second start of the exe; the window is another process and may
    // come to the front for it.
    unsafe { AllowSetForegroundWindow(ANY_PROCESS) };
    if !a.windows.is_empty() {
        a.tell(&Tell::Show { id });
        return;
    }
    if a.window_started.is_some_and(|t| t.elapsed() < Duration::from_secs(10)) {
        // It is starting: it gets this as soon as it has connected.
        a.pending_show = Some(id);
        return;
    }
    let Ok(exe) = std::env::current_exe() else { return };
    let mut args = vec![crate::WINDOW];
    if let Some(id) = &id {
        args.push(id);
    }
    match process::spawn(&exe, &args) {
        Ok(_) => a.window_started = Some(Instant::now()),
        Err(e) => app::log(&format!("the window could not be started: {e}")),
    }
}

/// While a window is open: once a second, look at what does not report by itself, and at the programs' files. Ends with
/// the last window. The first round comes at once.
pub(super) fn watch(shared: &Shared) {
    let shared = shared.clone();
    app::thread("watch", move || {
        loop {
            {
                let mut a = lock(&shared);
                if a.windows.is_empty() {
                    a.watching = false;
                    return;
                }
                if a.refresh() {
                    a.changed();
                }
            }
            look_at_files(&shared);
            std::thread::sleep(Duration::from_secs(1));
        }
    });
}

/// The drives (or shares) one has to wait for when one looks at a program: where it lies, and where the exe lies that
/// Windows starts for it.
pub(super) type Drives = [Option<String>; 2];

fn drives(e: &Entry) -> Drives {
    let drive = |path: &Path| match path.components().next() {
        Some(Component::Prefix(p)) => Some(p.as_os_str().to_string_lossy().to_lowercase()),
        _ => None,
    };
    [drive(&e.home), e.autostart.as_ref().and_then(|a| a.target.as_deref()).and_then(drive)]
}

/// Looks at the files of every program on the list. Not part of `Agent::refresh`, which the tray's thread calls too: a
/// drive that is asleep or gone makes one wait for seconds. So the lock is free meanwhile, nobody waits for it – and one
/// drive not for another: each is looked at on a thread of its own, that ends with it. One that has not answered since the
/// last round is not asked again.
pub(super) fn look_at_files(shared: &Shared) -> Vec<JoinHandle<()>> {
    look_at_files_with(shared, Entry::look)
}

pub(super) fn look_at_files_with(shared: &Shared, look: impl Fn(&Entry) -> Files + Clone + Send + 'static) -> Vec<JoinHandle<()>> {
    let mut by_drives: BTreeMap<Drives, Vec<Entry>> = BTreeMap::new();
    {
        let mut a = lock(shared);
        for e in &a.programs {
            by_drives.entry(drives(e)).or_default().push(e.clone());
        }
        by_drives.retain(|drives, _| a.looking.insert(drives.clone()));
    }
    let start = |(drives, programs): (Drives, Vec<Entry>)| {
        let (shared, look) = (shared.clone(), look.clone());
        std::thread::spawn(move || {
            let look = |e: Entry| {
                let files = look(&e);
                (e, files)
            };
            let seen = programs.into_iter().map(look).collect();
            let mut a = lock(&shared);
            a.looking.remove(&drives);
            if a.saw(seen) {
                a.changed();
            }
        })
    };
    by_drives.into_iter().map(start).collect()
}

pub(super) fn serve(shared: Shared, conn: Arc<Conn>) {
    let mut is_window = false;
    while let Some(ask) = conn.read::<Ask>() {
        if ask == Ask::Window {
            if !is_window {
                is_window = true;
                let (tx, rx) = sync_channel::<String>(64);
                {
                    let conn = conn.clone();
                    std::thread::spawn(move || {
                        for line in rx {
                            if conn.send_line(&line).is_err() {
                                conn.close();
                                break;
                            }
                        }
                    });
                }
                let mut a = lock(&shared);
                a.windows.push(WindowLink { conn: conn.clone(), tx, away: false });
                a.window_started = None;
                window_is_back(&a);
                a.refresh();
                a.last_sent.clear();
                a.changed();
                if let Some(id) = a.pending_show.take() {
                    a.tell(&Tell::Show { id });
                }
                if !a.watching {
                    a.watching = true;
                    watch(&shared);
                }
            }
            continue;
        }
        if let Ask::Away { on } = ask {
            let mut a = lock(&shared);
            if let Some(window) = a.windows.iter_mut().find(|w| Arc::ptr_eq(&w.conn, &conn)) {
                window.away = on;
                if !on {
                    window_is_back(&a);
                }
                // What is in sight now needs no mark.
                a.changed();
            }
            continue;
        }
        handle(&shared, ask);
    }
    if is_window {
        lock(&shared).windows.retain(|w| !Arc::ptr_eq(&w.conn, &conn));
    }
}

pub(super) fn handle(shared: &Shared, ask: Ask) {
    match ask {
        Ask::Show { id } => open_window(&mut lock(shared), id),
        Ask::Started { id } => follow(shared, &id, None),
        Ask::Quit { all } => {
            lock(shared).ask_to_quit(Quit { all, relaunch: false, reason: "asked to quit" });
        }
        Ask::RestartToolbox => lock(shared).ask_to_quit(Quit { all: false, relaunch: true, reason: "restart" }),
        Ask::Look { language, theme, zoom } => {
            let mut a = lock(shared);
            let new = with_look(&a.settings.value, language, theme, zoom);
            if new == a.settings.value {
                return;
            }
            a.settings.value = new;
            a.save();
            i18n::set_language(&a.settings.value.language);
            // Every running kit program switches along – and remembers it for its own windows (DESIGN.md 4.3).
            let hello = Command::Hello(a.hello());
            for link in a.links.values() {
                let _ = link.conn.send(&hello);
            }
            a.changed();
        }
        Ask::Add { folder } => {
            {
                let mut a = lock(shared);
                let a = &mut *a;
                let added = library::add(&mut a.settings.value, &a.programs, &a.base, &folder);
                a.save();
                a.reload();
                a.refresh();
                a.tell(&Tell::Added(added));
                a.changed();
            }
            follow_running(shared);
        }
        Ask::Replace { folder } => {
            {
                let mut a = lock(shared);
                let a = &mut *a;
                if let Err(e) = library::replace(&mut a.settings.value, &a.programs, &a.base, &folder) {
                    return a.toast(format!("{}: {e}", folder.display()), true);
                }
                a.save();
                a.reload();
                a.refresh();
                a.changed();
            }
            follow_running(shared);
        }
        Ask::Remove { stored } => {
            let mut a = lock(shared);
            // Off the list, a program also stops starting with Windows: the Toolbox would no longer show the switch.
            // Only an entry that starts this copy – another copy's is left alone.
            if let Some(entry) = a.programs.iter().find(|e| e.stored == stored).filter(|e| e.autostart_is_mine()) {
                if let Err(e) = autostart::set(entry.id(), None) {
                    app::log(&format!("the autostart entry of {} could not be removed: {e}", entry.id()));
                }
            }
            // … and its other traces go: added again one day, it would silently have the switch on.
            if let Some(id) = a.programs.iter().find(|e| e.stored == stored).map(|e| e.id().to_string()) {
                a.settings.value.restart_after_crash.retain(|i| i != &id);
                a.settings.value.notify_programs.retain(|i| i != &id);
                a.restarts.remove(&id);
                if a.recent.value.crashes.remove(&id).is_some() {
                    a.save_recent();
                }
            }
            a.settings.value.programs.retain(|s| s != &stored);
            a.save();
            a.reload();
            a.changed();
        }
        Ask::Open { id } => show_program(&mut lock(shared), &id),
        Ask::Start { id } => act(shared, start, id),
        Ask::Stop { id } => act(shared, stop, id),
        Ask::Restart { id } => act(shared, restart, id),
        Ask::Autostart { id, on } => {
            let mut a = lock(shared);
            let Some(entry) = a.entry(&id).filter(|e| e.has_autostart()).cloned() else { return };
            let result = match entry.exe() {
                Some(exe) if on => autostart::set(&id, Some(&exe)),
                // Off: only an entry that starts this copy.
                _ if !on && entry.autostart_is_mine() => autostart::set(&id, None),
                _ => Ok(()),
            };
            if let Err(e) = result {
                a.toast(t!("toast.autostart_failed", name = name_of(&entry), why = e), true);
            }
            if let Some(e) = a.entry_mut(&id) {
                e.read_autostart();
            }
            // Also after a refusal: the window then shows what holds.
            a.last_sent.clear();
            a.changed();
        }
        Ask::Update { id } => update_program(shared, id),
        Ask::UpdateAll => update_all(shared),
        Ask::Check => check_now(shared),
        Ask::CheckByItself { on } => set_checking(shared, on),
        Ask::Notify { what, on } => set_notify(shared, what, on),
        Ask::NewsSeen { id } => {
            let mut a = lock(shared);
            if a.updates.value.news.remove(&id).is_some() {
                a.save_updates();
                a.changed();
            }
        }
        Ask::Catalog => load_catalog(shared),
        Ask::Get { id } => get_program(shared, id),
        Ask::RestartAfterCrash { id, on } => {
            let mut a = lock(shared);
            if a.entry(&id).is_none_or(|e| !e.has_autostart()) {
                return;
            }
            let list = &mut a.settings.value.restart_after_crash;
            list.retain(|i| i != &id);
            if on {
                list.push(id.clone());
            }
            a.restarts.remove(&id);
            a.save();
            a.changed();
        }
        Ask::OwnAutostart { on } => set_own(shared, Some(on), None),
        Ask::OwnIcon { on } => {
            let mut a = lock(shared);
            a.settings.value.tray_icon = on;
            a.save();
            a.changed();
        }
        Ask::StartMenu { on } => set_own(shared, None, Some(on)),
        Ask::Export { file, logins } => export(shared, file, logins),
        Ask::Diagnosis => diagnose(shared),
        Ask::ImportCheck { file } => check_import(shared, file),
        Ask::Import { file } => import(shared, file),
        Ask::Traces { everything } => find_traces(shared, everything),
        Ask::CleanUp { traces } => clean_up(shared, traces),
        Ask::Uninstall => uninstall(shared),
        Ask::ForceEnd { id } => act(shared, force_end, id),
        Ask::ClearRecent => {
            let mut a = lock(shared);
            a.recent.value.messages.clear();
            a.save_recent();
            a.changed();
        }
        Ask::Welcomed => {
            let mut a = lock(shared);
            // Settings from before the welcome do not get the key.
            if a.welcome() {
                a.settings.set_extra(WELCOME, false.into());
                a.save();
                a.changed();
            }
        }
        Ask::Fetch { id } => fetch_program(shared, id),
        Ask::Window | Ask::Away { .. } | Ask::Unknown => {}
    }
}

/// The settings with another look; what is invalid leaves that part as it is.
pub(super) fn with_look(now: &library::Settings, language: String, theme: String, zoom: f32) -> library::Settings {
    library::Settings {
        language: if i18n::is_language(&language) { language } else { now.language.clone() },
        theme: if kit::ui::THEMES.contains(&theme.as_str()) { theme } else { now.theme.clone() },
        zoom: if (0.5..=3.0).contains(&zoom) { zoom } else { now.zoom },
        ..now.clone()
    }
}
