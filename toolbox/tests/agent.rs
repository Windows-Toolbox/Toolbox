//! The agent, tested without a window and without a tray icon (DESIGN.md 13): start it in the background, talk
//! to its pipe the way the window does, look at what it answers and at the files it writes. Everything runs in a
//! sandbox – its own pipe and job names, its own data folder – so a Toolbox that is really in use is never touched.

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
        let agent = Process::new(env!("CARGO_BIN_EXE_toolbox")).arg("--background").env(kit::app::data_dir_variable(ipc::TOOLBOX), &data).spawn().unwrap();
        let toolbox = Toolbox { child: Arc::new(Mutex::new(agent)), root, done: Arc::default() };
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
        let _ = std::fs::remove_dir_all(&self.root);
        forget_entries();
    }
}

fn read_json(file: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap()
}

/// Reads what the agent tells until `pick` finds what it waits for.
fn until<T>(conn: &Conn, mut pick: impl FnMut(&Value) -> Option<T>) -> T {
    let t = Instant::now();
    loop {
        let told: Value = conn.read().expect("the agent closed the pipe");
        if let Some(found) = pick(&told) {
            return found;
        }
        assert!(t.elapsed() < Duration::from_secs(15), "waited too long; last: {told}");
    }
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
    // Stop does nothing for one.
    window.send(&json!({"type": "stop", "id": "plain"})).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    assert!(child.try_wait().unwrap().is_none(), "nobody has ended it");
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

    // The pipe closes without `bye`: crashed.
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
    drop(toolbox);

    // The next agent finds it running an older build.
    let toolbox = Toolbox::start("restartbuild2");
    let _ = fake_exe(&toolbox, false);
    toolbox.write("Fake/program.json", FAKE);
    let (window, _) = toolbox.window();
    window.send(&json!({"type": "add", "folder": toolbox.root.join("Fake")})).unwrap();
    let link = program.accept().unwrap();
    hello_of(&link);
    program_hello(&link, std::process::id());
    program_status(&link, true);
    assert_eq!(link.read::<Command>(), Some(Command::Quit), "an older build that runs is started again");
    link.send(&State::Bye).unwrap();
    drop(link);
    drop(program);
    let text = until(&window, |told| (told["type"] == "toast").then(|| told["text"].as_str().unwrap_or_default().to_string()));
    assert_eq!(text, "Fake: new version loaded");
    let _ = current.kill();
    let _ = current.wait();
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
