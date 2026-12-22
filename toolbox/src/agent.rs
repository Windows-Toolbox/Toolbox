//! The agent role (DESIGN.md 8): the one tray icon with every program's menu and status, the list of programs,
//! and the pipe `windows-toolbox.toolbox`. It sleeps in the Windows message loop until a click or a message
//! arrives; only while a window is open it looks once a second at what cannot report by itself (scripts and plain
//! exes).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::mpsc::{SyncSender, sync_channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use kit::ipc::{self, Conn};
use kit::autostart;
use kit::manifest::Kind;
use kit::process::{self, Job};
use kit::proto::{Command, PROTOCOL, State, ToolboxHello, Tray as ProgramTray, Want};
use kit::settings::Settings;
use kit::tray::{self, Event, Icon, Item, Tray, Waker};
use kit::{app, i18n, t, update};
use windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;

use crate::backup::{self, Plan};
use crate::catalog::{self, Offer};
use crate::library::{self, Entry, Library, Missing, Run, Target, Updatable, Updating};
use crate::system::{self, Own, Trace};
use crate::talk::{Ask, Tell};

mod get;
mod lifecycle;
mod menu;
mod serve;
mod traces;
mod transfer;
mod updates;

use get::*;
use lifecycle::*;
use menu::*;
use serve::*;
use traces::*;
use transfer::*;
use updates::*;

/// Fixed identities of the tray icons – Windows remembers "show this icon" per exe path and uid (DESIGN.md 6).
const ICON_TOOLBOX: u32 = 1;
const ICON_FIRST_LIVE: u32 = 2;
/// "Any process may come to the front" – for `AllowSetForegroundWindow`.
const ANY_PROCESS: u32 = u32::MAX;

/// A kit program the agent is connected to.
struct Link {
    conn: Arc<Conn>,
    tray: ProgramTray,
    /// Its process, from its `hello`.
    pid: Option<u32>,
    /// It draws its tray icons itself (its `hello`, DESIGN.md 6): the Toolbox draws none of its live displays.
    own_icons: bool,
    /// Its first status was looked at: whether it runs an older build (`started_anew_if_old`).
    checked: bool,
}

/// A connected window. Its lines are written by a thread of its own, so a window that has stopped reading can
/// never make the agent wait.
struct WindowLink {
    conn: Arc<Conn>,
    tx: SyncSender<String>,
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
    settings: Settings<library::Settings>,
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
    quit: Option<bool>,
    /// … and to start anew right after (`restart_toolbox`).
    relaunch: bool,
    waker: Option<Waker>,
    /// The library as it was last sent to the window – unchanged, it is not sent again.
    last_sent: String,
    /// The thread that looks at scripts and plain exes once a second runs (only while a window is open).
    watching: bool,
    /// Updates under way, by program id (`library::OWN_ID`: the Toolbox) – "Get" shows its steps here too.
    updating: BTreeMap<String, Updating>,
    /// The list of "Get programs" as it was last loaded and checked; "Get" takes a program only from it.
    catalog: Vec<Offer>,
    /// When "Restart after a crash" started a program again, by id – at most three times in ten minutes.
    restarts: BTreeMap<String, Vec<Instant>>,
    /// What the Toolbox itself has in Windows.
    own: Own,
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
        Library { settings: self.settings.value.clone(), programs: self.programs.clone(), missing: self.missing.clone(), folder: self.base.clone(), data: app::data_dir(), updating: self.updating.clone(), own: self.own.clone() }
    }

    fn tell(&self, msg: &Tell) {
        if let Ok(line) = serde_json::to_string(msg) {
            for w in &self.windows {
                let _ = w.tx.try_send(line.clone());
            }
        }
    }

    /// Something the window or the tray shows may have changed.
    fn changed(&mut self) {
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

    /// A message for the window's bottom bar. What went wrong also goes to the log – there may be no window.
    fn toast(&self, text: String, error: bool) {
        if error {
            app::log(&text);
        }
        self.tell(&Tell::Toast { text, error });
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
        }
    }

    /// Looks at what does not report by itself: scripts (their job), plain exes (their process), and "Start with
    /// Windows" – Task Manager can switch it off at any time. Kit programs push their status. `true` if something
    /// changed.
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
                Kind::Script => Some(script_running(e.id())),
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
}

// ---------- the role ----------

