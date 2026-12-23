//! The conversation, tested without a window (DESIGN.md 13): start the demo, talk to its pipe, look at the saved
//! file. Everything runs in a sandbox – its own pipe names and its own data folder – so a demo or a Toolbox that
//! is really in use is never touched.

use std::path::{Path, PathBuf};
use std::process::{Child, Command as Process};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use kit::ipc::{self, Conn};
use kit::page::Block;
use kit::proto::{AgentCommand, Command, State, ToolboxHello, Want};

const ID: &str = "kit_demo";

/// How long a started program may take until its pipe is there. Windows holds some starts for a good five seconds
/// before the first line of ours runs (about 2 in 100 on the PC of 2026-12-22, any exe): five seconds were too few.
const START: Duration = Duration::from_secs(20);

/// One program id, one pipe: the tests of this file take turns.
fn turn() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    static SANDBOX: OnceLock<()> = OnceLock::new();
    SANDBOX.get_or_init(|| unsafe { std::env::set_var("TOOLBOX_SANDBOX", format!("chain{}", std::process::id())) });
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

struct Demo {
    child: Child,
    data: PathBuf,
}

impl Demo {
    /// `workers`: a double-click (true) or the Toolbox asking for the page of a stopped program (false).
    fn start(name: &str, workers: bool) -> Demo {
        let data = std::env::temp_dir().join(format!("kit-demo-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        Demo::start_in(data, workers)
    }

    fn start_in(data: PathBuf, workers: bool) -> Demo {
        Demo { child: Demo::spawn(&data, workers), data }
    }

    /// One that takes its time where this variable says so, in milliseconds (`slow` in the demo).
    fn start_slow(name: &str, workers: bool, variable: &str, ms: u64) -> Demo {
        let data = std::env::temp_dir().join(format!("kit-demo-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        Demo { child: Demo::spawn_with(&data, workers, &[(variable, ms.to_string())]), data }
    }

    fn spawn(data: &Path, workers: bool) -> Child {
        Demo::spawn_with(data, workers, &[])
    }

    fn spawn_with(data: &Path, workers: bool, variables: &[(&str, String)]) -> Child {
        assert!(!ipc::exists(ID), "a demo of an earlier test is still running");
        let mut cmd = Process::new(env!("CARGO_BIN_EXE_kit-demo"));
        cmd.env(kit::app::data_dir_variable(ID), data);
        cmd.envs(variables.iter().map(|(name, value)| (name, value)));
        if !workers {
            cmd.arg(kit::app::WORKERS_OFF);
        }
        cmd.spawn().unwrap()
    }

    fn connect(&self, language: &str, want: &[Want]) -> Arc<Conn> {
        let c = ipc::connect_wait(ID, START).expect("the demo's pipe never appeared");
        c.send(&Command::Hello(ToolboxHello { language: language.into(), want: want.to_vec(), ..Default::default() })).unwrap();
        let State::Hello { id, pid, protocol, .. } = next(&c) else { panic!("the first answer must be hello") };
        assert_eq!((id.as_str(), pid, protocol), (ID, self.child.id(), 1));
        c
    }

    /// Waits until its worker is at work. That the program runs is said as soon as its pipe is there, and on a busy PC the
    /// worker's thread may start later than that: with nothing begun, Quit has nothing to wait for.
    fn works(&self) {
        let page = self.connect("en", &[Want::Page]);
        until(&page, |s| matches!(s, State::Page(p) if find(&p.blocks, &|b| matches!(b, Block::Status { .. })).is_some()).then_some(()));
    }

    /// A double-click on the running demo.
    fn start_again(&self) {
        let second = Process::new(env!("CARGO_BIN_EXE_kit-demo")).env(kit::app::data_dir_variable(ID), &self.data).status().unwrap();
        assert!(second.success());
    }

    fn settings(&self) -> serde_json::Value {
        serde_json::from_str(&std::fs::read_to_string(self.data.join("settings.json")).unwrap()).unwrap()
    }

    /// The lines of its log, without date and time.
    fn log(&self) -> Vec<String> {
        let log = std::fs::read_to_string(self.data.join("log.txt")).unwrap_or_default();
        log.lines().map(|line| line.get(20..).unwrap_or(line).to_string()).collect()
    }

    /// The first and the last line of its life in the log, in the order they stand there.
    fn life(&self) -> Vec<String> {
        self.log().into_iter().filter(|line| line.starts_with("start ") || line.starts_with("end: ")).map(without_kit).collect()
    }

    fn start_line(&self, how: &str) -> String {
        format!("start v{}, pid {} ({how})", env!("CARGO_PKG_VERSION"), self.child.id())
    }

    /// How often its `shutdown` was called.
    fn shutdowns(&self) -> usize {
        std::fs::read_to_string(self.data.join("shutdown.txt")).unwrap_or_default().lines().count()
    }

    fn wait_exit(&mut self, within: Duration) {
        let t = Instant::now();
        while self.child.try_wait().unwrap().is_none() {
            assert!(t.elapsed() < within, "the demo did not end");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(self.child.try_wait().unwrap().unwrap().success());
    }
}

impl Drop for Demo {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.data);
    }
}

/// "start v0.1.0, kit 3a12c13, pid …": which commit that is changes with every commit.
fn without_kit(line: String) -> String {
    let Some((before, rest)) = line.split_once(", kit ") else { return line };
    let (commit, after) = rest.split_once(", ").expect("more follows");
    assert!(commit.trim_end_matches('+').chars().all(|c| c.is_ascii_hexdigit()), "{line}");
    format!("{before}, {after}")
}

/// A Toolbox that only listens. It has to be there before a second start of the demo: with none, the demo would open
/// its settings in a real window. Its pipe is free again when this is dropped – also after a failed test.
struct PretendToolbox {
    told: Receiver<AgentCommand>,
    over: Arc<AtomicBool>,
    listens: Option<JoinHandle<()>>,
}

impl PretendToolbox {
    fn new() -> PretendToolbox {
        let server = ipc::Server::bind(ipc::TOOLBOX).unwrap();
        let (tx, told) = channel();
        let over = Arc::new(AtomicBool::new(false));
        let listens = std::thread::spawn({
            let over = over.clone();
            move || {
                while let Ok(conn) = server.accept() {
                    if over.load(Ordering::SeqCst) {
                        break;
                    }
                    // Read elsewhere: whoever connects next is waited for at once.
                    let tx = tx.clone();
                    std::thread::spawn(move || {
                        while let Some(command) = conn.read() {
                            let _ = tx.send(command);
                        }
                    });
                }
            }
        });
        PretendToolbox { told, over, listens: Some(listens) }
    }

    /// Waits until the demo asks for its page. `started` comes on a connection of its own, before or after.
    fn wait_for_show(&self) {
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            match self.told.recv_timeout(until.saturating_duration_since(Instant::now())).expect("no `show` came") {
                AgentCommand::Show { id } => return assert_eq!(id.as_deref(), Some(ID)),
                AgentCommand::Started { id } => assert_eq!(id, ID),
                other => panic!("unexpected: {other:?}"),
            }
        }
    }
}

impl Drop for PretendToolbox {
    fn drop(&mut self) {
        self.over.store(true, Ordering::SeqCst);
        // Wakes the waiting `accept`.
        let _ = ipc::connect(ipc::TOOLBOX);
        let _ = self.listens.take().map(JoinHandle::join);
    }
}

/// The demos this test and its demo have started and that still run, as process ids. A settings window would be a
/// child of the demo.
fn running_demos(demo: &Demo) -> Vec<u32> {
    let (test, demo) = (std::process::id(), demo.child.id());
    let list = format!("Get-CimInstance Win32_Process -Filter \"Name='kit-demo.exe' and (ParentProcessId={test} or ParentProcessId={demo})\" | ForEach-Object ProcessId");
    let out = Process::new("powershell").args(["-NoProfile", "-NonInteractive", "-Command", &list]).output().unwrap();
    String::from_utf8_lossy(&out.stdout).split_whitespace().map(|pid| pid.parse().unwrap()).collect()
}

fn next(c: &Conn) -> State {
    c.read().expect("the pipe closed")
}

/// Reads states until `pick` finds what it waits for.
fn until<T>(c: &Conn, mut pick: impl FnMut(&State) -> Option<T>) -> T {
    let t = Instant::now();
    loop {
        if let Some(found) = pick(&next(c)) {
            return found;
        }
        assert!(t.elapsed() < Duration::from_secs(10), "waited too long");
    }
}

fn find<'a>(blocks: &'a [Block], pick: &dyn Fn(&Block) -> bool) -> Option<&'a Block> {
    blocks.iter().find_map(|b| match b {
        b if pick(b) => Some(b),
        Block::Section { blocks, .. } => find(blocks, pick),
        _ => None,
    })
}

