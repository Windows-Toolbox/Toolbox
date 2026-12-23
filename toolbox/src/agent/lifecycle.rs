//! Kit programs followed over their pipe; start, stop, restart, end by force – and what happens when a pipe closes: a
//! wanted end, a crash, a shutdown of Windows.

use super::*;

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
        a.links.insert(id.to_string(), Link::new(conn.clone()));
    }
    let (shared, id) = (shared.clone(), id.to_string());
    app::thread(&format!("follow {id}"), move || {
        while let Some(state) = conn.read::<State>() {
            heard(&shared, &id, &conn, state);
        }
        closed(&shared, &id, &conn);
    });
}

/// What a followed program says.
fn heard(shared: &Shared, id: &str, conn: &Conn, state: State) {
    match state {
        State::Hello { pid, own_icons, .. } => {
            // Held only if Windows says the same as the program: its exit code is read, and it may be ended by force.
            let process = if conn.server_pid() == Some(pid) { Process::open(pid).ok().map(Arc::new) } else { None };
            if let Some(link) = lock(shared).links.get_mut(id) {
                (link.pid, link.process, link.own_icons) = (Some(pid), process, own_icons);
            }
        }
        State::Status(s) => {
            let running = s.running;
            let first = {
                let mut a = lock(shared);
                let mut again = false;
                if let Some(e) = a.entry_mut(id) {
                    again = running && e.run.running == Some(false);
                    e.run = Run { running: Some(running), state: s.state, text: s.text, ..Default::default() };
                }
                // Switched on again, by whomever: from now on it is no longer the one that was stopped.
                if let Some(link) = a.links.get_mut(id).filter(|_| again) {
                    link.stop_asked = false;
                }
                // Stop did work, only late. After a failed Quit this says nothing: the process is still there.
                if !running && a.stuck.get(id) == Some(&Stuck::Stop) {
                    a.stuck.remove(id);
                }
                let first = a.links.get_mut(id).is_some_and(|l| !std::mem::replace(&mut l.checked, true));
                a.changed();
                first
            };
            watch_red(shared, id);
            if first {
                look_whose(shared, id, running);
            }
        }
        State::Tray(tray) => {
            let mut a = lock(shared);
            if let Some(link) = a.links.get_mut(id) {
                link.tray = tray;
            }
            a.changed();
        }
        // The answer to an entry of the tray menu: only this connection gets it.
        State::Toast { text, error } if !text.is_empty() => {
            let mut a = lock(shared);
            let name = a.entry(id).map_or_else(|| id.to_string(), name_of);
            a.toast(format!("{name}: {text}"), error);
        }
        State::Bye => {
            if let Some(link) = lock(shared).links.get_mut(id) {
                link.bye = true;
            }
        }
        _ => {}
    }
}

// ---------- whose process it is ----------

/// Which file a program's process runs, seen from the exe on the list.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Whose {
    /// The listed exe.
    Listed,
    /// The listed exe as it was: `build.ps1` and an update rename the running file (`X.<time>.old.exe`) and put the new
    /// one under its name. Stop and Start only switch the workers off and on, so the old build would keep running until
    /// the program is quit.
    OlderBuild,
    /// Any other file: another copy of the program, with a `data\` of its own.
    OtherCopy,
}

/// Whose process it is that runs the file `runs`. `None`: not known, one of the two cannot be read. The listed exe may be
/// missing, though: a process from another folder is another copy all the same.
pub(super) fn whose(runs: &Path, listed: &Path) -> Option<Whose> {
    let real = |path: &Path| std::fs::canonicalize(path).ok();
    real(runs)?;
    let (from, home) = (real(runs.parent()?)?, real(listed.parent()?)?);
    if real(listed).is_none() {
        return (from != home).then_some(Whose::OtherCopy);
    }
    Some(if library::same_file(runs, listed) {
        Whose::Listed
    } else if from == home && put_aside(runs, listed) {
        Whose::OlderBuild
    } else {
        Whose::OtherCopy
    })
}

