//! The agent role (DESIGN.md 8): the one tray icon with every program's menu and status, the list of programs,
//! and the pipe `windows-toolbox.toolbox`. It sleeps in the Windows message loop until a click or a message
//! arrives; only while a window is open it looks once a second at what cannot report by itself (plain exes).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{SyncSender, sync_channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use kit::ipc::{self, Conn};
use kit::autostart;
use kit::manifest::Kind;
use kit::process::{self, Process};
use kit::proto::{Command, PROTOCOL, State, ToolboxHello, Tray as ProgramTray, Want};
use kit::settings::Settings;
use kit::tray::{self, Event, Icon, Item, Mark, Tray, Waker};
use kit::{app, i18n, t, update};
use windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;

use crate::backup::{self, Plan};
use crate::catalog::{self, Offer};
use crate::diagnosis;
use crate::library::{self, Entry, Files, Library, Missing, Run, Target, Updatable, Updating};
use crate::recent;
use crate::system::{self, Own, Trace};
use crate::talk::{Ask, Notify, Tell};
use crate::versions::{self, updates_text};

mod check;
mod get;
mod lifecycle;
mod menu;
mod notices;
mod serve;
mod traces;
mod transfer;
mod updates;

use check::*;
use get::*;
use lifecycle::*;
use menu::*;
use notices::*;
use serve::*;
use traces::*;
use transfer::*;
use updates::*;

/// Fixed identities of the tray icons – Windows remembers "show this icon" per exe path and uid (DESIGN.md 6).
const ICON_TOOLBOX: u32 = 1;
const ICON_FIRST_LIVE: u32 = 2;
/// The key in `settings.json`, beside the settings themselves, that says whether the welcome is still to be shown. Only a
/// new file gets it, so whoever has settings already never sees the welcome.
const WELCOME: &str = "_welcome";
/// "Any process may come to the front" – for `AllowSetForegroundWindow`.
const ANY_PROCESS: u32 = u32::MAX;

/// A kit program the agent is connected to.
struct Link {
    conn: Arc<Conn>,
    tray: ProgramTray,
    /// Its process, from its `hello`.
    pid: Option<u32>,
    /// That process, held – only if Windows names the same one as the maker of the pipe.
    process: Option<Arc<Process>>,
    /// It draws its tray icons itself (its `hello`, DESIGN.md 6): the Toolbox draws none of its live displays.
    own_icons: bool,
    /// Its first status has come: whether it runs an older build is looked at then (`look_whose`).
    checked: bool,
    /// It said `bye`.
    bye: bool,
    /// The agent has asked it to quit: however its pipe closes now, that is no crash.
    quit_asked: bool,
    /// The user wants it off: Stop, or "End by force" – whatever came of it. That is no crash either, until it runs again.
    stop_asked: bool,
    /// It is being ended by force right now.
    forced: bool,
}

impl Link {
    fn new(conn: Arc<Conn>) -> Link {
        Link { conn, tray: ProgramTray::default(), pid: None, process: None, own_icons: false, checked: false, bye: false, quit_asked: false, stop_asked: false, forced: false }
    }
}

/// What a program did not do when it was asked to.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Stuck {
    Stop,
    Quit,
}

/// How the agent is to end.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Quit {
    /// Every background program first.
    all: bool,
    /// Start anew right after.
    relaunch: bool,
    /// For the log.
    reason: &'static str,
}

/// A connected window. Its lines are written by a thread of its own, so a window that has stopped reading can
/// never make the agent wait.
struct WindowLink {
    conn: Arc<Conn>,
    tx: SyncSender<String>,
    /// It lies in the taskbar: nobody sees what it says.
    away: bool,
}

/// What an entry of the tray menu does.
#[derive(Debug, Clone, PartialEq)]
enum Choice {
    Open(Option<String>),
    Start(String),
    Stop(String),
    Restart(String),
    /// An entry the program put into its menu: program id, action name.
    Program(String, String),
    Quit { all: bool },
    /// The Toolbox ends and starts anew; the programs keep running.
    RestartToolbox,
}

struct Agent {
    /// This is the developer's preview (`crate::NEXT`); a test says so without being built as one.
    next: bool,
    settings: Settings<library::Settings>,
    /// What was said lately, and the last crashes (`data\recent.json`).
    recent: Settings<recent::File>,
    /// What is known about newer versions (`data\updates.json`).
    updates: Settings<versions::File>,
    /// Somebody asks GitHub about them right now (`check`) …
    checking: bool,
    /// … and who does it by itself, while the switch is on.
    checker: Checker,
    /// What the tray has to say by itself.
    notices: Notices,
    /// The Toolbox's folder; stored program folders are relative to it.
    base: PathBuf,
    programs: Vec<Entry>,
    missing: Vec<Missing>,
    links: BTreeMap<String, Link>,
    windows: Vec<WindowLink>,
    /// A window process was started and has not connected yet.
    window_started: Option<Instant>,
    /// `show` arrived while the window was starting: where it should go once it is there.
    pending_show: Option<Option<String>>,
    /// The entries of the tray menu as it was last shown; `Event::Chosen` carries the position + 1.
    menu: Vec<Choice>,
    /// Somebody asked the agent to end (`quit` on the pipe); the tray thread does it.
    quit: Option<Quit>,
    /// Windows told the agent that the session ends.
    session_ending: bool,
    /// Does Windows end the session? A test says so without a shutdown.
    windows_ends: fn() -> bool,
    waker: Option<Waker>,
    /// The library as it was last sent to the window – unchanged, it is not sent again.
    last_sent: String,
    /// The thread that looks at plain exes once a second runs (only while a window is open).
    watching: bool,
    /// The drives whose programs are being looked at (`look_at_files`), each on a thread of its own.
    looking: BTreeSet<Drives>,
    /// Updates under way, by program id (`library::OWN_ID`: the Toolbox) – "Get" shows its steps here too.
    updating: BTreeMap<String, Updating>,
    /// The list of "Get programs" as it was last loaded and checked; "Get" takes a program only from it.
    catalog: Vec<Offer>,
    /// The programs being started, each with the number of its start (`Starting`), and how many starts there were.
    starting: BTreeMap<String, u64>,
    starts: u64,
    /// The programs whose end is being waited for – after Stop, or the Quit of a Restart –, each with the number of that
    /// wait (`begin_stop`), and how many there were.
    stopping: BTreeMap<String, (Stuck, u64)>,
    stops: u64,
    /// The programs that did not end when they were asked to. Only while the agent is connected to them.
    stuck: BTreeMap<String, Stuck>,
    /// How often each program has ended while its workers ran: tells a newer end from the one that is being looked at
    /// (`closed`).
    ends: BTreeMap<String, u64>,
    /// When "Restart after a crash" started a program again, by id – at most three times in ten minutes.
    restarts: BTreeMap<String, Vec<Instant>>,
    /// What the Toolbox itself has in Windows.
    own: Own,
    /// It lies in Downloads, Documents, on the desktop or in OneDrive (`system::awkward_place`). `false` until that is known.
    awkward_place: bool,
    /// Uninstall all happened: the folders that can now be deleted, said once the Toolbox has ended.
    uninstalled: Option<Vec<PathBuf>>,
}

type Shared = Arc<Mutex<Agent>>;

fn lock(shared: &Shared) -> MutexGuard<'_, Agent> {
    shared.lock().unwrap_or_else(|e| e.into_inner())
}

impl Agent {
    fn entry(&self, id: &str) -> Option<&Entry> {
        self.programs.iter().find(|e| e.id() == id)
    }

    fn entry_mut(&mut self, id: &str) -> Option<&mut Entry> {
        self.programs.iter_mut().find(|e| e.id() == id)
    }

    fn hello(&self) -> ToolboxHello {
        let s = &self.settings.value;
        // `exe`: a program remembers where the Toolbox lies, to start it for "Settings" in its own tray menu.
        // The preview is not what a program should start later.
        let exe = if crate::NEXT { String::new() } else { own_exe().display().to_string() };
        ToolboxHello { protocol: PROTOCOL, language: s.language.clone(), theme: s.theme.clone(), zoom: s.zoom, want: vec![Want::Status, Want::Tray], exe }
    }

    fn library(&self) -> Library {
        Library {
            settings: self.settings.value.clone(),
            programs: self.programs.clone(),
            missing: self.missing.clone(),
            folder: self.base.clone(),
            data: app::data_dir(),
            updating: self.updating.clone(),
            own: self.own.clone(),
            pid: std::process::id(),
            recent: self.recent.value.messages.clone(),
            crashes: self.recent.value.crashes.clone(),
            stuck: self.stuck.keys().cloned().collect(),
            welcome: self.welcome(),
            awkward_place: self.awkward_place,
            newer: self.newer(),
            news: self.news(),
            looked: self.updates.value.at.clone(),
            checking: self.checking,
        }
    }

