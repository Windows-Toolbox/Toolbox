//! The agent role (DESIGN.md 8): the one tray icon with every program's menu and status, the list of programs,
//! and the pipe `windows-toolbox.toolbox`. It sleeps in the Windows message loop until a click or a message
//! arrives; only while a window is open it looks once a second at what cannot report by itself (plain exes).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};
use std::sync::mpsc::{SyncSender, sync_channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use kit::ipc::{self, Conn};
use kit::autostart;
use kit::manifest::Kind;
use kit::process;
use kit::proto::{Command, PROTOCOL, State, ToolboxHello, Tray as ProgramTray, Want};
use kit::settings::Settings;
use kit::tray::{self, Event, Icon, Item, Tray, Waker};
use kit::{app, i18n, t, update};
use windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;

use crate::backup::{self, Plan};
use crate::catalog::{self, Offer};
use crate::library::{self, Entry, Files, Library, Missing, Run, Target, Updatable, Updating};
use crate::recent;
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
    /// This is the developer's preview (`crate::NEXT`); a test says so without being built as one.
    next: bool,
    settings: Settings<library::Settings>,
    /// What was said lately, and the last crashes (`data\recent.json`). Nothing writes it yet.
    recent: Settings<recent::File>,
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
    /// The thread that looks at plain exes once a second runs (only while a window is open).
    watching: bool,
    /// The drives whose programs are being looked at (`look_at_files`), each on a thread of its own.
    looking: BTreeSet<Drives>,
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
            ..Default::default()
        }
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
        next: crate::NEXT,
        settings,
        recent: Settings::load(app::data_dir().join("recent.json")),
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
        looking: BTreeSet::new(),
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
        Entry { stored: manifest.id.clone(), folder: PathBuf::new(), home: PathBuf::new(), manifest, kind, run: Run { running, ..Default::default() }, autostart: None, files: Files::default() }
    }

    fn agent(programs: Vec<Entry>) -> Agent {
        i18n::load(include_str!("../assets/i18n.json"));
        i18n::set_language("en");
        Agent {
            next: false,
            settings: Settings::load(std::env::temp_dir().join("toolbox-agent-test-none.json")),
            recent: Settings::load(std::env::temp_dir().join("toolbox-agent-test-no-recent.json")),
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
            looking: BTreeSet::new(),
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

    fn temp(name: &str) -> PathBuf {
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

    /// The thread that waits for the pipe of a started program: it does not sit out its 20 seconds when the program
    /// ends at once, or when the program is followed.
    #[test]
    fn waiting_for_a_started_program_ends_early() {
        let id = format!("toolbox_started_test_{}", std::process::id());
        let shared: Shared = Arc::new(Mutex::new(agent(vec![kit_program(&id, &PathBuf::new(), "P.exe")])));
        let shell = PathBuf::from(std::env::var("WINDIR").unwrap()).join("System32").join("cmd.exe");
        let pid = process::spawn(&shell, &["/c", "exit"]).unwrap();
        let t = Instant::now();
        follow_started(&shared, &id, pid);
        assert!(t.elapsed() < Duration::from_secs(12), "it waited {:?} for a program that had ended", t.elapsed());
        assert!(lock(&shared).links.is_empty());

        // The pipe appears while the process (this test) goes on: followed, and with that done.
        let server = ipc::Server::bind(&id).unwrap();
        let t = Instant::now();
        follow_started(&shared, &id, std::process::id());
        let conn = server.accept().unwrap();
        assert!(matches!(conn.read::<Command>(), Some(Command::Hello(_))));
        // Followed already, by its own `started`: no second connection, no waiting.
        follow_started(&shared, &id, std::process::id());
        assert!(t.elapsed() < Duration::from_secs(12) && lock(&shared).links.contains_key(&id));
        // Off the list: nobody to wait for.
        lock(&shared).programs.clear();
        lock(&shared).links.clear();
        follow_started(&shared, &id, std::process::id());
        assert!(t.elapsed() < Duration::from_secs(12));
        let _ = conn.send(&State::Bye);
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
        std::fs::remove_dir_all(&home).ok();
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
            a.windows.push(WindowLink { conn: ipc::connect(&id).unwrap(), tx });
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