/// Is `file` named the way a running exe is put aside: `<stem>.<anything>.old.exe`?
fn put_aside(file: &Path, exe: &Path) -> bool {
    let lower = |part: Option<&std::ffi::OsStr>| part.unwrap_or_default().to_string_lossy().to_lowercase();
    let (name, stem) = (lower(file.file_name()), lower(exe.file_stem()));
    name.strip_prefix(&format!("{stem}.")).and_then(|rest| rest.strip_suffix(".old.exe")).is_some_and(|between| !between.is_empty())
}

pub(super) fn whose_process(pid: u32, listed: &Path) -> Option<Whose> {
    whose(&Process::open(pid).ok()?.exe()?, listed)
}

/// The first status of a program the agent has found. One that runs an older build (after "Restart the Toolbox", or any
/// start of the Toolbox) is started again from the new exe, with its workers on as before. Another copy is never quit
/// or started again without a click.
fn look_whose(shared: &Shared, id: &str, running: bool) {
    let (pid, exe) = {
        let a = lock(shared);
        (a.links.get(id).and_then(|l| l.pid), a.entry(id).and_then(Entry::exe))
    };
    let (Some(pid), Some(exe)) = (pid, exe) else { return };
    match whose_process(pid, &exe) {
        Some(Whose::OlderBuild) if running => {
            app::log(&format!("{id} runs an older build – started again from the new one"));
            {
                let mut a = lock(shared);
                let name = a.entry(id).map_or_else(|| id.to_string(), name_of);
                a.toast(t!("toast.new_build", name = name), false);
            }
            act(shared, restart, id.to_string());
        }
        Some(Whose::OtherCopy) => {
            let path = Process::open(pid).ok().and_then(|p| p.exe()).unwrap_or_default();
            app::log(&format!("{id} runs from another folder: {}", path.display()));
        }
        _ => {}
    }
}

// ---------- the pipe has closed ----------

/// What is known when a program's pipe has closed without `bye`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(super) struct Close {
    /// Windows ends the session.
    pub ending: bool,
    /// The agent ended it by force …
    pub forced: bool,
    /// … or had asked it to quit …
    pub quit_asked: bool,
    /// … or the user had clicked Stop. It may have hung then, and ended late or in Task Manager.
    pub stop_asked: bool,
    /// Its files are just being swapped.
    pub installing: bool,
    /// Its workers ran. A process that only served its page has nothing to start again.
    pub ran: bool,
    /// "Restart after a crash" is on.
    pub switch: bool,
    /// It is still on the list.
    pub listed: bool,
    /// It runs again already: followed, and its last status says so. That a process is there is not enough – the window
    /// starts one with its workers off, only for the page.
    pub back: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Verdict {
    /// It ended with the Windows session.
    Session,
    /// It ended because the agent wanted it to.
    Wanted,
    /// `noted`: worth a message and the time of its last crash. `again`: start it again.
    Crash { noted: bool, again: bool },
}

pub(super) fn judge(c: &Close) -> Verdict {
    if c.ending {
        Verdict::Session
    } else if c.forced || c.quit_asked || c.stop_asked {
        Verdict::Wanted
    } else {
        let noted = c.ran && c.listed;
        Verdict::Crash { noted, again: noted && c.switch && !c.installing && !c.back }
    }
}

/// How long after the close it is decided what it was. When Windows shuts down, programs may end before the agent hears of
/// it; and what crashed may still be on its way out.
const DECIDE_AFTER: Duration = Duration::from_secs(2);