fn slider(state: &State) -> Option<f64> {
    let State::Page(p) = state else { return None };
    match find(&p.blocks, &|b| matches!(b, Block::Slider { .. })) {
        Some(Block::Slider { value, .. }) => Some(*value),
        _ => None,
    }
}

fn switch_label(state: &State) -> Option<String> {
    let State::Page(p) = state else { return None };
    match find(&p.blocks, &|b| matches!(b, Block::Switch { .. })) {
        Some(Block::Switch { label, .. }) => Some(label.clone()),
        _ => None,
    }
}

/// The page of a stopped program: `set` comes back at once, a drag writes the file once, a wrong value is
/// refused, a second start hands `start` over and shows the settings, `quit` ends cleanly.
#[test]
fn the_page_of_a_stopped_program() {
    let _turn = turn();
    let mut demo = Demo::start("page", false);
    let c = demo.connect("en", &[Want::Status, Want::Page]);
    let State::Status(st) = next(&c) else { panic!("status comes first") };
    assert!(!st.running, "the workers must be off");
    assert_eq!(slider(&next(&c)), Some(1.0), "then the page, with the default");

    // A drag: ten steps. Each one is pushed back at once; the file is written once, after the drag.
    for i in 1..=10 {
        c.send(&Command::Set { key: "rate".into(), value: (0.5 * i as f64).into() }).unwrap();
    }
    until(&c, |s| (slider(s) == Some(5.0)).then_some(()));
    assert!(!demo.data.join("settings.json").exists(), "written during the drag");
    std::thread::sleep(Duration::from_millis(1300));
    assert_eq!(demo.settings()["rate"], 5.0);

    // A refused set comes back as a toast plus the unchanged page.
    c.send(&Command::Set { key: "rate".into(), value: "fast".into() }).unwrap();
    assert!(matches!(next(&c), State::Toast { error: true, .. }));
    assert_eq!(slider(&next(&c)), Some(5.0));
    c.send(&Command::Set { key: "no_such_setting".into(), value: 1.into() }).unwrap();
    assert!(matches!(next(&c), State::Toast { error: true, .. }));
    assert_eq!(slider(&next(&c)), Some(5.0));

    // An action: its result as a toast.
    c.send(&Command::Action { name: "reset".into(), confirmed: false }).unwrap();
    assert_eq!(until(&c, |s| if let State::Toast { text, error: false } = s { Some(text.clone()) } else { None }), "Counter reset");

    // A second start = the single-instance lock: it sends `start` and `show` to the running one and ends.
    let toolbox = PretendToolbox::new();
    demo.start_again();
    until(&c, |s| matches!(s, State::Status(st) if st.running).then_some(()));
    // Now it measures: the status text changes by itself.
    until(&c, |s| matches!(s, State::Status(st) if st.text.starts_with("Value")).then_some(()));
    // The demo has no window of its own: it asks the Toolbox for its page – and opens none itself. (An answer to
    // something sent later means that `show` is through.)
    toolbox.wait_for_show();
    c.send(&Command::Set { key: "rate".into(), value: 4.5.into() }).unwrap();
    until(&c, |s| (slider(s) == Some(4.5)).then_some(()));
    assert_eq!(running_demos(&demo), [demo.child.id()], "a settings window was opened");
    drop(toolbox);

    c.send(&Command::Quit).unwrap();
    until(&c, |s| matches!(s, State::Bye).then_some(()));
    assert_eq!(c.read_line(), None, "after bye the pipe closes");
    demo.wait_exit(Duration::from_secs(3));
    // Quit with the workers on waited for the worker to end its work (it saves there).
    assert!(demo.data.join("work_ended.txt").exists(), "Quit cut the worker off");
}

