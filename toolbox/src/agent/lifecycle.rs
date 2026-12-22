//! Kit programs followed over their pipe; start, stop, restart – also after a crash.

use super::*;

pub(super) fn script_running(id: &str) -> bool {
    Job::open(id).is_some_and(|job| job.active_processes() > 0)
}

/// Connects to a kit program and follows its status and tray data on a thread of its own. If the agent follows it
/// already, only `first` is sent.
pub(super) fn follow(shared: &Shared, id: &str, first: Option<Command>) {
    {
        let a = lock(shared);
        if a.entry(id).is_none_or(|e| e.kind != Kind::Kit) {
            return;
        }
        if let Some(link) = a.links.get(id) {
            if let Some(cmd) = &first {
                let _ = link.conn.send(cmd);
            }
            return;
        }
    }
    let Ok(conn) = ipc::connect(id) else { return };
    {
        let mut a = lock(shared);
        if let Some(link) = a.links.get(id) {
            // Somebody else was quicker (the program announced itself twice).
            if let Some(cmd) = &first {
                let _ = link.conn.send(cmd);
            }
            return;
        }
        if conn.send(&Command::Hello(a.hello())).is_err() {
            return;
        }
        if let Some(cmd) = &first {
            let _ = conn.send(cmd);
        }
        a.links.insert(id.to_string(), Link { conn: conn.clone(), tray: ProgramTray::default(), pid: None, own_icons: false, checked: false });
    }
    let (shared, id) = (shared.clone(), id.to_string());
    std::thread::spawn(move || {
        let mut bye = false;
        while let Some(state) = conn.read::<State>() {
            let mut a = lock(&shared);
            match state {
                State::Hello { pid, own_icons, .. } => {
                    if let Some(link) = a.links.get_mut(&id) {
                        link.pid = Some(pid);
                        link.own_icons = own_icons;
                    }
                    continue;
                }
                State::Status(s) => {
                    let running = s.running;
                    if let Some(e) = a.entry_mut(&id) {
                        e.run = Run { running: Some(s.running), state: s.state, text: s.text, ..Default::default() };
                    }
                    let first = a.links.get_mut(&id).is_some_and(|l| !std::mem::replace(&mut l.checked, true));
                    if first && running && outdated(&a, &id) {
                        started_anew_if_old(&mut a, &shared, &id);
                    }
                }
                State::Tray(tray) => {
                    if let Some(link) = a.links.get_mut(&id) {
                        link.tray = tray;
                    }
                }
                State::Bye => {
                    bye = true;
                    continue;
                }
                _ => continue,
            }
            a.changed();
        }
        let mut a = lock(&shared);
        // Not if the agent itself let go of it (the program was taken off the list).
        if a.links.get(&id).is_some_and(|l| Arc::ptr_eq(&l.conn, &conn)) {
            a.links.remove(&id);
            let (ran, again) = a.entry(&id).map_or((false, false), |e| (e.run.running == Some(true), e.restart_after_crash(&a.settings.value)));
            if let Some(e) = a.entry_mut(&id) {
                // A pipe that closes without `bye`: the program did not end on purpose (DESIGN.md 8).
                e.run = Run { running: Some(false), crashed: !bye, ..Default::default() };
            }
            if !bye {
                app::log(&format!("{id} ended without saying bye – crashed?"));
                // Only what ran: a process that only served its page has nothing to start again.
                if ran && again {
                    restart_after_crash(&mut a, &shared, &id);
                }
            }
            a.changed();
        }
    });
}

/// How often "Restart after a crash" starts a program again within `RESTART_WINDOW` before it gives up.
pub(super) const RESTARTS: usize = 3;

pub(super) const RESTART_WINDOW: Duration = Duration::from_secs(600);

/// Which restart within `RESTART_WINDOW` this one would be (noted in `times`) – `None`: there were enough.
pub(super) fn next_restart(times: &mut Vec<Instant>, now: Instant) -> Option<usize> {
    times.retain(|t| now.duration_since(*t) < RESTART_WINDOW);
    if times.len() >= RESTARTS {
        return None;
    }
    times.push(now);
    Some(times.len())
}

