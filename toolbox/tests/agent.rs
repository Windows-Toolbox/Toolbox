//! The agent, tested without a window and without a tray icon (DESIGN.md 13): start it in the background, talk
//! to its pipe the way the window does, look at what it answers and at the files it writes. Everything runs in a
//! sandbox – its own pipe names, its own data folder – so a Toolbox that is really in use is never touched.

use std::path::{Path, PathBuf};
use std::process::{Child, Command as Process};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use kit::ipc::{self, Conn};
use kit::proto::{Command, Health, State, Status, Want};
use serde_json::{Value, json};

/// How long a started program may take until its pipe is there. Windows holds some starts for a good five seconds
/// before the first line of ours runs (about 2 in 100 on the PC of 2026-12-22, any exe): five seconds were too few.
const START: Duration = Duration::from_secs(20);

/// One agent pipe: the tests of this file take turns.
fn turn() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    static SANDBOX: OnceLock<()> = OnceLock::new();
    SANDBOX.get_or_init(|| unsafe { std::env::set_var("TOOLBOX_SANDBOX", format!("agent{}", std::process::id())) });
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// The registry entries of this file's sandbox go: every test starts without what another one – or an earlier run
/// that had the same process id – left behind.
fn forget_entries() {
    assert!(!ipc::sandbox().is_empty(), "never the real entries");
    let _ = Process::new("reg").args(["delete", &format!(r"HKCU\Software\WindowsToolbox\Sandbox{}", ipc::sandbox()), "/f"]).output();
}

/// The same file, however the two paths are written: cargo hands over `C:/…` if its target folder was named so.
fn same_file(a: &Path, b: &Path) -> bool {
    std::fs::canonicalize(a).unwrap() == std::fs::canonicalize(b).unwrap()
}

struct Toolbox {
    child: Arc<Mutex<Child>>,
    /// A folder of its own: `Toolbox\data\` for the agent, the test's programs next to it.
    root: PathBuf,
    /// The test is over (told to the watchdog).
    done: Arc<AtomicBool>,
}

impl Toolbox {
    fn start(name: &str) -> Toolbox {
        Toolbox::start_with(name, |_| {})
    }

