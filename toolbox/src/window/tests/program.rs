//! A program's page: its connection, what is typed and clicked on it, its pictures.

use std::path::PathBuf;

use kit::ui::frame::PageState;

use super::*;
use crate::library::Files;
use crate::recent::Crash;

/// Every kind of block once, and each way a choice and a button can look.
fn every_block() -> Page {
    let mut page = page(r#"{"blocks":[
        {"type":"text","text":"A paragraph that says what this program does."},
        {"type":"section","title":"Controls","blocks":[
            {"type":"switch","label":"A switch that is on","key":"on","value":true},
            {"type":"text","text":"What the switch above does."},
            {"type":"switch","label":"A switch that is off","key":"off","value":false},
            {"type":"slider","label":"A slider","key":"rate","value":2.5,"min":0,"max":10,"step":0.5,"unit":"s"},
            {"type":"text","text":"What the slider above does."},
            {"type":"choice","label":"A choice","key":"size","value":"m","options":[{"value":"s","label":"Small"},{"value":"m","label":"Medium"},{"value":"l","label":"Large"}]},
            {"type":"text","text":"What the choice above does."},
            {"type":"choice","label":"Marked","key":"keys","value":"a","options":[{"value":"a","label":"F13"},{"value":"b","label":"F14","state":"warn"},{"value":"c","label":"F15","state":"bad"}]},
            {"type":"choice","label":"Pictures","key":"zone","value":"l","options":[{"value":"l","label":"Left","text":"2560×1440","picture":{"frame":[5120,1440],"rect":[0,0,2560,1440]}},{"value":"r","label":"Right","text":"2560×1440","picture":{"frame":[5120,1440],"rect":[2560,0,2560,1440]}}]},
            {"type":"entry","label":"Text","key":"name","value":"Anna"},
            {"type":"entry","label":"Secret","key":"token","value":"secret","secret":true},
            {"type":"text","text":"What the text field above is for."},
            {"type":"buttons","buttons":[{"label":"Primary","action":"a","look":"primary"},{"label":"Plain","action":"b"},{"label":"Danger","action":"c","look":"danger","confirm":"Sure?"},{"label":"Link","action":"d","look":"link"}]}
        ]},
        {"type":"section","title":"States","blocks":[
            {"type":"status","text":"all well","state":"ok"},
            {"type":"status","text":"look here","state":"warn"},
            {"type":"status","text":"broken","state":"bad"},
            {"type":"status","text":"not known","state":"unknown"}
        ]},
        {"type":"section","title":"Folded","open":false,"blocks":[]},
        {"type":"tiles","tiles":[{"caption":"CPU","value":"54 °C","text":"max. 71 °C"},{"caption":"GPU","value":"48 °C","text":""}]},
        {"type":"screen","caption":"Screen","size":[5120,1440],"taskbar":60,"areas":[{"rect":[0,0,2560,1440],"label":"Left half","text":"","look":"plain"},{"rect":[2560,0,2560,1440],"label":"Game","text":"held","look":"active"}]},
        {"type":"list","key":"games","groups":[{"id":"on","label":"Active","open":true},{"id":"off","label":"Others","open":true}],"sorts":[],"empty":"None","items":[
            {"id":"a","title":"First","subtitle":"a.exe","state":"ok","text":"held","group":"on","tags":["Left"],"button":{"label":"Play","action":"play"},"note":"2 days ago"},
            {"id":"b","title":"Second","subtitle":"b.exe","state":"warn","text":"waits","group":"off"}
        ]}
    ]}"#);
    page.blocks.push(Block::Unknown);
    page
}

fn tabbed() -> Page {
    page(r#"{"blocks":[
        {"type":"status","text":"stands above the tabs","state":"ok"},
        {"type":"section","title":"Set up","tab":"setup","open":false,"blocks":[]},
        {"type":"section","title":"Fans","tab":"fans","blocks":[
            {"type":"switch","label":"Control the fans","key":"on","value":true},
            {"type":"buttons","buttons":[{"label":"Test","action":"test","look":"primary"},{"label":"Delete","action":"delete","look":"danger","confirm":"Delete all measured values? They cannot be brought back."}]}
        ]},
        {"type":"section","title":"Curves","tab":"fans","blocks":[{"type":"text","text":"A second section of the same tab keeps its heading."}]},
        {"type":"section","title":"Good to know","tab":"info","open":false,"blocks":[]}
    ]}"#)
}

/// Both ends of the connection between the window and the program whose page is shown.
fn page_conn(id: &str) -> (Arc<Conn>, Arc<Conn>) {
    let server = ipc::Server::bind(id).unwrap();
    let window = ipc::connect(id).unwrap();
    (window, server.accept().unwrap())
}