/// A pipe has closed (DESIGN.md 8). Runs on the program's `follow` thread, which has nothing else to do any more.
fn closed(shared: &Shared, id: &str, conn: &Arc<Conn>) {
    let (since, (time, at)) = (Instant::now(), recent::now());
    let (link, ran, close, this) = {
        let mut a = lock(shared);
        // Not if the agent itself let go of it (the program was taken off the list).
        if !a.links.get(id).is_some_and(|l| Arc::ptr_eq(&l.conn, conn)) {
            return;
        }
        let Some(link) = a.links.remove(id) else { return };
        a.stuck.remove(id);
        a.no_longer_red(id);
        let ran = a.entry(id).is_some_and(|e| e.run.running == Some(true));
        let close = Close { ending: a.ending(), forced: link.forced, quit_asked: link.quit_asked, stop_asked: link.stop_asked, ..Default::default() };
        let crashed = !link.bye && matches!(judge(&close), Verdict::Crash { .. });
        if let Some(e) = a.entry_mut(id) {
            e.run = Run { running: Some(false), crashed, ..Default::default() };
        }
        let this = a.ends.entry(id.to_string()).or_default();
        *this += u64::from(ran);
        let this = *this;
        if ran {
            // It had started; what became of it is said here.
            a.starting.remove(id);
        }
        a.changed();
        if link.bye {
            return;
        }
        (link, ran, close, this)
    };
    match judge(&close) {
        Verdict::Session => return app::log(&format!("{id} ended with the Windows session")),
        Verdict::Wanted => return app::log(&format!("{id} ended as asked")),
        Verdict::Crash { .. } => {}
    }
    let how = how_ended(link.process.as_deref().and_then(ended_with));
    // Exactly then, also if the exit code was there at once.
    std::thread::sleep((since + DECIDE_AFTER).saturating_duration_since(Instant::now()));

    let mut a = lock(shared);
    let entry = a.entry(id);
    let close = Close {
        ending: a.ending(),
        ran,
        installing: matches!(a.updating.get(id), Some(Updating::Installing(_))),
        switch: entry.is_some_and(|e| e.restart_after_crash(&a.settings.value)),
        listed: entry.is_some(),
        // It ran and ended once more since then: it was back, and that end has its own decision.
        back: a.ends.get(id) != Some(&this) || (a.links.contains_key(id) && entry.is_some_and(|e| e.run.running == Some(true))),
        ..close
    };
    let Verdict::Crash { noted, again } = judge(&close) else {
        app::log(&format!("{id} ended with the Windows session"));
        if let Some(e) = a.entry_mut(id) {
            e.run.crashed = false;
        }
        return a.changed();
    };
    app::log(&format!("{id} ended without saying bye ({how})"));
    if !noted {
        return;
    }
    // Written to the file together with the message.
    a.recent.value.crashes.insert(id.to_string(), recent::Crash { time, at });
    let name = a.entry(id).map_or_else(|| id.to_string(), name_of);
    if !again {
        let text = t!("home.crashed", name = name);
        a.notify(About::Crash(id), &text, true);
        return a.remember(text, true);
    }
    // "Restart after a crash": at most three times in ten minutes; then the agent gives up and says so, so a program
    // that crashes at once does not run in circles.
    let Some(n) = next_restart(a.restarts.entry(id.to_string()).or_default(), Instant::now()) else {
        if let Some(e) = a.entry_mut(id) {
            e.run.gave_up = true;
        }
        return a.report(About::GaveUp(id), t!("toast.crash.gave_up", name = name), true);
    };
    app::log(&format!("{id} is started again after its crash ({n} of {RESTARTS})"));
    a.report(About::Crash(id), t!("toast.crash.restarted", name = name, n = n), false);
    drop(a);
    act(shared, start_after_crash, id.to_string());
}

/// The code a process ended with; it may need a moment after its pipe has closed.
fn ended_with(process: &Process) -> Option<u32> {
    process.wait(Duration::from_secs(1));
    process.exit_code()
}

/// How a program ended, for the log.
pub(super) fn how_ended(code: Option<u32>) -> String {
    match code {
        None => "exit code not known".into(),
        // What a Rust program ends with after a panic: more stands in its own log.
        Some(101) => "panic".into(),
        Some(code) if code >= 0xC000_0000 => format!("crash {}", code_text(code)),
        Some(code) => format!("exit code {code}"),
    }
}