/// Runs the agent until it is asked to quit. `open`: also open the window (a double-click) – not when started
/// with Windows.
pub fn run(open: bool) {
    let server = match ipc::Server::bind(crate::PIPE) {
        Ok(server) => server,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            // An agent runs already: the second double-click only opens its window.
            if open {
                unsafe { AllowSetForegroundWindow(ANY_PROCESS) };
                if let Ok(conn) = ipc::connect(crate::PIPE) {
                    let _ = conn.send(&Ask::Show { id: None });
                }
            }
            return;
        }
        Err(e) => return app::log(&format!("the pipe could not be created: {e}")),
    };

    let base = app::program_dir();
    let mut settings = Settings::<library::Settings>::load(app::data_dir().join("settings.json"));
    settings.value = settings.value.clone().at_start(settings.existed);
    if !settings.existed {
        if let Err(e) = settings.save() {
            app::log(&format!("the settings could not be saved: {e}"));
        }
    }
    i18n::set_language(&settings.value.language);
    let (programs, missing) = library::load(&settings.value, &base, &[]);
    let agent = Agent {
        settings,
        base,
        programs,
        missing,
        links: BTreeMap::new(),
        windows: vec![],
        window_started: None,
        pending_show: None,
        menu: vec![],
        quit: None,
        relaunch: false,
        waker: None,
        last_sent: String::new(),
        watching: false,
        updating: BTreeMap::new(),
        catalog: vec![],
        restarts: BTreeMap::new(),
        own: Own::default(),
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
        });
    }

    let waker = tray::create({
        let shared = shared.clone();
        let mut live_shown = 0;
        move |tray, event| {
            match event {
                // Windows ends the session: every program gets this message itself and saves; the Toolbox holds
                // nothing unsaved.
                Event::EndSession => {}
                Event::Wake => {
                    let mut a = lock(&shared);
                    if let Some(all) = a.quit.take() {
                        quit_now(&mut a, all);
                        if std::mem::take(&mut a.relaunch) {
                            relaunch(&a);
                        }
                        tray.quit();
                    } else {
                        show_icons(&a, tray, &mut live_shown);
                    }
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
        std::thread::spawn(move || {
            loop {
                match server.accept() {
                    Ok(conn) => {
                        let shared = shared.clone();
                        std::thread::spawn(move || serve(shared, conn));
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

    fn entry(json: &str, running: Option<bool>) -> Entry {
        let manifest = Manifest::parse(json).unwrap();
        let kind = manifest.kind();
        Entry { stored: manifest.id.clone(), folder: PathBuf::new(), home: PathBuf::new(), manifest, kind, options: Default::default(), run: Run { running, ..Default::default() }, autostart: None }
    }

    fn agent(programs: Vec<Entry>) -> Agent {
        i18n::load(include_str!("../assets/i18n.json"));
        i18n::set_language("en");
        Agent {
            settings: Settings::load(std::env::temp_dir().join("toolbox-agent-test-none.json")),
            base: PathBuf::new(),
            programs,
            missing: vec![],
            links: BTreeMap::new(),
            windows: vec![],
            window_started: None,
            pending_show: None,
            menu: vec![],
            quit: None,
            relaunch: false,
            waker: None,
            last_sent: String::new(),
            watching: false,
            updating: BTreeMap::new(),
            catalog: vec![],
            restarts: BTreeMap::new(),
            own: Own::default(),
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
            entry(r#"{"id":"rayman","name":"Rayman","run":"r.ps1","button":{"de":"Spielen","en":"Play"}}"#, Some(false)),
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
                "○ Rayman > Play",
                "● Game > Running",
                "-",
                "Quit > Only the Toolbox | Toolbox and all programs | Restart the Toolbox",
            ]
        );
        assert_eq!(a.menu[0], Choice::Open(None));
        assert_eq!(a.menu[1], Choice::Open(Some("monitor".into())));
        assert_eq!(a.menu[3], Choice::Stop("monitor".into()));
        assert_eq!(a.menu[4], Choice::Start("rayman".into()));
        assert_eq!(a.menu.last(), Some(&Choice::RestartToolbox));
        assert!(own_exe().is_file());
        // The ids are the positions: the fourth entry is "Stop" of the monitor.
        let Item::Sub { items, .. } = &menu[2] else { panic!() };
        assert!(matches!(&items[2], Item::Entry { id: 4, .. }));
        let _ = MenuEntry::default();
    }

    #[test]
    fn a_crashed_program_shows_it() {
        let mut a = agent(vec![entry(r#"{"id":"monitor","name":"Monitor","exe":"M.exe","protocol":1}"#, Some(false))]);
        a.programs[0].run.crashed = true;
        assert_eq!(labels(&build_menu(&mut a))[2], "⚠ Monitor > Start | Settings");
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

    #[test]
    fn an_invalid_look_changes_nothing() {
        let now = library::Settings { language: "de".into(), theme: "light".into(), zoom: 1.25, programs: vec!["x".into()], ..Default::default() };
        assert_eq!(with_look(&now, "xx".into(), "pink".into(), 99.0), now);
        let new = with_look(&now, "en".into(), "pink".into(), 2.0);
        assert_eq!((new.language.as_str(), new.theme.as_str(), new.zoom, new.programs), ("en", "light", 2.0, now.programs));
    }
}