/// "Restart after a crash" (DESIGN.md 8): starts the program again after a moment – at most three times in ten
/// minutes; then it gives up and says so, so a program that crashes at once does not run in circles.
pub(super) fn restart_after_crash(a: &mut Agent, shared: &Shared, id: &str) {
    let name = a.entry(id).map(name_of).unwrap_or_else(|| id.to_string());
    let Some(n) = next_restart(a.restarts.entry(id.to_string()).or_default(), Instant::now()) else {
        if let Some(e) = a.entry_mut(id) {
            e.run.gave_up = true;
        }
        return a.toast(t!("toast.crash.gave_up", name = name), true);
    };
    app::log(&format!("{id} is started again after its crash ({n} of {RESTARTS})"));
    a.toast(t!("toast.crash.restarted", name = name, n = n), false);
    let (shared, id) = (shared.clone(), id.to_string());
    std::thread::spawn(move || {
        // What crashed may still be on its way out.
        std::thread::sleep(Duration::from_secs(2));
        act(&shared, start, id);
    });
}

/// Connects to every kit program on the list whose process is there. Called at the start and when the list
/// changes; afterwards programs announce themselves (`started`), so nothing is polled.
pub(super) fn follow_running(shared: &Shared) {
    let ids: Vec<String> = lock(shared).programs.iter().filter(|e| e.kind == Kind::Kit).map(|e| e.id().to_string()).collect();
    for id in ids {
        if ipc::exists(&id) {
            follow(shared, &id, None);
        }
    }
}

/// Does the program's process run an older build than its exe now is? `build.ps1` and an update rename the
/// running exe and put the new one under its name – Stop and Start only switch the workers off and on, so without
/// this the old build would keep running until the program is quit.
pub(super) fn outdated(a: &Agent, id: &str) -> bool {
    let (Some(pid), Some(exe)) = (a.links.get(id).and_then(|l| l.pid), a.entry(id).and_then(Entry::exe)) else { return false };
    exe.exists() && process::runs_from(pid, &exe) == Some(false)
}

/// A program the agent finds running an older build when it connects (after "Restart the Toolbox", or any start
/// of the Toolbox): it is started again from the new exe, with its workers on as before.
pub(super) fn started_anew_if_old(a: &mut Agent, shared: &Shared, id: &str) {
    app::log(&format!("{id} runs an older build – started again from the new one"));
    let name = a.entry(id).map(name_of).unwrap_or_else(|| id.to_string());
    a.toast(t!("toast.new_build", name = name), false);
    act(shared, restart, id.to_string());
}

/// Asks a kit program to quit – over the agent's connection, or a new one (which must begin with `hello`, or the
/// program closes it unheard).
pub(super) fn send_quit(shared: &Shared, id: &str) {
    let (link, hello) = {
        let a = lock(shared);
        (a.links.get(id).map(|l| l.conn.clone()), a.hello())
    };
    match link {
        Some(conn) => {
            let _ = conn.send(&Command::Quit);
        }
        None => {
            if let Ok(conn) = ipc::connect(id) {
                let _ = conn.send(&Command::Hello(hello));
                let _ = conn.send(&Command::Quit);
            }
        }
    }
}

/// Quits a kit program and waits until it has ended. `false`: it did not end within five seconds.
pub(super) fn quit_program(shared: &Shared, id: &str) -> bool {
    send_quit(shared, id);
    wait_until(Duration::from_secs(5), || !ipc::exists(id))
}

/// Some of these wait (a restart waits until the program has ended), so each runs on a thread of its own.
pub(super) fn act(shared: &Shared, what: fn(&Shared, &str), id: String) {
    let shared = shared.clone();
    std::thread::spawn(move || {
        what(&shared, &id);
        // What was started or stopped needs a moment until it shows.
        std::thread::sleep(Duration::from_millis(400));
        let mut a = lock(&shared);
        if a.refresh() {
            a.changed();
        }
    });
}

pub(super) fn name_of(entry: &Entry) -> String {
    entry.manifest.name.get(&i18n::language()).to_string()
}

