use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

use super::*;
use crate::library::{Missing, Run, Settings};
use kit::manifest::Manifest;
use kit::page::Block;

fn entry(folder: &str, json: &str, run: Run) -> Entry {
    let manifest = Manifest::parse(json).unwrap();
    let kind = manifest.kind();
    let options = manifest.options.iter().map(|(name, option)| (name.clone(), option.default.clone())).collect();
    Entry { stored: folder.into(), folder: folder.into(), home: folder.into(), manifest, kind, options, run, autostart: None }
}

/// DESIGN.md 13: the drawing, without a window. Every kind of program, running, stopped and crashed, the gear
/// with everything it can show, the empty library, dark and light – each is drawn into memory. What must hold:
/// nothing panics, and the window chooses a sensible page by itself.
#[test]
fn every_page_is_drawn_without_a_window() {
    let id = format!("toolbox-window-test-{}", std::process::id());
    let server = ipc::Server::bind(&id).unwrap();
    let agent = ipc::connect(&id).unwrap();
    let _agent_side = server.accept().unwrap();
    i18n::load(include_str!("../../assets/i18n.json"));

    let running = Run { running: Some(true), text: "52 °C".into(), ..Default::default() };
    let crashed = Run { running: Some(false), crashed: true, ..Default::default() };
    let programs = vec![
        entry("C:\\Nowhere\\Monitor", r#"{"id":"monitor","name":{"de":"Monitor","en":"Monitor"},"version":"2.0","category":{"de":"Allgemein","en":"General"},"description":"Temperatures","exe":"M.exe","protocol":1,"background":true}"#, running.clone()),
        entry("C:\\Nowhere\\Crashed", r#"{"id":"crashed","name":"Crashed","exe":"C.exe","protocol":1}"#, crashed),
        entry("C:\\Nowhere\\Rayman", r#"{"id":"rayman","name":"Rayman","category":"Games","run":"r.ps1","hint":"Set the game to windowed mode first.","button":{"de":"Spielen","en":"Play"},"options":{"Pos":{"values":["Left","Center"],"default":"Center"}}}"#, Run { running: Some(false), ..Default::default() }),
        entry("C:\\Nowhere\\Game", r#"{"id":"game","name":"Game","category":"Games","exe":"G.exe"}"#, running),
        // "Start with Windows": switched off in Task Manager, and an entry that starts another copy.
        Entry { autostart: Some(kit::autostart::Entry { state: Autostart::DisabledByWindows, target: Some("C:\\Nowhere\\Plus\\P.exe".into()) }), ..entry("C:\\Nowhere\\Plus", r#"{"id":"plus","name":"Plus","exe":"P.exe","protocol":1,"background":true}"#, Run::default()) },
        Entry { autostart: Some(kit::autostart::Entry { state: Autostart::On, target: Some(std::env::current_exe().unwrap()) }), ..entry("C:\\Nowhere\\Other", r#"{"id":"other","name":"Other","exe":"O.exe","protocol":1,"background":true}"#, Run::default()) },
    ];
    let missing = vec![
        Missing { stored: "..\\Gone".into(), folder: "C:\\Gone".into(), problem: Problem::NotFound },
        Missing { stored: "..\\Broken".into(), folder: "C:\\Broken".into(), problem: Problem::Broken("expected value at line 1".into()) },
        Missing { stored: "..\\Twice".into(), folder: "C:\\Twice".into(), problem: Problem::SameId("Monitor".into()) },
    ];
    let library = |programs: &[Entry], theme: &str| Arc::new(Library { settings: Settings { language: "en".into(), theme: theme.into(), zoom: 1.0, ..Default::default() }, programs: programs.to_vec(), missing: missing.clone(), folder: "C:\\Nowhere\\Toolbox\\dist".into(), data: "C:\\Nowhere\\Toolbox\\dist\\data".into(), updating: Default::default(), own: Default::default() });

    for theme in ["dark", "light"] {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let mut app = App { shared: shared.clone(), agent: agent.clone(), look: None, zoom_changed: None, zoom_exact: 1.0, selected: None, wanted: None, tab: String::new(), gear: false, view: PageView::default(), viewed: None, toast: Toast::default(), conflicts: vec![], picking: Arc::new(AtomicBool::new(false)), catalog_open: false, catalog: None, plan: None, traces: None, first_frame: true };
        let ctx = egui::Context::default();
        let draw = |app: &mut App| ctx.run_ui(Default::default(), |ui| app.frame(ui)).textures_delta.clear();

        // Before the agent has said anything, and with nothing on the list.
        draw(&mut app);
        lock(&shared).library = Some(library(&[], theme));
        draw(&mut app);
        assert_eq!((app.selected.as_deref(), app.look.as_ref().map(|l| l.theme.as_str())), (None, Some(theme)));

        // With programs: the first one is chosen, its category is the tab.
        lock(&shared).library = Some(library(&programs, theme));
        draw(&mut app);
        assert_eq!((app.selected.as_deref(), app.tab.as_str()), (Some("monitor"), "General"));
        // "General" stays the first tab even when a game stands first on the list.
        let mut games_first = programs.clone();
        games_first.rotate_left(2);
        assert_eq!(tabs(&library(&games_first, theme)), ["General", "Games"]);
        // A kit program whose page has arrived – with a block this Toolbox does not know.
        {
            let mut s = lock(&shared);
            s.page.page = Some(Page { blocks: vec![Block::Section { open: true, tab: String::new(), title: "Section".into(), blocks: vec![Block::Switch { label: "Switch".into(), key: "on".into(), value: true }, Block::Unknown] }] });
            s.toasts.push(("Saved".into(), false));
        }
        draw(&mut app);
        // Each program in turn; `show <id>` from the agent chooses the page and its tab.
        for e in &programs {
            lock(&shared).show = Some(Some(e.id().to_string()));
            draw(&mut app);
            assert_eq!((app.selected.as_deref(), app.tab.as_str()), (Some(e.id()), category(e)));
            draw(&mut app);
        }
        // An update under way – on a page and for the Toolbox in the gear – and one program that can be updated.
        {
            let mut updating = library(&programs, theme);
            let u = Arc::make_mut(&mut updating);
            u.updating.insert("monitor".into(), Updating::Downloading("2.1".into()));
            u.updating.insert(library::OWN_ID.into(), Updating::Checking);
            u.programs[1].manifest.repository = Some("Windows-Toolbox/Crashed".into());
            u.programs[1].manifest.update_key = Some(kit::update::KEY.into());
            lock(&shared).library = Some(updating);
            for id in ["monitor", "crashed"] {
                lock(&shared).show = Some(Some(id.into()));
                draw(&mut app);
            }
            app.gear = true;
            draw(&mut app);
            // "Get programs": loading, failed, and loaded – one program on the list already, one being got.
            app.catalog_open = true;
            draw(&mut app);
            lock(&shared).catalog = Some(Err("GitHub cannot be reached".into()));
            draw(&mut app);
            let offer = |id: &str| Offer { id: id.into(), name: id.into(), description: "What it does".into(), repository: "o/r".into(), update_key: kit::update::KEY.into() };
            lock(&shared).catalog = Some(Ok(vec![offer("monitor"), offer("new_one"), offer("other_one")]));
            Arc::make_mut(lock(&shared).library.as_mut().unwrap()).updating.insert("new_one".into(), Updating::Installing("1.0".into()));
            draw(&mut app);
            assert!(matches!(&app.catalog, Some(Ok(list)) if list.len() == 3));
            app.gear = false;
            app.catalog_open = false;
        }
        // The gear with everything M6 shows: the Toolbox's own switches (on, switched off by Windows, another
        // copy's), "Restart after a crash" that gave up, an import to confirm, Clean up and Uninstall all.
        {
            let mut own = library(&programs, theme);
            let u = Arc::make_mut(&mut own);
            u.own = crate::system::Own { exe: "C:\\Nowhere\\Toolbox.exe".into(), autostart: kit::autostart::Entry { state: Autostart::DisabledByWindows, target: Some("C:\\Nowhere\\Toolbox.exe".into()) }, shortcut: Some(std::env::current_exe().unwrap()) };
            u.settings.restart_after_crash = vec!["monitor".into()];
            u.programs[0].run.gave_up = true;
            lock(&shared).library = Some(own);
            lock(&shared).show = Some(Some("monitor".into()));
            draw(&mut app);
            app.gear = true;
            let plan = Plan { file: "C:\\Backup.zip".into(), toolbox: true, programs: vec!["Monitor".into()], skipped: vec!["Gone".into()] };
            lock(&shared).plan = Some(Ok(plan));
            lock(&shared).traces = Some((false, vec![Trace::Autostart { id: "gone".into(), target: Some("C:\\Gone\\G.exe".into()) }, Trace::Shortcut { path: "C:\\S.lnk".into(), target: None }]));
            draw(&mut app);
            assert!(app.plan.is_some() && app.traces.is_some());
            lock(&shared).plan = Some(Err("this zip holds no exported settings".into()));
            lock(&shared).traces = Some((true, vec![]));
            draw(&mut app);
            lock(&shared).imported = true;
            draw(&mut app);
            assert_eq!(app.look.as_ref().map(|l| l.theme.as_str()), Some(theme), "after an import the look comes from the library");
            app.gear = false;
        }
        // A tab that lost its last program: the window moves on by itself.
        lock(&shared).library = Some(library(&programs[..4], theme));
        draw(&mut app);
        assert_eq!(app.tab, "General");

        // The gear, with a question from "Add program…" and the folders that show no program.
        lock(&shared).added = Some(Added { conflicts: vec![Conflict { name: "Game".into(), listed: "C:\\Nowhere\\Game".into(), new: "D:\\Copy\\Game".into() }], ..Default::default() });
        draw(&mut app);
        assert!(app.gear && app.conflicts.len() == 1, "a conflict opens the gear, where it is asked about");
        draw(&mut app);

        // The agent ends: the window is asked to close.
        lock(&shared).closed = true;
        draw(&mut app);
    }
}

// ---------- pictures and clicks ----------

/// The window with these programs, drawn into memory, and the agent's end of its pipe. Every path and number in it
/// is made up, so the pictures are the same in every run. `page`: the first program's page, as if it had arrived.
fn harness(name: &str, theme: &str, size: [f32; 2], programs: Vec<Entry>, page: Option<Page>) -> (Harness<'static, App>, Arc<Conn>) {
    harness_with(name, theme, size, programs, page, true)
}

/// `named`: every picture checks that everything in it has a name for a screen reader.
fn harness_with(name: &str, theme: &str, size: [f32; 2], programs: Vec<Entry>, page: Option<Page>, named: bool) -> (Harness<'static, App>, Arc<Conn>) {
    let id = format!("toolbox-picture-{name}-{}", std::process::id());
    let server = ipc::Server::bind(&id).unwrap();
    let agent = ipc::connect(&id).unwrap();
    let agent_side = server.accept().unwrap();
    i18n::load(include_str!("../../assets/i18n.json"));
    // `connecting` keeps the window from looking for the program, which does not exist.
    let page = page.map(|page| PageLink { id: programs[0].id().to_string(), page: Some(page), connecting: true, ..Default::default() }).unwrap_or_default();
    let library = Library {
        settings: Settings { language: "en".into(), theme: theme.into(), zoom: 1.0, ..Default::default() },
        programs,
        missing: vec![],
        folder: "C:\\Nowhere\\Toolbox".into(),
        data: "C:\\Nowhere\\Toolbox\\data".into(),
        updating: Default::default(),
        own: Default::default(),
    };
    let shared = Arc::new(Mutex::new(Shared { library: Some(Arc::new(library)), page, ..Default::default() }));
    let app = App { shared, agent, look: None, zoom_changed: None, zoom_exact: 1.0, selected: None, wanted: None, tab: String::new(), gear: false, view: PageView::default(), viewed: None, toast: Toast::default(), conflicts: vec![], picking: Arc::new(AtomicBool::new(false)), catalog_open: false, catalog: None, plan: None, traces: None, first_frame: true };
    // The symbols (●, ⚠ …) come from the Windows fonts, as in the real window.
    let fonts = |ctx: &egui::Context| ctx.add_font_provider(Arc::new(egui_system_font_provider::SystemFontProvider::new()));
    let mut harness = Harness::builder().with_size(size).with_pixels_per_point(1.0).with_context_setup(fonts).with_accessibility_check(named).build_eframe(|_| app);
    harness.run_steps(4);
    (harness, agent_side)
}

/// Programs without a page of their own – a kit program's would show a spinner, and every picture would differ.
fn collection() -> Vec<Entry> {
    let stopped = Run { running: Some(false), ..Default::default() };
    vec![
        entry("C:\\Nowhere\\Game", r#"{"id":"game","name":"Game","version":"1.2","description":"A plain exe","exe":"G.exe"}"#, Run { running: Some(true), ..Default::default() }),
        entry("C:\\Nowhere\\Broken", r#"{"id":"broken","name":"Broken","exe":"B.exe"}"#, Run { crashed: true, ..stopped.clone() }),
        entry("C:\\Nowhere\\Rayman", r#"{"id":"rayman","name":"Rayman","category":"Games","run":"r.ps1","hint":"Set the game to windowed mode first.","button":{"de":"Spielen","en":"Play"},"options":{"Pos":{"values":["Left","Center"],"default":"Center"}}}"#, stopped),
    ]
}

/// A running kit program with this id.
fn demo(id: &str) -> Entry {
    let json = format!(r#"{{"id":"{id}","name":"Demo","version":"1.0","description":"Shows its page","exe":"D.exe","protocol":1}}"#);
    entry("C:\\Nowhere\\Demo", &json, Run { running: Some(true), ..Default::default() })
}

fn page(json: &str) -> Page {
    let page: Page = serde_json::from_str(json).unwrap();
    assert!(!page.blocks.contains(&Block::Unknown), "the test's page is wrong");
    page
}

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

/// The pictures lie in `tests\snapshots\`. After a wanted change: run the tests with the environment variable
/// `UPDATE_SNAPSHOTS=1`, then look at the pictures git shows as changed.
#[test]
fn pictures() {
    let mut results = egui_kittest::SnapshotResults::new();
    for theme in ["dark", "light"] {
        let (mut h, _agent) = harness(&format!("programs-{theme}"), theme, [980.0, 640.0], collection(), None);
        results.add(h.try_snapshot(format!("exe_{theme}")));
        for id in ["broken", "rayman"] {
            lock(&h.state().shared).show = Some(Some(id.into()));
            h.run_steps(4);
            results.add(h.try_snapshot(format!("{id}_{theme}")));
        }

        let run = Run { running: Some(true), text: "52 °C".into(), gave_up: true, ..Default::default() };
        let monitor = entry("C:\\Nowhere\\Monitor", r#"{"id":"monitor","name":"Monitor","version":"2.0","description":"Temperatures","exe":"M.exe","protocol":1,"background":true}"#, run);
        let monitor = Entry { autostart: Some(kit::autostart::Entry { state: Autostart::DisabledByWindows, target: Some("C:\\Nowhere\\Monitor\\M.exe".into()) }), ..monitor };
        let page = Page { blocks: vec![Block::Section { open: true, tab: String::new(), title: "Section".into(), blocks: vec![Block::Switch { label: "Switch".into(), key: "on".into(), value: true }] }] };
        let (mut h, _agent) = harness(&format!("page-{theme}"), theme, [980.0, 640.0], vec![monitor], Some(page));
        results.add(h.try_snapshot(format!("kit_{theme}")));

        // A kit program's own page: every kind of block, tabs, the question of a button.
        for (name, height, page) in [("blocks", 1500.0, every_block()), ("tabs", 640.0, tabbed())] {
            // The sort menu of the block `list` has no name yet (kit\src\ui\page\list.rs); with one, check it here too.
            let named = name != "blocks";
            let (mut h, _agent) = harness_with(&format!("{name}-{theme}"), theme, [980.0, height], vec![demo("demo")], Some(page), named);
            results.add(h.try_snapshot(format!("{name}_{theme}")));
            if name == "tabs" {
                h.get_by_label("Delete").click();
                h.run_steps(30);
                results.add(h.try_snapshot(format!("question_{theme}")));
            }
        }

        let (mut h, _agent) = harness(&format!("gear-{theme}"), theme, [980.0, 1150.0], collection(), None);
        let offer = |id: &str, name: &str| Offer { id: id.into(), name: name.into(), description: "What it does".into(), repository: "o/r".into(), update_key: kit::update::KEY.into() };
        let app = h.state_mut();
        app.gear = true;
        app.catalog_open = true;
        app.catalog = Some(Ok(vec![offer("game", "Game"), offer("new_one", "New one")]));
        app.plan = Some(Ok(Plan { file: "C:\\Nowhere\\Backup.zip".into(), toolbox: true, programs: vec!["Game".into()], skipped: vec!["Gone".into()] }));
        app.traces = Some((false, vec![Trace::Autostart { id: "gone".into(), target: Some("C:\\Nowhere\\Gone.exe".into()) }]));
        h.run_steps(4);
        results.add(h.try_snapshot(format!("gear_{theme}")));

        let (mut h, _agent) = harness(&format!("welcome-{theme}"), theme, [980.0, 640.0], vec![], None);
        results.add(h.try_snapshot(format!("welcome_{theme}")));
    }
}

/// Real clicks: the tabs, the list and the gear change what is shown; the frame's buttons reach the agent.
#[test]
fn clicks() {
    fn click(h: &mut Harness<'static, App>, label: &str) {
        h.get_by_label(label).click();
        h.run_steps(4);
    }
    let (mut h, agent) = harness("clicks", "dark", [980.0, 640.0], collection(), None);
    assert_eq!(h.state().selected.as_deref(), Some("game"));
    click(&mut h, "Broken");
    assert_eq!(h.state().selected.as_deref(), Some("broken"));
    click(&mut h, "Games");
    assert_eq!((h.state().tab.as_str(), h.state().selected.as_deref()), ("Games", Some("rayman")));
    click(&mut h, "Settings");
    assert!(h.state().gear);
    click(&mut h, "Settings");
    assert!(!h.state().gear);
    click(&mut h, "Remove from the list");
    assert_eq!(agent.read::<Ask>(), Some(Ask::Remove { stored: "C:\\Nowhere\\Rayman".into() }));
}

/// Both ends of the connection between the window and the program whose page is shown.
fn page_conn(id: &str) -> (Arc<Conn>, Arc<Conn>) {
    let server = ipc::Server::bind(id).unwrap();
    let window = ipc::connect(id).unwrap();
    (window, server.accept().unwrap())
}

/// The window with a text field on the demo's page, "Annax" typed into it, and the ends of the agent and the program.
fn typing(name: &str) -> (Harness<'static, App>, Arc<Conn>, Arc<Conn>) {
    let id = format!("window_{name}_{}", std::process::id());
    let field = page(r#"{"blocks":[{"type":"entry","label":"Name","key":"name","value":"Anna"}]}"#);
    let programs = [vec![demo(&id)], collection()].concat();
    let (mut h, agent) = harness(name, "dark", [980.0, 640.0], programs, Some(field));
    let (window, program) = page_conn(&id);
    lock(&h.state().shared).page.conn = Some(window);
    h.get_by_role(egui::accesskit::Role::TextInput).click();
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
    lock(&h.state().shared).show = Some(Some("rayman".into()));
    h.run_steps(4);
    assert_eq!(h.state().selected.as_deref(), Some("rayman"));
    assert_eq!((program.read::<Command>(), program.read::<Command>()), (typed(), None), "once, then the connection is closed");
    h.get_by_label("Remove from the list").click();
    h.run_steps(4);
    assert_eq!(agent.read::<Ask>(), Some(Ask::Remove { stored: "C:\\Nowhere\\Rayman".into() }), "the agent has heard nothing before");

    let (mut h, _agent, program) = typing("typed_gear");
    h.state_mut().gear = true;
    h.run_steps(4);
    assert_eq!((program.read::<Command>(), program.read::<Command>()), (typed(), None), "the same for the settings");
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
    let (h, agent) = harness("option", "dark", [980.0, 640.0], collection(), None);
    h.state().send_from_page("rayman", Kind::Script, vec![Command::Set { key: "Pos".into(), value: "Left".into() }]);
    assert_eq!(agent.read::<Ask>(), Some(Ask::SetOption { id: "rayman".into(), name: "Pos".into(), value: "Left".into() }));
}

/// The question of a danger button, with the mouse: nothing reaches the program before yes.
#[test]
fn a_danger_button_asks_first() {
    let id = format!("window_ask_{}", std::process::id());
    let (mut h, _agent) = harness("ask", "dark", [980.0, 640.0], vec![demo(&id)], Some(tabbed()));
    let (window, program) = page_conn(&id);
    lock(&h.state().shared).page.conn = Some(window);
    let click = |h: &mut Harness<'static, App>, label: &str, last: bool| {
        let nodes: Vec<_> = h.get_all_by_label(label).collect();
        if last { nodes.last().unwrap().click() } else { nodes[0].click() }
        drop(nodes);
        h.run_steps(8);
    };
    click(&mut h, "Delete", false);
    click(&mut h, "Cancel", false);
    click(&mut h, "Test", false);
    click(&mut h, "Delete", false);
    click(&mut h, "Delete", true);
    drop(h);
    let action = |name: &str, confirmed| Some(Command::Action { name: name.into(), confirmed });
    assert_eq!([program.read(), program.read(), program.read()], [action("test", false), action("delete", true), None]);
}

/// Tab shows where the focus is.
#[test]
fn the_focus_has_a_frame() {
    let (mut h, _agent) = harness("focus", "dark", [980.0, 640.0], collection(), None);
    let framed = |h: &Harness<'static, App>| h.output().shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(r) if r.stroke.width == 2.0 && r.stroke_kind == egui::StrokeKind::Outside));
    assert!(!framed(&h));
    h.key_press(egui::Key::Tab);
    h.run_steps(4);
    assert!(framed(&h));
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