    /// The welcome is still to be shown: until "Got it" (`Ask::Welcomed`), over every restart.
    fn welcome(&self) -> bool {
        self.settings.extra(WELCOME) == Some(&true.into())
    }

    /// `true`: at least one window took it.
    fn tell(&self, msg: &Tell) -> bool {
        let Ok(line) = serde_json::to_string(msg) else { return false };
        // Every window gets it, not only the first that takes it.
        self.windows.iter().filter(|w| w.tx.try_send(line.clone()).is_ok()).count() > 0
    }

    /// Something the window or the tray shows may have changed.
    fn changed(&mut self) {
        self.note_troubles();
        if !self.windows.is_empty() {
            if let Ok(line) = serde_json::to_string(&Tell::Library(self.library())) {
                if line != self.last_sent {
                    for w in &self.windows {
                        let _ = w.tx.try_send(line.clone());
                    }
                    self.last_sent = line;
                }
            }
        }
        if let Some(waker) = self.waker {
            waker.wake();
        }
    }

    /// The answer to a click, for the window's bottom bar. If no window is in sight to show it, it is kept among the recent
    /// messages (`Library::recent`), and a notification if wanted. What went wrong also goes to the log.
    fn toast(&mut self, text: String, error: bool) {
        if !self.say(&text, error) || !self.watched() {
            self.notify(About::Answer, &text, error);
            self.remember(text, error);
        }
    }

    /// Something that happened by itself, or that is worth more than a glance: shown like `toast`, and always kept.
    fn report(&mut self, about: About, text: String, error: bool) {
        self.say(&text, error);
        self.notify(about, &text, error);
        self.remember(text, error);
    }

    fn say(&self, text: &str, error: bool) -> bool {
        if error {
            app::log(text);
        }
        self.tell(&Tell::Toast { text: text.to_string(), error })
    }

    /// Only kept among the recent messages. The log is up to the caller.
    fn remember(&mut self, text: String, error: bool) {
        let (time, at) = recent::now();
        self.recent.value.say(recent::Message { time, at, text, error });
        self.save_recent();
        self.changed();
    }

    /// Written at once with every change, always under the agent's lock: two writers of one file would get in each other's
    /// way (`kit::file::write`).
    fn save_recent(&mut self) {
        if let Err(e) = self.recent.save() {
            app::log(&format!("the recent messages could not be saved: {e}"));
        }
    }

    /// Ends the agent; the tray thread does it as soon as it wakes.
    fn ask_to_quit(&mut self, quit: Quit) {
        self.quit = Some(quit);
        if let Some(waker) = self.waker {
            waker.wake();
        }
    }

    /// Windows logs off, shuts down or restarts. Programs that end now have not crashed.
    fn ending(&self) -> bool {
        self.session_ending || (self.windows_ends)()
    }

    fn save(&mut self) {
        if let Err(e) = self.settings.save() {
            app::log(&format!("the settings could not be saved: {e}"));
        }
    }

    /// Reads the folders on the list again; what is known about running programs is carried over.
    fn reload(&mut self) {
        let (programs, missing) = library::load(&self.settings.value, &self.base, &self.programs);
        self.programs = programs;
        self.missing = missing;
        // A program that left the list is no longer followed.
        let gone: Vec<String> = self.links.keys().filter(|id| !self.programs.iter().any(|e| e.id() == id.as_str())).cloned().collect();
        for id in gone {
            if let Some(link) = self.links.remove(&id) {
                link.conn.close();
            }
            self.stuck.remove(&id);
            self.no_longer_red(&id);
        }
    }

    /// Looks at what does not report by itself: plain exes (their process), and "Start with
    /// Windows" – Task Manager can switch it off at any time. Kit programs push their status. `true` if something
    /// changed. It also runs for the tray menu, without a window: the programs' files are looked at elsewhere
    /// (`look_at_files`).
    fn refresh(&mut self) -> bool {
        // The Toolbox's own entry (the Start menu shortcut is read only when it may have changed – it needs COM).
        let own = autostart::read(crate::PIPE);
        let mut changed = own != self.own.autostart;
        self.own.autostart = own;
        for e in &mut self.programs {
            changed |= e.read_autostart();
            let running = match e.kind {
                // Followed: its status is pushed. Not followed: its workers do not run.
                Kind::Kit if self.links.contains_key(e.id()) => continue,
                Kind::Kit => Some(false),
                Kind::Exe => Some(e.exe().is_some_and(|exe| !process::running(&exe).is_empty())),
            };
            if e.run.running != running {
                // "Crashed" stays until the program runs again.
                let after = running != Some(true);
                e.run = Run { running, crashed: e.run.crashed && after, gave_up: e.run.gave_up && after, ..Default::default() };
                changed = true;
            }
        }
        changed
    }

    /// Takes over what `Entry::look` found – not for a program that has left the list meanwhile, or whose folder or
    /// manifest is another one now. `true` if something changed.
    fn saw(&mut self, seen: Vec<(Entry, Files)>) -> bool {
        let mut changed = false;
        for (then, files) in seen {
            if let Some(e) = self.programs.iter_mut().find(|e| e.home == then.home && e.manifest == then.manifest && e.files != files) {
                e.files = files;
                changed = true;
            }
        }
        changed
    }
}

// ---------- the role ----------

/// The last line of the agent's life in the log, once: when Windows shuts down after a Quit, the first reason counts.
fn note_end(reason: &str) {
    static SAID: AtomicBool = AtomicBool::new(false);
    if !SAID.swap(true, Ordering::SeqCst) {
        app::log(&format!("end: {reason}"));
    }
}

/// Where the Toolbox that runs already lies and where this one does – if those are two folders. `None` also if one of them
/// cannot be read. Another build in the same folder (`Toolbox.<time>.old.exe`) is no second copy.
fn two_folders(running: &Path, own: &Path) -> Option<(PathBuf, PathBuf)> {
    let (running, own) = (running.parent()?, own.parent()?);
    let real = |folder: &Path| std::fs::canonicalize(folder).ok();
    (real(running)? != real(own)?).then(|| (running.to_path_buf(), own.to_path_buf()))
}

/// What is said to somebody who starts a second copy of the Toolbox.
fn second_text(running: &Path, own: &Path) -> String {
    let with = |folder: &Path, version: &str| match version {
        "" => folder.display().to_string(),
        version => t!("second.version", folder = folder.display(), version = version),
    };
    let version = std::fs::read_to_string(running.join("program.json")).ok().and_then(|json| kit::manifest::Manifest::parse(&json).ok()).map(|m| m.version).unwrap_or_default();
    t!("second.text", running = with(running, &version), own = with(own, crate::META.version))
}

/// An agent runs already: this start only opens its window. If that one lies in another folder, this is said first – the
/// window would show another list and other settings than one expects here.
fn show_running() {
    let running = ipc::connect(crate::PIPE).ok().and_then(|conn| conn.server_pid()).and_then(|pid| Process::open(pid).ok()?.exe());
    let folders = running.and_then(|running| two_folders(&running, &std::env::current_exe().ok()?));
    if let Some((running, own)) = folders {
        // Only read: this copy may have none yet, and it does not start.
        let settings = Settings::<library::Settings>::load(app::data_dir().join("settings.json"));
        i18n::set_language(&settings.value.checked().language);
        app::message_box(crate::NAME, &second_text(&running, &own), false);
    }
    unsafe { AllowSetForegroundWindow(ANY_PROCESS) };
    // A new connection: the message may have been open for a long time.
    if let Ok(conn) = ipc::connect(crate::PIPE) {
        let _ = conn.send(&Ask::Show { id: None });
    }
}

/// Finds out whether the Toolbox lies in an awkward place, once. The lock stays free meanwhile: nobody waits for it.
fn note_place(shared: &Shared, awkward: impl FnOnce(&Path) -> bool) {
    let folder = lock(shared).base.clone();
    let awkward = awkward(&folder);
    let mut a = lock(shared);
    a.awkward_place = awkward;
    a.changed();
}

