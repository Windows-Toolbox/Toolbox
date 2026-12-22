//! A program's page: its connection, what is typed and clicked on it, its pictures.

use super::*;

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
/// the program it was typed for, before its connection is closed, and not to the script shown next.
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
    for (name, place) in [("only_overview", "Overview"), ("only_get", "Get programs"), ("only_settings", "Settings"), ("only_script", "Rayman"), ("only_exe", "Game")] {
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

/// A script's page has no text field today; if it gets one, its text is an option to save.
#[test]
fn what_a_scripts_page_sends_is_an_option() {
    let (h, agent) = open("option", SIZE, library(collection()), None);
    h.state().send_from_page("rayman", Kind::Script, vec![Command::Set { key: "Pos".into(), value: "Left".into() }]);
    assert_eq!(agent.read::<Ask>(), Some(Ask::SetOption { id: "rayman".into(), name: "Pos".into(), value: "Left".into() }));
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

/// Every click in the frame reaches the agent.
#[test]
fn the_frame_s_buttons_reach_the_agent() {
    let (mut h, agent) = open("frame", SIZE, library(vec![demo_background()]), Some("frame_demo"));
    let id = || "frame_demo".to_string();
    click(&mut h, Role::Button, "Stop");
    click(&mut h, Role::Switch, "Start with Windows");
    click(&mut h, Role::Switch, "Restart after a crash");
    click(&mut h, Role::Button, "More");
    click(&mut h, Role::Button, "Restart");
    click(&mut h, Role::Button, "More");
    click(&mut h, Role::Button, "Remove from the list …");
    h.run_steps(4);
    click_slowly(&mut h, "Cancel", false);
    click(&mut h, Role::Button, "More");
    click(&mut h, Role::Button, "Remove from the list …");
    h.run_steps(4);
    click_slowly(&mut h, "Remove from the list", false);
    let expected = [
        Ask::Stop { id: id() },
        Ask::Autostart { id: id(), on: true },
        Ask::RestartAfterCrash { id: id(), on: true },
        Ask::Restart { id: id() },
        Ask::Remove { stored: "C:\\Nowhere\\Demo".into() },
    ];
    for ask in expected {
        assert_eq!(agent.read::<Ask>(), Some(ask));
    }
}

/// A kit program that stays in the background, so it has both switches. Its page does not come.
fn demo_background() -> Entry {
    let mut demo = demo("frame_demo");
    demo.manifest.background = true;
    demo
}

/// After three attempts without a page: "Try again" starts anew.
#[test]
fn a_page_that_does_not_come_can_be_asked_for_again() {
    let (mut h, _agent) = open("retry", SIZE, library(vec![demo_background()]), Some("frame_demo"));
    // As if a fourth attempt were not made: the last one failed.
    let failed = |h: &Window| {
        let mut s = lock(&h.state().shared);
        let serial = s.page.serial + 1;
        s.page = PageLink { id: "frame_demo".into(), serial, tries: 3, lost: Some(Instant::now()), ..Default::default() };
    };
    failed(&h);
    h.run_steps(4);
    assert!(says(&h, "The program did not send its page."));
    click(&mut h, Role::Button, "Try again");
    assert!(lock(&h.state().shared).page.tries < 3);
    assert!(!says(&h, "The program did not send its page."));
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
        let page = Page { blocks: vec![Block::Section { open: true, tab: String::new(), title: "Section".into(), blocks: vec![Block::Switch { label: "Switch".into(), key: "on".into(), value: true }] }] };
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