pub(super) fn start(shared: &Shared, id: &str) {
    let Some(entry) = lock(shared).entry(id).cloned() else { return };
    let failed = |why: String| lock(shared).toast(t!("toast.did_not_start", name = name_of(&entry), why = why), true);
    match entry.kind {
        Kind::Kit => {
            // Its process may be there already, serving its page with the workers off: then `start` goes to that
            // very process instead of launching a second one (DESIGN.md 4.4).
            if lock(shared).links.contains_key(id) || ipc::exists(id) {
                // That process may be an older build (rebuilt or updated meanwhile): then it ends, and the new exe
                // starts instead.
                follow(shared, id, None);
                wait_until(Duration::from_secs(1), || lock(shared).links.get(id).is_none_or(|l| l.pid.is_some()));
                if !outdated(&lock(shared), id) {
                    follow(shared, id, Some(Command::Start));
                    return;
                }
                app::log(&format!("{id} runs an older build – Start starts the new one"));
                if !quit_program(shared, id) {
                    return lock(shared).toast(t!("toast.did_not_stop", name = name_of(&entry)), true);
                }
                lock(shared).toast(t!("toast.new_build", name = name_of(&entry)), false);
            }
            if let Some(exe) = entry.exe() {
                match process::spawn(&exe, &[]) {
                    // On a thread of its own: an update that starts a program again goes on with the next one.
                    Ok(pid) => {
                        let (shared, id) = (shared.clone(), id.to_string());
                        std::thread::spawn(move || follow_started(&shared, &id, pid));
                    }
                    Err(e) => failed(e.to_string()),
                }
            }
        }
        Kind::Exe => {
            if let Some(Err(e)) = entry.exe().map(|exe| process::spawn(&exe, &[])) {
                failed(e.to_string());
            }
        }
        Kind::Script => {
            if !script_running(id) {
                let started = library::script_command(&entry).and_then(|cmd| {
                    let job = Job::create(id).map_err(|e| e.to_string())?;
                    job.spawn(&cmd, Some(&entry.home)).map_err(|e| e.to_string())
                });
                if let Err(e) = started {
                    return failed(e);
                }
            }
            if let Some(launch) = &entry.manifest.launch {
                if !process::open(launch) {
                    failed(launch.clone());
                }
            }
        }
    }
}

/// How long a program that was just started may take until its pipe is there. Windows holds some starts for a good five
/// seconds before the program's first line runs (measured 2026-12-22).
pub(super) const PIPE_WAIT: Duration = Duration::from_secs(20);

/// Follows a kit program the agent has just started (process `pid`) as soon as its pipe is there. It also announces
/// itself (`started`), but only to the Toolbox in daily use: the preview (`crate::NEXT`) would never hear of it. Returns
/// when the program is followed, whoever was quicker, or when nothing more can come: it has ended, or left the list.
pub(super) fn follow_started(shared: &Shared, id: &str, pid: u32) {
    wait_until(PIPE_WAIT, || {
        // Asked before the pipe: a process may hand over to another one, which serves the pipe, and end.
        let ended = process::wait_exit(pid, Duration::ZERO);
        if ipc::exists(id) {
            follow(shared, id, None);
        }
        let a = lock(shared);
        ended || a.links.contains_key(id) || a.entry(id).is_none()
    });
}

pub(super) fn stop(shared: &Shared, id: &str) {
    let Some(entry) = lock(shared).entry(id).cloned() else { return };
    match entry.kind {
        // Switches the workers off; the process ends by itself when nobody looks at its page.
        Kind::Kit => {
            if let Some(link) = lock(shared).links.get(id) {
                let _ = link.conn.send(&Command::Stop);
            }
        }
        // The script together with everything it started.
        Kind::Script => {
            if let Some(job) = Job::open(id) {
                job.terminate();
            }
        }
        Kind::Exe => {}
    }
}

pub(super) fn wait_until(timeout: Duration, mut done: impl FnMut() -> bool) -> bool {
    let t = Instant::now();
    while !done() {
        if t.elapsed() > timeout {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    true
}

pub(super) fn restart(shared: &Shared, id: &str) {
    let Some(entry) = lock(shared).entry(id).cloned() else { return };
    let ended = match entry.kind {
        Kind::Kit => quit_program(shared, id),
        Kind::Script => {
            stop(shared, id);
            wait_until(Duration::from_secs(5), || !script_running(id))
        }
        Kind::Exe => return,
    };
    if ended {
        start(shared, id);
    } else {
        lock(shared).toast(t!("toast.did_not_stop", name = name_of(&entry)), true);
    }
}