/// Language and look arrive with `hello`: the page comes in that language, a later `hello` switches it for every
/// connection, and the program remembers it.
#[test]
fn language_and_look() {
    let _turn = turn();
    let mut demo = Demo::start("language", false);
    let c = demo.connect("de", &[Want::Page]);
    assert_eq!(switch_label(&next(&c)).as_deref(), Some("Ab 60 warnen"));
    // A second viewer in English: both get the English page.
    let c2 = demo.connect("en", &[Want::Page]);
    assert_eq!(switch_label(&next(&c2)).as_deref(), Some("Warn from 60"));
    assert_eq!(switch_label(&next(&c)).as_deref(), Some("Warn from 60"));
    // The same connection changes its mind – and wants the tray as well.
    c.send(&Command::Hello(ToolboxHello { language: "de".into(), theme: "light".into(), zoom: 1.25, want: vec![Want::Page, Want::Tray], ..Default::default() })).unwrap();
    assert_eq!(switch_label(&next(&c)).as_deref(), Some("Ab 60 warnen"));
    let State::Tray(tray) = next(&c) else { panic!("the tray was asked for") };
    assert_eq!(tray.menu[0].label, "Zähler zurücksetzen");
    assert_eq!(switch_label(&next(&c2)).as_deref(), Some("Ab 60 warnen"));
    // An unknown language leaves the language alone.
    c.send(&Command::Hello(ToolboxHello { language: "xx".into(), theme: "light".into(), zoom: 1.25, want: vec![Want::Page], ..Default::default() })).unwrap();

    c.send(&Command::Quit).unwrap();
    until(&c, |s| matches!(s, State::Bye).then_some(()));
    demo.wait_exit(Duration::from_secs(3));
    assert_eq!(demo.settings()["_toolbox"], serde_json::json!({"language": "de", "theme": "light", "zoom": 1.25}));

    // Started again, it speaks German from the first message on – before any Toolbox said hello with a language.
    let mut again = Demo::start_in(demo.data.clone(), false);
    let c = ipc::connect_wait(ID, START).unwrap();
    c.send_line(r#"{"type":"hello","protocol":1,"want":["page"]}"#).unwrap();
    assert!(matches!(next(&c), State::Hello { .. }));
    // (A hello without a language means "en" – the remembered one only counts until the first hello.)
    assert_eq!(switch_label(&next(&c)).as_deref(), Some("Warn from 60"));
    c.send(&Command::Quit).unwrap();
    again.wait_exit(Duration::from_secs(3));
}

/// A second start says `hello` like everybody, but with the look the running program has saved: a double-click
/// changes neither its language nor its theme.
#[test]
fn a_second_start_leaves_language_and_look_alone() {
    let _turn = turn();
    let mut demo = Demo::start("again", false);
    let c = demo.connect("de", &[Want::Page]);
    c.send(&Command::Hello(ToolboxHello { language: "de".into(), theme: "light".into(), zoom: 1.25, want: vec![Want::Page], ..Default::default() })).unwrap();
    let look = serde_json::json!({"language": "de", "theme": "light", "zoom": 1.25});
    let t = Instant::now();
    while !demo.data.join("settings.json").exists() {
        assert!(t.elapsed() < Duration::from_secs(10), "the look was not saved");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(demo.settings()["_toolbox"], look);

    let toolbox = PretendToolbox::new();
    demo.start_again();
    // The hello was sent before it, on the same connection.
    toolbox.wait_for_show();
    c.send(&Command::Set { key: "rate".into(), value: 2.0.into() }).unwrap();
    until(&c, |s| {
        assert!(switch_label(s).is_none_or(|label| label == "Ab 60 warnen"), "it speaks another language now");
        (slider(s) == Some(2.0)).then_some(())
    });
    drop(toolbox);
    c.send(&Command::Quit).unwrap();
    demo.wait_exit(Duration::from_secs(3));
    assert_eq!(demo.settings()["_toolbox"], look);
}

/// The same at a moment when the look of the Toolbox is not in the file yet – a new program, double-clicked twice: the
/// second start finds no settings and knows only "like Windows".
#[test]
fn a_second_start_before_the_look_is_saved() {
    let _turn = turn();
    let mut demo = Demo::start("early", false);
    let toolbox = PretendToolbox::new();
    let c = demo.connect("de", &[Want::Page]);
    c.send(&Command::Hello(ToolboxHello { language: "de".into(), theme: "light".into(), want: vec![Want::Page], ..Default::default() })).unwrap();
    demo.start_again();
    toolbox.wait_for_show();
    drop(toolbox);
    c.send(&Command::Quit).unwrap();
    demo.wait_exit(Duration::from_secs(3));
    assert_eq!(demo.settings()["_toolbox"], serde_json::json!({"language": "de", "theme": "light", "zoom": 1.0}));
}

/// A new program follows Windows, dark or light – and still does when its first setting has been saved. Seen in the
/// file: a `hello` with the look it has already leaves nothing but its own note there.
#[test]
fn a_new_program_follows_windows() {
    let _turn = turn();
    let mut demo = Demo::start("new", false);
    for rate in [2.0, 3.0] {
        let c = ipc::connect_wait(ID, START).unwrap();
        c.send(&Command::Hello(ToolboxHello { language: kit::i18n::system_language().into(), theme: "system".into(), want: vec![Want::Page], ..Default::default() })).unwrap();
        c.send(&Command::Set { key: "rate".into(), value: rate.into() }).unwrap();
        until(&c, |s| (slider(s) == Some(rate)).then_some(()));
        c.send(&Command::Quit).unwrap();
        demo.wait_exit(Duration::from_secs(3));
        assert_eq!(demo.settings(), serde_json::json!({"rate": rate, "warn_hot": false, "_toolbox": {"theme": "system"}}));
        demo.child = Demo::spawn(&demo.data, false);
    }
}

/// With the workers off, only somebody who wants the page keeps the program alive (found in M0): the agent,
/// connected for status and tray, must not.
#[test]
fn a_stopped_program_ends_when_nobody_looks_at_its_page() {
    let _turn = turn();
    let mut demo = Demo::start("idle", false);
    let agent = demo.connect("en", &[Want::Status, Want::Tray]);
    let page = demo.connect("en", &[Want::Page]);
    std::thread::sleep(Duration::from_millis(3000));
    assert!(demo.child.try_wait().unwrap().is_none(), "the page viewer keeps it alive");
    drop(page);
    until(&agent, |s| matches!(s, State::Bye).then_some(()));
    demo.wait_exit(Duration::from_secs(3));
}

/// A program that starts its workers tells the agent (`started`), so the agent never has to poll; and `stop`
/// switches the workers off without ending the process while its page is shown.
#[test]
fn started_is_announced_and_stop_keeps_the_page() {
    let _turn = turn();
    let agent = ipc::Server::bind(ipc::TOOLBOX).unwrap();
    let mut demo = Demo::start("started", true);
    let announced: AgentCommand = agent.accept().unwrap().read().unwrap();
    assert_eq!(announced, AgentCommand::Started { id: ID.into() });

    let c = demo.connect("en", &[Want::Status, Want::Page]);
    until(&c, |s| matches!(s, State::Status(st) if st.running).then_some(()));
    c.send(&Command::Stop).unwrap();
    until(&c, |s| matches!(s, State::Status(st) if !st.running).then_some(()));
    std::thread::sleep(Duration::from_millis(2500));
    assert!(demo.child.try_wait().unwrap().is_none(), "stopped, but its page is still shown");
    // Start again: announced again.
    c.send(&Command::Start).unwrap();
    assert_eq!(agent.accept().unwrap().read::<AgentCommand>().unwrap(), AgentCommand::Started { id: ID.into() });
    // A connection that does not start with hello is closed.
    let rude = ipc::connect(ID).unwrap();
    rude.send(&Command::Quit).unwrap();
    assert_eq!(rude.read_line(), None);
    assert!(demo.child.try_wait().unwrap().is_none(), "a quit without hello is not obeyed");
    c.send(&Command::Quit).unwrap();
    demo.wait_exit(Duration::from_secs(3));
}

/// The switch for the icon outlasts the program: in the file next to its settings, and on the page after the next start.
/// A start by hand then shows the page at once, or nobody would see that anything has started.
#[test]
fn a_hidden_icon_stays_hidden() {
    let _turn = turn();
    let toolbox = PretendToolbox::new();
    let icon = |s: &State| if let State::Page(page) = s { page.icon } else { None };
    let mut demo = Demo::start("icon", true);
    let c = demo.connect("en", &[Want::Page]);
    assert!(until(&c, icon));
    c.send(&Command::Action { name: "kit.icon.off".into(), confirmed: false }).unwrap();
    until(&c, |s| (icon(s) == Some(false)).then_some(()));
    c.send(&Command::Quit).unwrap();
    demo.wait_exit(Duration::from_secs(5));
    let demo = Demo::start_in(demo.data.clone(), true);
    toolbox.wait_for_show();
    let c = demo.connect("en", &[Want::Page]);
    assert!(!until(&c, icon));
    c.send(&Command::Quit).unwrap();
}

const LATE: &str = "the program did not end in time";

/// One line when the workers first run, one when the program ends – and a second start adds none.
#[test]
fn start_and_end_are_in_the_log() {
    let _turn = turn();
    let toolbox = PretendToolbox::new();
    let mut demo = Demo::start("life", true);
    let c = demo.connect("en", &[Want::Page]);
    demo.start_again();
    toolbox.wait_for_show();
    // Stop and Start are no new life.
    c.send(&Command::Stop).unwrap();
    c.send(&Command::Start).unwrap();
    c.send(&Command::Quit).unwrap();
    demo.wait_exit(Duration::from_secs(5));
    assert_eq!(demo.life(), [demo.start_line("by hand"), "end: asked to quit".into()]);
    assert_eq!(demo.shutdowns(), 1);
}

/// A process that only serves its page leaves no trace in the log. If it gets `start`, its life begins there – and the
/// Toolbox had started it.
#[test]
fn a_page_alone_is_not_in_the_log() {
    let _turn = turn();
    let mut demo = Demo::start("page_only", false);
    let c = demo.connect("en", &[Want::Page]);
    c.send(&Command::Quit).unwrap();
    demo.wait_exit(Duration::from_secs(3));
    assert_eq!(demo.life(), [""; 0]);

    demo.child = Demo::spawn(&demo.data, false);
    let c = demo.connect("en", &[Want::Status, Want::Page]);
    c.send(&Command::Start).unwrap();
    until(&c, |s| matches!(s, State::Status(st) if st.running).then_some(()));
    assert_eq!(demo.life(), [demo.start_line("Toolbox")]);
    // Stopped, and nobody looks at its page any more.
    c.send(&Command::Stop).unwrap();
    until(&c, |s| matches!(s, State::Status(st) if !st.running).then_some(()));
    drop(c);
    demo.wait_exit(Duration::from_secs(5));
    assert_eq!(demo.life(), [demo.start_line("Toolbox"), "end: nobody needs it any more".into()]);
}

/// A panic: thread, version and process in the log with the way there, code 101, and no `bye`.
#[test]
fn a_panic_is_in_the_log() {
    let _turn = turn();
    let mut demo = Demo::start("panic", true);
    let c = demo.connect("en", &[]);
    c.send(&Command::Action { name: "test_panic".into(), confirmed: false }).unwrap();
    assert_eq!(c.read_line(), None, "no bye");
    assert_eq!(demo.child.wait().unwrap().code(), Some(101));
    let log = demo.log();
    let at = log.iter().position(|line| line.starts_with("PANIC")).expect("no panic in the log");
    let first = format!("PANIC in thread \"pipe\" (v{}, pid {}): panicked at ", env!("CARGO_PKG_VERSION"), demo.child.id());
    assert!(log[at].starts_with(&first) && log[at].ends_with("a test asked for it"), "{log:?}");
    let text = std::fs::read_to_string(demo.data.join("log.txt")).unwrap();
    assert!(text.lines().any(|line| line.starts_with("  kit-demo.exe+0x")), "{text}");
    assert_eq!(demo.life(), [demo.start_line("by hand")], "a crash is no end on purpose");
}

/// `shutdown()` may take its time: the last word is out before it.
#[test]
fn bye_does_not_wait_for_shutdown() {
    let _turn = turn();
    let mut demo = Demo::start_slow("slow_shutdown", false, "KIT_DEMO_SHUTDOWN_MS", 3000);
    let c = demo.connect("en", &[Want::Status]);
    let quit = Instant::now();
    c.send(&Command::Quit).unwrap();
    until(&c, |s| matches!(s, State::Bye).then_some(()));
    assert!(quit.elapsed() < Duration::from_secs(2), "bye came after {:?}", quit.elapsed());
    demo.wait_exit(Duration::from_secs(5));
    assert!(quit.elapsed() >= Duration::from_secs(3), "shutdown was cut off");
    assert!(!demo.log().iter().any(|line| line == LATE));
}

/// A client whose pipe is full because it does not read keeps `bye` neither from the others nor the program alive.
#[test]
fn bye_comes_although_another_client_does_not_read() {
    let _turn = turn();
    let mut demo = Demo::start("deaf", false);
    // Connected first, so it is the first in the list.
    let deaf = demo.connect("en", &[Want::Page]);
    let c = demo.connect("en", &[Want::Page]);
    // Each one sends the page again: far more than the 64 KB of a pipe, but fewer than the 256 lines that may wait. (In steps
    // of 1/64, which JSON carries exactly.)
    let mut sent = 0;
    for i in 1..=150 {
        c.send(&Command::Set { key: "rate".into(), value: (1.0 + i as f64 / 64.0).into() }).unwrap();
        sent += until(&c, |s| (slider(s) == Some(1.0 + i as f64 / 64.0)).then(|| serde_json::to_string(s).unwrap().len()));
    }
    assert!(sent > 100 * 1024, "only {sent} bytes: the pipe is not full");
    let quit = Instant::now();
    c.send(&Command::Quit).unwrap();
    until(&c, |s| matches!(s, State::Bye).then_some(()));
    assert!(quit.elapsed() < Duration::from_secs(1), "bye came after {:?}", quit.elapsed());
    demo.wait_exit(Duration::from_secs(2));
    assert!(!demo.log().iter().any(|line| line == LATE));
    drop(deaf);
}

/// What was said before `bye` comes before it, also to a client that is late with reading: nothing follows the last word.
#[test]
fn bye_is_the_last_word() {
    let _turn = turn();
    let mut demo = Demo::start("last_word", false);
    let c = demo.connect("en", &[Want::Page]);
    // More than fits into the pipe, so lines wait in the program when it is asked to end.
    for i in 1..=150 {
        c.send(&Command::Set { key: "rate".into(), value: (1.0 + i as f64 / 64.0).into() }).unwrap();
    }
    c.send(&Command::Quit).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    let said: Vec<State> = std::iter::from_fn(|| c.read()).collect();
    let bye = said.iter().position(|s| matches!(s, State::Bye)).expect("no bye");
    assert_eq!(bye + 1, said.len(), "something came after bye");
    assert_eq!(said.iter().rev().find_map(slider), Some(1.0 + 150.0 / 64.0), "the last page was lost");
    demo.wait_exit(Duration::from_secs(2));
}

/// `shutdown()` that never comes back: the process ends all the same, before a Toolbox of 1.0.1 gives up (5 s) – and
/// what was changed last is saved.
#[test]
fn a_hanging_shutdown_is_cut_off() {
    let _turn = turn();
    let mut demo = Demo::start_slow("hangs", false, "KIT_DEMO_SHUTDOWN_MS", 60_000);
    let c = demo.connect("en", &[Want::Page]);
    c.send(&Command::Set { key: "rate".into(), value: 3.5.into() }).unwrap();
    let quit = Instant::now();
    c.send(&Command::Quit).unwrap();
    // `wait_exit` wants the code 0.
    demo.wait_exit(Duration::from_secs(8));
    assert!(quit.elapsed() > Duration::from_secs(4), "ended after {:?}: it did not hang", quit.elapsed());
    assert_eq!(demo.settings()["rate"], 3.5);
    assert_eq!(demo.log(), [LATE]);
    assert_eq!(demo.shutdowns(), 1);
}

/// Another program holds the settings file while a change is being written: the page answers as ever, and a Quit in the middle
/// of it still saves what was changed last.
#[test]
fn a_held_settings_file_holds_up_nobody() {
    use std::os::windows::fs::OpenOptionsExt;
    let _turn = turn();
    let mut demo = Demo::start("held", false);
    let c = demo.connect("en", &[Want::Page]);
    let set = |rate: f64| {
        let t = Instant::now();
        c.send(&Command::Set { key: "rate".into(), value: rate.into() }).unwrap();
        until(&c, |s| (slider(s) == Some(rate)).then_some(()));
        t.elapsed()
    };
    let (file, new) = (demo.data.join("settings.json"), demo.data.join("settings.json.tmp"));
    let appears = |path: &Path| {
        let t = Instant::now();
        while !path.exists() {
            assert!(t.elapsed() < Duration::from_secs(10), "{} never came", path.display());
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    set(2.0);
    appears(&file);
    // Others may read it, but not replace it. A file that has just come may be in use for a moment (a virus scanner).
    let t = Instant::now();
    let held = loop {
        match std::fs::OpenOptions::new().read(true).share_mode(1).open(&file) {
            Ok(held) => break held,
            Err(e) => assert!(t.elapsed() < Duration::from_secs(5), "{e}"),
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    set(2.5);
    appears(&new);
    let took = set(3.5);
    assert!(took < Duration::from_millis(1000), "the page answered after {took:?}");
    assert!(new.exists(), "it is still being written");
    c.send(&Command::Quit).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    drop(held);
    demo.wait_exit(Duration::from_secs(5));
    assert_eq!(demo.settings()["rate"], 3.5);
    assert!(!new.exists() && !demo.log().iter().any(|line| line == LATE));
}

/// Quit twice while the worker still puts its work away – and by then the housekeeping, too, finds that nobody needs the
/// program: only the first one ends it, and the others do not hold it up.
#[test]
fn only_the_first_end_counts() {
    let _turn = turn();
    let mut demo = Demo::start_slow("twice", true, "KIT_DEMO_WORK_END_MS", 2600);
    let c = demo.connect("en", &[Want::Status]);
    let c2 = demo.connect("en", &[Want::Status]);
    until(&c, |s| matches!(s, State::Status(st) if st.running).then_some(()));
    demo.works();
    let quit = Instant::now();
    c.send(&Command::Quit).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    c2.send(&Command::Quit).unwrap();
    until(&c2, |s| matches!(s, State::Bye).then_some(()));
    demo.wait_exit(Duration::from_secs(3));
    assert!(quit.elapsed() < Duration::from_secs(4), "it took {:?}", quit.elapsed());
    assert_eq!(demo.life(), [demo.start_line("by hand"), "end: asked to quit".into()]);
    assert!(!demo.log().iter().any(|line| line == LATE));
    assert_eq!(demo.shutdowns(), 1);
    assert!(demo.data.join("work_ended.txt").exists(), "the worker was cut off");
}

/// `start` that comes while the program already ends does not bring its workers back.
#[test]
fn start_during_the_end_is_too_late() {
    let _turn = turn();
    let mut demo = Demo::start_slow("too_late", true, "KIT_DEMO_WORK_END_MS", 1000);
    let c = demo.connect("en", &[Want::Status]);
    let c2 = demo.connect("en", &[Want::Status]);
    until(&c2, |s| matches!(s, State::Status(st) if st.running).then_some(()));
    demo.works();
    c.send(&Command::Quit).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    c2.send(&Command::Start).unwrap();
    until(&c2, |s| matches!(s, State::Status(st) if !st.running).then_some(()));
    let mut again = false;
    until(&c2, |s| {
        again |= matches!(s, State::Status(st) if st.running);
        matches!(s, State::Bye).then_some(())
    });
    assert!(!again, "it runs again");
    demo.wait_exit(Duration::from_secs(3));
    assert_eq!(demo.life(), [demo.start_line("by hand"), "end: asked to quit".into()]);
}