/// The window with a text field on the demo's page, "Annax" typed into it, and the ends of the agent and the program.
fn typing(name: &str) -> (Window, Arc<Conn>, Arc<Conn>) {
    let id = format!("window_{name}_{}", std::process::id());
    let field = page(r#"{"blocks":[{"type":"entry","label":"Name","key":"name","value":"Anna"}]}"#);
    let programs = [vec![demo(&id)], collection()].concat();
    let (mut h, agent) = open_page(name, SIZE, library(programs), field);
    let (window, program) = page_conn(&id);
    lock(&h.state().shared).page.conn = Some(window);
    h.get_by_role(Role::TextInput).click();
    h.run_steps(4);
    h.key_press(egui::Key::End);
    h.run_steps(2);
    h.event(egui::Event::Text("x".into()));
    h.run_steps(4);
    (h, agent, program)
}

fn typed() -> Option<Command> {
    Some(Command::Set { key: "name".into(), value: "Annax".into() })
}

/// The agent shows another program while somebody types – no click takes the focus out of the field. The text goes to
/// the program it was typed for, before its connection is closed, and not to the one shown next.
#[test]
fn typed_text_is_sent_when_another_program_is_shown() {
    let (mut h, agent, program) = typing("typed_change");
    show(&mut h, Some("rayman"));
    assert_eq!(h.state().place, program_page("rayman"));
    assert_eq!((program.read::<Command>(), program.read::<Command>()), (typed(), None), "once, then the connection is closed");
    click(&mut h, Role::Button, "Play");
    assert_eq!(agent.read::<Ask>(), Some(Ask::Start { id: "rayman".into() }), "the agent has heard nothing before");
}

/// The next program has a field of the same name: it hears nothing of what was typed before, and shows its own text.
#[test]
fn typed_text_never_reaches_another_kit_program() {
    let (mut h, _agent, first) = typing("typed_other");
    let id = format!("window_typed_second_{}", std::process::id());
    let server = ipc::Server::bind(&id).unwrap();
    change(&mut h, |l| l.programs.push(demo(&id)));
    show(&mut h, Some(&id));
    let second = server.accept().unwrap();
    assert!(matches!(second.read::<Command>(), Some(Command::Hello(_))));
    second.send(&State::Page(page(r#"{"blocks":[{"type":"entry","label":"Name","key":"name","value":"Berta"}]}"#))).unwrap();
    let start = Instant::now();
    while h.query_by_role(Role::TextInput).is_none() {
        assert!(start.elapsed() < Duration::from_secs(10), "the second page does not arrive");
        std::thread::sleep(Duration::from_millis(5));
        h.run_steps(1);
    }
    assert_eq!(h.get_by_role(Role::TextInput).value().as_deref(), Some("Berta"));
    go(&mut h, "Overview");
    assert_eq!((first.read::<Command>(), first.read::<Command>()), (typed(), None));
    assert_eq!(second.read::<Command>(), None, "nothing, then its connection is closed too");
}

#[test]
fn typed_text_is_sent_when_another_place_is_shown() {
    for (name, place) in [("typed_overview", Place::Overview), ("typed_get", Place::Get), ("typed_settings", Place::Settings)] {
        let (mut h, _agent, program) = typing(name);
        h.state_mut().place = place;
        h.run_steps(4);
        assert_eq!((program.read::<Command>(), program.read::<Command>()), (typed(), None), "{name}");
    }
}

/// Only a program's page is connected to its program – and only a kit program has one.
#[test]
fn only_a_program_s_page_has_a_connection() {
    let id = format!("window_only_{}", std::process::id());
    let programs = [vec![demo(&id)], collection()].concat();
    for (name, place) in [("only_overview", "Overview"), ("only_get", "Get programs"), ("only_settings", "Settings"), ("only_exe", "Rayman"), ("only_exe_runs", "Game")] {
        let (mut h, _agent) = open_page(name, SIZE, library(programs.clone()), tabbed());
        let (window, program) = page_conn(&format!("{id}_{name}"));
        lock(&h.state().shared).page.conn = Some(window);
        h.run_steps(2);
        assert!(lock(&h.state().shared).page.conn.is_some(), "it stays while the page is shown");
        go(&mut h, place);
        {
            let s = lock(&h.state().shared);
            assert!(s.page.id.is_empty() && s.page.conn.is_none() && !s.page.connecting && s.page.page.is_none(), "{place}");
        }
        assert_eq!(program.read::<Command>(), None, "{place}: closed");
    }
    // Neither does a window that opens somewhere else.
    let (h, _agent) = open("only_start", SIZE, library(programs), None);
    assert_eq!(lock(&h.state().shared).page.serial, 0, "it never looked for a program");
}

#[test]
fn typed_text_is_sent_when_the_window_closes() {
    let (mut h, _agent, program) = typing("typed_close");
    eframe::App::on_exit(h.state_mut(), None);
    drop(h);
    assert_eq!((program.read::<Command>(), program.read::<Command>()), (typed(), None));
}

/// The question of a danger button, with the mouse: nothing reaches the program before yes.
#[test]
fn a_danger_button_asks_first() {
    let id = format!("window_ask_{}", std::process::id());
    let (mut h, _agent) = open_page("ask", SIZE, library(vec![demo(&id)]), tabbed());
    let (window, program) = page_conn(&id);
    lock(&h.state().shared).page.conn = Some(window);
    click_slowly(&mut h, "Delete", false);
    click_slowly(&mut h, "Cancel", false);
    click_slowly(&mut h, "Test", false);
    click_slowly(&mut h, "Delete", false);
    click_slowly(&mut h, "Delete", true);
    drop(h);
    let action = |name: &str, confirmed| Some(Command::Action { name: name.into(), confirmed });
    assert_eq!([program.read(), program.read(), program.read()], [action("test", false), action("delete", true), None]);
}

/// What a program says about a refused setting arrives as an error, everything else as a plain message.
#[test]
fn a_toast_keeps_its_error() {
    let id = format!("window_toast_{}", std::process::id());
    let server = ipc::Server::bind(&id).unwrap();
    let shared = Arc::new(Mutex::new(Shared::default()));
    let look = Look { language: "en".into(), theme: "dark".into(), zoom: 1.0 };
    link::open_page(&shared, &egui::Context::default(), &demo(&id), &look);
    let program = server.accept().unwrap();
    assert!(matches!(program.read::<Command>(), Some(Command::Hello(_))));
    for error in [true, false] {
        program.send(&State::Toast { text: "Text".into(), error }).unwrap();
    }
    let start = Instant::now();
    while lock(&shared).toasts.len() < 2 {
        assert!(start.elapsed() < Duration::from_secs(10), "the toasts do not arrive");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(lock(&shared).toasts, [("Text".to_string(), true), ("Text".to_string(), false)]);
}

/// What was opened since the last look (`facts::OPENED`: a test opens nothing for real).
fn opened() -> Vec<PathBuf> {
    facts::OPENED.take()
}

/// Chooses a line of the ⋯ menu.
fn choose(h: &mut Window, name: &str) {
    click(h, Role::Button, "More");
    click(h, Role::Button, name);
}

/// The lines of the ⋯ menu that can be clicked, from top to bottom; it is closed again.
fn menu(h: &mut Window) -> Vec<String> {
    let buttons = |h: &Window| -> Vec<(String, f32)> { h.query_all_by_role(Role::Button).map(|n| (n.accesskit_node().label().unwrap_or_default(), n.rect().min.y)).collect() };
    let before = buttons(h);
    click(h, Role::Button, "More");
    let mut lines: Vec<_> = buttons(h).into_iter().filter(|b| !before.contains(b)).collect();
    lines.sort_by(|a, b| a.1.total_cmp(&b.1));
    h.key_press(egui::Key::Escape);
    h.run_steps(4);
    assert_eq!(buttons(h), before, "the menu is closed");
    lines.into_iter().map(|(name, _)| name).collect()
}

/// Everything there is to know about its files; none of them is there.
fn all_files() -> Files {
    Files { looked: true, readme: Some("C:\\Nowhere\\Demo\\README.md".into()), log: true, settings: true, ..Default::default() }
}

/// Everything the old page could do, and what is new, by the names a screen reader hears: each reaches the agent, or
/// opens the right file.
#[test]
fn every_click_in_the_frame_does_what_it_says() {
    let mut program = demo_background();
    program.manifest.repository = Some("o/r".into());
    program.manifest.update_key = Some(kit::update::KEY.into());
    program.files = all_files();
    let window = |name: &str, program: &Entry| open(name, SIZE, library(vec![program.clone()]), Some("frame_demo"));
    let id = || "frame_demo".to_string();
    opened();

    let (mut h, agent) = window("frame", &program);
    click(&mut h, Role::Button, "Stop");
    click(&mut h, Role::Switch, "Start with Windows");
    click(&mut h, Role::Switch, "Restart after a crash");
    for name in ["Restart", "Update", "Open folder", "Open log", "Open settings file", "README"] {
        choose(&mut h, name);
    }
    for ask in [Ask::Stop { id: id() }, Ask::Autostart { id: id(), on: true }, Ask::RestartAfterCrash { id: id(), on: true }, Ask::Restart { id: id() }, Ask::Update { id: id() }] {
        assert_eq!(agent.read::<Ask>(), Some(ask));
    }
    assert_eq!(opened(), ["", "data\\log.txt", "data\\settings.json", "README.md"].map(|file| Path::new("C:\\Nowhere\\Demo").join(file)));

    // What a line opens stands at the bottom while the mouse is over it. While another program is updated, "Update" waits.
    change(&mut h, |l| drop(l.updating.insert("other".into(), Updating::Checking)));
    click(&mut h, Role::Button, "More");
    assert!(h.get_by_role_and_label(Role::Button, "Update").accesskit_node().is_disabled());
    for (name, file) in [("Open folder", ""), ("Open log", "\\data\\log.txt"), ("Open settings file", "\\data\\settings.json"), ("README", "\\README.md")] {
        h.get_by_role_and_label(Role::Button, name).hover();
        h.run_steps(3);
        assert!(h.query_by_label(&format!("C:\\Nowhere\\Demo{file}")).is_some(), "{name}");
    }

    program.manifest.window = true;
    let (mut h, agent) = window("frame_open", &program);
    click(&mut h, Role::Button, "Open");
    choose(&mut h, "Stop");
    assert_eq!([agent.read(), agent.read()], [Some(Ask::Open { id: id() }), Some(Ask::Stop { id: id() })]);

    program.run = Run { running: Some(false), ..Default::default() };
    let (mut h, agent) = window("frame_start", &program);
    click(&mut h, Role::Button, "Start");
    // After a crash the same button is called "Restart", and the notice leads to the log.
    change(&mut h, |l| l.programs[0].run.crashed = true);
    click(&mut h, Role::Button, "Restart");
    click(&mut h, Role::Button, "Open log");
    assert_eq!([agent.read(), agent.read()], [Some(Ask::Start { id: id() }), Some(Ask::Start { id: id() })]);
    assert_eq!(opened(), [PathBuf::from("C:\\Nowhere\\Demo\\data\\log.txt")]);
}

/// The switch for the icon goes to the program, not to the agent, and is there only if the program's page knows it.
#[test]
fn the_icon_is_switched_by_the_program() {
    const ICON: &str = "Icon in the taskbar";
    for (name, json, sent) in [("on", r#"{"blocks":[],"icon":true}"#, "kit.icon.off"), ("off", r#"{"blocks":[],"icon":false}"#, "kit.icon.on")] {
        let id = format!("window_icon_{name}_{}", std::process::id());
        let (mut h, agent) = open_page(&format!("icon_{name}"), SIZE, library(vec![demo(&id)]), page(json));
        let (window, program) = page_conn(&id);
        lock(&h.state().shared).page.conn = Some(window);
        click(&mut h, Role::Switch, ICON);
        assert_eq!(program.read::<Command>(), Some(Command::Action { name: sent.into(), confirmed: false }));
        click(&mut h, Role::Button, "Stop");
        assert_eq!(agent.read::<Ask>(), Some(Ask::Stop { id }), "the agent has heard nothing before");
    }
    let (h, _agent) = open_page("icon_old", SIZE, library(vec![demo("icon_old")]), page(r#"{"blocks":[]}"#));
    assert!(h.query_by_role_and_label(Role::Switch, ICON).is_none(), "a program of an older kit");
}

/// The agent hears of "Remove" only after yes: not after Cancel, not after Esc, and not when another place was shown.
#[test]
fn removing_asks_first() {
    const QUESTION: &str = "Remove Demo from the list?";
    let (mut h, agent) = open("remove", SIZE, library(vec![demo_background()]), Some("frame_demo"));
    let ask = |h: &mut Window| {
        assert!(!says(h, QUESTION));
        choose(h, "Remove from the list …");
        h.run_steps(4);
        assert!(says(h, QUESTION));
    };
    ask(&mut h);
    click_slowly(&mut h, "Cancel", false);
    ask(&mut h);
    h.key_press(egui::Key::Escape);
    h.run_steps(8);
    ask(&mut h);
    h.state_mut().place = Place::Overview;
    h.run_steps(4);
    h.state_mut().place = program_page("frame_demo");
    h.run_steps(4);
    click(&mut h, Role::Button, "Stop");
    assert_eq!(agent.read::<Ask>(), Some(Ask::Stop { id: "frame_demo".into() }), "nothing before");
    ask(&mut h);
    click_slowly(&mut h, "Remove from the list", false);
    assert_eq!(agent.read::<Ask>(), Some(Ask::Remove { stored: "C:\\Nowhere\\Demo".into() }));
    assert!(!says(&h, QUESTION));
}

/// Cube Game: its window is the game.
fn cube_game(run: Run) -> Entry {
    let json = r#"{"id":"cube_game","name":"Cube Game","version":"1.0.0","category":{"de":"Spiele","en":"Games"},"description":"The game window itself is the arena – and it keeps shrinking.","exe":"CubeGame.exe","protocol":1,"background":false,"window":true,"button":{"de":"Spielen","en":"Play"}}"#;
    entry("C:\\Nowhere\\Cube", json, run)
}

fn running(text: &str) -> Run {
    Run { running: Some(true), state: kit::proto::Health::Ok, text: text.into(), ..Default::default() }
}

fn stopped() -> Run {
    Run { running: Some(false), ..Default::default() }
}

#[test]
fn a_program_with_a_window_of_its_own_is_opened() {
    let programs = vec![hardware_monitor(), cube_game(running(""))];
    let (mut h, agent) = open("own_window", SIZE, library(programs), None);
    for (name, id) in [("Hardware Monitor", "hardware_monitor"), ("Cube Game", "cube_game")] {
        go(&mut h, name);
        assert_eq!(menu(&mut h)[..2], ["Stop", "Restart"], "{name}");
        click(&mut h, Role::Button, "Open");
        assert_eq!(agent.read::<Ask>(), Some(Ask::Open { id: id.into() }));
    }
    // Stopped, it is started like any other, with its own word.
    change(&mut h, |l| l.programs[1].run = stopped());
    assert!(h.query_by_role_and_label(Role::Button, "Open").is_none());
    assert_eq!(menu(&mut h), ["Open folder", "Remove from the list …"]);
    click(&mut h, Role::Button, "Play");
    assert_eq!(agent.read::<Ask>(), Some(Ask::Start { id: "cube_game".into() }));
}

/// A plain exe: its own word for Start. It has no page, and once it runs there is nothing to click.
#[test]
fn a_plain_exe() {
    let (mut h, agent) = open("plain", SIZE, library(collection()), Some("rayman"));
    click(&mut h, Role::Button, "Play");
    assert_eq!(agent.read::<Ask>(), Some(Ask::Start { id: "rayman".into() }));
    change(&mut h, |l| l.programs[2].run = running(""));
    for name in ["Rayman", "Game"] {
        go(&mut h, name);
        assert_eq!(menu(&mut h), ["Open folder", "Remove from the list …"], "{name}: nobody can stop it");
        assert!(["Stop", "Start", "Play", "Open"].iter().all(|b| h.query_by_role_and_label(Role::Button, b).is_none()), "{name}");
    }
    // Neither is ever looked for.
    assert_eq!(lock(&h.state().shared).page.serial, 0, "no connection was ever tried");
}

/// While an update is under way its step stands in place of the button; it can still be stopped and opened. A second one
/// cannot be started.
#[test]
fn an_update_shows_its_step() {
    let mut monitor = hardware_monitor();
    monitor.manifest.repository = Some("o/r".into());
    monitor.manifest.update_key = Some(kit::update::KEY.into());
    monitor.files.looked = true;
    let (mut h, _agent) = open_page("updating", SIZE, library(vec![monitor]), tabbed());
    assert!(menu(&mut h).contains(&"Update".to_string()));
    change(&mut h, |l| drop(l.updating.insert("hardware_monitor".into(), Updating::Downloading("1.0.4".into()))));
    assert!(says(&h, "Loading version 1.0.4 …"));
    assert!(h.query_by_role_and_label(Role::Button, "Open").is_none());
    assert_eq!(menu(&mut h), ["Open", "Stop", "Restart", "Open folder", "Remove from the list …"]);
    change(&mut h, |l| l.updating.clear());
    assert!(h.query_by_role_and_label(Role::Button, "Open").is_some() && !says(&h, "Loading version"));
}

/// The program's words change every second: what stands around them stays where it is – also in a narrow window, where the
/// longer ones need a second line.
#[test]
fn nothing_jumps_when_the_status_changes() {
    for (name, size) in [("still", SIZE), ("still_narrow", SMALLEST)] {
        let (mut h, _agent) = open_page(name, size, library(vec![Entry { run: running(""), ..hardware_monitor() }]), tabbed());
        let long = "CPU 100 °C · GPU 100 °C · 3 fans at 2150 rpm";
        let texts = ["CPU 9 °C", long, "CPU 54 °C · GPU 48 °C", "", long, "CPU 100 °C"];
        let mut show = |text: &str| {
            change(&mut h, |l| l.programs[0].run = running(text));
            assert!(says(&h, text));
            let button = |name: &str| h.get_by_role_and_label(Role::Button, name).rect();
            [button("Open"), button("More"), button("Test"), h.get_by_role_and_label(Role::Switch, "Start with Windows").rect(), h.get_by_role_and_label(Role::Switch, "Control the fans").rect()]
        };
        // Once it has needed the second line it keeps the room.
        let places = show(long);
        for text in texts {
            assert_eq!(show(text), places, "{name}: {text:?}");
        }
    }
}

/// A kit program that stays in the background, so it has both switches. Its page does not come.
fn demo_background() -> Entry {
    let mut demo = demo("frame_demo");
    demo.manifest.background = true;
    demo
}

/// As if the last attempt to get the page had failed.
fn no_page(h: &mut Window) {
    {
        let mut s = lock(&h.state().shared);
        s.page = PageLink { id: s.page.id.clone(), serial: s.page.serial + 1, tries: 3, lost: Some(Instant::now()), ran: s.page.ran, ..Default::default() };
    }
    h.run_steps(4);
}

/// After three attempts without a page: "Try again" starts anew.
#[test]
fn a_page_that_does_not_come_can_be_asked_for_again() {
    let (mut h, _agent) = open("retry", SIZE, library(vec![demo_background()]), Some("frame_demo"));
    no_page(&mut h);
    assert!(says(&h, "The program did not send its page."));
    click(&mut h, Role::Button, "Try again");
    assert!(lock(&h.state().shared).page.tries < 3);
    assert!(!says(&h, "The program did not send its page."));
}

/// The page of a program that does not run did not come. Then the program starts: now it can send it.
#[test]
fn a_program_that_starts_is_asked_for_its_page_again() {
    const NO_PAGE: &str = "The program did not send its page.";
    let id = format!("window_starts_{}", std::process::id());
    let (mut h, _agent) = open("starts", SIZE, library(vec![Entry { run: stopped(), ..demo(&id) }]), Some(&id));
    no_page(&mut h);
    change(&mut h, |l| l.programs[0].run.text = "another status".into());
    assert!(says(&h, NO_PAGE), "it still does not run");
    let server = ipc::Server::bind(&id).unwrap();
    change(&mut h, |l| l.programs[0].run = running(""));
    assert!(!says(&h, NO_PAGE));
    let program = server.accept().unwrap();
    assert!(matches!(program.read::<Command>(), Some(Command::Hello(_))));
    program.send(&State::Page(tabbed())).unwrap();
    draw_until(&mut h, "its page does not arrive", |h| h.query_by_role_and_label(Role::Switch, "Control the fans").is_some());

    // One that runs and sends nothing is not asked for ever.
    no_page(&mut h);
    change(&mut h, |l| l.programs[0].run = running("another status"));
    assert!(says(&h, NO_PAGE));
}

/// An exe that Windows does not start: the notice says why, and names the log only if there is one. "Try again" forgets it.
#[test]
fn why_a_program_could_not_be_started_is_said() {
    let dir = std::env::temp_dir().join(format!("toolbox-window-damaged-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("D.exe"), "no program").unwrap();
    let id = format!("window_damaged_{}", std::process::id());
    let damaged = Entry { home: dir.clone(), run: stopped(), ..demo(&id) };
    let (mut h, _agent) = open("damaged", SIZE, library(vec![damaged.clone(), demo("other")]), Some(&id));
    draw_until(&mut h, "it is not said", |h| says(h, "Windows could not start it: "));
    let why = h.state().page_error(&damaged).unwrap();
    assert!(says(&h, &why) && says(&h, "The program did not send its page.") && !says(&h, "Open log"), "{why}");
    assert_eq!(h.state().page_error(&demo("other")), None);
    change(&mut h, |l| l.programs[0].files = all_files());
    assert!(says(&h, "Details are in its log (⋯ → Open log)."));
    lock(&h.state().shared).page.retry();
    assert_eq!(h.state().page_error(&damaged), None);
    drop(h);
    std::fs::remove_dir_all(&dir).ok();
}

/// An update begins and ends: the button gives way to the step, and nothing else on the page moves – neither where the
/// buttons stand beside the text nor where they stand below it. (In the smallest window at 200 % the step needs a line of
/// its own.)
#[test]
fn nothing_moves_when_an_update_begins() {
    let mut monitor = hardware_monitor();
    monitor.manifest.description = "Temperatures, fans and power, in the taskbar and in a window of its own".into();
    monitor.manifest.repository = Some("o/r".into());
    monitor.manifest.update_key = Some(kit::update::KEY.into());
    monitor.files = all_files();
    for (name, size, zoom) in [("update_wide", SIZE, 1.0), ("update_150", SIZE, 1.5), ("update_small", SMALLEST, 1.0)] {
        let mut library = library(vec![monitor.clone()]);
        library.settings.zoom = zoom;
        let (mut h, _agent) = open_page(name, size, library, tabbed());
        let places = |h: &Window| {
            let switches = ["Start with Windows", "Restart after a crash", "Control the fans"].map(|name| h.get_by_role_and_label(Role::Switch, name).rect());
            [h.get_by_role_and_label(Role::Button, "More").rect(), h.get_by_label_contains("Temperatures, fans").rect(), switches[0], switches[1], switches[2]]
        };
        let before = places(&h);
        for step in [Updating::Checking, Updating::Downloading("1.0.4".into()), Updating::Installing("1.0.4".into())] {
            change(&mut h, |l| drop(l.updating.insert("hardware_monitor".into(), step.clone())));
            for (now, before) in places(&h).iter().zip(&before) {
                assert!((now.min - before.min).length() < 0.5 && (now.max - before.max).length() < 0.5, "{name}, {step:?}: {now:?}, before {before:?}");
            }
        }
        change(&mut h, |l| l.updating.clear());
        assert_eq!(places(&h), before, "{name}");
    }
}

/// Without its exe a program that does not run cannot send a page: the notice about the file is all there is to say, and
/// nobody tries to start it. What runs is still asked.
#[test]
fn a_missing_exe_is_said_once() {
    const MISSING: &str = "C:\\Nowhere\\Demo\\D.exe is missing.";
    let gone = Entry { run: stopped(), files: Files { looked: true, start_missing: true, ..Default::default() }, ..demo_background() };
    let (mut h, _agent) = open("missing", SIZE, library(vec![gone.clone()]), Some("frame_demo"));
    let attempts = |h: &Window| lock(&h.state().shared).page.serial;
    assert!(says(&h, MISSING) && !says(&h, "The program did not send its page."));
    assert_eq!(h.state().page_of(&gone).0, PageState::NotNeeded);
    assert_eq!(attempts(&h), 1, "only the change of the place");
    // The file is back: its page is looked for at once.
    change(&mut h, |l| l.programs[0].files.start_missing = false);
    assert!(attempts(&h) > 1 && !says(&h, MISSING));

    let runs = Entry { files: Files { looked: true, start_missing: true, ..Default::default() }, ..demo_background() };
    let (h, _agent) = open("missing_runs", SIZE, library(vec![runs]), Some("frame_demo"));
    assert!(says(&h, MISSING) && h.query_by_role_and_label(Role::Button, "Stop").is_some());
    assert!(attempts(&h) > 1);
}

/// A program that can be updated, with all its files.
fn with_source(run: Run, files: Files) -> Entry {
    let mut demo = demo_background();
    demo.manifest.repository = Some("o/r".into());
    demo.manifest.update_key = Some(kit::update::KEY.into());
    Entry { run, files, ..demo }
}

fn gone() -> Files {
    Files { start_missing: true, ..all_files() }
}

fn stuck(entry: Entry) -> Library {
    let id = entry.id().to_string();
    Library { stuck: [id].into(), ..library(vec![entry]) }
}

fn has_button(h: &Window, name: &str) -> bool {
    h.query_by_role_and_label(Role::Button, name).is_some()
}

/// It did not end when it was asked to: the red button is there whether it is shown as running or not, asks nothing more,
/// and goes when the agent says that the program has ended. Another program's page does not have it.
#[test]
fn a_program_that_does_not_end_can_be_ended_by_force() {
    const TEXT: &str = "Demo does not react to being stopped.";
    let id = || "frame_demo".to_string();
    for (name, run) in [("stuck_runs", running("52 °C")), ("stuck_stopped", stopped())] {
        let mut library = stuck(with_source(run, all_files()));
        library.programs.extend(collection());
        let (mut h, agent) = open(name, SIZE, library, Some("frame_demo"));
        assert!(says(&h, TEXT), "{name}");
        look_over(&h, name);
        click(&mut h, Role::Button, "End by force");
        assert_eq!(agent.read::<Ask>(), Some(Ask::ForceEnd { id: id() }), "{name}");
        go(&mut h, "Rayman");
        assert!(!says(&h, TEXT) && !has_button(&h, "End by force"));
        go(&mut h, "Demo");
        change(&mut h, |l| l.stuck.clear());
        assert!(!says(&h, TEXT) && !has_button(&h, "End by force"), "{name}: it has ended");
        // One click, one line to the agent.
        choose(&mut h, "Remove from the list …");
        h.run_steps(4);
        click_slowly(&mut h, "Remove from the list", false);
        assert_eq!(agent.read::<Ask>(), Some(Ask::Remove { stored: "C:\\Nowhere\\Demo".into() }), "{name}");
    }
}

/// Without its exe a program can be loaded again, running or not – but not while something is being loaded, not without a
/// place to get it from, not one that is built here, and not by an agent that does not know the click.
#[test]
fn a_program_without_its_exe_can_be_downloaded_again() {
    const BUTTON: &str = "Download again";
    let fetch = || Some(Ask::Fetch { id: "frame_demo".into() });
    for (name, run) in [("fetch", stopped()), ("fetch_runs", running(""))] {
        let (mut h, agent) = open(name, SIZE, library(vec![with_source(run, gone())]), Some("frame_demo"));
        assert!(says(&h, "C:\\Nowhere\\Demo\\D.exe is missing. A virus scanner may have removed it."), "{name}");
        look_over(&h, name);
        click(&mut h, Role::Button, BUTTON);
        assert_eq!(agent.read::<Ask>(), fetch(), "{name}");
        for id in ["frame_demo", "other"] {
            change(&mut h, |l| drop(l.updating.insert(id.into(), Updating::Checking)));
            assert!(!has_button(&h, BUTTON) && says(&h, "is missing."), "{name}: {id} is being loaded");
            change(&mut h, |l| l.updating.clear());
            assert!(has_button(&h, BUTTON), "{name}");
        }
        change(&mut h, |l| l.programs[0].files.start_missing = false);
        assert!(!has_button(&h, BUTTON) && !says(&h, "is missing."), "{name}: it is back");
    }

    let no_source = Entry { run: stopped(), files: gone(), ..demo_background() };
    let built = with_source(stopped(), Files { built: true, ..gone() });
    for (name, entry) in [("fetch_no_source", no_source), ("fetch_built", built)] {
        let (h, _agent) = open(name, SIZE, library(vec![entry]), Some("frame_demo"));
        assert!(says(&h, "is missing.") && !has_button(&h, BUTTON), "{name}");
    }
    // An agent from before the field `pid`.
    let older = Library { pid: 0, ..library(vec![with_source(stopped(), gone())]) };
    let (mut h, _agent) = open("fetch_older", SIZE, older, Some("frame_demo"));
    assert!(says(&h, "is missing.") && !has_button(&h, BUTTON), "an older agent");
    change(&mut h, |l| drop(l.updating.insert("other".into(), Updating::Checking)));
    assert!(!has_button(&h, BUTTON));
}

/// The files are being loaded again, and are there: until then nothing else on the page moves.
#[test]
fn nothing_moves_while_a_program_is_downloaded_again() {
    for (name, size, zoom) in [("again_wide", SIZE, 1.0), ("again_150", SIZE, 1.5), ("again_small", SMALLEST, 1.0)] {
        let mut library = library(vec![with_source(stopped(), gone())]);
        library.settings.zoom = zoom;
        let (mut h, _agent) = open(name, size, library, Some("frame_demo"));
        let places = |h: &Window| {
            let switches = ["Start with Windows", "Restart after a crash"].map(|name| h.get_by_role_and_label(Role::Switch, name).rect());
            [h.get_by_role_and_label(Role::Button, "More").rect(), switches[0], switches[1]]
        };
        let before = places(&h);
        for step in [Updating::Checking, Updating::Downloading("1.0.4".into()), Updating::Installing("1.0.4".into())] {
            change(&mut h, |l| drop(l.updating.insert("frame_demo".into(), step.clone())));
            for (now, before) in places(&h).iter().zip(&before) {
                assert!((now.min - before.min).length() < 0.5 && (now.max - before.max).length() < 0.5, "{name}, {step:?}: {now:?}, before {before:?}");
            }
        }
        change(&mut h, |l| l.updating.clear());
        assert_eq!(places(&h), before, "{name}");
    }
}

/// When it crashed last stands below the status, whatever it does now – also after a restart of the Toolbox, which knows
/// nothing else about it.
#[test]
fn the_last_crash_is_named() {
    const TEXT: &str = "Last crash: 2026-12-22 19:31";
    let at = || Crash { time: 1, at: "2026-12-22 19:31".into() };
    for (name, run) in [("last_stopped", stopped()), ("last_runs", running("52 °C")), ("last_crashed", Run { crashed: true, ..stopped() })] {
        let (mut h, _agent) = open(name, SIZE, library([vec![with_source(run, all_files())], collection()].concat()), Some("frame_demo"));
        assert!(!says(&h, "Last crash"), "{name}");
        change(&mut h, |l| drop(l.crashes.insert("frame_demo".into(), at())));
        assert!(says(&h, TEXT), "{name}");
        go(&mut h, "Rayman");
        assert!(!says(&h, "Last crash"), "{name}: that was another one");
    }
}

/// Everything that can be wrong with a program at once.
fn all_wrong(run: Run, zoom: f32) -> Library {
    let mut library = stuck(with_source(run, gone()));
    library.crashes.insert("frame_demo".into(), Crash { time: 1, at: "2026-12-22 19:31".into() });
    library.settings.zoom = zoom;
    library
}

/// Both notices with their buttons fit into the smallest window, also with the text twice as large; every button has a
/// name, and Tab reaches it.
fn the_notices_fit(language: &str) {
    for (name, zoom) in [("wrong", 1.0), ("wrong_200", 2.0)] {
        for (kind, run) in [("stopped", stopped()), ("runs", running("52 °C")), ("crashed", Run { crashed: true, ..stopped() })] {
            let mut library = all_wrong(run, zoom);
            library.settings.language = language.into();
            let at = format!("{name}_{kind}_{language}");
            let (mut h, _agent) = open(&at, SMALLEST, library, Some("frame_demo"));
            look_over(&h, &at);
            let screen = h.ctx.content_rect();
            for text in [t!("kit.frame.stuck", name = "Demo"), t!("kit.frame.missing.why"), t!("kit.frame.last_crash", at = "2026-12-22 19:31")] {
                let rect = h.get_by_label_contains(&text).rect();
                assert!(rect.min.x >= 0.0 && rect.max.x <= screen.max.x, "{at}: {text:?} at {rect:?}");
            }
            let reached = tab_round(&mut h);
            for button in [t!("kit.frame.force"), t!("kit.frame.fetch")] {
                let thing = things(&h).into_iter().find(|t| t.name == button).unwrap_or_else(|| panic!("{at}: no {button:?}"));
                assert!(thing.role == Role::Button && reached.contains(&thing.id), "{at}: {button:?}");
            }
        }
    }
}

#[test]
fn the_notices_fit_the_smallest_window() {
    the_notices_fit("en");
}

/// German words are longer. The language belongs to the whole process, so this test runs once more in one of its own.
#[test]
fn the_german_notices_fit_the_smallest_window() {
    const GERMAN: &str = "TOOLBOX_TEST_GERMAN_NOTICES";
    if std::env::var_os(GERMAN).is_some() {
        the_notices_fit("de");
        return assert_eq!(t!("kit.frame.force"), "Beenden erzwingen");
    }
    let name = "window::tests::program::the_german_notices_fit_the_smallest_window";
    let out = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", name]).env(GERMAN, "1").output().unwrap();
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success() && said.contains("1 passed"), "{said}{}", String::from_utf8_lossy(&out.stderr));
}

/// While an update swaps the files the window must not start the exe for its page.
#[test]
fn no_page_is_looked_for_while_files_are_swapped() {
    let mut library = library(vec![demo_background()]);
    library.updating.insert("frame_demo".into(), Updating::Installing("2.0".into()));
    let (mut h, _agent) = open("swapping", SIZE, library, Some("frame_demo"));
    let attempts = |h: &Window| lock(&h.state().shared).page.serial;
    assert_eq!(attempts(&h), 1, "only the change of the place");
    assert!(!says(&h, "The program did not send its page."));
    change(&mut h, |l| l.updating.clear());
    assert!(attempts(&h) > 1);
}

/// A program that is started and never opens its pipe. It ends when this is dropped – after a minute at the latest.
struct Slow(PathBuf);

impl Slow {
    fn new(name: &str) -> Slow {
        let dir = std::env::temp_dir().join(format!("toolbox-window-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Slow.cmd"), "@echo off\r\necho x>started\r\nfor /l %%i in (1,1,60) do (\r\nif not exist run exit\r\nping -n 2 127.0.0.1 >nul\r\n)\r\n").unwrap();
        std::fs::write(dir.join("run"), "").unwrap();
        Slow(dir)
    }

    fn entry(&self, id: &str) -> Entry {
        let mut slow = demo(id);
        slow.manifest.exe = Some("Slow.cmd".into());
        slow.run = stopped();
        Entry { home: self.0.clone(), ..slow }
    }
}

impl Drop for Slow {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(self.0.join("run"));
        // It reads its file while it runs.
        let start = Instant::now();
        while std::fs::remove_dir_all(&self.0).is_err() && start.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

/// Draws the window until `done`.
fn draw_until(h: &mut Window, what: &str, mut done: impl FnMut(&Window) -> bool) {
    let start = Instant::now();
    while !done(h) {
        assert!(start.elapsed() < Duration::from_secs(10), "{what}");
        std::thread::sleep(Duration::from_millis(5));
        h.run_steps(1);
    }
}

/// The window goes on while it waits for a program. Leaving the page ends the wait at once, and the program that comes
/// too late hears nothing.
#[test]
fn leaving_a_page_ends_the_wait() {
    let slow = Slow::new("wait_left");
    let id = format!("window_wait_left_{}", std::process::id());
    let (mut h, _agent) = open("wait_left", SIZE, library([vec![slow.entry(&id)], collection()].concat()), None);
    let shared = h.state().shared.clone();
    let nobody_waits = Arc::strong_count(&shared);
    go(&mut h, "Demo");
    draw_until(&mut h, "it is not started", |_| slow.0.join("started").exists());
    assert!(lock(&shared).page.connecting && Arc::strong_count(&shared) == nobody_waits + 1, "a thread waits");
    let start = Instant::now();
    h.run_steps(20);
    assert!(start.elapsed() < Duration::from_secs(5), "the window waits too");
    assert_eq!(h.state().page_of(&slow.entry(&id)).0, PageState::Loading);

    go(&mut h, "Rayman");
    let start = Instant::now();
    while Arc::strong_count(&shared) > nobody_waits {
        assert!(start.elapsed() < Duration::from_secs(5), "it goes on waiting");
        std::thread::sleep(Duration::from_millis(5));
    }
    let server = ipc::Server::bind(&id).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    drop(ipc::connect(&id).unwrap());
    assert_eq!(server.accept().unwrap().read::<Command>(), None, "the first to come is the test itself");
    let s = lock(&shared);
    assert!(s.page.id.is_empty() && !s.page.connecting && s.page.conn.is_none());
}

/// A program that takes its time: its page comes, and it hears of the look as it is then.
#[test]
fn a_slow_program_is_waited_for() {
    let slow = Slow::new("wait_slow");
    let id = format!("window_wait_slow_{}", std::process::id());
    let (mut h, _agent) = open("wait_slow", SIZE, library(vec![slow.entry(&id)]), Some(&id));
    draw_until(&mut h, "it is not started", |_| slow.0.join("started").exists());
    h.state_mut().look.as_mut().unwrap().theme = "light".into();
    h.run_steps(2);
    let server = ipc::Server::bind(&id).unwrap();
    let program = server.accept().unwrap();
    let Some(Command::Hello(hello)) = program.read::<Command>() else { panic!("no hello") };
    assert_eq!((hello.theme.as_str(), hello.want), ("light", vec![Want::Page]));
    program.send(&State::Page(tabbed())).unwrap();
    draw_until(&mut h, "its page does not arrive", |h| h.query_by_role_and_label(Role::Switch, "Control the fans").is_some());
}

/// There is no use in waiting 20 s for a program that has ended.
#[test]
fn a_program_that_ends_is_not_waited_for() {
    let slow = Slow::new("wait_ends");
    std::fs::remove_file(slow.0.join("run")).unwrap();
    let id = format!("window_wait_ends_{}", std::process::id());
    let (mut h, _agent) = open("wait_ends", SIZE, library(vec![slow.entry(&id)]), Some(&id));
    draw_until(&mut h, "the attempt does not end", |h| lock(&h.state().shared).page.tries > 0);
    assert!(lock(&h.state().shared).page.conn.is_none());
}

/// The pictures lie in `tests\snapshots\`. After a wanted change: run the tests with the environment variable
/// `UPDATE_SNAPSHOTS=1`, then look at the pictures git shows as changed.
#[test]
fn pictures() {
    let mut results = egui_kittest::SnapshotResults::new();
    for theme in ["dark", "light"] {
        for (name, id) in [("exe", "game"), ("broken", "broken"), ("rayman", "rayman")] {
            let (mut h, _agent) = open(&format!("{name}-{theme}"), SIZE, themed(theme, library(collection())), Some(id));
            results.add(h.try_snapshot(format!("{name}_{theme}")));
        }

        let run = Run { running: Some(true), text: "52 °C".into(), ..Default::default() };
        let monitor = entry("C:\\Nowhere\\Monitor", r#"{"id":"monitor","name":"Monitor","version":"2.0","description":"Temperatures","exe":"M.exe","protocol":1,"background":true}"#, run);
        let monitor = Entry { autostart: Some(kit::autostart::Entry { state: Autostart::DisabledByWindows, target: Some("C:\\Nowhere\\Monitor\\M.exe".into()) }), ..monitor };
        let page = Page { blocks: vec![Block::Section { open: true, tab: String::new(), title: "Section".into(), blocks: vec![Block::Switch { label: "Switch".into(), key: "on".into(), value: true }] }], ..Page::default() };
        let (mut h, _agent) = open_page(&format!("page-{theme}"), SIZE, themed(theme, library(vec![monitor])), page);
        results.add(h.try_snapshot(format!("kit_{theme}")));

        // A kit program's own page: every kind of block, tabs, the question of a button.
        for (name, height, page) in [("blocks", 1500.0, every_block()), ("tabs", SIZE[1], tabbed())] {
            let (mut h, _agent) = open_page(&format!("{name}-{theme}"), [SIZE[0], height], themed(theme, library(vec![demo("demo")])), page);
            results.add(h.try_snapshot(format!("{name}_{theme}")));
            if name == "tabs" {
                h.get_by_label("Delete").click();
                h.run_steps(30);
                results.add(h.try_snapshot(format!("question_{theme}")));
            }
        }
    }
}

/// The states of a program's page, the open ⋯ menu and the question before a program leaves the list.
#[test]
fn pictures_of_the_states() {
    let mut results = egui_kittest::SnapshotResults::new();
    let missing = || Files { start_missing: true, ..all_files() };
    let program = |run: Run, files: Files| {
        let mut demo = demo_background();
        demo.manifest.repository = Some("o/r".into());
        demo.manifest.update_key = Some(kit::update::KEY.into());
        Entry { run, files, ..demo }
    };
    let monitor = || Entry { run: running("CPU 54 °C · GPU 48 °C"), files: all_files(), ..hardware_monitor() };
    let crashed = |gave_up| Run { crashed: true, gave_up, ..stopped() };
    for theme in ["dark", "light"] {
        let mut shot = |name: &str, entry: Entry, page: Option<Page>, prepare: &dyn Fn(&mut Window)| {
            let library = themed(theme, library(vec![entry]));
            let (mut h, _agent) = match page {
                Some(page) => open_page(&format!("{name}-{theme}"), SIZE, library, page),
                None => {
                    let id = library.programs[0].id().to_string();
                    open(&format!("{name}-{theme}"), SIZE, library, Some(&id))
                }
            };
            prepare(&mut h);
            results.add(h.try_snapshot(format!("{name}_{theme}")));
        };
        let as_it_is = |_: &mut Window| {};
        shot("program_running", program(running("52 °C"), all_files()), Some(tabbed()), &as_it_is);
        shot("program_stopped", program(stopped(), all_files()), Some(tabbed()), &as_it_is);
        shot("program_crashed", program(crashed(false), all_files()), Some(tabbed()), &as_it_is);
        shot("program_gave_up", program(crashed(true), all_files()), Some(tabbed()), &as_it_is);
        shot("program_monitor", monitor(), Some(tabbed()), &as_it_is);
        shot("program_cube_game", cube_game(running("")), Some(page(r#"{"blocks":[{"type":"text","text":"What the game says."}]}"#)), &as_it_is);
        shot("program_missing", program(stopped(), missing()), None, &as_it_is);
        shot("program_missing_runs", program(running(""), missing()), Some(tabbed()), &as_it_is);
        shot("program_updating", monitor(), Some(tabbed()), &|h| change(h, |l| drop(l.updating.insert("hardware_monitor".into(), Updating::Downloading("1.0.4".into())))));
        shot("program_no_page", program(stopped(), all_files()), Some(tabbed()), &no_page);
        shot("program_menu", monitor(), Some(tabbed()), &|h| {
            click(h, Role::Button, "More");
            h.run_steps(20);
        });
        shot("program_remove", monitor(), Some(tabbed()), &|h| {
            choose(h, "Remove from the list …");
            h.run_steps(30);
        });
    }
}

/// A newer version is there, or one has just come: said on its page, with what is new in it.
#[test]
fn a_newer_version_on_the_page() {
    let version = |version: &str, notes: &str| crate::versions::Version { version: version.into(), notes: notes.into() };
    let with = |notes: &str| {
        let mut library = library(vec![with_source(running("52 °C"), all_files())]);
        library.newer = [("frame_demo".to_string(), version("1.3", notes))].into();
        library.news = [("frame_demo".to_string(), version("1.2", "• Now with sound"))].into();
        library
    };
    let (mut h, agent) = open_page("page_newer", SIZE, with("• Twice as fast"), tabbed());
    assert!(says(&h, "Version 1.3 is available.") && says(&h, "New in version 1.2") && says(&h, "• Now with sound") && !says(&h, "• Twice as fast"));
    h.get_by_label("What is new?").click();
    h.run_steps(30);
    assert!(says(&h, "• Twice as fast"));
    click(&mut h, Role::Button, "Update");
    assert_eq!(agent.read::<Ask>(), Some(Ask::Update { id: "frame_demo".into() }));
    click(&mut h, Role::Button, "Got it");
    assert_eq!(agent.read::<Ask>(), Some(Ask::NewsSeen { id: "frame_demo".into() }));

    let mut results = egui_kittest::SnapshotResults::new();
    for theme in ["dark", "light"] {
        let (mut h, _agent) = open_page(&format!("page_newer-{theme}"), SIZE, themed(theme, with("• Twice as fast\n• The values can be copied")), tabbed());
        h.get_by_label("What is new?").click();
        h.run_steps(30);
        results.add(h.try_snapshot(format!("program_newer_{theme}")));
    }
}

/// What went wrong: a program that does not end, one without its exe that can be loaded again, both at once, and the last
/// crash – as large as usual, and in the smallest window with the text twice as large.
#[test]
fn pictures_of_what_went_wrong() {
    let mut results = egui_kittest::SnapshotResults::new();
    for theme in ["dark", "light"] {
        let mut shot = |name: &str, size, library: Library| {
            let has_page = library.programs[0].run.running == Some(true) || !library.programs[0].files.start_missing;
            let (mut h, _agent) = open(&format!("{name}-{theme}"), size, themed(theme, library), Some("frame_demo"));
            if has_page {
                // It is of no interest here: it has arrived and is empty.
                let mut s = lock(&h.state().shared);
                s.page = PageLink { id: "frame_demo".into(), serial: s.page.serial + 1, page: Some(Page::default()), connecting: true, ran: true, ..Default::default() };
            }
            h.run_steps(4);
            if h.ctx.zoom_factor() > 1.0 {
                h.get_by_role_and_label(Role::Button, "End by force").scroll_to_me();
                h.run_steps(20);
            }
            results.add(h.try_snapshot(format!("{name}_{theme}")));
        };
        let crashed = || Run { crashed: true, ..stopped() };
        shot("wrong_stuck", SIZE, stuck(with_source(stopped(), all_files())));
        shot("wrong_fetch", SIZE, library(vec![with_source(stopped(), gone())]));
        shot("wrong_all", SIZE, all_wrong(running("52 °C"), 1.0));
        shot("wrong_all_small", SMALLEST, all_wrong(crashed(), 1.0));
        shot("wrong_all_200", SMALLEST, all_wrong(crashed(), 2.0));
    }
}