    /// `prepare` gets the folder of the test, before the agent starts: what an earlier Toolbox left behind.
    fn start_with(name: &str, prepare: impl FnOnce(&Path)) -> Toolbox {
        assert!(!ipc::exists(ipc::TOOLBOX), "the agent of an earlier test is still running");
        forget_entries();
        let root = std::env::temp_dir().join(format!("toolbox-agent-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        // English, whatever language this PC speaks.
        let data = root.join("Toolbox").join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("settings.json"), r#"{"language": "en"}"#).unwrap();
        prepare(&root);
        let toolbox = Toolbox { child: Arc::new(Mutex::new(Toolbox::agent(&root))), root, done: Arc::default() };
        // A test waits for the agent's answers without a time limit of its own. Should an answer never come, this
        // ends the agent after a minute: the pipe closes and the waiting test fails instead of hanging forever.
        let (child, done) = (toolbox.child.clone(), toolbox.done.clone());
        std::thread::spawn(move || {
            for _ in 0..600 {
                std::thread::sleep(Duration::from_millis(100));
                if done.load(Ordering::SeqCst) {
                    return;
                }
            }
            eprintln!("the test took too long – ending its agent");
            let _ = child.lock().unwrap_or_else(|e| e.into_inner()).kill();
            // Whatever still waits for something else (a client that never connects) is ended the hard way.
            std::thread::sleep(Duration::from_secs(5));
            if !done.load(Ordering::SeqCst) {
                std::process::exit(3);
            }
        });
        toolbox
    }

    fn agent(root: &Path) -> Child {
        let data = root.join("Toolbox").join("data");
        // Not this PC's OneDrive: the test's folder is in none, except where a test makes it one.
        let cloud = std::fs::read_to_string(root.join("onedrive.txt")).unwrap_or_default();
        let mut agent = Process::new(env!("CARGO_BIN_EXE_toolbox"));
        agent.arg("--background").env(kit::app::data_dir_variable(ipc::TOOLBOX), data);
        agent.env("OneDrive", cloud).env_remove("OneDriveConsumer").env_remove("OneDriveCommercial");
        agent.spawn().unwrap()
    }

    /// Quits the agent and starts it once more, with everything it has written.
    fn again(&mut self) {
        ipc::connect(ipc::TOOLBOX).unwrap().send(&json!({"type": "quit"})).unwrap();
        self.wait_exit();
        *self.child.lock().unwrap() = Toolbox::agent(&self.root);
    }

    fn recent(&self) -> Value {
        read_json(&self.root.join("Toolbox").join("data").join("recent.json"))
    }

    /// The lines of its log, without date and time.
    fn log(&self) -> Vec<String> {
        let text = std::fs::read_to_string(self.root.join("Toolbox").join("data").join("log.txt")).unwrap_or_default();
        text.lines().map(|l| l.get(20..).unwrap_or(l).to_string()).collect()
    }

    fn write(&self, path: &str, text: &str) {
        let file = self.root.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }

    /// Connects the way the window does; the first thing that comes back is the library.
    fn window(&self) -> (Arc<Conn>, Value) {
        let conn = ipc::connect_wait(ipc::TOOLBOX, START).expect("the agent's pipe never appeared");
        conn.send(&json!({"type": "window"})).unwrap();
        let library = library(&conn, |_| true);
        (conn, library)
    }

    fn settings(&self) -> Value {
        read_json(&self.root.join("Toolbox").join("data").join("settings.json"))
    }

    fn wait_exit(&mut self) {
        let mut child = self.child.lock().unwrap_or_else(|e| e.into_inner());
        let t = Instant::now();
        while child.try_wait().unwrap().is_none() {
            assert!(t.elapsed() < Duration::from_secs(5), "the agent did not end");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(child.try_wait().unwrap().unwrap().success());
    }
}

impl Drop for Toolbox {
    fn drop(&mut self) {
        self.done.store(true, Ordering::SeqCst);
        let mut child = self.child.lock().unwrap_or_else(|e| e.into_inner());
        let _ = child.kill();
        let _ = child.wait();
        // An agent that has started itself anew ("Restart the Toolbox") is nobody's child.
        if let Ok(left) = ipc::connect(ipc::TOOLBOX) {
            let _ = left.send(&json!({"type": "quit"}));
            let t = Instant::now();
            while ipc::exists(ipc::TOOLBOX) && t.elapsed() < Duration::from_secs(5) {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        let _ = std::fs::remove_dir_all(&self.root);
        forget_entries();
    }
}

fn read_json(file: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap()
}

/// Reads what the agent tells until `pick` finds what it waits for.
fn until<T>(conn: &Conn, pick: impl FnMut(&Value) -> Option<T>) -> T {
    until_within(conn, Duration::from_secs(15), pick)
}

fn until_within<T>(conn: &Conn, limit: Duration, mut pick: impl FnMut(&Value) -> Option<T>) -> T {
    let t = Instant::now();
    loop {
        let told: Value = conn.read().expect("the agent closed the pipe");
        if let Some(found) = pick(&told) {
            return found;
        }
        assert!(t.elapsed() < limit, "waited too long; last: {told}");
    }
}

/// The text of the next toast.
fn toast(conn: &Conn) -> String {
    until(conn, |told| (told["type"] == "toast").then(|| told["text"].as_str().unwrap_or_default().to_string()))
}

/// The next library that fits, and the toasts before it.
fn library_and_toasts(conn: &Conn, fits: impl Fn(&Value) -> bool) -> (Value, Vec<String>) {
    let mut toasts = vec![];
    let library = until(conn, |told| {
        if told["type"] == "toast" {
            toasts.push(told["text"].as_str().unwrap_or_default().to_string());
        }
        (told["type"] == "library" && fits(told)).then(|| told.clone())
    });
    (library, toasts)
}

/// Every toast that has come by now: a change of the look comes after them.
fn toasts_so_far(window: &Conn, zoom: f32) -> Vec<String> {
    window.send(&json!({"type": "look", "language": "en", "theme": "dark", "zoom": zoom})).unwrap();
    library_and_toasts(window, |l| l["settings"]["zoom"] == json!(zoom)).1
}

fn texts(messages: &Value) -> Vec<&str> {
    messages.as_array().unwrap().iter().map(|m| m["text"].as_str().unwrap()).collect()
}

/// The next library that fits.
fn library(conn: &Conn, fits: impl Fn(&Value) -> bool) -> Value {
    until(conn, |told| (told["type"] == "library" && fits(told)).then(|| told.clone()))
}

/// Everything in this folder: the path below it, and what is in it.
fn everything_in(folder: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    fn walk(folder: &Path, below: &Path, out: &mut Vec<(PathBuf, Vec<u8>)>) {
        for item in std::fs::read_dir(folder).unwrap().map(|e| e.unwrap()) {
            let below = below.join(item.file_name());
            if item.path().is_dir() { walk(&item.path(), &below, out) } else { out.push((below, std::fs::read(item.path()).unwrap())) }
        }
    }
    let mut out = vec![];
    walk(folder, Path::new(""), &mut out);
    out.sort();
    out
}

/// A plain exe on the list: added through the folder above it, not started while its exe is missing, seen while it runs
/// and when it has ended, taken off the list again. The Toolbox cannot stop one, so there is no Stop. And the Toolbox's
/// own settings.
#[test]
fn a_plain_exe_from_add_to_remove() {
    let _turn = turn();
    let mut toolbox = Toolbox::start("plain");
    toolbox.write("Fake/program.json", r#"{"id":"plain","name":"Plain","category":"Games","exe":"Fake.exe"}"#);
    toolbox.write("Notes/readme.txt", "not a program");
    let (window, first) = toolbox.window();
    assert_eq!(first["programs"], json!([]), "a fresh Toolbox lists nothing");
    assert_eq!(first["settings"]["theme"], "dark");

    // "Add program…" on the folder above: the one program below it is found.
    window.send(&json!({"type": "add", "folder": toolbox.root})).unwrap();
    let added = until(&window, |told| (told["type"] == "added").then(|| told.clone()));
    assert_eq!((&added["added"], &added["known"]), (&json!(["Plain"]), &json!(0)));
    let listed = library(&window, |l| l["programs"][0]["manifest"]["id"] == "plain");
    let program = &listed["programs"][0];
    assert_eq!((&program["kind"], &program["run"]["running"]), (&json!("exe"), &json!(false)));
    assert_eq!(toolbox.settings()["programs"], json!([r"..\Fake"]), "remembered relative to the Toolbox's folder");

    // Its exe is not there: Windows says why.
    window.send(&json!({"type": "start", "id": "plain"})).unwrap();
    let told = until(&window, |told| (told["type"] == "toast").then(|| told.clone()));
    assert_eq!(told["error"], true);
    assert!(told["text"].as_str().unwrap().starts_with("Plain could not be started: "), "{told}");

    // It runs, whoever started it – here this test, which also ends that very process.
    let (_, child) = fake_exe(&toolbox, true);
    let mut child = child.unwrap();
    library(&window, |l| l["programs"][0]["run"]["running"] == true);
    child.kill().unwrap();
    child.wait().unwrap();
    library(&window, |l| l["programs"][0]["run"]["running"] == false);

    // Language and look: saved, and back in the library.
    window.send(&json!({"type": "look", "language": "de", "theme": "light", "zoom": 1.25})).unwrap();
    library(&window, |l| l["settings"]["theme"] == "light");
    let saved = toolbox.settings();
    assert_eq!((&saved["language"], &saved["theme"], &saved["zoom"]), (&json!("de"), &json!("light"), &json!(1.25)));
    // What is invalid changes nothing.
    window.send(&json!({"type": "look", "language": "xx", "theme": "pink", "zoom": 99.0})).unwrap();

    // Off the list: the folder stays.
    window.send(&json!({"type": "remove", "stored": r"..\Fake"})).unwrap();
    library(&window, |l| l["programs"] == json!([]));
    assert!(toolbox.root.join("Fake/Fake.exe").exists());
    let saved = toolbox.settings();
    assert_eq!((&saved["programs"], &saved["theme"]), (&json!([]), &json!("light")));

    // `quit` – a public message, sent by anybody: the window is told, the agent ends.
    ipc::connect(ipc::TOOLBOX).unwrap().send(&json!({"type": "quit"})).unwrap();
    until(&window, |told| (told["type"] == "bye").then_some(()));
    toolbox.wait_exit();
}

/// A Toolbox that was used with 1.0.x and has a script on its list: the program beside it is there as ever, the script is a
/// folder with a reason. Its line stays in the settings until the user takes it away, and its folder is never touched.
#[test]
fn a_script_on_an_old_list() {
    let _turn = turn();
    const SCRIPT: &str = r#"{"id":"rayman","name":{"de":"Rayman (Skript)","en":"Rayman (script)"},"run":"r.ps1","launch":"uplay://launch/410/0","options":{"Pos":{"values":["Left","Right"]}},"hint":"Words"}"#;
    let mut toolbox = Toolbox::start_with("old_list", |root| {
        let write = |path: &str, text: &str| {
            std::fs::create_dir_all(root.join(path).parent().unwrap()).unwrap();
            std::fs::write(root.join(path), text).unwrap();
        };
        write("Script/program.json", SCRIPT);
        write("Script/r.ps1", "'started' > started.txt");
        write("Script/data/settings.json", r#"{"Pos": "Right"}"#);
        write("Game/program.json", r#"{"id":"game","name":"Game","exe":"G.exe"}"#);
        write("Toolbox/data/settings.json", r#"{"language": "en", "theme": "dark", "zoom": 1.0, "programs": ["..\\Script", "..\\Game"], "restart_after_crash": []}"#);
    });
    let folder = toolbox.root.join("Script");
    let before = everything_in(&folder);
    assert_eq!(before.len(), 3);
    let (window, first) = toolbox.window();
    let missing = json!([{"stored": r"..\Script", "folder": folder, "problem": {"problem": "script", "detail": {"de": "Rayman (Skript)", "en": "Rayman (script)"}}}]);
    let as_expected = |l: &Value| {
        assert_eq!((l["programs"].as_array().unwrap().len(), &l["programs"][0]["manifest"]["id"]), (1, &json!("game")), "{l}");
        assert_eq!(l["missing"], missing);
    };
    as_expected(&first);

    // The settings are written again: the line stays.
    window.send(&json!({"type": "look", "language": "en", "theme": "light", "zoom": 1.0})).unwrap();
    as_expected(&library(&window, |l| l["settings"]["theme"] == "light"));
    let lines = json!([r"..\Script", r"..\Game"]);
    assert_eq!((&toolbox.settings()["programs"], &toolbox.settings()["theme"]), (&lines, &json!("light")));

    // Added again it is only named, and it takes nobody's place.
    window.send(&json!({"type": "add", "folder": folder})).unwrap();
    let added = until(&window, |told| (told["type"] == "added").then(|| told.clone()));
    assert_eq!((&added["scripts"], &added["added"], &added["known"]), (&json!([{"de": "Rayman (Skript)", "en": "Rayman (script)"}]), &json!([]), &json!(0)));
    window.send(&json!({"type": "replace", "folder": folder})).unwrap();
    let told = until(&window, |told| (told["type"] == "toast").then(|| told.clone()));
    assert!(told["error"] == true && told["text"].as_str().unwrap().ends_with("The Toolbox can no longer start scripts: Rayman (script)"), "{told}");
    // Neither do a window of 1.0.x and the messages it sends for one: nothing starts, nothing is written.
    for ask in [json!({"type": "set_option", "id": "rayman", "name": "Pos", "value": "Left"}), json!({"type": "start", "id": "rayman"}), json!({"type": "restart", "id": "rayman"})] {
        window.send(&ask).unwrap();
    }
    window.send(&json!({"type": "look", "language": "en", "theme": "dark", "zoom": 1.0})).unwrap();
    as_expected(&library(&window, |l| l["settings"]["theme"] == "dark"));
    assert_eq!(toolbox.settings()["programs"], lines);
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(everything_in(&folder), before, "not a byte of it has changed");

    // The ✕: only its line goes.
    window.send(&json!({"type": "remove", "stored": r"..\Script"})).unwrap();
    let after = library(&window, |l| l["missing"] == json!([]));
    assert_eq!(after["programs"][0]["manifest"]["id"], "game");
    assert_eq!(toolbox.settings()["programs"], json!([r"..\Game"]));
    assert_eq!(everything_in(&folder), before);
    window.send(&json!({"type": "quit"})).unwrap();
    toolbox.wait_exit();
}

/// What was said lately and the last crashes lie in a file of their own: the window gets them with the first library, also
/// about a program that is not there.
#[test]
fn what_was_said_lately_reaches_the_window() {
    let _turn = turn();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let messages = json!([{"time": now, "at": "2026-12-22 19:31", "text": "Fake did not stop.", "error": true}]);
    let crashes = json!({"fake_kit": {"time": now, "at": "2026-12-22 19:30"}});
    let file = json!({"messages": messages, "crashes": crashes}).to_string();
    let mut toolbox = Toolbox::start_with("recent", |root| std::fs::write(root.join("Toolbox/data/recent.json"), &file).unwrap());
    let (window, first) = toolbox.window();
    assert_eq!((&first["recent"], &first["crashes"]), (&messages, &crashes));
    assert_eq!((&first["stuck"], &first["welcome"], &first["awkward_place"]), (&json!([]), &json!(false), &json!(false)));
    window.send(&json!({"type": "quit"})).unwrap();
    toolbox.wait_exit();
}

/// A kit program – played by this test: the agent connects when the program is there, shows its status, passes
/// language and commands on, notices a crash (the pipe closes without `bye`) and a clean end.
#[test]
fn a_kit_program_is_followed() {
    let _turn = turn();
    const ID: &str = "fake_kit";
    let program = ipc::Server::bind(ID).unwrap();
    let mut toolbox = Toolbox::start("kit");
    toolbox.write("Fake/program.json", r#"{"id":"fake_kit","name":"Fake","exe":"Fake.exe","protocol":1,"background":true}"#);
    let (window, _) = toolbox.window();
    window.send(&json!({"type": "add", "folder": toolbox.root.join("Fake")})).unwrap();

    // The program's pipe exists, so the agent connects: hello first, asking for status and tray.
    let hello = |conn: &Conn| match conn.read::<Command>().expect("the agent hung up") {
        Command::Hello(hello) => hello,
        other => panic!("the first message must be hello, not {other:?}"),
    };
    let status = |conn: &Conn, text: &str| conn.send(&State::Status(Status { running: true, state: Health::Warn, text: text.into() })).unwrap();
    let link = program.accept().unwrap();
    let said = hello(&link);
    assert_eq!((said.language.as_str(), said.want), ("en", vec![Want::Status, Want::Tray]));
    status(&link, "42 °C");
    let listed = library(&window, |l| l["programs"][0]["run"]["running"] == true);
    assert_eq!(listed["programs"][0]["run"], json!({"running": true, "state": "warn", "text": "42 °C", "crashed": false, "gave_up": false}));

    // A new language reaches the running program at once.
    window.send(&json!({"type": "look", "language": "de", "theme": "dark", "zoom": 1.0})).unwrap();
    assert_eq!(hello(&link).language, "de");
    // Stop from the window is the program's `stop`.
    window.send(&json!({"type": "stop", "id": ID})).unwrap();
    assert_eq!(link.read::<Command>(), Some(Command::Stop));
    program_status(&link, false);
    library(&window, |l| l["programs"][0]["run"]["running"] == false);

    // It runs again – switched on elsewhere –, and the pipe closes without `bye`: crashed. The Stop before it is over.
    status(&link, "41 °C");
    library(&window, |l| l["programs"][0]["run"]["text"] == "41 °C");
    drop(link);
    library(&window, |l| l["programs"][0]["run"]["crashed"] == true && l["programs"][0]["run"]["running"] == false);

    // Started again, the program announces itself; the agent connects, and "crashed" is gone with the first status.
    ipc::connect(ipc::TOOLBOX).unwrap().send(&json!({"type": "started", "id": ID})).unwrap();
    let link = program.accept().unwrap();
    assert_eq!(hello(&link).language, "de");
    status(&link, "43 °C");
    library(&window, |l| l["programs"][0]["run"]["text"] == "43 °C" && l["programs"][0]["run"]["crashed"] == false);

    // "Restart after a crash" (DESIGN.md 8): switched on, a crash starts the program again – here that is this
    // test's pipe, so "start" arrives at it. Three times in ten minutes, then the agent gives up and says so.
    window.send(&json!({"type": "restart_after_crash", "id": ID, "on": true})).unwrap();
    library(&window, |l| l["settings"]["restart_after_crash"] == json!([ID]));
    assert_eq!(toolbox.settings()["restart_after_crash"], json!([ID]));
    let mut link = link;
    for n in 1..=3 {
        drop(link);
        let text = until(&window, |told| (told["type"] == "toast").then(|| told["text"].as_str().unwrap_or_default().to_string()));
        assert_eq!(text, format!("Fake ist abgestürzt und wurde neu gestartet ({n} von 3)."));
        link = program.accept().unwrap();
        hello(&link);
        assert_eq!(link.read::<Command>(), Some(Command::Start));
        status(&link, "back");
        library(&window, |l| l["programs"][0]["run"]["text"] == "back");
    }
    drop(link);
    let gave_up = library(&window, |l| l["programs"][0]["run"]["gave_up"] == true);
    assert_eq!(gave_up["programs"][0]["run"]["crashed"], true);
    // The program comes back by itself: what it reports clears "gave up".
    ipc::connect(ipc::TOOLBOX).unwrap().send(&json!({"type": "started", "id": ID})).unwrap();
    let link = program.accept().unwrap();
    hello(&link);
    status(&link, "44 °C");
    library(&window, |l| l["programs"][0]["run"]["gave_up"] == false && l["programs"][0]["run"]["text"] == "44 °C");

    // "Toolbox and all programs": the program is asked to quit. It says `bye` – that is no crash.
    window.send(&json!({"type": "quit", "all": true})).unwrap();
    assert_eq!(link.read::<Command>(), Some(Command::Quit));
    link.send(&State::Bye).unwrap();
    until(&window, |told| (told["type"] == "bye").then_some(()));
    toolbox.wait_exit();
}

/// The program's exe for the tests that need one: a copy of `PING.EXE` – it starts without a window and ends at once
/// (without arguments it only prints how to use it). `running` also starts one that keeps running for a minute:
/// a process that really runs from the program's exe.
fn fake_exe(toolbox: &Toolbox, running: bool) -> (PathBuf, Option<Child>) {
    use std::os::windows::process::CommandExt;
    let exe = toolbox.root.join("Fake").join("Fake.exe");
    std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
    std::fs::copy(Path::new(&std::env::var("WINDIR").unwrap()).join("System32").join("PING.EXE"), &exe).unwrap();
    let child = running.then(|| Process::new(&exe).args(["-n", "60", "127.0.0.1"]).creation_flags(0x0800_0000).stdout(std::process::Stdio::null()).spawn().unwrap());
    (exe, child)
}

const FAKE: &str = r#"{"id":"fake_kit","name":"Fake","exe":"Fake.exe","protocol":1,"background":true}"#;

fn hello_of(conn: &Conn) {
    match conn.read::<Command>().expect("the agent hung up") {
        Command::Hello(_) => {}
        other => panic!("the first message must be hello, not {other:?}"),
    }
}

fn program_hello(conn: &Conn, pid: u32) {
    conn.send(&State::Hello { protocol: 1, id: "fake_kit".into(), version: "1.0.0".into(), pid, own_icons: false }).unwrap();
}

fn program_status(conn: &Conn, running: bool) {
    conn.send(&State::Status(Status { running, state: Health::Ok, text: "ok".into() })).unwrap();
}

/// Start on a program whose process is there with its workers off: the same build gets `start`; an older build
/// (its process no longer runs from the program's exe – `build.ps1` renamed it and put the new one in its place)
/// is asked to quit, and the new exe is started.
#[test]
fn start_loads_a_new_build() {
    let _turn = turn();
    const ID: &str = "fake_kit";
    let program = ipc::Server::bind(ID).unwrap();
    let toolbox = Toolbox::start("newbuild");
    let (_, current) = fake_exe(&toolbox, true);
    let mut current = current.unwrap();
    toolbox.write("Fake/program.json", FAKE);
    let (window, _) = toolbox.window();
    window.send(&json!({"type": "add", "folder": toolbox.root.join("Fake")})).unwrap();
    let link = program.accept().unwrap();
    hello_of(&link);
    // The same build: its process runs from the program's exe.
    program_hello(&link, current.id());
    program_status(&link, false);
    library(&window, |l| l["programs"][0]["run"]["running"] == false);
    window.send(&json!({"type": "start", "id": ID})).unwrap();
    assert_eq!(link.read::<Command>(), Some(Command::Start), "the same build: only its workers are switched on");
    program_status(&link, true);
    window.send(&json!({"type": "stop", "id": ID})).unwrap();
    assert_eq!(link.read::<Command>(), Some(Command::Stop));
    program_status(&link, false);
    library(&window, |l| l["programs"][0]["run"]["running"] == false);

    // Rebuilt meanwhile: this process (the test) does not run from Fake.exe.
    program_hello(&link, std::process::id());
    std::thread::sleep(Duration::from_millis(200));
    window.send(&json!({"type": "start", "id": ID})).unwrap();
    assert_eq!(link.read::<Command>(), Some(Command::Quit), "an older build is asked to quit");
    link.send(&State::Bye).unwrap();
    drop(link);
    drop(program);
    let text = until(&window, |told| (told["type"] == "toast").then(|| told["text"].as_str().unwrap_or_default().to_string()));
    assert_eq!(text, "Fake: new version loaded");
    let _ = current.kill();
    let _ = current.wait();
}

/// A program the agent started is followed without announcing itself: `started` goes to the Toolbox in daily use, never
/// to the preview. Here this test plays the program: it opens the pipe after Start – and after Restart – and says
/// nothing. The program's "exe" is a script that notes each start and keeps running for a while; it ends when its folder
/// is deleted at the end of the test.
#[test]
fn a_started_program_need_not_announce_itself() {
    let _turn = turn();
    const ID: &str = "fake_kit";
    let toolbox = Toolbox::start("quiet");
    toolbox.write("Fake/program.json", &FAKE.replace("Fake.exe", "Fake.cmd"));
    let script = [
        "@echo off", "echo x>>started.txt", r#"cd /d "%SystemRoot%""#, "set n=0", ":wait", "set /a n+=1", "if %n% geq 40 exit", "ping -n 2 127.0.0.1 >nul", "goto wait", "",
    ];
    toolbox.write("Fake/Fake.cmd", &script.join("\r\n"));
    let started = |times: usize| {
        let t = Instant::now();
        while std::fs::read_to_string(toolbox.root.join("Fake/started.txt")).unwrap_or_default().lines().count() < times {
            assert!(t.elapsed() < START, "the program was not started");
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    // Its pipe appears, and the agent is there with its hello.
    let appear = || {
        let program = ipc::Server::bind(ID).unwrap();
        let link = program.accept().unwrap();
        hello_of(&link);
        program_status(&link, true);
        (program, link)
    };
    let (window, _) = toolbox.window();
    window.send(&json!({"type": "add", "folder": toolbox.root.join("Fake")})).unwrap();
    library(&window, |l| l["programs"][0]["run"]["running"] == false);

    window.send(&json!({"type": "start", "id": ID})).unwrap();
    started(1);
    let (program, link) = appear();
    library(&window, |l| l["programs"][0]["run"]["running"] == true);

    window.send(&json!({"type": "restart", "id": ID})).unwrap();
    assert_eq!(link.read::<Command>(), Some(Command::Quit));
    link.send(&State::Bye).unwrap();
    drop(link);
    drop(program);
    library(&window, |l| l["programs"][0]["run"]["running"] == false);
    started(2);
    let (_program, link) = appear();
    library(&window, |l| l["programs"][0]["run"]["running"] == true);
    link.send(&State::Bye).unwrap();
}

/// "Open": `show` for a program that runs, its page for one that does not. And what the window learns about the files:
/// the first look comes by itself, a deleted exe shows, a folder that is gone says nothing.
#[test]
fn open_and_the_files() {
    let _turn = turn();
    const ID: &str = "fake_kit";
    let program = ipc::Server::bind(ID).unwrap();
    let toolbox = Toolbox::start("open");
    toolbox.write("Fake/program.json", FAKE);
    toolbox.write("Fake/Fake.exe", "not really");
    let (window, first) = toolbox.window();
    let agent = toolbox.child.lock().unwrap().id();
    assert_eq!(first["pid"], json!(agent), "the window learns which process the agent is");
    window.send(&json!({"type": "add", "folder": toolbox.root.join("Fake")})).unwrap();
    let link = program.accept().unwrap();
    hello_of(&link);
    program_status(&link, true);
    library(&window, |l| l["programs"][0]["run"]["running"] == true);
    window.send(&json!({"type": "open", "id": ID})).unwrap();
    assert_eq!(link.read::<Command>(), Some(Command::Show));

    link.send(&State::Bye).unwrap();
    drop(link);
    drop(program);
    library(&window, |l| l["programs"][0]["run"]["running"] == false);
    window.send(&json!({"type": "open", "id": ID})).unwrap();
    assert_eq!(until(&window, |told| (told["type"] == "show").then(|| told["id"].clone())), ID);
    drop(window);

    // Another window: what was seen is there, or comes at once.
    let (window, _) = toolbox.window();
    let seen = |fits: fn(&Value) -> bool| library(&window, |l| fits(&l["programs"][0]["files"]));
    window.send(&json!({"type": "look", "language": "en", "theme": "light", "zoom": 1.0})).unwrap();
    let files = seen(|f| f["looked"] == true)["programs"][0]["files"].clone();
    assert_eq!((&files["exe"][1], &files["start_missing"]), (&json!(10), &json!(false)));
    std::fs::remove_file(toolbox.root.join("Fake/Fake.exe")).unwrap();
    seen(|f| f["looked"] == true && f["start_missing"] == true && f["exe"].is_null());
    std::fs::remove_dir_all(toolbox.root.join("Fake")).unwrap();
    seen(|f| f["looked"] == false && f["start_missing"] == false);
}

/// When the agent starts ("Restart the Toolbox") and finds a program running an older build, it starts that
/// program again from the new exe; one running the current build is left alone.
#[test]
fn a_restarted_toolbox_loads_new_builds() {
    let _turn = turn();
    const ID: &str = "fake_kit";
    let program = ipc::Server::bind(ID).unwrap();
    let toolbox = Toolbox::start("restartbuild");
    let (_, current) = fake_exe(&toolbox, true);
    let mut current = current.unwrap();
    toolbox.write("Fake/program.json", FAKE);
    let (window, _) = toolbox.window();
    window.send(&json!({"type": "add", "folder": toolbox.root.join("Fake")})).unwrap();
    let link = program.accept().unwrap();
    hello_of(&link);
    // The current build, running: nothing happens.
    program_hello(&link, current.id());
    program_status(&link, true);
    library(&window, |l| l["programs"][0]["run"]["running"] == true);
    drop(window);
    drop(link);
    // Its folder can go only without it.
    let _ = current.kill();
    let _ = current.wait();
    drop(toolbox);

    // The next agent finds it running an older build: put aside, as `build.ps1` and an update do it.
    let toolbox = Toolbox::start("restartbuild2");
    let _ = fake_exe(&toolbox, false);
    let mut older = running_copy(&toolbox, "Fake/Fake.1.old.exe");
    toolbox.write("Fake/program.json", FAKE);
    let (window, _) = toolbox.window();
    window.send(&json!({"type": "add", "folder": toolbox.root.join("Fake")})).unwrap();
    let link = program.accept().unwrap();
    hello_of(&link);
    program_hello(&link, older.id());
    program_status(&link, true);
    assert_eq!(link.read::<Command>(), Some(Command::Quit), "an older build that runs is started again");
    link.send(&State::Bye).unwrap();
    drop(link);
    drop(program);
    let text = until(&window, |told| (told["type"] == "toast").then(|| told["text"].as_str().unwrap_or_default().to_string()));
    assert_eq!(text, "Fake: new version loaded");
    let _ = older.kill();
    let _ = older.wait();
}

/// A process of its own that does nothing for a minute, from a file at this place: a copy of `PING.EXE`.
fn running_copy(toolbox: &Toolbox, path: &str) -> Child {
    use std::os::windows::process::CommandExt;
    let exe = toolbox.root.join(path);
    std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
    std::fs::copy(Path::new(&std::env::var("WINDIR").unwrap()).join("System32").join("PING.EXE"), &exe).unwrap();
    Process::new(&exe).args(["-n", "60", "127.0.0.1"]).creation_flags(0x0800_0000).stdout(std::process::Stdio::null()).spawn().unwrap()
}

/// Puts the program on the list whose pipe this test holds; the agent has said hello to it.
fn add_played(toolbox: &Toolbox, window: &Conn, program: &ipc::Server) -> Arc<Conn> {
    toolbox.write("Fake/program.json", FAKE);
    window.send(&json!({"type": "add", "folder": toolbox.root.join("Fake")})).unwrap();
    let link = program.accept().unwrap();
    hello_of(&link);
    link
}

const RUNNING: fn(&Value) -> bool = |l| l["programs"][0]["run"]["running"] == true;
const NOT_RUNNING: fn(&Value) -> bool = |l| l["programs"][0]["run"]["running"] == false;

/// A program that runs from the folder of another copy – with settings of its own – is shown as running, and never quit
/// without a click.
#[test]
fn another_copy_is_left_alone() {
    let _turn = turn();
    let program = ipc::Server::bind("fake_kit").unwrap();
    let mut toolbox = Toolbox::start("othercopy");
    let _ = fake_exe(&toolbox, false);
    let mut other = running_copy(&toolbox, "Other/Fake.exe");
    let (window, _) = toolbox.window();
    let link = add_played(&toolbox, &window, &program);
    program_hello(&link, other.id());
    program_status(&link, true);
    library(&window, RUNNING);
    // The log names its path as soon as it has been looked at.
    let t = Instant::now();
    let named = || toolbox.log().iter().filter(|l| l.starts_with("fake_kit runs from another folder: ") && l.ends_with(r"Other\Fake.exe")).count();
    while named() == 0 {
        assert!(t.elapsed() < Duration::from_secs(5), "{:?}", toolbox.log());
        std::thread::sleep(Duration::from_millis(20));
    }
    // Start is nothing new for it: it runs.
    window.send(&json!({"type": "start", "id": "fake_kit"})).unwrap();
    assert_eq!(link.read::<Command>(), Some(Command::Start), "no Quit before it");
    std::thread::sleep(Duration::from_millis(500));
    window.send(&json!({"type": "open", "id": "fake_kit"})).unwrap();
    assert_eq!(link.read::<Command>(), Some(Command::Show), "and none after it");
    assert_eq!((named(), toasts_so_far(&window, 1.5)), (1, vec![]));

    // Nor when the Toolbox starts and finds it.
    drop((window, link));
    toolbox.again();
    let link = program.accept().unwrap();
    hello_of(&link);
    program_hello(&link, other.id());
    program_status(&link, true);
    let (window, _) = toolbox.window();
    std::thread::sleep(Duration::from_millis(1000));
    window.send(&json!({"type": "open", "id": "fake_kit"})).unwrap();
    assert_eq!(link.read::<Command>(), Some(Command::Show));
    link.send(&State::Bye).unwrap();
    let _ = other.kill();
    let _ = other.wait();
}

/// The answer to a click is kept only if no window was there to show it; what happened by itself, and a program that did
/// not start, in both cases. "Clear" leaves the crashes. A file that cannot be read is put aside.
#[test]
fn messages_are_not_lost() {
    let _turn = turn();
    let program = ipc::Server::bind("fake_kit").unwrap();
    let toolbox = Toolbox::start_with("messages", |root| std::fs::write(root.join("Toolbox/data/recent.json"), "{ broken").unwrap());
    toolbox.write("Plain/program.json", r#"{"id":"plain","name":"Plain","exe":"Plain.exe"}"#);
    let nothing = |name: &str| json!({"type": "replace", "folder": toolbox.root.join(name)});
    let failed_start = json!({"type": "start", "id": "plain"});

    // Nobody watches: a connection that is no window.
    let nobody = ipc::connect_wait(ipc::TOOLBOX, START).unwrap();
    nobody.send(&json!({"type": "add", "folder": toolbox.root.join("Plain")})).unwrap();
    nobody.send(&nothing("Nothing1")).unwrap();
    nobody.send(&failed_start).unwrap();
    let t = Instant::now();
    while !toolbox.root.join("Toolbox/data/recent.json").exists() || std::fs::read_to_string(toolbox.root.join("Toolbox/data/recent.json")).unwrap() == "{ broken" || texts(&toolbox.recent()["messages"]).len() < 2 {
        assert!(t.elapsed() < Duration::from_secs(10), "{:?}", toolbox.log());
        std::thread::sleep(Duration::from_millis(50));
    }
    let aside = std::fs::read_dir(toolbox.root.join("Toolbox/data")).unwrap().filter(|f| f.as_ref().unwrap().file_name().to_string_lossy().starts_with("recent.broken-")).count();
    assert_eq!(aside, 1);

    let (window, first) = toolbox.window();
    let before = texts(&first["recent"]);
    assert_eq!(before.len(), 2);
    assert!(before[0].starts_with("Plain could not be started: "), "{before:?}");
    assert!(before[1].contains("Nothing1"), "{before:?}");
    let message = &first["recent"][0];
    assert!(message["error"] == true && message["time"].as_u64().unwrap() > 1_700_000_000 && message["at"].as_str().unwrap().len() == 16, "{message}");

    // With a window: the answer is only shown.
    window.send(&nothing("Nothing2")).unwrap();
    assert!(toast(&window).contains("Nothing2"));
    assert_eq!(texts(&toolbox.recent()["messages"]), before);
    // A failed start is shown and kept; the same text moves up instead of standing there twice.
    window.send(&nothing("Nothing3")).unwrap();
    window.send(&failed_start).unwrap();
    assert!(toast(&window).contains("Nothing3"));
    assert_eq!(toast(&window), before[0]);
    assert_eq!(toasts_so_far(&window, 1.5), [""; 0]);
    assert_eq!(texts(&toolbox.recent()["messages"]), before);

    // A crash: without "Restart after a crash" it is only kept, and its time is noted.
    window.send(&json!({"type": "remove", "stored": r"..\Plain"})).unwrap();
    let link = add_played(&toolbox, &window, &program);
    program_status(&link, true);
    library(&window, RUNNING);
    drop(link);
    let (told, toasts) = library_and_toasts(&window, |l| l["crashes"]["fake_kit"]["time"].is_u64());
    assert_eq!((texts(&told["recent"])[0], toasts), ("Fake crashed.", vec![]));
    assert_eq!(told["programs"][0]["run"]["crashed"], true);
    assert!(toolbox.log().contains(&"fake_kit ended without saying bye (exit code not known)".to_string()), "{:?}", toolbox.log());

    window.send(&json!({"type": "clear_recent"})).unwrap();
    let cleared = library(&window, |l| l["recent"] == json!([]));
    assert_eq!(cleared["crashes"], told["crashes"]);
    assert_eq!((&toolbox.recent()["messages"], &toolbox.recent()["crashes"]), (&json!([]), &told["crashes"]));

    // Off the list, its crash and its switch go: added again one day, it starts from scratch.
    window.send(&json!({"type": "restart_after_crash", "id": "fake_kit", "on": true})).unwrap();
    library(&window, |l| l["settings"]["restart_after_crash"] == json!(["fake_kit"]));
    window.send(&json!({"type": "remove", "stored": r"..\Fake"})).unwrap();
    let removed = library(&window, |l| l["programs"] == json!([]));
    assert_eq!((&removed["crashes"], &removed["settings"]["restart_after_crash"]), (&json!({}), &json!([])));
    assert_eq!((&toolbox.recent()["crashes"], &toolbox.settings()["restart_after_crash"]), (&json!({}), &json!([])));
}

/// The recent messages outlive the agent – as does the crash of a program whose folder is not there at the start, and
/// when the list is read again. What is older than 14 days does not.
#[test]
fn messages_survive_a_restart() {
    let _turn = turn();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let old = now - 15 * 24 * 60 * 60;
    let mut toolbox = Toolbox::start_with("survive", |root| {
        let file = json!({
            "messages": [{"time": now, "at": "a", "text": "new", "error": false}, {"time": old, "at": "b", "text": "old", "error": false}],
            "crashes": {"away": {"time": now, "at": "a"}, "long_ago": {"time": old, "at": "b"}},
        });
        std::fs::write(root.join("Toolbox/data/recent.json"), file.to_string()).unwrap();
        std::fs::write(root.join("Toolbox/data/settings.json"), r#"{"language": "en", "programs": ["..\\Away"]}"#).unwrap();
    });
    let as_expected = |l: &Value| {
        assert_eq!((&l["missing"][0]["stored"], &l["crashes"]), (&json!(r"..\Away"), &json!({"away": {"time": now, "at": "a"}})), "{l}");
    };
    let (window, first) = toolbox.window();
    as_expected(&first);
    assert_eq!(texts(&first["recent"]), ["new"]);
    // The list is read again, and something is written.
    toolbox.write("Plain/program.json", r#"{"id":"plain","name":"Plain","exe":"Plain.exe"}"#);
    window.send(&json!({"type": "add", "folder": toolbox.root.join("Plain")})).unwrap();
    window.send(&json!({"type": "start", "id": "plain"})).unwrap();
    let said = library(&window, |l| l["recent"].as_array().unwrap().len() == 2);
    as_expected(&said);
    drop(window);
    toolbox.again();
    let (_, after) = toolbox.window();
    as_expected(&after);
    assert_eq!(after["recent"], said["recent"]);
}

/// What a program answers on the agent's own connection – after an entry of the tray menu – reaches the window.
#[test]
fn a_program_s_answer_reaches_the_window() {
    let _turn = turn();
    let program = ipc::Server::bind("fake_kit").unwrap();
    let toolbox = Toolbox::start("answer");
    let (window, _) = toolbox.window();
    let link = add_played(&toolbox, &window, &program);
    link.send(&State::Toast { text: String::new(), error: false }).unwrap();
    link.send(&State::Toast { text: "3 games added".into(), error: false }).unwrap();
    let told = until(&window, |told| (told["type"] == "toast").then(|| told.clone()));
    assert_eq!(told, json!({"type": "toast", "text": "Fake: 3 games added", "error": false}));
    link.send(&State::Bye).unwrap();
}

/// The pipe closes without `bye` after a click on Restart: that is what was asked for. No crash, no message, and "Restart
/// after a crash" does nothing on top – the program is started once.
#[test]
fn an_end_that_was_asked_for_is_no_crash() {
    let _turn = turn();
    let program = ipc::Server::bind("fake_kit").unwrap();
    let toolbox = Toolbox::start("wanted");
    let (window, _) = toolbox.window();
    let link = add_played(&toolbox, &window, &program);
    note_starts(&toolbox);
    toolbox.write("Fake/program.json", &FAKE.replace("Fake.exe", "Fake.cmd"));
    window.send(&json!({"type": "add", "folder": toolbox.root.join("Fake")})).unwrap();
    library(&window, |l| l["programs"][0]["manifest"]["exe"] == "Fake.cmd");
    program_status(&link, true);
    window.send(&json!({"type": "restart_after_crash", "id": "fake_kit", "on": true})).unwrap();
    library(&window, |l| RUNNING(l) && l["settings"]["restart_after_crash"] == json!(["fake_kit"]));
    window.send(&json!({"type": "restart", "id": "fake_kit"})).unwrap();
    assert_eq!(link.read::<Command>(), Some(Command::Quit));
    drop(link);
    drop(program);
    let after = library(&window, NOT_RUNNING);
    assert_eq!(after["programs"][0]["run"]["crashed"], false);
    // The start itself may take its time (`START`) …
    let asked = Instant::now();
    while starts(&toolbox).is_empty() && asked.elapsed() < START {
        std::thread::sleep(Duration::from_millis(50));
    }
    // … and then longer than the agent takes to decide about a crash.
    std::thread::sleep(Duration::from_secs(4));
    assert_eq!(starts(&toolbox), ["--by toolbox"]);
    let (after, toasts) = {
        window.send(&json!({"type": "look", "language": "en", "theme": "dark", "zoom": 1.5})).unwrap();
        library_and_toasts(&window, |l| l["settings"]["zoom"] == 1.5)
    };
    assert_eq!((&after["recent"], &after["crashes"], toasts), (&json!([]), &json!({}), vec![]));
    assert_eq!(after["programs"][0]["run"]["crashed"], false);
    assert!(toolbox.log().contains(&"fake_kit ended as asked".to_string()), "{:?}", toolbox.log());
}

/// The program's "exe" as a script: it notes the arguments of each start, opens no pipe and runs for a while. It ends when
/// its folder is deleted at the end of the test.
fn note_starts(toolbox: &Toolbox) {
    let script = ["@echo off", "echo %*>>started.txt", r#"cd /d "%SystemRoot%""#, "set n=0", ":wait", "set /a n+=1", "if %n% geq 40 exit", "ping -n 2 127.0.0.1 >nul", "goto wait", ""];
    toolbox.write("Fake/Fake.cmd", &script.join("\r\n"));
}

fn starts(toolbox: &Toolbox) -> Vec<String> {
    std::fs::read_to_string(toolbox.root.join("Fake/started.txt")).unwrap_or_default().lines().map(|l| l.trim().to_string()).collect()
}

/// A program that ends at once says so, with its exit code.
#[test]
fn a_program_that_ends_at_once() {
    let _turn = turn();
    let toolbox = Toolbox::start("endsatonce");
    let _ = fake_exe(&toolbox, false);
    toolbox.write("Fake/program.json", FAKE);
    let (window, _) = toolbox.window();
    window.send(&json!({"type": "add", "folder": toolbox.root.join("Fake")})).unwrap();
    window.send(&json!({"type": "start", "id": "fake_kit"})).unwrap();
    // PING.EXE does not know the arguments it gets.
    let text = "Fake could not be started: it ended again at once (code 1). Its log may say more.";
    assert_eq!(until_within(&window, START, |told| (told["type"] == "toast").then(|| told["text"].clone())), text);
    let kept = library(&window, |l| l["recent"] != json!([]));
    assert_eq!((texts(&kept["recent"]), &kept["programs"][0]["run"]["crashed"]), (vec![text], &json!(false)));
}

/// A program that runs but opens no pipe: after 20 seconds that is said once. A second click meanwhile starts nothing.
#[test]
fn a_program_that_never_answers() {
    let _turn = turn();
    let toolbox = Toolbox::start("noanswer");
    note_starts(&toolbox);
    toolbox.write("Fake/program.json", &FAKE.replace("Fake.exe", "Fake.cmd"));
    let (window, _) = toolbox.window();
    window.send(&json!({"type": "add", "folder": toolbox.root.join("Fake")})).unwrap();
    for _ in 0..3 {
        window.send(&json!({"type": "start", "id": "fake_kit"})).unwrap();
        std::thread::sleep(Duration::from_millis(500));
    }
    let text = until_within(&window, Duration::from_secs(30), |told| (told["type"] == "toast").then(|| told["text"].clone()));
    assert_eq!(text, "Fake could not be started: it does not answer.");
    assert_eq!((starts(&toolbox), toasts_so_far(&window, 1.5)), (vec!["--by toolbox".to_string()], vec![]));
}

/// The process is there, with its workers off, and does not switch them on.
#[test]
fn a_process_that_does_not_switch_on() {
    let _turn = turn();
    let program = ipc::Server::bind("fake_kit").unwrap();
    let toolbox = Toolbox::start("switchon");
    let (window, _) = toolbox.window();
    let link = add_played(&toolbox, &window, &program);
    program_hello(&link, std::process::id());
    program_status(&link, false);
    for _ in 0..2 {
        window.send(&json!({"type": "start", "id": "fake_kit"})).unwrap();
        std::thread::sleep(Duration::from_millis(500));
    }
    assert_eq!(link.read::<Command>(), Some(Command::Start));
    assert_eq!(toast(&window), "Fake could not be started: it does not answer.");
    window.send(&json!({"type": "open", "id": "fake_kit"})).unwrap();
    assert_eq!(link.read::<Command>(), Some(Command::Show), "the second click has sent nothing");

    window.send(&json!({"type": "start", "id": "fake_kit"})).unwrap();
    assert_eq!(link.read::<Command>(), Some(Command::Start));
    // Stop meanwhile: nobody waits for that start any more, and the next one is free.
    window.send(&json!({"type": "stop", "id": "fake_kit"})).unwrap();
    assert_eq!(link.read::<Command>(), Some(Command::Stop));
    window.send(&json!({"type": "start", "id": "fake_kit"})).unwrap();
    assert_eq!(link.read::<Command>(), Some(Command::Start));
    // It ends instead. This test goes on, so there is no exit code.
    drop(link);
    drop(program);
    assert_eq!(toast(&window), "Fake could not be started: it ended again at once (code ?). Its log may say more.");
    assert_eq!(toasts_so_far(&window, 1.5), [""; 0]);
}

/// An older build that does nothing right now has to end before Start can load the new one. If it does not, that is said, and
/// nothing is started.
#[test]
fn an_older_build_that_does_not_make_way() {
    let _turn = turn();
    let program = ipc::Server::bind("fake_kit").unwrap();
    let toolbox = Toolbox::start("noway");
    let _ = fake_exe(&toolbox, false);
    let mut older = running_copy(&toolbox, "Fake/Fake.1.old.exe");
    let (window, _) = toolbox.window();
    let link = add_played(&toolbox, &window, &program);
    program_hello(&link, older.id());
    program_status(&link, false);
    window.send(&json!({"type": "start", "id": "fake_kit"})).unwrap();
    assert_eq!(link.read::<Command>(), Some(Command::Quit));
    let (_, toasts) = library_and_toasts(&window, |l| l["stuck"] == json!(["fake_kit"]));
    assert_eq!(toasts, ["Fake could not be stopped."]);
    // The next click is heard.
    window.send(&json!({"type": "start", "id": "fake_kit"})).unwrap();
    assert_eq!(link.read::<Command>(), Some(Command::Quit));
    let _ = older.kill();
    let _ = older.wait();
}

/// A program that does not stop, and then does not quit: one message each, however often one clicks. Late, it does stop:
/// that ends the first. Nothing but its end ends the second.
#[test]
fn a_program_that_does_not_end_is_stuck() {
    let _turn = turn();
    let program = ipc::Server::bind("fake_kit").unwrap();
    let toolbox = Toolbox::start("stuck");
    let (window, _) = toolbox.window();
    let link = add_played(&toolbox, &window, &program);
    program_status(&link, true);
    library(&window, RUNNING);
    let (stuck, free) = (|l: &Value| l["stuck"] == json!(["fake_kit"]), |l: &Value| l["stuck"] == json!([]));
    let text = "Fake could not be stopped.";

    window.send(&json!({"type": "stop", "id": "fake_kit"})).unwrap();
    window.send(&json!({"type": "stop", "id": "fake_kit"})).unwrap();
    assert_eq!([link.read::<Command>(), link.read::<Command>()], [Some(Command::Stop), Some(Command::Stop)]);
    let (_, toasts) = library_and_toasts(&window, stuck);
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!([toasts, toasts_so_far(&window, 1.25)].concat(), [text]);
    program_status(&link, false);
    library(&window, |l| free(l) && NOT_RUNNING(l));

    program_status(&link, true);
    library(&window, RUNNING);
    window.send(&json!({"type": "restart", "id": "fake_kit"})).unwrap();
    window.send(&json!({"type": "restart", "id": "fake_kit"})).unwrap();
    // The look was changed above.
    hello_of(&link);
    assert_eq!(link.read::<Command>(), Some(Command::Quit));
    let (_, toasts) = library_and_toasts(&window, stuck);
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!([toasts, toasts_so_far(&window, 1.5)].concat(), [text]);
    program_status(&link, false);
    let off = library(&window, NOT_RUNNING);
    assert!(stuck(&off), "a process that only serves its page says that too");
    drop(link);
    let gone = library(&window, free);
    assert_eq!((&gone["programs"][0]["run"]["crashed"], texts(&gone["recent"])), (&json!(false), vec![text]));
}

/// A list with the program that notes its starts, played by this test: it runs, and "Restart after a crash" is on.
fn add_played_with_restart(toolbox: &Toolbox, window: &Conn, program: &ipc::Server) -> Arc<Conn> {
    let link = add_played(toolbox, window, program);
    note_starts(toolbox);
    toolbox.write("Fake/program.json", &FAKE.replace("Fake.exe", "Fake.cmd"));
    window.send(&json!({"type": "add", "folder": toolbox.root.join("Fake")})).unwrap();
    library(window, |l| l["programs"][0]["manifest"]["exe"] == "Fake.cmd");
    program_hello(&link, std::process::id());
    program_status(&link, true);
    window.send(&json!({"type": "restart_after_crash", "id": "fake_kit", "on": true})).unwrap();
    library(window, |l| RUNNING(l) && l["settings"]["restart_after_crash"] == json!(["fake_kit"]));
    link
}

/// It hangs, Stop gets no answer, "End by force" fails – this test is no process that may be ended –, and the user ends it in
/// Task Manager. It was stopped: no crash, and "Restart after a crash" does not bring it back. What he is to do is kept.
#[test]
fn what_was_stopped_does_not_come_back() {
    let _turn = turn();
    let program = ipc::Server::bind("fake_kit").unwrap();
    let toolbox = Toolbox::start("stopped");
    let (window, _) = toolbox.window();
    let link = add_played_with_restart(&toolbox, &window, &program);
    window.send(&json!({"type": "stop", "id": "fake_kit"})).unwrap();
    assert_eq!(link.read::<Command>(), Some(Command::Stop));
    // It goes on saying that it runs: that is no new start.
    program_status(&link, true);
    let (_, toasts) = library_and_toasts(&window, |l| l["stuck"] == json!(["fake_kit"]));
    assert_eq!(toasts, ["Fake could not be stopped."]);
    window.send(&json!({"type": "force_end", "id": "fake_kit"})).unwrap();
    let advice = toast(&window);
    assert!(advice.starts_with("Fake could not be ended this way either."), "{advice}");
    let kept = library(&window, |l| l["recent"].as_array().unwrap().len() == 2);
    assert_eq!(texts(&kept["recent"]), [advice.as_str(), "Fake could not be stopped."]);

    drop(link);
    drop(program);
    let after = library(&window, NOT_RUNNING);
    assert_eq!(after["programs"][0]["run"]["crashed"], false);
    // Longer than the agent takes to decide about a crash.
    std::thread::sleep(Duration::from_secs(4));
    assert_eq!((starts(&toolbox), toasts_so_far(&window, 1.5)), (vec![], vec![]));
    let (_, last) = toolbox.window();
    assert_eq!((&last["crashes"], &last["recent"], &last["programs"][0]["run"]["crashed"]), (&json!({}), &kept["recent"], &json!(false)));
    assert!(toolbox.log().contains(&"fake_kit ended as asked".to_string()), "{:?}", toolbox.log());
}

/// Restart while Stop is still being waited for is no second click on the same button: the program ends and starts again,
/// and nothing is said about the Stop.
#[test]
fn restart_takes_over_from_stop() {
    let _turn = turn();
    let program = ipc::Server::bind("fake_kit").unwrap();
    let toolbox = Toolbox::start("takesover");
    let (window, _) = toolbox.window();
    let link = add_played_with_restart(&toolbox, &window, &program);
    window.send(&json!({"type": "stop", "id": "fake_kit"})).unwrap();
    assert_eq!(link.read::<Command>(), Some(Command::Stop));
    window.send(&json!({"type": "restart", "id": "fake_kit"})).unwrap();
    assert_eq!(link.read::<Command>(), Some(Command::Quit));
    drop(link);
    drop(program);
    let t = Instant::now();
    while starts(&toolbox).is_empty() {
        assert!(t.elapsed() < START, "it was not started again");
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!((starts(&toolbox), toasts_so_far(&window, 1.5)), (vec!["--by toolbox".to_string()], vec![]));
}

/// The other way round: Stop while the Quit of a Restart is being waited for. It ends and is not started.
#[test]
fn stop_takes_over_from_restart() {
    let _turn = turn();
    let program = ipc::Server::bind("fake_kit").unwrap();
    let toolbox = Toolbox::start("calledoff");
    let (window, _) = toolbox.window();
    let link = add_played_with_restart(&toolbox, &window, &program);
    window.send(&json!({"type": "restart", "id": "fake_kit"})).unwrap();
    assert_eq!(link.read::<Command>(), Some(Command::Quit));
    window.send(&json!({"type": "stop", "id": "fake_kit"})).unwrap();
    assert_eq!(link.read::<Command>(), Some(Command::Stop));
    drop(link);
    drop(program);
    library(&window, NOT_RUNNING);
    std::thread::sleep(Duration::from_secs(4));
    assert_eq!((starts(&toolbox), toasts_so_far(&window, 1.5)), (vec![], vec![]));
}

/// What says hello is not what holds the pipe: neither of the two is ended.
#[test]
fn a_mismatch_is_not_ended_by_force() {
    let _turn = turn();
    let program = ipc::Server::bind("fake_kit").unwrap();
    let toolbox = Toolbox::start("mismatch");
    let (window, _) = toolbox.window();
    // It even runs from the listed exe.
    let (_, named) = fake_exe(&toolbox, true);
    let mut named = named.unwrap();
    let link = add_played(&toolbox, &window, &program);
    program_hello(&link, named.id());
    program_status(&link, true);
    library(&window, RUNNING);
    // Not stuck yet: nothing happens at all.
    window.send(&json!({"type": "force_end", "id": "fake_kit"})).unwrap();
    window.send(&json!({"type": "restart", "id": "fake_kit"})).unwrap();
    assert_eq!(link.read::<Command>(), Some(Command::Quit));
    let (_, toasts) = library_and_toasts(&window, |l| l["stuck"] == json!(["fake_kit"]));
    assert_eq!(toasts, ["Fake could not be stopped."]);
    window.send(&json!({"type": "force_end", "id": "fake_kit"})).unwrap();
    assert!(toast(&window).starts_with("Fake could not be ended this way either."));
    assert!(named.try_wait().unwrap().is_none(), "the one that was named still runs");
    window.send(&json!({"type": "open", "id": "fake_kit"})).unwrap();
    assert_eq!(link.read::<Command>(), Some(Command::Show), "and so does the one with the pipe, this test");
    let _ = named.kill();
    let _ = named.wait();
}

/// No test of its own: the program of the next test. A copy of this exe runs it as `Fake.exe`: it holds the pipe, says that
/// it runs, and does nothing it is asked – but to `show` it ends like after a panic.
#[test]
#[ignore = "played by a copy of this exe, started by another test"]
fn a_program_that_hears_nothing() {
    let Ok(id) = std::env::var("AGENT_TEST_PLAYS") else { return };
    assert!(!ipc::sandbox().is_empty(), "never a real pipe");
    // Should the test that started it fail: not for ever.
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(60));
        std::process::exit(4);
    });
    let program = ipc::Server::bind(&id).unwrap();
    loop {
        let conn = program.accept().unwrap();
        std::thread::spawn(move || {
            hello_of(&conn);
            program_hello(&conn, std::process::id());
            program_status(&conn, true);
            while let Some(cmd) = conn.read::<Command>() {
                if cmd == Command::Show {
                    std::process::exit(101);
                }
            }
        });
    }
}

/// Starts it, puts it on the list and switches "Restart after a crash" on. Started by the agent, the copy knows neither the
/// arguments nor what to play, and ends at once.
fn add_a_program_that_hears_nothing(toolbox: &Toolbox, window: &Conn) -> Child {
    let exe = toolbox.root.join("Fake").join("Fake.exe");
    toolbox.write("Fake/program.json", FAKE);
    std::fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
    let child = Process::new(&exe).args(["--exact", "a_program_that_hears_nothing", "--ignored"]).env("AGENT_TEST_PLAYS", "fake_kit").stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().unwrap();
    let t = Instant::now();
    while !ipc::exists("fake_kit") {
        assert!(t.elapsed() < START, "the program never opened its pipe");
        std::thread::sleep(Duration::from_millis(20));
    }
    window.send(&json!({"type": "add", "folder": toolbox.root.join("Fake")})).unwrap();
    window.send(&json!({"type": "restart_after_crash", "id": "fake_kit", "on": true})).unwrap();
    library(window, |l| RUNNING(l) && l["settings"]["restart_after_crash"] == json!(["fake_kit"]));
    child
}

/// "End by force" for a program that does not react to Quit: its process ends, and that counts as wanted.
#[test]
fn a_program_is_ended_by_force() {
    let _turn = turn();
    let toolbox = Toolbox::start("force");
    let (window, _) = toolbox.window();
    let mut child = add_a_program_that_hears_nothing(&toolbox, &window);
    window.send(&json!({"type": "restart", "id": "fake_kit"})).unwrap();
    library(&window, |l| l["stuck"] == json!(["fake_kit"]));
    assert!(child.try_wait().unwrap().is_none());
    window.send(&json!({"type": "force_end", "id": "fake_kit"})).unwrap();
    let (ended, _) = library_and_toasts(&window, |l| l["stuck"] == json!([]) && l["recent"].as_array().unwrap().len() == 2);
    assert_eq!(texts(&ended["recent"]), ["Fake was ended by force.", "Fake could not be stopped."]);
    assert_eq!(child.wait().unwrap().code(), Some(1));
    // No restart, although the switch is on.
    std::thread::sleep(Duration::from_millis(3500));
    assert_eq!(toasts_so_far(&window, 1.5), [""; 0]);
    let (_, last) = toolbox.window();
    assert_eq!((&last["crashes"], &last["programs"][0]["run"]["crashed"], &last["recent"]), (&json!({}), &json!(false), &ended["recent"]));
}

/// A real process that panics: the log says so, and "Restart after a crash" starts it again – which this copy does not
/// survive, and that is said too.
#[test]
fn a_real_crash() {
    let _turn = turn();
    let toolbox = Toolbox::start("crash");
    let (window, _) = toolbox.window();
    let mut child = add_a_program_that_hears_nothing(&toolbox, &window);
    // Its crashes are to be notified, and the window lies in the taskbar.
    window.send(&json!({"type": "notify", "what": {"program": "fake_kit"}, "on": true})).unwrap();
    window.send(&json!({"type": "away", "on": true})).unwrap();
    library(&window, |l| l["settings"]["notify_programs"] == json!(["fake_kit"]));
    window.send(&json!({"type": "open", "id": "fake_kit"})).unwrap();
    assert_eq!(child.wait().unwrap().code(), Some(101));
    let since = Instant::now();
    assert_eq!(toast(&window), "Fake crashed and was started again (1 of 3).");
    assert!(since.elapsed() > Duration::from_millis(1700), "decided after {:?}", since.elapsed());
    assert_eq!(toast(&window), "Fake could not be started: it ended again at once (code 101). Its log may say more.");
    let after = library(&window, |l| l["recent"].as_array().unwrap().len() == 2);
    assert!(after["crashes"]["fake_kit"]["time"].is_u64() && after["programs"][0]["run"]["crashed"] == true, "{after}");
    assert!(toolbox.log().contains(&"fake_kit ended without saying bye (panic)".to_string()), "{:?}", toolbox.log());
    // Nobody asked to be told about answers: only the crash comes up.
    let notified: Vec<String> = toolbox.log().into_iter().filter(|l| l.starts_with("notification: ")).collect();
    assert_eq!(notified, ["notification: Windows Toolbox: Fake crashed and was started again (1 of 3)."]);
}

/// The life of the agent in its log: one line for the start and one for the end, with the reason.
#[test]
fn the_log_tells_the_agent_s_life() {
    let _turn = turn();
    let mut toolbox = Toolbox::start("life");
    let first = toolbox.child.lock().unwrap().id();
    // Not as a window: none opens after the restart.
    ipc::connect_wait(ipc::TOOLBOX, START).unwrap().send(&json!({"type": "restart_toolbox"})).unwrap();
    toolbox.wait_exit();
    let (window, library) = toolbox.window();
    let second = library["pid"].as_u64().unwrap();
    assert_ne!(second, first as u64);
    window.send(&json!({"type": "quit"})).unwrap();
    until(&window, |told| (told["type"] == "bye").then_some(()));
    assert!(kit::process::wait_exit(second as u32, Duration::from_secs(5)));
    // Without the kit's commit, which changes with every commit.
    let without_kit = |line: String| match line.split_once(", kit ") {
        Some((before, rest)) => format!("{before}, {}", rest.split_once(", ").unwrap().1),
        None => line,
    };
    let life: Vec<String> = toolbox.log().into_iter().filter(|l| l.starts_with("start ") || l.starts_with("end: ")).map(without_kit).collect();
    let start = |pid: u64, how: &str| format!("start v{}, pid {pid} ({how})", env!("CARGO_PKG_VERSION"));
    assert_eq!(life, [start(first as u64, "by hand"), "end: restart".into(), start(second, "new version or restart"), "end: asked to quit".into()]);
}

/// "Start with Windows" for a background kit program: switched on and off from the window, an entry of another copy
/// left alone, and taken away with the program when it leaves the list. In the sandbox the entries lie where
/// Windows does not look.
#[test]
fn start_with_windows() {
    use kit::autostart::{self, State as Autostart};
    let _turn = turn();
    const ID: &str = "fake_autostart";
    let mut toolbox = Toolbox::start("autostart");
    toolbox.write("Plus/program.json", r#"{"id":"fake_autostart","name":"Plus","exe":"Plus.exe","protocol":1,"background":true}"#);
    toolbox.write("Plus/Plus.exe", "");
    toolbox.write("Game/program.json", r#"{"id":"fake_game","name":"Game","exe":"Game.exe"}"#);
    let exe = toolbox.root.join("Plus").join("Plus.exe");
    let (window, _) = toolbox.window();
    window.send(&json!({"type": "add", "folder": toolbox.root.join("Plus")})).unwrap();
    window.send(&json!({"type": "add", "folder": toolbox.root.join("Game")})).unwrap();
    let listed = library(&window, |l| l["programs"].as_array().is_some_and(|p| p.len() == 2));
    assert_eq!(listed["programs"][0]["autostart"], json!({"state": "off", "target": null}));
    assert_eq!(listed["programs"][1]["autostart"], json!(null), "a plain exe has no switch");

    window.send(&json!({"type": "autostart", "id": ID, "on": true})).unwrap();
    library(&window, |l| l["programs"][0]["autostart"]["state"] == "on");
    assert_eq!(autostart::read(ID), autostart::Entry { state: Autostart::On, target: Some(exe.clone()) });
    window.send(&json!({"type": "autostart", "id": ID, "on": false})).unwrap();
    library(&window, |l| l["programs"][0]["autostart"]["state"] == "off");

    // Another copy holds the entry (set behind the agent's back – it looks once a second while a window is open):
    // switching off here leaves it, switching on takes it over.
    let other = std::env::current_exe().unwrap();
    autostart::set(ID, Some(&other)).unwrap();
    library(&window, |l| l["programs"][0]["autostart"]["state"] == "on");
    window.send(&json!({"type": "autostart", "id": ID, "on": false})).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(autostart::read(ID).target, Some(other.clone()), "not this copy's entry");
    window.send(&json!({"type": "autostart", "id": ID, "on": true})).unwrap();
    library(&window, |l| l["programs"][0]["autostart"]["target"] == json!(exe));

    // Off the list: the entry goes too.
    window.send(&json!({"type": "remove", "stored": r"..\Plus"})).unwrap();
    library(&window, |l| l["programs"].as_array().is_some_and(|p| p.len() == 1));
    assert_eq!(autostart::state(ID), Autostart::Off);

    window.send(&json!({"type": "quit"})).unwrap();
    toolbox.wait_exit();
}

/// A second start while an agent runs only asks it to open the window – it must end at once and never become a
/// second agent. (With `--background` it does not even ask, so no window appears in this test.)
#[test]
fn a_second_start_ends_at_once() {
    let _turn = turn();
    let mut toolbox = Toolbox::start("second");
    let (window, _) = toolbox.window();
    let second = Process::new(env!("CARGO_BIN_EXE_toolbox")).arg("--background").env(kit::app::data_dir_variable(ipc::TOOLBOX), toolbox.root.join("Other").join("data")).status().unwrap();
    assert!(second.success());
    assert!(!toolbox.root.join("Other").exists(), "the second start must not write settings of its own");
    window.send(&json!({"type": "quit"})).unwrap();
    toolbox.wait_exit();
}

/// A second start by a double-click, with a data folder of its own. The agent then has a window to show already – this test –,
/// so none opens. What stood in the log of the second one when the window was asked to come to the front.
fn double_click(exe: &Path, data: &Path, window: &Conn) -> String {
    let mut second = Process::new(exe).env(kit::app::data_dir_variable(ipc::TOOLBOX), data).spawn().unwrap();
    let show = until(window, |told| (told["type"] == "show").then(|| told.clone()));
    let log = std::fs::read_to_string(data.join("log.txt")).unwrap_or_default();
    assert_eq!(show["id"], json!(null));
    assert!(second.wait().unwrap().success());
    log
}

/// A second copy of the Toolbox, in another folder, says so before it shows the window of the one that runs. A message box
/// goes to the log here.
#[test]
fn a_second_copy_says_so() {
    let _turn = turn();
    let mut toolbox = Toolbox::start("copy");
    let (window, first) = toolbox.window();
    let running = Path::new(env!("CARGO_BIN_EXE_toolbox"));
    let copy = toolbox.root.join("Copy").join("Toolbox.exe");
    std::fs::create_dir_all(copy.parent().unwrap()).unwrap();
    std::fs::copy(running, &copy).unwrap();

    // From the same folder: only the window.
    let data = toolbox.root.join("Same").join("data");
    assert_eq!(double_click(running, &data, &window), "");
    assert!(!data.exists(), "it writes nothing of its own");

    // From another one: first the message – in its own language –, then the window.
    let data = copy.parent().unwrap().join("data");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("settings.json"), r#"{"language": "en"}"#).unwrap();
    let log = double_click(&copy, &data, &window);
    assert_eq!(log.matches("message box: Windows Toolbox: A Toolbox from another folder is running already:").count(), 1, "{log}");
    let own = format!("{} (version {})", copy.parent().unwrap().display(), env!("CARGO_PKG_VERSION"));
    let other = running.parent().unwrap().components().collect::<PathBuf>();
    assert!(log.contains(&own), "{own} in {log}");
    assert!(log.to_lowercase().contains(&other.display().to_string().to_lowercase()), "{other:?} in {log}");
    assert!(log.find(&own) > log.to_lowercase().find(&other.display().to_string().to_lowercase()), "the running one first: {log}");
    assert_eq!(std::fs::read_to_string(data.join("settings.json")).unwrap(), r#"{"language": "en"}"#);

    // Started with Windows, it says and shows nothing.
    let data = toolbox.root.join("Quiet").join("data");
    for argument in ["--background", kit::autostart::ARGUMENT] {
        let status = Process::new(&copy).arg(argument).env(kit::app::data_dir_variable(ipc::TOOLBOX), &data).status().unwrap();
        assert!(status.success() && !data.exists());
    }
    window.send(&json!({"type": "look", "language": "en", "theme": "light", "zoom": 1.0})).unwrap();
    until(&window, |told| {
        assert_ne!(told["type"], "show");
        (told["type"] == "library" && told["settings"]["theme"] == "light").then_some(())
    });
    assert_eq!(library_pid(&toolbox), first["pid"], "still the same agent");
    window.send(&json!({"type": "quit"})).unwrap();
    toolbox.wait_exit();
}

fn library_pid(toolbox: &Toolbox) -> Value {
    toolbox.window().1["pid"].clone()
}

/// The welcome: only with a new `settings.json`, over a restart, and gone for good after "Got it".
#[test]
fn the_welcome_comes_once() {
    let _turn = turn();
    let mut toolbox = Toolbox::start_with("welcome", |root| std::fs::remove_file(root.join("Toolbox/data/settings.json")).unwrap());
    let (window, first) = toolbox.window();
    assert_eq!((&first["welcome"], &toolbox.settings()["_welcome"]), (&json!(true), &json!(true)));
    drop(window);
    toolbox.again();
    let (window, first) = toolbox.window();
    assert_eq!(first["welcome"], true, "closing the window is not \"Got it\"");
    // Another change of the settings keeps it.
    window.send(&json!({"type": "look", "language": "en", "theme": "light", "zoom": 1.0})).unwrap();
    assert_eq!(library(&window, |l| l["settings"]["theme"] == "light")["welcome"], true);

    window.send(&json!({"type": "welcomed"})).unwrap();
    library(&window, |l| l["welcome"] == false);
    assert_eq!(toolbox.settings()["_welcome"], false);
    drop(window);
    toolbox.again();
    let (window, first) = toolbox.window();
    assert_eq!((&first["welcome"], &first["settings"]["theme"]), (&json!(false), &json!("light")));
    window.send(&json!({"type": "quit"})).unwrap();
    toolbox.wait_exit();
}

/// Whoever has settings never sees the welcome, and his file gets no key for it. The advice about the place is there all the
/// same (the window shows it only in the welcome): the folder of this test is a OneDrive for this agent.
#[test]
fn no_welcome_with_settings() {
    let _turn = turn();
    let mut toolbox = Toolbox::start_with("no-welcome", |root| std::fs::write(root.join("onedrive.txt"), root.display().to_string()).unwrap());
    let (window, first) = toolbox.window();
    assert_eq!(first["welcome"], false);
    if first["awkward_place"] == false {
        library(&window, |l| l["awkward_place"] == true);
    }
    window.send(&json!({"type": "welcomed"})).unwrap();
    window.send(&json!({"type": "look", "language": "en", "theme": "light", "zoom": 1.0})).unwrap();
    library(&window, |l| l["settings"]["theme"] == "light" && l["welcome"] == false);
    assert_eq!(toolbox.settings().get("_welcome"), None);
    window.send(&json!({"type": "quit"})).unwrap();
    toolbox.wait_exit();
}

/// "Download again" as far as it goes without GitHub: a program that names no place to load it from.
#[test]
fn download_again_without_a_source() {
    let _turn = turn();
    let mut toolbox = Toolbox::start("fetch");
    toolbox.write("Fake/program.json", FAKE);
    let (window, _) = toolbox.window();
    window.send(&json!({"type": "add", "folder": toolbox.root.join("Fake")})).unwrap();
    library(&window, |l| l["programs"][0]["manifest"]["id"] == "fake_kit");
    window.send(&json!({"type": "fetch", "id": "toolbox"})).unwrap();
    window.send(&json!({"type": "fetch", "id": "fake_kit"})).unwrap();
    assert_eq!(toast(&window), "Fake could not be got: the program names no repository or no key for updates");
    // The end of the last step came before the message, and nothing else need come by itself: a change of the look brings the
    // library once more.
    window.send(&json!({"type": "look", "language": "en", "theme": "dark", "zoom": 1.5})).unwrap();
    assert_eq!(library(&window, |l| l["settings"]["zoom"] == json!(1.5))["updating"], json!({}));
    window.send(&json!({"type": "quit"})).unwrap();
    toolbox.wait_exit();
}

/// What the Toolbox itself puts into Windows (DESIGN.md 8, 9): its own "Start with Windows" and the Start menu
/// shortcut, switched on and off from the settings; Clean up lists only what belongs to no program any more, and a
/// moved program's entry is pointed at its new place instead. In the sandbox the Run key lies where Windows does
/// not look and the shortcut lies in the test's folder.
#[test]
fn the_toolbox_in_windows() {
    use kit::autostart::{self, State as Autostart};
    let _turn = turn();
    let mut toolbox = Toolbox::start("windows");
    let exe = PathBuf::from(env!("CARGO_BIN_EXE_toolbox"));
    let shortcut = toolbox.root.join("Toolbox").join("data").join(format!("start-menu{}", ipc::sandbox())).join("Windows Toolbox.lnk");
    // A program on the list whose folder was moved (its entry names the old place), and one that was deleted.
    toolbox.write("Moved/program.json", r#"{"id":"fake_moved","name":"Moved","exe":"Moved.exe","protocol":1,"background":true}"#);
    toolbox.write("Moved/Moved.exe", "");
    autostart::set("fake_moved", Some(Path::new(r"C:\Old Place\Moved.exe"))).unwrap();
    autostart::set("fake_deleted", Some(Path::new(r"C:\Deleted\Gone.exe"))).unwrap();

    let (window, first) = toolbox.window();
    assert_eq!(first["own"]["autostart"], json!({"state": "off", "target": null}));
    window.send(&json!({"type": "own_autostart", "on": true})).unwrap();
    library(&window, |l| l["own"]["autostart"]["state"] == "on");
    // The Toolbox's exe by its name (`Toolbox.exe`) – the same file as cargo's `toolbox.exe`.
    assert_eq!(autostart::state("toolbox"), Autostart::On);
    assert!(same_file(&autostart::read("toolbox").target.unwrap(), &exe));
    window.send(&json!({"type": "start_menu", "on": true})).unwrap();
    let listed = library(&window, |l| !l["own"]["shortcut"].is_null());
    assert!(shortcut.is_file(), "the shortcut lies in the sandbox's folder");
    assert!(same_file(Path::new(listed["own"]["shortcut"].as_str().unwrap()), &exe));

    // Clean up: the deleted program's entry – not the Toolbox's, and not the moved one's, which is repaired.
    window.send(&json!({"type": "add", "folder": toolbox.root.join("Moved")})).unwrap();
    library(&window, |l| l["programs"].as_array().is_some_and(|p| p.len() == 1));
    window.send(&json!({"type": "traces", "everything": false})).unwrap();
    let found = until(&window, |told| (told["type"] == "traces").then(|| told.clone()));
    assert_eq!(found["traces"], json!([{"kind": "autostart", "id": "fake_deleted", "target": r"C:\Deleted\Gone.exe"}]));
    assert_eq!(autostart::read("fake_moved").target, Some(toolbox.root.join("Moved").join("Moved.exe")), "pointed at the new place");
    window.send(&json!({"type": "clean_up", "traces": found["traces"]})).unwrap();
    let text = until(&window, |told| (told["type"] == "toast").then(|| told["text"].clone()));
    assert_eq!(text, "Removed: 1.");
    assert_eq!(autostart::state("fake_deleted"), Autostart::Off);
    assert_eq!(autostart::state("toolbox"), Autostart::On, "Clean up leaves what belongs to a program");

    // Uninstall all lists everything; then both switches off again from the settings.
    window.send(&json!({"type": "traces", "everything": true})).unwrap();
    let all = until(&window, |told| (told["type"] == "traces").then(|| told["traces"].clone()));
    let kinds: Vec<String> = all.as_array().unwrap().iter().map(|t| format!("{}:{}", t["kind"].as_str().unwrap(), t["id"].as_str().unwrap_or("lnk"))).collect();
    assert!(kinds.contains(&"autostart:toolbox".into()) && kinds.contains(&"autostart:fake_moved".into()) && kinds.contains(&"shortcut:lnk".into()), "{kinds:?}");
    window.send(&json!({"type": "own_autostart", "on": false})).unwrap();
    library(&window, |l| l["own"]["autostart"]["state"] == "off");
    window.send(&json!({"type": "start_menu", "on": false})).unwrap();
    library(&window, |l| l["own"]["shortcut"].is_null());
    assert!(!shortcut.exists());

    // Uninstall all: every entry out of Windows, and the agent ends (in the sandbox it opens no folder).
    window.send(&json!({"type": "uninstall"})).unwrap();
    until(&window, |told| (told["type"] == "bye").then_some(()));
    toolbox.wait_exit();
    assert!(autostart::all().is_empty(), "nothing of ours is left: {:?}", autostart::all());
    // Then it says which folders can be deleted now (in the sandbox the message box goes to the log).
    let log = std::fs::read_to_string(toolbox.root.join("Toolbox").join("data").join("log.txt")).unwrap();
    let folder = toolbox.root.join("Toolbox").display().to_string();
    let said = log.split("simply delete these folders:").nth(1).unwrap_or_else(|| panic!("no farewell in the log: {log}"));
    assert!(said.lines().nth(1).is_some_and(|l| l == format!("• {folder}")), "{said}");
}

/// Export and import all settings (DESIGN.md 8): one zip with the Toolbox's settings and each program's; the import
/// is shown first, then the files are put back – and a program that is not on the list is left out.
#[test]
fn settings_export_and_import() {
    let _turn = turn();
    let mut toolbox = Toolbox::start("backup");
    toolbox.write("Game/program.json", r#"{"id":"fake_game","name":"Game","exe":"Game.exe"}"#);
    toolbox.write("Game/data/settings.json", r#"{"Pos": "Left"}"#);
    let (window, _) = toolbox.window();
    window.send(&json!({"type": "add", "folder": toolbox.root.join("Game")})).unwrap();
    library(&window, |l| l["programs"].as_array().is_some_and(|p| p.len() == 1));
    window.send(&json!({"type": "look", "language": "en", "theme": "light", "zoom": 1.5})).unwrap();
    library(&window, |l| l["settings"]["theme"] == "light");

    // More than the settings: a program's other files in data\ go along (a log does not).
    toolbox.write("Game/data/backup/list.txt", "before");
    toolbox.write("Game/data/log.txt", "log");
    let zip = toolbox.root.join("Backup.zip");
    window.send(&json!({"type": "export", "file": zip})).unwrap();
    let text = until(&window, |told| (told["type"] == "toast").then(|| told["text"].as_str().unwrap_or_default().to_string()));
    assert!(text.starts_with("Settings saved:") && text.ends_with("(the Toolbox + 1 programs)"), "{text}");

    // Everything changed afterwards …
    toolbox.write("Game/data/settings.json", r#"{"Pos": "Right"}"#);
    window.send(&json!({"type": "look", "language": "en", "theme": "dark", "zoom": 1.0})).unwrap();
    library(&window, |l| l["settings"]["theme"] == "dark");
    toolbox.write("Game/data/backup/list.txt", "after");

    // … the plan first: nothing is changed by it.
    window.send(&json!({"type": "import_check", "file": zip})).unwrap();
    let plan = until(&window, |told| (told["type"] == "plan").then(|| told.clone()));
    assert_eq!(plan["Ok"]["toolbox"], true, "{plan}");
    assert_eq!(plan["Ok"]["programs"], json!(["Game"]));
    assert_eq!(toolbox.settings()["theme"], "dark");
    // … then the import puts it back.
    window.send(&json!({"type": "import", "file": zip})).unwrap();
    until(&window, |told| (told["type"] == "imported").then_some(()));
    let saved = toolbox.settings();
    assert_eq!((&saved["theme"], &saved["zoom"]), (&json!("light"), &json!(1.5)));
    assert_eq!(read_json(&toolbox.root.join("Game/data/settings.json"))["Pos"], "Left");
    assert_eq!(std::fs::read_to_string(toolbox.root.join("Game/data/backup/list.txt")).unwrap(), "before");

    // Not ours: said so, nothing changed.
    std::fs::write(toolbox.root.join("Other.zip"), b"not a zip").unwrap();
    window.send(&json!({"type": "import_check", "file": toolbox.root.join("Other.zip")})).unwrap();
    let plan = until(&window, |told| (told["type"] == "plan").then(|| told.clone()));
    assert!(plan["Err"].is_string(), "{plan}");

    // Off the list, the program is left out of an import.
    window.send(&json!({"type": "remove", "stored": r"..\Game"})).unwrap();
    library(&window, |l| l["programs"] == json!([]));
    std::fs::write(toolbox.root.join("Toolbox/data/settings.json"), r#"{"language": "en"}"#).unwrap();
    window.send(&json!({"type": "import_check", "file": zip})).unwrap();
    let plan = until(&window, |told| (told["type"] == "plan").then(|| told.clone()));
    // The Toolbox's list in the file names the program's folder, which exists: it comes back with the import.
    assert_eq!(plan["Ok"]["programs"], json!(["Game"]), "{plan}");

    window.send(&json!({"type": "quit"})).unwrap();
    toolbox.wait_exit();
}