/// The large ones are Windows' own (`0xC0000005`) and known only in this form.
fn code_text(code: u32) -> String {
    if code >= 0xC000_0000 { format!("0x{code:08X}") } else { code.to_string() }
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

// ---------- start, stop, restart ----------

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

/// How long a program that was just started may take until its pipe is there. Windows holds some starts for a good five
/// seconds before the program's first line runs (measured 2026-12-22).
pub(super) const PIPE_WAIT: Duration = Duration::from_secs(20);

/// How long a program that is there may take to do what it was asked: to run, to stop, to end.
const ANSWER_WAIT: Duration = Duration::from_secs(10);

/// Follows a kit program whose process is there, if the agent does not yet, and waits a moment for its `hello` and its
/// first status: whose process it is, and whether its workers run.
fn connect(shared: &Shared, id: &str) {
    if ipc::exists(id) {
        follow(shared, id, None);
        wait_until(Duration::from_secs(1), || lock(shared).links.get(id).is_none_or(|l| l.pid.is_some() && l.checked));
    }
}

/// A start under way: until it is known what came of it, a second click does nothing (`Agent::starting`). Quit, Restart and
/// Stop take the entry away – nobody waits for the outcome any more – and a later start has another number. It takes
/// the lock when it goes: never let it go with the lock held.
pub(super) struct Starting {
    shared: Shared,
    id: String,
    number: u64,
}

impl Starting {
    pub(super) fn begin(shared: &Shared, id: &str) -> Option<Starting> {
        let mut a = lock(shared);
        if a.starting.contains_key(id) {
            return None;
        }
        a.starts += 1;
        let number = a.starts;
        a.starting.insert(id.to_string(), number);
        Some(Starting { shared: shared.clone(), id: id.to_string(), number })
    }

    /// The outcome still matters: nobody has asked for something else, and the program is on the list.
    fn counts(&self, a: &Agent) -> bool {
        a.starting.get(&self.id) == Some(&self.number) && a.entry(&self.id).is_some()
    }

    fn failed(&self, why: String) {
        let mut a = lock(&self.shared);
        if self.counts(&a) {
            did_not_start(&mut a, &self.id, why);
        }
    }
}

impl Drop for Starting {
    fn drop(&mut self) {
        let mut a = lock(&self.shared);
        if a.starting.get(&self.id) == Some(&self.number) {
            a.starting.remove(&self.id);
        }
    }
}

fn did_not_start(a: &mut Agent, id: &str, why: String) {
    let name = a.entry(id).map_or_else(|| id.to_string(), name_of);
    a.report(About::Answer, t!("toast.did_not_start", name = name, why = why), true);
}

/// `what` failed. The program is stuck as long as the agent is connected to it. Nothing to say if it has left the list.
fn did_not_stop(a: &mut Agent, id: &str, what: Stuck) {
    let Some(name) = a.entry(id).map(name_of) else { return };
    if a.links.contains_key(id) {
        let stuck = a.stuck.entry(id.to_string()).or_insert(what);
        if what == Stuck::Quit {
            *stuck = what;
        }
    }
    a.report(About::Answer, t!("toast.did_not_stop", name = name), true);
}

fn why_ended(code: Option<u32>) -> String {
    t!("toast.why.ended", code = code.map_or_else(|| "?".into(), code_text))
}

pub(super) fn start(shared: &Shared, id: &str) {
    start_by(shared, id, "toolbox");
}

fn start_after_crash(shared: &Shared, id: &str) {
    start_by(shared, id, "crash");
}

/// `by`: what a kit program writes into its log as the reason (`app::BY`).
fn start_by(shared: &Shared, id: &str, by: &str) {
    let Some(entry) = lock(shared).entry(id).cloned() else { return };
    let Some(exe) = entry.exe() else { return };
    if entry.kind == Kind::Exe {
        if let Err(e) = process::spawn(&exe, &[]) {
            did_not_start(&mut lock(shared), id, e.to_string());
        }
        return;
    }
    let Some(starting) = Starting::begin(shared, id) else { return };
    // Its process may be there already, serving its page with the workers off: then `start` goes to that very process
    // instead of launching a second one (DESIGN.md 4.4).
    connect(shared, id);
    let there = lock(shared).links.get(id).map(|l| (l.conn.clone(), l.process.clone(), l.pid, l.checked));
    if let Some((conn, process, pid, checked)) = there {
        let idle = checked && lock(shared).entry(id).is_some_and(|e| e.run.running != Some(true));
        // It may run another file than the listed one, an older build (rebuilt or updated meanwhile) or another copy: if it
        // does nothing right now, it ends, and the listed exe starts instead.
        let other = idle && exe.is_file() && matches!(pid.and_then(|pid| whose_process(pid, &exe)), Some(Whose::OlderBuild | Whose::OtherCopy));
        if !other {
            return switch_on(shared, &starting, &conn, process.as_deref());
        }
        app::log(&format!("{id} runs another file than the listed one – Start starts that one"));
        // What was asked for here is not over with the Quit.
        if !quit_and_wait(shared, id, false) {
            did_not_stop(&mut lock(shared), id, Stuck::Quit);
            return;
        }
        lock(shared).toast(t!("toast.new_build", name = name_of(&entry)), false);
    } else if ipc::exists(id) {
        // Its pipe is there, and nobody can connect to it.
        return starting.failed(t!("toast.why.no_answer"));
    }
    match process::start(&exe, &[app::BY, by]) {
        // On a thread of its own: an update that starts a program again goes on with the next one.
        Ok(process) => {
            app::thread(&format!("follow {id}"), move || {
                match follow_started(&starting, &process) {
                    Came::Up | Came::Irrelevant => {}
                    Came::Ended(code) => starting.failed(why_ended(code)),
                    Came::NoAnswer => starting.failed(t!("toast.why.no_answer")),
                };
            });
        }
        Err(e) => starting.failed(e.to_string()),
    }
}

/// `start` for a program whose process is there, and a look whether it does it.
fn switch_on(shared: &Shared, starting: &Starting, conn: &Arc<Conn>, process: Option<&Process>) {
    let id = &starting.id;
    if let Some(link) = lock(shared).links.get_mut(id).filter(|l| Arc::ptr_eq(&l.conn, conn)) {
        link.stop_asked = false;
    }
    let _ = conn.send(&Command::Start);
    let mut gone = false;
    let over = wait_until(ANSWER_WAIT, || {
        let a = lock(shared);
        gone = !a.links.get(id).is_some_and(|l| Arc::ptr_eq(&l.conn, conn));
        gone || !starting.counts(&a) || a.entry(id).is_some_and(|e| e.run.running == Some(true))
    });
    if gone {
        // If it ran before it went, that is no failed start (`closed`).
        starting.failed(why_ended(process.and_then(ended_with)));
    } else if !over {
        starting.failed(t!("toast.why.no_answer"));
    }
}

/// What came of a program the agent has started.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Came {
    /// It is followed, and it says that it runs – or it has said nothing for a while, but it is there.
    Up,
    /// Its process has ended, and there is no pipe – or none any more.
    Ended(Option<u32>),
    NoAnswer,
    /// It has left the list, or was asked for something else meanwhile.
    Irrelevant,
}