/// Runs the agent until it is asked to quit. `open`: also open the window (a double-click) – not when started
/// with Windows.
pub fn run(open: bool) {
    let server = match ipc::Server::bind(crate::PIPE) {
        Ok(server) => server,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            // An agent runs already: the second double-click only opens its window.
            if open {
                show_running();
            }
            return;
        }
        Err(e) => return app::log(&format!("the pipe could not be created: {e}")),
    };
    let args: Vec<String> = std::env::args().collect();
    app::log(&format!("start v{}, pid {} ({})", crate::META.version, std::process::id(), app::how_started(&args)));

    let base = app::program_dir();
    let mut settings = Settings::<library::Settings>::load(app::data_dir().join("settings.json"));
    settings.value = settings.value.clone().at_start(settings.existed);
    if !settings.existed {
        settings.set_extra(WELCOME, true.into());
        if let Err(e) = settings.save() {
            app::log(&format!("the settings could not be saved: {e}"));
        }
    }
    i18n::set_language(&settings.value.language);
    let (programs, missing) = library::load(&settings.value, &base, &[]);
    // Only what is too old goes. A crash of a program that is not there right now stays: its drive may come later.
    let mut recent = Settings::<recent::File>::load(app::data_dir().join("recent.json"));
    recent.value.prune(recent::now().0);
    let agent = Agent {
        next: crate::NEXT,
        settings,
        recent,
        updates: Settings::load(app::data_dir().join("updates.json")),
        checking: false,
        checker: Checker::default(),
        notices: Notices::default(),
        base,
        programs,
        missing,
        links: BTreeMap::new(),
        windows: vec![],
        window_started: None,
        pending_show: None,
        menu: vec![],
        quit: None,
        session_ending: false,
        windows_ends: process::windows_ends,
        waker: None,
        last_sent: String::new(),
        watching: false,
        looking: BTreeSet::new(),
        updating: BTreeMap::new(),
        catalog: vec![],
        starting: BTreeMap::new(),
        starts: 0,
        stopping: BTreeMap::new(),
        stops: 0,
        stuck: BTreeMap::new(),
        ends: BTreeMap::new(),
        restarts: BTreeMap::new(),
        own: Own::default(),
        awkward_place: false,
        uninstalled: None,
    };
    let shared: Shared = Arc::new(Mutex::new(agent));
    // After a move, what Windows remembers by path follows the folder (DESIGN.md 2); then what holds is read.
    {
        let shared = shared.clone();
        std::thread::spawn(move || {
            repair_all(&lock(&shared));
            let mut a = lock(&shared);
            read_own(&mut a);
            a.changed();
            drop(a);
            note_place(&shared, system::awkward_place);
        });
    }

    let waker = tray::create({
        let shared = shared.clone();
        let mut live_shown = 0;
        move |tray, event| {
            match event {
                // Windows ends the session: every program gets this message itself and saves; the Toolbox holds
                // nothing unsaved. The log first, there may be little time.
                Event::EndSession => {
                    note_end("Windows shuts down");
                    lock(&shared).session_ending = true;
                    tray.quit();
                }
                Event::Wake => {
                    let mut a = lock(&shared);
                    if let Some(quit) = a.quit.take() {
                        note_end(quit.reason);
                        quit_now(&mut a, quit.all);
                        if quit.relaunch {
                            relaunch(&a);
                        }
                        tray.quit();
                    } else {
                        show_icons(&a, tray, &mut live_shown);
                        if let Some(note) = a.take_notification() {
                            tray.notify(ICON_TOOLBOX, &note);
                        }
                    }
                }
                Event::Notified => {
                    let mut a = lock(&shared);
                    let about = a.notified();
                    open_window(&mut a, Some(about));
                }
                // A live display belongs to its program: the click shows that program (its window, or its page).
                Event::LeftClick(uid) => {
                    let mut a = lock(&shared);
                    let owner = uid.checked_sub(ICON_FIRST_LIVE).and_then(|n| lines_and_live(&a).1.into_iter().nth(n as usize)).map(|(id, _, _)| id);
                    match owner {
                        Some(id) => show_program(&mut a, &id),
                        None => open_window(&mut a, None),
                    }
                }
                Event::Menu => {
                    let mut a = lock(&shared);
                    // The menu shows what is true now, also for what does not report by itself.
                    if a.refresh() {
                        a.changed();
                    }
                    return build_menu(&mut a);
                }
                Event::Chosen(n) => {
                    let choice = lock(&shared).menu.get(n as usize - 1).cloned();
                    if let Some(choice) = choice {
                        chosen(&shared, tray, choice);
                    }
                }
            }
            vec![]
        }
    });
    lock(&shared).waker = Some(waker);

    {
        let shared = shared.clone();
        app::thread("pipe", move || {
            loop {
                match server.accept() {
                    Ok(conn) => {
                        let shared = shared.clone();
                        app::thread("pipe", move || serve(shared, conn));
                    }
                    Err(e) => {
                        app::log(&format!("accepting a connection failed: {e}"));
                        std::thread::sleep(Duration::from_millis(500));
                    }
                }
            }
        });
    }

    follow_running(&shared);
    keep_checking(&shared);
    if open {
        open_window(&mut lock(&shared), None);
    }
    waker.wake();
    tray::run_loop();
    // Give the window's writer a moment to hand over the `bye`.
    std::thread::sleep(Duration::from_millis(150));
    // After Uninstall all: everything has ended; what is left are the folders – said, then the Toolbox's opened.
    let uninstalled = lock(&shared).uninstalled.take();
    if let Some(folders) = uninstalled {
        // A developer's folders are git clones: said, so nobody deletes unpushed work by following the message.
        let in_git = |f: &PathBuf| f.ancestors().any(|d| d.join(".git").exists());
        let list: String = folders
            .iter()
            .map(|f| if in_git(f) { format!("\n• {} {}", f.display(), t!("gear.uninstall.git")) } else { format!("\n• {}", f.display()) })
            .collect();
        app::message_box(crate::NAME, &t!("gear.uninstall.done", folders = list), false);
        // Tests never open a window.
        if ipc::sandbox().is_empty() {
            process::open(&folders[0].to_string_lossy());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kit::manifest::Manifest;
    use kit::proto::MenuEntry;

    pub(super) fn entry(json: &str, running: Option<bool>) -> Entry {
        let manifest = Manifest::parse(json).unwrap();
        let kind = manifest.kind();
        Entry { stored: manifest.id.clone(), folder: PathBuf::new(), home: PathBuf::new(), manifest, kind, run: Run { running, ..Default::default() }, autostart: None, files: Files::default() }
    }

    pub(super) fn agent(programs: Vec<Entry>) -> Agent {
        i18n::load(include_str!("../assets/i18n.json"));
        i18n::set_language("en");
        // A file of its own for each: the tests run at the same time.
        static AGENTS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let recent = format!("toolbox-agent-unit-{}-recent-{}.json", std::process::id(), AGENTS.fetch_add(1, Ordering::SeqCst));
        Agent {
            next: false,
            settings: Settings::load(std::env::temp_dir().join("toolbox-agent-test-none.json")),
            updates: Settings::load(std::env::temp_dir().join(recent.replace("recent", "updates"))),
            checking: false,
            checker: Checker::default(),
            notices: Notices::default(),
            recent: Settings::load(std::env::temp_dir().join(recent)),
            base: PathBuf::new(),
            programs,
            missing: vec![],
            links: BTreeMap::new(),
            windows: vec![],
            window_started: None,
            pending_show: None,
            menu: vec![],
            quit: None,
            session_ending: false,
            windows_ends: || false,
            waker: None,
            last_sent: String::new(),
            watching: false,
            looking: BTreeSet::new(),
            updating: BTreeMap::new(),
            catalog: vec![],
            starting: BTreeMap::new(),
            starts: 0,
            stopping: BTreeMap::new(),
            stops: 0,
            stuck: BTreeMap::new(),
            ends: BTreeMap::new(),
            restarts: BTreeMap::new(),
            own: Own::default(),
            awkward_place: false,
            uninstalled: None,
        }
    }

    fn labels(items: &[Item]) -> Vec<String> {
        items
            .iter()
            .map(|i| match i {
                Item::Entry { label, .. } => label.clone(),
                Item::Sub { label, items } => format!("{label} > {}", labels(items).join(" | ")),
                Item::Separator => "-".into(),
            })
            .collect()
    }

    /// The tray menu as data (DESIGN.md 13): which entries, and what each one does.
    #[test]
    fn the_tray_menu() {
        let mut a = agent(vec![
            entry(r#"{"id":"monitor","name":"Monitor","exe":"M.exe","protocol":1,"background":true}"#, Some(true)),
            entry(r#"{"id":"rayman","name":"Rayman","exe":"r.exe","button":{"de":"Spielen","en":"Play"}}"#, Some(false)),
            entry(r#"{"id":"game","name":"Game","exe":"G.exe"}"#, Some(true)),
        ]);
        a.programs[0].run.text = "52 °C".into();
        // A link without a real pipe is not needed for the menu: the program's entries come from its tray data.
        let menu = build_menu(&mut a);
        assert_eq!(
            labels(&menu),
            [
                "Open Toolbox",
                "-",
                "● Monitor\t52 °C > Settings | Restart | Stop",
                "● Game > Running",
                "○ More (1) > ○ Rayman > Play",
                "-",
                "Quit > Only the Toolbox | Toolbox and all programs | Restart the Toolbox",
            ]
        );
        assert_eq!(a.menu[0], Choice::Open(None));
        assert_eq!(a.menu[1], Choice::Open(Some("monitor".into())));
        assert_eq!(a.menu[3], Choice::Stop("monitor".into()));
        assert_eq!(a.menu[4], Choice::Start("rayman".into()));
        // Nothing runs: no submenu for all there is.
        for e in &mut a.programs {
            e.run = Run { running: Some(false), ..Default::default() };
        }
        assert_eq!(labels(&build_menu(&mut a))[2..5], ["○ Monitor > Start | Settings", "○ Rayman > Play", "○ Game > Start"]);
        a.programs[0].run.running = Some(true);
        let menu = build_menu(&mut a);
        assert_eq!(a.menu.last(), Some(&Choice::RestartToolbox));
        assert!(own_exe().is_file());
        // The ids are the positions: the fourth entry is "Stop" of the monitor.
        let Item::Sub { items, .. } = &menu[2] else { panic!() };
        assert!(matches!(&items[2], Item::Entry { id: 4, .. }));
    }

    #[test]
    fn a_crashed_program_shows_it() {
        let mut a = agent(vec![entry(r#"{"id":"monitor","name":"Monitor","exe":"M.exe","protocol":1}"#, Some(false))]);
        a.programs[0].run.crashed = true;
        assert_eq!(labels(&build_menu(&mut a))[..5], ["▲ Monitor crashed – start again", "-", "Open Toolbox", "-", "▲ Monitor > Start | Settings"]);
        assert_eq!(a.menu[0], Choice::Start("monitor".into()));
    }

    /// First what is wrong, then what is new; the groups of the window; and what people want most stands in the menu itself.
    #[test]
    fn the_whole_tray_menu() {
        let program = |id: &str, name: &str, category: &str, running| entry(&format!(r#"{{"id":"{id}","name":"{name}","category":"{category}","exe":"M.exe","protocol":1,"background":true}}"#), Some(running));
        let mut a = agent(vec![program("discord_plus", "Discord Plus", "Extras", false), program("multiclaude", "Multiclaude", "Extras", true), program("zones", "Zones", "Tools", true), program("game", "Game", "Games", false)]);
        a.programs[0].run.crashed = true;
        a.stuck.insert("zones".into(), Stuck::Quit);
        a.updates.value.newer.insert("game".into(), versions::Version { version: "9".into(), notes: String::new() });
        let id = format!("toolbox-menu-test-{}", std::process::id());
        let _server = ipc::Server::bind(&id).unwrap();
        let mut link = Link::new(ipc::connect(&id).unwrap());
        let of = |label: &str, action: &str| MenuEntry { label: label.into(), action: action.into() };
        link.tray.menu = vec![of("Something", "other"), of("Switch to account 2", "next")];
        a.links.insert("multiclaude".into(), link);
        assert_eq!(
            labels(&build_menu(&mut a)),
            [
                "▲ Discord Plus crashed – start again",
                "▲ Zones does not end …",
                "■ 1 update available …",
                "-",
                "Open Toolbox",
                "-",
                "TOOLS",
                "● Zones > Settings | Restart | Stop",
                "EXTRAS",
                "● Multiclaude > Settings | Something | Restart | Stop",
                "      Switch to account 2",
                "○ More (2) > ○ Game > Start | Settings | ▲ Discord Plus > Start | Settings",
                "-",
                "Quit > Only the Toolbox | Toolbox and all programs | Restart the Toolbox",
            ]
        );
        assert_eq!(a.menu[..4], [Choice::Start("discord_plus".into()), Choice::Open(Some("zones".into())), Choice::Open(Some(library::OWN_ID.into())), Choice::Open(None)]);
        assert!(a.menu.contains(&Choice::Program("multiclaude".into(), "next".into())));
    }

    /// The file a test of `report` or `remember` has written.
    pub(super) fn forget(shared: &Shared) {
        std::fs::remove_file(&lock(shared).recent.path).unwrap();
        let _ = std::fs::remove_file(&lock(shared).updates.path);
    }

    pub(super) fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("toolbox-agent-unit-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A kit program with an id – so a pipe name – of this test run.
    fn kit_program(id: &str, home: &std::path::Path, exe: &str) -> Entry {
        Entry { home: home.into(), folder: home.into(), ..entry(&format!(r#"{{"id":"{id}","name":"P","exe":"{exe}","protocol":1}}"#), Some(false)) }
    }

    /// The step of the watch loop: what is deleted shows after the next look, and only then; a folder that cannot be
    /// reached says nothing about what is in it.
    #[test]
    fn a_deleted_exe_shows_after_the_next_look() {
        let root = temp("look");
        let home = root.join("P");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(home.join("P.exe"), "x").unwrap();
        let shared: Shared = Arc::new(Mutex::new(agent(vec![kit_program("p", &home, "P.exe")])));
        let files = || lock(&shared).programs[0].files.clone();
        let look = || look_at_files(&shared).into_iter().for_each(|t| t.join().unwrap());
        assert_eq!(files(), Files::default());
        look();
        assert!(files().looked && files().exe.is_some() && !files().start_missing);

        std::fs::remove_file(home.join("P.exe")).unwrap();
        assert!(!files().start_missing, "not looked again yet");
        look();
        assert!(files().looked && files().exe.is_none() && files().start_missing);

        std::fs::remove_dir_all(&home).unwrap();
        look();
        assert_eq!(files(), Files::default(), "the folder cannot be reached: nothing is missing");

        // Seen before the list was read again: what belongs to another folder is not taken over.
        let old = lock(&shared).programs[0].clone();
        lock(&shared).programs[0].home = root.join("Elsewhere");
        let seen = Files { looked: true, start_missing: true, ..Default::default() };
        assert!(!lock(&shared).saw(vec![(old.clone(), seen.clone())]));
        lock(&shared).programs[0].home = old.home.clone();
        assert!(lock(&shared).saw(vec![(old.clone(), seen.clone())]));
        assert!(!lock(&shared).saw(vec![(old, seen)]), "the same again is no change");
        std::fs::remove_dir_all(&root).ok();
    }

    /// One drive does not answer: the others are looked at as ever, round after round, and nobody waits. It is not asked
    /// again before it has answered.
    #[test]
    fn a_drive_that_hangs_holds_up_nobody() {
        let program = |id: &str, home: &str| kit_program(id, std::path::Path::new(home), "P.exe");
        let mut far = program("noted", r"C:\Noted");
        // Windows starts another copy of it, from the drive that hangs.
        far.autostart = Some(autostart::Entry { state: autostart::State::On, target: Some(r"\\nas\share\P.exe".into()) });
        let list = vec![program("away", r"\\nas\share\Away"), far, program("here", r"C:\Here"), program("there", r"D:\There")];
        let shared: Shared = Arc::new(Mutex::new(agent(list)));
        let (looks, looked) = std::sync::mpsc::channel::<String>();
        let answer = Arc::new((Mutex::new(false), std::sync::Condvar::new()));
        let look = {
            let answer = answer.clone();
            move |e: &Entry| {
                looks.send(e.id().to_string()).unwrap();
                if ["away", "noted"].contains(&e.id()) {
                    drop(answer.1.wait_while(answer.0.lock().unwrap(), |answered| !*answered).unwrap());
                }
                Files { looked: true, ..Default::default() }
            }
        };
        let seen = || lock(&shared).programs.iter().filter(|e| e.files.looked).map(|e| e.id().to_string()).collect::<Vec<_>>();
        let mut hanging = vec![];
        for round in 0..3 {
            let threads = look_at_files_with(&shared, look.clone());
            assert_eq!(threads.len(), if round == 0 { 4 } else { 2 }, "round {round}");
            assert!(lock(&shared).looking.len() >= 2);
            let mut asked: Vec<_> = threads.iter().map(|_| looked.recv_timeout(Duration::from_secs(10)).unwrap()).collect();
            asked.sort();
            assert_eq!(asked, if round == 0 { vec!["away", "here", "noted", "there"] } else { vec!["here", "there"] });
            let start = Instant::now();
            while seen() != ["here", "there"] || lock(&shared).looking.len() > 2 {
                assert!(start.elapsed() < Duration::from_secs(10), "{:?}", seen());
                std::thread::sleep(Duration::from_millis(1));
            }
            for e in &mut lock(&shared).programs {
                e.files = Files::default();
            }
            hanging.extend(threads);
        }
        *answer.0.lock().unwrap() = true;
        answer.1.notify_all();
        hanging.into_iter().for_each(|t| t.join().unwrap());
        assert_eq!(seen(), ["away", "noted"]);
        assert!(lock(&shared).looking.is_empty());
    }

    /// `refresh` also runs for the tray menu, without a window: it leaves what was seen of the files as it is, and it
    /// does not touch a kit program's files. For that the "exe" here is a pipe: whoever looks at it is noticed.
    #[test]
    fn refresh_looks_at_no_file() {
        let id = format!("toolbox-files-test-{}\\P.exe", std::process::id());
        let server = ipc::Server::bind(&id).unwrap();
        let (tx, looked_at) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let conn = server.accept();
            let _ = tx.send(conn.is_ok());
        });
        let exe = PathBuf::from(ipc::pipe_name(&id));
        let mut a = agent(vec![kit_program("files_test", exe.parent().unwrap(), &exe.file_name().unwrap().to_string_lossy())]);
        assert_eq!(a.programs[0].exe(), Some(exe.clone()));
        let seen = Files { looked: true, exe: Some((1, 2)), start_missing: true, readme: Some("R".into()), log: true, settings: true, built: true, other_copy: Some("O".into()) };
        a.programs[0].files = seen.clone();
        a.programs[0].run.running = Some(true);
        assert!(a.windows.is_empty() && a.refresh(), "it did look whether the program runs");
        assert_eq!((a.programs[0].run.running, &a.programs[0].files), (Some(false), &seen));
        assert!(looked_at.recv_timeout(Duration::from_millis(300)).is_err(), "refresh touched the program's exe");
        // The trap works: a look at the file is noticed.
        let _ = std::fs::metadata(&exe);
        assert_eq!(looked_at.recv_timeout(Duration::from_secs(10)), Ok(true));
    }

    /// The program of a test, on a thread of its own: it hears the agent's hello and says that it runs. Its end of the
    /// connection comes back.
    fn played(server: ipc::Server) -> std::thread::JoinHandle<(ipc::Server, Arc<Conn>)> {
        std::thread::spawn(move || {
            let conn = server.accept().unwrap();
            assert!(matches!(conn.read::<Command>(), Some(Command::Hello(_))));
            conn.send(&State::Status(kit::proto::Status { running: true, ..Default::default() })).unwrap();
            (server, conn)
        })
    }

    /// The thread that waits for a started program: it does not sit out its 20 seconds when the program ends at once, or when
    /// the program is followed and runs.
    #[test]
    fn waiting_for_a_started_program_ends_early() {
        let id = format!("toolbox_started_test_{}", std::process::id());
        let shared: Shared = Arc::new(Mutex::new(agent(vec![kit_program(&id, &PathBuf::new(), "P.exe")])));
        let shell = PathBuf::from(std::env::var("WINDIR").unwrap()).join("System32").join("cmd.exe");
        let program = process::start(&shell, &["/c", "exit", "7"]).unwrap();
        let t = Instant::now();
        let starting = Starting::begin(&shared, &id).unwrap();
        assert!(Starting::begin(&shared, &id).is_none(), "a second click meanwhile");
        assert_eq!(follow_started(&starting, &program), Came::Ended(Some(7)));
        assert!(t.elapsed() < Duration::from_secs(12), "it waited {:?} for a program that had ended", t.elapsed());
        assert!(lock(&shared).links.is_empty());

        // The pipe appears while the process (this test) goes on: followed, and with its first status done.
        let program_side = played(ipc::Server::bind(&id).unwrap());
        let t = Instant::now();
        let me = Process::open(std::process::id()).unwrap();
        assert_eq!(follow_started(&starting, &me), Came::Up);
        let (_server, conn) = program_side.join().unwrap();
        // Followed already, by its own `started`: no second connection, no waiting.
        assert_eq!(follow_started(&starting, &me), Came::Up);
        assert!(t.elapsed() < Duration::from_secs(12) && lock(&shared).links.contains_key(&id));
        // The one before counts for this too: it has ended, but its pipe is there.
        assert_eq!(follow_started(&starting, &program), Came::Up);
        // Off the list: nobody to wait for.
        lock(&shared).programs.clear();
        lock(&shared).links.clear();
        assert_eq!(follow_started(&starting, &me), Came::Irrelevant);
        assert!(t.elapsed() < Duration::from_secs(12));
        let _ = conn.send(&State::Bye);
        // With its end the next start is free.
        drop(starting);
        assert!(lock(&shared).starting.is_empty());
    }

    /// It opens its pipe and is gone before it has said that it runs: the agent was connected already, but that is a failed
    /// start all the same.
    #[test]
    fn an_end_before_the_first_status_is_a_failed_start() {
        let id = format!("toolbox_gap_test_{}", std::process::id());
        let shared: Shared = Arc::new(Mutex::new(agent(vec![kit_program(&id, &PathBuf::new(), "P.exe")])));
        let shell = PathBuf::from(std::env::var("WINDIR").unwrap()).join("System32").join("cmd.exe");
        let program = process::start(&shell, &["/c", "exit", "101"]).unwrap();
        assert!(program.wait(Duration::from_secs(20)));
        let server = ipc::Server::bind(&id).unwrap();
        let followed = {
            let shared = shared.clone();
            std::thread::spawn(move || {
                let conn = server.accept().unwrap();
                assert!(matches!(conn.read::<Command>(), Some(Command::Hello(_))));
                // It stays for a moment: whoever takes the connection alone for a start says so now.
                std::thread::sleep(Duration::from_millis(300));
                let followed = lock(&shared).links.len();
                drop(server);
                drop(conn);
                followed
            })
        };
        let starting = Starting::begin(&shared, &id).unwrap();
        assert_eq!(follow_started(&starting, &program), Came::Ended(Some(101)));
        assert_eq!(followed.join().unwrap(), 1, "the agent was connected");
        // Nobody waits for it any more: Stop, Quit and Restart take the start away.
        lock(&shared).starting.clear();
        assert_eq!(follow_started(&starting, &program), Came::Irrelevant);
    }

    /// An update starts a program again with `start` and goes on with the next: it must not wait for the pipe.
    #[test]
    fn start_does_not_wait_for_the_pipe() {
        let home = temp("start");
        std::fs::write(home.join("P.cmd"), "@ping -n 4 127.0.0.1 >nul\r\n@echo x>done.txt\r\n").unwrap();
        let id = format!("toolbox_start_test_{}", std::process::id());
        let shared: Shared = Arc::new(Mutex::new(agent(vec![kit_program(&id, &home, "P.cmd")])));
        start(&shared, &id);
        assert!(!home.join("done.txt").exists(), "start came back only after the program had ended");
        // The lock is free while the other thread waits.
        assert!(wait_until(Duration::from_secs(1), || shared.try_lock().is_ok()));
        assert!(wait_until(Duration::from_secs(30), || home.join("done.txt").exists()), "the program was started");
        // It has ended without a pipe: said, although no window is there.
        assert!(wait_until(Duration::from_secs(30), || lock(&shared).starting.is_empty()));
        let texts: Vec<String> = lock(&shared).recent.value.messages.iter().map(|m| m.text.clone()).collect();
        assert_eq!(texts, ["P could not be started: it ended again at once (code 0). Its log may say more."]);
        forget(&shared);
        std::fs::remove_dir_all(&home).ok();
    }

    /// A folder with files that are not run, only compared.
    fn files(root: &Path, names: &[&str]) {
        for name in names {
            std::fs::create_dir_all(root.join(name).parent().unwrap()).unwrap();
            std::fs::write(root.join(name), "x").unwrap();
        }
    }

    #[test]
    fn whose_process_it_is() {
        let root = temp("whose");
        files(&root, &["P/Fake.exe", "P/Fake.153012.old.exe", "P/Fake..old.exe", "P/Fake.old.exe", "P/Fakes.1.old.exe", "P/Fake.1.exe", "P/Fake.exe.1.old", "P/sub/Fake.1.old.exe"]);
        files(&root, &["Copy/Fake.exe", "Copy/Fake.153012.old.exe", "Gone/Fake.1.old.exe"]);
        let listed = root.join("P").join("Fake.exe");
        let table = [
            ("P/Fake.exe", Some(Whose::Listed)),
            ("p/FAKE.EXE", Some(Whose::Listed)),
            ("P/sub/../Fake.exe", Some(Whose::Listed)),
            ("P/Fake.153012.old.exe", Some(Whose::OlderBuild)),
            ("P/fake.153012.OLD.exe", Some(Whose::OlderBuild)),
            // Similar names in the same folder.
            ("P/Fake..old.exe", Some(Whose::OtherCopy)),
            ("P/Fake.old.exe", Some(Whose::OtherCopy)),
            ("P/Fakes.1.old.exe", Some(Whose::OtherCopy)),
            ("P/Fake.1.exe", Some(Whose::OtherCopy)),
            ("P/Fake.exe.1.old", Some(Whose::OtherCopy)),
            ("P/sub/Fake.1.old.exe", Some(Whose::OtherCopy)),
            // Another folder, whatever the name.
            ("Copy/Fake.exe", Some(Whose::OtherCopy)),
            ("Copy/Fake.153012.old.exe", Some(Whose::OtherCopy)),
            ("P/Nothing.exe", None),
            ("Nowhere/Fake.exe", None),
        ];
        for (runs, result) in table {
            assert_eq!(whose(&root.join(runs), &listed), result, "{runs}");
        }
        // The listed exe is gone: what runs from its folder is not known, what runs from another one is another copy.
        let gone = root.join("Gone").join("Fake.exe");
        assert_eq!(whose(&root.join("Gone/Fake.1.old.exe"), &gone), None);
        assert_eq!(whose(&root.join("P/Fake.exe"), &gone), Some(Whose::OtherCopy));
        assert_eq!(whose(&listed, &root.join("Nowhere/Fake.exe")), None, "its folder cannot be read either");
        assert_eq!(whose_process(u32::MAX - 3, &listed), None);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn what_a_closed_pipe_means() {
        let crash = Close { ran: true, switch: true, listed: true, ..Default::default() };
        let table = [
            (crash, Verdict::Crash { noted: true, again: true }),
            (Close { ending: true, ..crash }, Verdict::Session),
            (Close { forced: true, ..crash }, Verdict::Wanted),
            (Close { quit_asked: true, ..crash }, Verdict::Wanted),
            (Close { stop_asked: true, ..crash }, Verdict::Wanted),
            (Close { installing: true, ..crash }, Verdict::Crash { noted: true, again: false }),
            (Close { ran: false, ..crash }, Verdict::Crash { noted: false, again: false }),
            (Close { switch: false, ..crash }, Verdict::Crash { noted: true, again: false }),
            (Close { listed: false, ..crash }, Verdict::Crash { noted: false, again: false }),
            (Close { back: true, ..crash }, Verdict::Crash { noted: true, again: false }),
        ];
        for (close, verdict) in table {
            assert_eq!(judge(&close), verdict, "{close:?}");
        }
        // All of them together: only what is no crash at all keeps it from being one.
        for n in 0..512u32 {
            let on = |bit: u32| n >> bit & 1 == 1;
            let c = Close { ending: on(0), forced: on(1), quit_asked: on(2), installing: on(3), ran: on(4), switch: on(5), listed: on(6), back: on(7), stop_asked: on(8) };
            match judge(&c) {
                Verdict::Session => assert!(c.ending),
                Verdict::Wanted => assert!(!c.ending && (c.forced || c.quit_asked || c.stop_asked)),
                Verdict::Crash { noted, again } => {
                    assert!(!c.ending && !c.forced && !c.quit_asked && !c.stop_asked, "{c:?}");
                    assert_eq!(noted, c.ran && c.listed, "{c:?}");
                    assert_eq!(again, c.ran && c.listed && c.switch && !c.installing && !c.back, "{c:?}");
                }
            }
        }
    }

    #[test]
    fn how_a_program_ended() {
        let table = [
            (None, "exit code not known"),
            (Some(0), "exit code 0"),
            (Some(101), "panic"),
            (Some(259), "exit code 259"),
            (Some(0xC000_0005), "crash 0xC0000005"),
            (Some(0xBFFF_FFFF), "exit code 3221225471"),
        ];
        for (code, text) in table {
            assert_eq!(how_ended(code), text);
        }
    }

    /// A program that is on the list with "Restart after a crash" on, played by the test: followed, and its workers run.
    fn followed(name: &str, windows_ends: fn() -> bool) -> (Shared, String, ipc::Server, Arc<Conn>) {
        let id = format!("toolbox_{name}_{}", std::process::id());
        let json = format!(r#"{{"id":"{id}","name":"P","exe":"P.exe","protocol":1,"background":true}}"#);
        let mut a = agent(vec![entry(&json, Some(false))]);
        a.settings.value.restart_after_crash = vec![id.clone()];
        a.windows_ends = windows_ends;
        let shared: Shared = Arc::new(Mutex::new(a));
        let server = ipc::Server::bind(&id).unwrap();
        follow(&shared, &id, None);
        let conn = server.accept().unwrap();
        assert!(matches!(conn.read::<Command>(), Some(Command::Hello(_))));
        conn.send(&State::Status(kit::proto::Status { running: true, ..Default::default() })).unwrap();
        assert!(wait_until(Duration::from_secs(5), || lock(&shared).programs[0].run.running == Some(true)));
        (shared, id, server, conn)
    }

    /// Windows shuts down, and a program ends without `bye`: no crash, no message, no restart. Also if Windows says so only
    /// after the pipe has closed.
    #[test]
    fn a_shutdown_is_no_crash() {
        static LATE: AtomicBool = AtomicBool::new(false);
        let (shared, _, _server, conn) = followed("shutdown_test", || true);
        let (later, _, _later_server, later_conn) = followed("late_shutdown_test", || LATE.load(Ordering::SeqCst));
        drop((conn, later_conn));
        assert!(wait_until(Duration::from_secs(5), || lock(&shared).links.is_empty() && lock(&later).links.is_empty()));
        assert!(!lock(&shared).programs[0].run.crashed);
        assert!(lock(&later).programs[0].run.crashed, "not known yet");
        LATE.store(true, Ordering::SeqCst);
        assert!(wait_until(Duration::from_secs(5), || !lock(&later).programs[0].run.crashed), "taken back");
        for shared in [&shared, &later] {
            let a = lock(shared);
            assert_eq!(a.recent.value, recent::File::default());
            assert!(a.restarts.is_empty() && !a.recent.path.exists());
        }
        // The agent has heard it itself (`Event::EndSession`).
        let mut a = agent(vec![]);
        assert!(!a.ending());
        a.session_ending = true;
        assert!(a.ending());
    }

    /// A program that crashes and is back before it is decided what to do is not started a second time – and one that
    /// crashes twice within that time is started once.
    #[test]
    fn a_program_that_is_back_is_not_started() {
        let (shared, id, server, conn) = followed("back_test", || false);
        let again = |server: &ipc::Server| {
            follow(&shared, &id, None);
            let conn = server.accept().unwrap();
            assert!(matches!(conn.read::<Command>(), Some(Command::Hello(_))));
            conn.send(&State::Status(kit::proto::Status { running: true, ..Default::default() })).unwrap();
            assert!(wait_until(Duration::from_secs(5), || lock(&shared).programs[0].run.running == Some(true)));
            conn
        };
        let gone = || assert!(wait_until(Duration::from_secs(1), || lock(&shared).links.is_empty()));
        drop(conn);
        gone();
        let conn = again(&server);
        std::thread::sleep(Duration::from_millis(2500));
        {
            let a = lock(&shared);
            assert!(a.restarts.is_empty() && a.links.contains_key(&id));
            assert_eq!(a.recent.value.messages.iter().map(|m| m.text.as_str()).collect::<Vec<_>>(), ["P crashed."]);
            assert!(a.recent.value.crashes.contains_key(&id));
        }
        // Twice in a row; its pipe stays, so the restart arrives there.
        drop(conn);
        gone();
        std::thread::sleep(Duration::from_millis(500));
        let conn = again(&server);
        drop(conn);
        gone();
        let conn = server.accept().unwrap();
        assert!(matches!(conn.read::<Command>(), Some(Command::Hello(_))));
        assert_eq!(conn.read::<Command>(), Some(Command::Start));
        conn.send(&State::Status(kit::proto::Status { running: true, ..Default::default() })).unwrap();
        assert!(wait_until(Duration::from_secs(5), || lock(&shared).starting.is_empty()));
        assert_eq!(lock(&shared).restarts[&id].len(), 1);

        // The window has started its process again, only for the page: that is not back, `start` goes to it.
        drop(conn);
        gone();
        follow(&shared, &id, None);
        let conn = server.accept().unwrap();
        assert!(matches!(conn.read::<Command>(), Some(Command::Hello(_))));
        conn.send(&State::Status(kit::proto::Status::default())).unwrap();
        assert_eq!(conn.read::<Command>(), Some(Command::Start));
        conn.send(&State::Status(kit::proto::Status { running: true, ..Default::default() })).unwrap();
        assert!(wait_until(Duration::from_secs(5), || lock(&shared).starting.is_empty()));
        assert_eq!(lock(&shared).restarts[&id].len(), 2);
        conn.send(&State::Bye).unwrap();
        forget(&shared);
    }

    /// Stop for a program whose process is there, but which the agent does not follow yet: it connects first.
    #[test]
    fn stop_connects_first() {
        let id = format!("toolbox_stop_test_{}", std::process::id());
        let shared: Shared = Arc::new(Mutex::new(agent(vec![kit_program(&id, &PathBuf::new(), "P.exe")])));
        let server = ipc::Server::bind(&id).unwrap();
        let stopping = {
            let (shared, id) = (shared.clone(), id.clone());
            std::thread::spawn(move || stop(&shared, &id))
        };
        let conn = server.accept().unwrap();
        assert!(matches!(conn.read::<Command>(), Some(Command::Hello(_))));
        conn.send(&State::Status(kit::proto::Status { running: true, ..Default::default() })).unwrap();
        assert_eq!(conn.read::<Command>(), Some(Command::Stop));
        assert!(!stopping.is_finished(), "it waits for what comes of it");
        conn.send(&State::Status(kit::proto::Status::default())).unwrap();
        stopping.join().unwrap();
        let a = lock(&shared);
        assert!(a.stuck.is_empty() && a.stopping.is_empty() && a.recent.value.messages.is_empty());
        drop(a);
        conn.send(&State::Bye).unwrap();
    }

    /// Before an update or an import: a process of another copy is not asked to quit – followed or not.
    #[test]
    fn make_way_leaves_another_copy_alone() {
        let home = temp("way");
        files(&home, &["P.exe"]);
        let id = format!("toolbox_way_test_{}", std::process::id());
        let shared: Shared = Arc::new(Mutex::new(agent(vec![kit_program(&id, &home, "P.exe")])));
        let server = ipc::Server::bind(&id).unwrap();
        // Not followed: a short connection finds out that the process behind the pipe is this test.
        assert!(!make_way(&shared, &id));
        assert_eq!(server.accept().unwrap().read_line(), None, "nothing was said to it");

        follow(&shared, &id, None);
        let conn = server.accept().unwrap();
        assert!(matches!(conn.read::<Command>(), Some(Command::Hello(_))));
        conn.send(&State::Hello { protocol: 1, id: id.clone(), version: String::new(), pid: std::process::id(), own_icons: true }).unwrap();
        conn.send(&State::Status(kit::proto::Status { running: true, ..Default::default() })).unwrap();
        assert!(wait_until(Duration::from_secs(5), || lock(&shared).programs[0].run.running == Some(true)));
        assert!(!make_way(&shared, &id), "it did not run from this folder, so nothing is started again");
        lock(&shared).links[&id].conn.send(&Command::Show).unwrap();
        assert_eq!(conn.read::<Command>(), Some(Command::Show), "no Quit before it");
        assert!(!lock(&shared).links[&id].quit_asked && lock(&shared).recent.value.messages.is_empty());
        conn.send(&State::Bye).unwrap();
        std::fs::remove_dir_all(&home).ok();
    }

    #[test]
    fn who_may_be_ended_by_force() {
        let sure = Proof { held: Some(7), server: Some(7), hello: Some(7), whose: Some(Whose::Listed), agent: 1 };
        let table = [
            (sure, true),
            (Proof { whose: Some(Whose::OlderBuild), ..sure }, true),
            (Proof { whose: Some(Whose::OtherCopy), ..sure }, false),
            (Proof { whose: None, ..sure }, false),
            (Proof { held: None, ..sure }, false),
            (Proof { server: None, ..sure }, false),
            (Proof { server: Some(8), ..sure }, false),
            (Proof { hello: None, ..sure }, false),
            (Proof { hello: Some(8), ..sure }, false),
            (Proof { held: Some(8), ..sure }, false),
            (Proof { held: None, server: None, hello: None, ..sure }, false),
            (Proof { agent: 7, ..sure }, false),
        ];
        for (proof, may) in table {
            assert_eq!(proven(&proof), may, "{proof:?}");
        }
    }

    /// Windows takes its time to say where Downloads is: nobody waits for it.
    #[test]
    fn the_place_holds_up_nobody() {
        let shared: Shared = Arc::new(Mutex::new(agent(vec![])));
        lock(&shared).base = r"C:\Users\a\Downloads\Toolbox".into();
        let (answer, wait) = std::sync::mpsc::channel::<bool>();
        let (asked, begun) = std::sync::mpsc::channel::<PathBuf>();
        let looking = {
            let shared = shared.clone();
            std::thread::spawn(move || {
                note_place(&shared, |folder| {
                    asked.send(folder.to_path_buf()).unwrap();
                    wait.recv().unwrap()
                })
            })
        };
        assert_eq!(begun.recv_timeout(Duration::from_secs(10)).unwrap(), Path::new(r"C:\Users\a\Downloads\Toolbox"));
        assert!(!shared.try_lock().expect("the lock is free meanwhile").library().awkward_place);
        answer.send(true).unwrap();
        looking.join().unwrap();
        assert!(lock(&shared).library().awkward_place);
    }

    #[test]
    fn whether_it_is_a_second_copy() {
        let root = temp("copies");
        files(&root, &["One/Toolbox.exe", "One/Toolbox.153012.old.exe", "Two/Toolbox.exe"]);
        let (one, two) = (root.join("One"), root.join("Two"));
        let exe = one.join("Toolbox.exe");
        assert_eq!(two_folders(&two.join("Toolbox.exe"), &exe), Some((two.clone(), one.clone())));
        assert_eq!(two_folders(&exe, &exe), None);
        assert_eq!(two_folders(&one.join("Toolbox.153012.old.exe"), &exe), None, "another build of the same folder");
        assert_eq!(two_folders(&root.join("two/../ONE/TOOLBOX.EXE"), &exe), None, "written in another way");
        assert_eq!(two_folders(&root.join("Gone/Toolbox.exe"), &exe), None, "it cannot be found out");

        // Both folders are named, with their versions as far as they are known.
        i18n::load(include_str!("../assets/i18n.json"));
        i18n::set_language("en");
        let own = format!("{} (version {})", one.display(), crate::META.version);
        let lines = |text: &str| text.lines().map(str::to_string).collect::<Vec<_>>();
        let text = lines(&second_text(&two, &one));
        assert!(text.contains(&two.display().to_string()) && text.contains(&own), "{text:?}");
        std::fs::write(two.join("program.json"), r#"{"id":"toolbox","name":"Windows Toolbox","exe":"Toolbox.exe","version":"0.9.1"}"#).unwrap();
        let text = lines(&second_text(&two, &one));
        assert!(text.contains(&format!("{} (version 0.9.1)", two.display())) && text.contains(&own), "{text:?}");
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn which_release_is_loaded() {
        let table = [
            (Mode::Update, "1.0.1", "1.0.0", Decision::Go),
            (Mode::Update, "1.0.0", "1.0.0", Decision::UpToDate),
            (Mode::Update, "0.9.9", "1.0.0", Decision::UpToDate),
            (Mode::Again, "1.0.1", "1.0.0", Decision::Go),
            (Mode::Again, "1.0.0", "1.0.0", Decision::Go),
            (Mode::Again, "0.9.9", "1.0.0", Decision::Older),
            // By number, not by letter.
            (Mode::Update, "1.10.0", "1.9.0", Decision::Go),
            (Mode::Again, "1.9.0", "1.10.0", Decision::Older),
        ];
        for (mode, release, installed, decision) in table {
            assert_eq!(decide(mode, release, installed), decision, "{mode:?}: {release} over {installed}");
        }
    }

    /// A window that takes what it is told, without a process behind it.
    fn listening(shared: &Shared, name: &str) -> (std::sync::mpsc::Receiver<String>, ipc::Server) {
        let id = format!("toolbox-{name}-window-{}", std::process::id());
        let server = ipc::Server::bind(&id).unwrap();
        let (tx, told) = std::sync::mpsc::sync_channel(64);
        lock(shared).windows.push(WindowLink { conn: ipc::connect(&id).unwrap(), tx, away: false });
        (told, server)
    }

    fn next_toast(told: &std::sync::mpsc::Receiver<String>) -> (String, bool) {
        loop {
            let line = told.recv_timeout(Duration::from_secs(10)).expect("a message");
            if let Tell::Toast { text, error } = serde_json::from_str(&line).unwrap() {
                return (text, error);
            }
        }
    }

    /// "Download again" from the checked zip on: the exe is back, what is in `data\` stays, and an older version is refused.
    #[test]
    fn a_program_is_whole_again() {
        use kit::update::zip;
        let root = temp("again");
        let id = format!("toolbox_again_test_{}", std::process::id());
        let manifest = |version: &str| format!(r#"{{"id":"{id}","name":"P","exe":"P.exe","protocol":1,"version":"{version}"}}"#);
        let release = |version: &str| zip::write(&[("program.json".into(), manifest(version).into_bytes()), ("P.exe".into(), format!("exe {version}").into_bytes())]);
        files(&root, &["P/data/settings.json"]);
        std::fs::write(root.join("P/program.json"), manifest("1.1.0")).unwrap();
        let mut a = agent(vec![]);
        a.settings.value.programs = vec![root.join("P").display().to_string()];
        a.reload();
        let shared: Shared = Arc::new(Mutex::new(a));
        let target = || target_of(&lock(&shared), &id).unwrap();
        let exe = || std::fs::read_to_string(root.join("P/P.exe")).ok();

        let why = swap(&shared, &target(), Mode::Again, &release("1.0.0")).unwrap_err();
        assert!(why.contains("older") && exe().is_none(), "{why}");
        assert!(lock(&shared).programs[0].files.start_missing, "looked at, and still gone");
        assert!(swap(&shared, &target(), Mode::Update, &release("1.1.0")).is_err(), "an update wants something newer");

        assert_eq!(swap(&shared, &target(), Mode::Again, &release("1.1.0")), Ok("1.1.0".into()));
        assert_eq!(exe().as_deref(), Some("exe 1.1.0"));
        assert!(!lock(&shared).programs[0].files.start_missing, "the page knows it at once");
        assert_eq!(swap(&shared, &target(), Mode::Again, &release("1.2.0")), Ok("1.2.0".into()));
        assert_eq!((exe().as_deref(), target().version.as_str()), (Some("exe 1.2.0"), "1.2.0"));
        assert_eq!(std::fs::read_to_string(root.join("P/data/settings.json")).unwrap(), "x");
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn what_download_again_says() {
        let _ = agent(vec![]);
        let target = Target { id: "p".into(), name: "P".into(), home: PathBuf::new(), version: "1.1.0".into(), repository: None, key: None };
        let older = t!("update.older", version = "1.0.0", installed = "1.1.0");
        let table = [
            (Outcome::Updated("1.2.0".into()), "P 1.2.0 is complete again.", false),
            (Outcome::NoRelease, "P could not be got: there is no release on GitHub yet", true),
            (Outcome::Failed(older), "P could not be got: GitHub only has version 1.0.0, here it was 1.1.0 already", true),
        ];
        for (outcome, text, error) in table {
            assert_eq!(fetched_text(&target, &outcome), (text.to_string(), error));
        }
    }

    /// Two clicks on Get, one right after the other: the second one finds the first one's step, whatever the first one's
    /// thread has got to by then. The same goes for Download again and Update. No test asks GitHub: the repository here is no
    /// name of one, so it is refused before.
    #[test]
    fn two_clicks_at_once() {
        let id = format!("toolbox_twice_test_{}", std::process::id());
        let json = |id: &str| format!(r#"{{"id":"{id}","name":"Listed","exe":"P.exe","protocol":1,"repository":"none","update_key":"none"}}"#);
        let mut a = agent(vec![entry(&json("listed"), Some(false))]);
        a.catalog = vec![serde_json::from_str(&format!(r#"{{"id":"{id}","name":"Offered","repository":"none","update_key":"none"}}"#)).unwrap()];
        let shared: Shared = Arc::new(Mutex::new(a));
        let (told, _server) = listening(&shared, "twice");
        let busy_text = (t!("toast.update.busy"), false);
        {
            // Under one lock, so that no thread comes in between.
            let mut a = lock(&shared);
            assert_eq!(begin_get(&mut a, &id).map(|(offer, _)| offer.id), Some(id.clone()));
            assert_eq!(a.updating.get(&id), Some(&Updating::Checking));
            assert!(begin_get(&mut a, &id).is_none());
        }
        assert_eq!(next_toast(&told), busy_text);
        // The first one is still at it: nothing else begins.
        for ask in [Ask::Get { id: id.clone() }, Ask::Fetch { id: "listed".into() }, Ask::Update { id: "listed".into() }, Ask::UpdateAll] {
            handle(&shared, ask);
            assert_eq!(next_toast(&told), busy_text);
        }
        assert_eq!(lock(&shared).updating.len(), 1);
        lock(&shared).updating.clear();

        // Each by itself, to its end: one message, and the way is free again.
        for (ask, name) in [(Ask::Get { id: id.clone() }, "Offered could not be got: "), (Ask::Fetch { id: "listed".into() }, "Listed could not be got: ")] {
            handle(&shared, ask);
            let (text, error) = next_toast(&told);
            assert!(text.starts_with(name) && error, "{text}");
            assert!(lock(&shared).updating.is_empty());
        }
        // Not on the list of programs to get, not on this list, and the Toolbox itself: nothing begins, nothing is said.
        for ask in [Ask::Get { id: "nobody".into() }, Ask::Fetch { id: "nobody".into() }, Ask::Fetch { id: library::OWN_ID.into() }] {
            handle(&shared, ask);
            assert!(lock(&shared).updating.is_empty());
        }
        assert!(told.recv_timeout(Duration::from_millis(300)).is_err());
    }

    /// After Get: a program that runs already, from another folder, is followed and shown – and not asked to quit.
    #[test]
    fn what_was_got_is_followed() {
        let root = temp("got");
        let id = format!("toolbox_got_test_{}", std::process::id());
        files(&root, &["programs/p/P.exe"]);
        std::fs::write(root.join("programs/p/program.json"), format!(r#"{{"id":"{id}","name":"P","exe":"P.exe","protocol":1}}"#)).unwrap();
        let mut a = agent(vec![]);
        a.base = root.clone();
        a.settings = Settings::load(root.join("settings.json"));
        let shared: Shared = Arc::new(Mutex::new(a));
        let server = ipc::Server::bind(&id).unwrap();
        put_on_list(&shared, &root.join("programs").join("p")).unwrap();
        let conn = server.accept().unwrap();
        assert!(matches!(conn.read::<Command>(), Some(Command::Hello(_))));
        // The process behind the pipe is this test: another copy.
        conn.send(&State::Hello { protocol: 1, id: id.clone(), version: String::new(), pid: std::process::id(), own_icons: true }).unwrap();
        conn.send(&State::Status(kit::proto::Status { running: true, ..Default::default() })).unwrap();
        assert!(wait_until(Duration::from_secs(5), || lock(&shared).programs[0].run.running == Some(true)));
        // Looked at by now or not: the next thing it hears is this, and no Quit.
        std::thread::sleep(Duration::from_millis(300));
        lock(&shared).links[&id].conn.send(&Command::Show).unwrap();
        assert_eq!(conn.read::<Command>(), Some(Command::Show));
        assert!(put_on_list(&shared, &root.join("programs").join("p")).is_ok(), "loaded once more into a folder on the list");
        assert!(put_on_list(&shared, &root.join("nothing")).is_err());
        conn.send(&State::Bye).unwrap();
        std::fs::remove_dir_all(&root).ok();
    }

    /// What the update of the Toolbox itself came to is kept: its window closes right after.
    #[test]
    fn which_update_is_worth_keeping() {
        let target = |id: &str| Target { id: id.into(), name: "T".into(), home: PathBuf::new(), version: "1".into(), repository: None, key: None };
        let outcomes = [Outcome::Updated("2".into()), Outcome::Failed("why".into()), Outcome::UpToDate, Outcome::NoRelease];
        assert_eq!(outcomes.each_ref().map(|o| own_update(&target(library::OWN_ID), o)), [true, true, false, false]);
        assert_eq!(outcomes.each_ref().map(|o| own_update(&target("p"), o)), [false; 4]);
    }

    #[test]
    fn three_restarts_in_ten_minutes() {
        let start = Instant::now();
        let at = |seconds: u64| start + Duration::from_secs(seconds);
        let mut times = vec![];
        assert_eq!([0, 10, 20].map(|s| next_restart(&mut times, at(s))), [Some(1), Some(2), Some(3)]);
        assert_eq!(next_restart(&mut times, at(30)), None, "the fourth is refused");
        assert_eq!(next_restart(&mut times, at(605)), Some(3), "the first one is more than ten minutes ago");
        assert_eq!(next_restart(&mut times, at(606)), None);
    }

    /// Clean up and Uninstall all in the preview: refused with the reason, before anything is listed, let alone removed.
    #[test]
    fn the_preview_leaves_windows_alone() {
        let shared: Shared = Arc::new(Mutex::new(agent(vec![])));
        let (tx, told) = std::sync::mpsc::sync_channel(8);
        let id = format!("toolbox-preview-test-{}", std::process::id());
        let _server = ipc::Server::bind(&id).unwrap();
        {
            let mut a = lock(&shared);
            a.next = true;
            a.windows.push(WindowLink { conn: ipc::connect(&id).unwrap(), tx, away: false });
        }
        let asks: [fn(&Shared); 4] = [|s| find_traces(s, false), |s| find_traces(s, true), |s| clean_up(s, vec![]), uninstall];
        for ask in asks {
            ask(&shared);
            let line = told.recv_timeout(Duration::from_secs(5)).unwrap();
            assert_eq!(serde_json::from_str::<Tell>(&line).unwrap(), Tell::Toast { text: t!("toast.next.not_here"), error: false });
        }
        assert!(told.recv_timeout(Duration::from_millis(300)).is_err(), "nothing follows the refusal");
        let a = lock(&shared);
        assert!(a.quit.is_none() && a.uninstalled.is_none());
    }

    #[test]
    fn an_invalid_look_changes_nothing() {
        let now = library::Settings { language: "de".into(), theme: "light".into(), zoom: 1.25, programs: vec!["x".into()], ..Default::default() };
        assert_eq!(with_look(&now, "xx".into(), "pink".into(), 99.0), now);
        let new = with_look(&now, "en".into(), "pink".into(), 2.0);
        assert_eq!((new.language.as_str(), new.theme.as_str(), new.zoom, new.programs), ("en", "light", 2.0, now.programs));
    }
}