/// Follows a kit program the agent has just started as soon as its pipe is there. It also announces itself (`started`),
/// but only to the Toolbox in daily use: the preview (`crate::NEXT`) would never hear of it. Returns when the program is
/// followed – whoever was quicker – and runs, or when nothing more can come.
///
/// The connection alone is not enough: a program opens its pipe first and may die right after it, before its first status.
/// For `closed` its workers have not run then, so that is no crash, and only here it can be said.
pub(super) fn follow_started(starting: &Starting, process: &Process) -> Came {
    let (shared, id) = (&starting.shared, &starting.id);
    let mut came = Came::NoAnswer;
    let begun = Instant::now();
    let mut linked: Option<Instant> = None;
    wait_until(PIPE_WAIT + ANSWER_WAIT, || {
        // Asked before the pipe, but it counts after it: a process may hand over to another one, which serves the pipe, and
        // end.
        let ended = process.wait(Duration::ZERO);
        if ipc::exists(id) {
            follow(shared, id, None);
        }
        let a = lock(shared);
        if a.links.contains_key(id) {
            let since = *linked.get_or_insert_with(Instant::now);
            came = Came::Up;
            return a.entry(id).is_none_or(|e| e.run.running == Some(true)) || !starting.counts(&a) || since.elapsed() > ANSWER_WAIT;
        }
        came = if !starting.counts(&a) {
            Came::Irrelevant
        } else if ended {
            Came::Ended(process.exit_code())
        } else {
            Came::NoAnswer
        };
        came != Came::NoAnswer || begun.elapsed() > PIPE_WAIT
    });
    came
}

/// Begins to wait for the end of a program. `None`: the same is waited for already – clicked twice, and the first one says
/// what came of it. Another click than the one before takes the wait over: the last one counts.
fn begin_stop(a: &mut Agent, id: &str, what: Stuck) -> Option<u64> {
    if a.stopping.get(id).is_some_and(|(before, _)| *before == what) {
        return None;
    }
    a.stops += 1;
    let number = a.stops;
    a.stopping.insert(id.to_string(), (what, number));
    Some(number)
}

/// Is this wait still the last one?
fn waits(a: &Agent, id: &str, number: u64) -> bool {
    a.stopping.get(id).is_some_and(|(_, last)| *last == number)
}

/// The wait is over. `false`: another click has taken it over, and that one says and does what is left.
fn end_stop(a: &mut Agent, id: &str, number: u64) -> bool {
    let last = waits(a, id, number);
    if last {
        a.stopping.remove(id);
    }
    last
}

/// Switches the workers off; the process ends by itself when nobody looks at its page.
pub(super) fn stop(shared: &Shared, id: &str) {
    if lock(shared).entry(id).is_none_or(|e| e.kind != Kind::Kit) {
        return;
    }
    connect(shared, id);
    let (conn, number) = {
        let mut a = lock(shared);
        let Some(link) = a.links.get_mut(id) else { return };
        // From now on its end is a wanted one, also a late one, or one in Task Manager.
        link.stop_asked = true;
        let conn = link.conn.clone();
        a.starting.remove(id);
        (conn, begin_stop(&mut a, id, Stuck::Stop))
    };
    let _ = conn.send(&Command::Stop);
    let Some(number) = number else { return };
    let done = |a: &Agent| {
        let there = a.links.get(id).filter(|l| Arc::ptr_eq(&l.conn, &conn));
        there.is_none_or(|l| l.bye || (l.checked && a.entry(id).is_none_or(|e| e.run.running != Some(true))))
    };
    wait_until(ANSWER_WAIT, || {
        let a = lock(shared);
        done(&a) || !waits(&a, id, number)
    });
    let mut a = lock(shared);
    if end_stop(&mut a, id, number) && !done(&a) {
        did_not_stop(&mut a, id, Stuck::Stop);
    }
}

/// Asks a kit program to quit – over the agent's connection, or a new one (which must begin with `hello`, or the
/// program closes it unheard). From now on its end is a wanted one, however it ends.
fn send_quit(shared: &Shared, id: &str, forget_start: bool) {
    let (link, hello) = {
        let mut a = lock(shared);
        let link = a.links.get_mut(id).map(|l| {
            l.quit_asked = true;
            l.conn.clone()
        });
        if link.is_some() && forget_start {
            a.starting.remove(id);
        }
        (link, a.hello())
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

/// Quits a kit program and waits until it has ended – its pipe is gone, and the agent has noticed. `false`: it did not end
/// in time. That is all: what to say and to mark is up to the caller.
pub(super) fn quit_program(shared: &Shared, id: &str) -> bool {
    quit_and_wait(shared, id, true)
}

/// `forget_start`: whoever waits for this program to start need not wait any more.
fn quit_and_wait(shared: &Shared, id: &str, forget_start: bool) -> bool {
    send_quit(shared, id, forget_start);
    wait_until(ANSWER_WAIT, || !ipc::exists(id) && !lock(shared).links.contains_key(id))
}

pub(super) fn restart(shared: &Shared, id: &str) {
    if lock(shared).entry(id).is_none_or(|e| e.kind != Kind::Kit) {
        return;
    }
    connect(shared, id);
    let number = begin_stop(&mut lock(shared), id, Stuck::Quit);
    let Some(number) = number else { return };
    let quit = quit_program(shared, id);
    if !end_stop(&mut lock(shared), id, number) {
        // Stop was clicked meanwhile: it is not to run again.
        return;
    }
    if quit {
        start(shared, id);
    } else {
        did_not_stop(&mut lock(shared), id, Stuck::Quit);
    }
}

// ---------- end by force ----------

/// What is known about a process before it is ended by force.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Proof {
    /// The process the agent holds.
    pub held: Option<u32>,
    /// Who made the pipe, as Windows says …
    pub server: Option<u32>,
    /// … and who the program says it is (`hello`).
    pub hello: Option<u32>,
    pub whose: Option<Whose>,
    /// The agent's own process.
    pub agent: u32,
}

/// May this process be ended? Only if every sign says that it is the program on the list. No process is ever looked up by
/// the name of its exe for this.
pub(super) fn proven(p: &Proof) -> bool {
    let Some(pid) = p.held else { return false };
    p.server == Some(pid) && p.hello == Some(pid) && matches!(p.whose, Some(Whose::Listed | Whose::OlderBuild)) && pid != p.agent
}

/// "End by force", for a program that did not end when it was asked to.
pub(super) fn force_end(shared: &Shared, id: &str) {
    let (conn, hello, process, exe, name) = {
        let mut a = lock(shared);
        // It has ended or stopped meanwhile: nothing is left to do, and the window shows it.
        if !a.stuck.contains_key(id) {
            return;
        }
        let Some((exe, name)) = a.entry(id).map(|e| (e.exe(), name_of(e))) else { return };
        // Marked before the end, or its pipe would close like after a crash. Marked already: a second click.
        let Some(link) = a.links.get_mut(id).filter(|l| !l.forced) else { return };
        link.forced = true;
        // This one stays if it fails: the end may be under way all the same, or the user goes on in Task Manager.
        link.stop_asked = true;
        (link.conn.clone(), link.pid, link.process.clone(), exe, name)
    };
    let runs = process.as_ref().and_then(|p| p.exe());
    let proof = Proof {
        held: process.as_ref().map(|p| p.pid()),
        server: conn.server_pid(),
        hello,
        whose: runs.zip(exe).and_then(|(runs, exe)| whose(&runs, &exe)),
        agent: std::process::id(),
    };
    let ended = match process.filter(|_| proven(&proof)) {
        Some(process) => match process.end() {
            Ok(()) if process.wait(Duration::from_secs(5)) => Ok(()),
            Ok(()) => Err("it is still there".to_string()),
            Err(e) => Err(e.to_string()),
        },
        None => Err(format!("it is not certain that it is the program's process: {proof:?}")),
    };
    match ended {
        Ok(()) => {
            app::log(&format!("{id} was ended by force"));
            lock(shared).report(About::Answer, t!("toast.forced", name = name), false);
        }
        Err(why) => {
            app::log(&format!("{id} could not be ended by force: {why}"));
            let mut a = lock(shared);
            if let Some(link) = a.links.get_mut(id).filter(|l| Arc::ptr_eq(&l.conn, &conn)) {
                link.forced = false;
            }
            // Kept too: it says what is left to do, and the line at the bottom may cut it off.
            a.report(About::Answer, t!("toast.force_failed", name = name), true);
        }
    }
}
