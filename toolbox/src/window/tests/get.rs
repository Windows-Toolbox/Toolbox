//! "Get programs". Nothing here loads anything: the test plays the agent.

use super::*;

const WAIT: &str = "One at a time – the other buttons wait until it is done.";

/// The answer to `Ask::Catalog`.
fn answer(h: &mut Window, list: Result<Vec<Offer>, String>) {
    lock(&h.state().shared).catalog = Some(list);
    h.run_steps(4);
}

/// These programs can be updated: they name where their releases are, and the agent has looked at them.
fn updatable(library: &mut Library, ids: &[&str]) {
    for entry in library.programs.iter_mut().filter(|e| ids.contains(&e.manifest.id.as_str())) {
        entry.manifest.repository = Some("o/r".into());
        entry.manifest.update_key = Some(kit::update::KEY.into());
        entry.files.looked = true;
    }
}

/// What stands on the page (not in the bar at the left) under these names, from the top.
fn order(h: &Window, names: &[&str]) -> Vec<String> {
    let bar = h.get_by_role_and_label(Role::Tab, "Overview").rect().max.x;
    let mut found: Vec<(f32, String)> = names.iter().flat_map(|name| h.query_all_by_role_and_label(Role::Label, name).map(|n| (n.rect(), name.to_string()))).filter(|(r, _)| r.min.x > bar).map(|(r, name)| (r.min.y, name)).collect();
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    found.into_iter().map(|(_, name)| name).collect()
}

/// The words of a label or a button.
fn words(node: &egui_kittest::Node) -> String {
    let node = node.accesskit_node();
    node.label().or_else(|| node.value()).unwrap_or_default()
}

fn disabled(h: &Window, name: &str) -> bool {
    h.get_by_role_and_label(Role::Button, name).accesskit_node().is_disabled()
}

#[test]
fn the_list_loads_fails_and_comes() {
    let (mut h, agent) = open("get", SIZE, library(collection()), None);
    go(&mut h, "Get programs");
    assert!(says(&h, "Loading the list from GitHub …"));
    answer(&mut h, Err("GitHub cannot be reached – is this PC online?".into()));
    assert!(says(&h, "The list could not be loaded: GitHub cannot be reached – is this PC online?") && !says(&h, "Loading the list"));
    click(&mut h, Role::Button, "Try again");
    assert!(says(&h, "Loading the list from GitHub …") && !says(&h, "could not be loaded"));
    answer(&mut h, Ok(vec![]));
    assert!(says(&h, "The list is empty.") && !says(&h, "Loading the list"));
    go(&mut h, "Get programs");
    answer(&mut h, Ok(vec![offer("game", "Game"), offer("new_one", "New one"), offer("cube_game", "Cube Game")]));
    assert!(says(&h, "What it does") && !says(&h, "The list is empty."));
    click(&mut h, Role::Button, "New one: Get");
    let catalog = Some(Ask::Catalog);
    assert_eq!([agent.read(), agent.read(), agent.read(), agent.read()], [catalog.clone(), catalog.clone(), catalog, Some(Ask::Get { id: "new_one".into() })]);

    change(&mut h, |l| drop(l.updating.insert("new_one".into(), Updating::Installing("1.0".into()))));
    assert!(says(&h, "Installing version 1.0 …") && h.query_by_label("New one: Get").is_none());
    // It is on the list now; the agent says `show`, and the window goes to its page.
    change(&mut h, |l| {
        l.updating.clear();
        l.programs.push(entry("C:\\Nowhere\\New", r#"{"id":"new_one","name":"New one","exe":"N.exe"}"#, Run::default()));
    });
    show(&mut h, Some("new_one"));
    assert_eq!(h.state().place, program_page("new_one"));
}

/// Only a click loads the list: not the window's start, not a change of the library, not a `show`.
#[test]
fn the_list_is_loaded_by_a_click_only() {
    let (mut h, agent) = open("get_click", SIZE, library(collection()), None);
    go(&mut h, "Settings");
    h.state().ask(Ask::Start { id: "before".into() });
    go(&mut h, "Get programs");
    answer(&mut h, Ok(all_released()));
    change(&mut h, |l| l.programs.truncate(1));
    show(&mut h, None);
    assert!(says(&h, "Screen Zones"), "the list is still there");
    h.state().ask(Ask::Start { id: "after".into() });
    assert_eq!([agent.read(), agent.read(), agent.read()], [Some(Ask::Start { id: "before".into() }), Some(Ask::Catalog), Some(Ask::Start { id: "after".into() })]);
}

#[test]
fn the_programs_stand_in_their_groups() {
    let (mut h, _agent) = open("get_groups", SIZE, library(vec![]), None);
    go(&mut h, "Get programs");
    answer(&mut h, Ok(all_released()));
    let all = ["TOOLS", "Screen Zones", "Hardware Monitor", "Steam Shortcuts", "GAMES", "Cube Game", "Last Bastion", "EXTRAS", "Discord Plus", "Multiclaude", "MUSIC"];
    assert_eq!(order(&h, &all), all[..10]);
    assert_eq!(h.get_all_by_role(Role::Button).filter(|n| n.accesskit_node().label().is_some_and(|l| l.ends_with(": Get"))).count(), all_released().len());

    // What a listed program says of itself counts for its offer too.
    let json = r#"{"id":"discord_plus","name":"Discord Plus","category":"Music","exe":"D.exe"}"#;
    change(&mut h, |l| l.programs.push(entry("C:\\Nowhere\\D", json, Run::default())));
    assert_eq!(order(&h, &all), ["TOOLS", "Screen Zones", "Hardware Monitor", "Steam Shortcuts", "GAMES", "Cube Game", "Last Bastion", "EXTRAS", "Multiclaude", "MUSIC", "Discord Plus"]);
}

#[test]
fn an_installed_program_is_on_the_list_and_cannot_be_got() {
    let (mut h, _agent) = open("get_listed", SIZE, library(vec![hardware_monitor()]), None);
    go(&mut h, "Get programs");
    answer(&mut h, Ok(all_released()));
    assert!(h.query_by_label("Hardware Monitor: Get").is_none());
    let words: Vec<_> = h.query_all_by_label_contains("on the list").map(|n| n.rect()).collect();
    let name = h.get_all_by_role_and_label(Role::Label, "Hardware Monitor").last().unwrap().rect();
    assert_eq!(words.len(), 1, "only this one");
    assert!(words[0].min.y < name.max.y + 16.0 && words[0].max.y > name.min.y && words[0].min.x > name.max.x, "{:?} beside {name:?}", words[0]);
    // Taken off the list, it can be got again.
    change(&mut h, |l| l.programs.clear());
    assert!(!disabled(&h, "Hardware Monitor: Get") && !says(&h, "on the list"));
}

/// The badges: under the description of the program they belong to, one line each, marked by a shape and not by the colour
/// alone.
#[test]
fn what_a_program_needs_stands_under_its_description() {
    let (mut h, _agent) = open("get_needs", [SIZE[0], 1000.0], library(vec![]), None);
    go(&mut h, "Get programs");
    answer(&mut h, Ok(all_released()));
    let all = [
        "Hardware Monitor", "asks once for admin rights (for the driver PawnIO)",
        "Steam Shortcuts", "needs Steam",
        "Cube Game",
        "Discord Plus", "needs Discord on this PC", "has to be set up once, about 3 minutes",
        "Multiclaude", "needs Claude Code and two Claude subscriptions",
    ];
    assert_eq!(order(&h, &all), all);
    let warn = h.ctx.global_style().visuals.warn_fg_color;
    let diamonds = |h: &Window| h.output().shapes.iter().filter(|s| matches!(&s.shape, egui::Shape::Path(p) if p.points.len() == 4 && p.fill == warn)).count();
    assert_eq!(diamonds(&h), 5, "a shape for each line");
    let place = |h: &Window, name: &str| h.get_by_role_and_label(Role::Label, name).rect();
    let description = h.query_all_by_label_contains("Extensions for Discord").next().unwrap().rect();
    let lines = [place(&h, all[6]), place(&h, all[7])];
    assert!(description.max.y <= lines[0].min.y && lines[0].max.y <= lines[1].min.y, "{description:?}, {lines:?}");
    assert!(lines.iter().all(|line| line.min.x == description.min.x), "{description:?}, {lines:?}");

    // On the list already: it needs the same.
    change(&mut h, |l| l.programs.push(hardware_monitor()));
    assert!(says(&h, "on the list") && says(&h, all[1]));
    assert_eq!(diamonds(&h), 5);

    // What the signed list says wins over the table, also that nothing is needed.
    let mut list = all_released();
    list.retain(|o| ["discord_plus", "cube_game"].contains(&o.id.as_str()));
    for offer in &mut list {
        offer.needs = Some(if offer.id == "cube_game" { vec!["needs a mouse".into()] } else { vec![] });
    }
    answer(&mut h, Ok(list));
    assert!(says(&h, "needs a mouse") && !says(&h, "needs Discord") && !says(&h, "has to be set up once"));
    assert_eq!(diamonds(&h), 1);
}

/// Every text and button of the page stays where it is while a program is got, whatever the step – only what stands at
/// the program itself changes.
#[test]
fn nothing_moves_when_get_becomes_a_step() {
    for (name, size, zoom) in [("get_step", SIZE, 1.0), ("get_step_150", SIZE, 1.5), ("get_step_small", SMALLEST, 1.0), ("get_step_200", SMALLEST, 2.0)] {
        let mut library = library(vec![]);
        library.settings.zoom = zoom;
        let (mut h, _agent) = open(name, size, library, None);
        go(&mut h, "Get programs");
        answer(&mut h, Ok(all_released()));
        // The first line says something else while the others wait.
        let changes = [t!("get.open.hint"), t!("get.wait"), "Discord Plus: Get".into()];
        let places = |h: &Window| -> Vec<_> {
            let nodes = [Role::Label, Role::Button].into_iter().flat_map(|role| h.query_all_by_role(role));
            nodes.map(|n| (words(&n), n.rect())).filter(|(name, _)| !changes.contains(name)).collect()
        };
        let before = places(&h);
        assert!(before.iter().any(|(name, _)| name == "has to be set up once, about 3 minutes") && before.len() > 20, "{name}: {before:?}");
        for step in [Updating::Checking, Updating::Downloading("1.0.0".into()), Updating::Installing("10.10.10".into())] {
            let text = facts::step_text(&step);
            change(&mut h, |l| l.updating = [("discord_plus".to_string(), step)].into());
            let mut now = places(&h);
            let all = now.len();
            now.retain(|(name, _)| *name != text);
            assert_eq!(now.len(), all - 1, "{name}: {text}");
            for ((words, place), (now, then)) in before.iter().zip(&now) {
                // egui rounds the height of a line: far less than a pixel.
                let moved = (place.min - then.min).length().max((place.max - then.max).length());
                assert!(words == now && moved < 0.2, "{name}: {text}: {words:?} at {place:?}, now {now:?} at {then:?}");
            }
            assert_eq!(now.len(), before.len(), "{name}: {text}");
        }
    }
}

/// What is not released yet stands on the list, but cannot be got: the button says so, does nothing, and says why. Three
/// can be got at the first release.
#[test]
fn what_is_not_released_yet_cannot_be_got() {
    let (mut h, agent) = open("get_soon", SIZE, library(vec![]), None);
    go(&mut h, "Get programs");
    answer(&mut h, Ok(first_list()));
    let buttons = |h: &Window, end: &str| {
        let mut names: Vec<String> = h.query_all_by_role(Role::Button).map(|n| words(&n)).filter_map(|w| w.strip_suffix(end).map(str::to_string)).collect();
        names.sort();
        names
    };
    assert_eq!(buttons(&h, ": Get"), ["Cube Game", "Hardware Monitor", "Screen Zones"]);
    let soon = ["Discord Plus", "Last Bastion", "Multiclaude", "Steam Shortcuts"];
    assert_eq!(buttons(&h, ": Coming soon"), soon);
    for name in soon {
        assert!(disabled(&h, &format!("{name}: Coming soon")));
        click(&mut h, Role::Button, &format!("{name}: Coming soon"));
    }
    h.get_by_role_and_label(Role::Button, "Steam Shortcuts: Coming soon").hover();
    h.run_steps(20);
    assert!(says(&h, "This program has not been released yet."));
    click(&mut h, Role::Button, "Cube Game: Get");
    assert_eq!([agent.read(), agent.read()], [Some(Ask::Catalog), Some(Ask::Get { id: "cube_game".into() })], "nothing in between");
    // Whoever has it already sees that instead.
    change(&mut h, |l| l.programs.push(entry("C:\\Nowhere\\S", r#"{"id":"steam_shortcuts","name":"Steam Shortcuts","exe":"S.exe"}"#, Run::default())));
    assert!(says(&h, "on the list") && !buttons(&h, ": Coming soon").contains(&"Steam Shortcuts".to_string()));
}

/// The icon comes from the exe of the installed program; what is not installed has a letter.
#[test]
fn an_installed_program_has_its_icon() {
    let windows = std::env::var("SystemRoot").unwrap();
    let mut installed = entry(&windows, r#"{"id":"explorer","name":"Explorer","exe":"explorer.exe"}"#, Run::default());
    installed.files.exe = Some((1, 1));
    let (mut h, _agent) = open("get_icon", SIZE, library(vec![installed]), None);
    go(&mut h, "Get programs");
    answer(&mut h, Ok(vec![offer("explorer", "Explorer"), offer("new_one", "New one")]));
    let pictures = |h: &Window| h.output().shapes.iter().filter(|s| matches!(&s.shape, egui::Shape::Mesh(m) if m.calc_bounds().width() == 32.0)).count();
    assert_eq!(pictures(&h), 1);
    change(&mut h, |l| l.programs.clear());
    assert_eq!(pictures(&h), 0);
}

/// While one is got or updated – here or on another page – every other button waits, and it is said why.
#[test]
fn one_at_a_time() {
    let mut library = library(collection());
    updatable(&mut library, &["broken"]);
    let (mut h, agent) = open("get_one", SIZE, library, None);
    go(&mut h, "Get programs");
    answer(&mut h, Ok(vec![offer("new_one", "New one"), offer("cube_game", "Cube Game"), offer("broken", "Broken")]));
    assert!(!says(&h, WAIT));
    let place = h.get_by_role_and_label(Role::Button, "Cube Game: Get").rect();

    for (id, others) in [("new_one", &["Cube Game: Get", "Update all"][..]), ("broken", &["Cube Game: Get", "New one: Get", "Update all"]), ("toolbox", &["Cube Game: Get", "New one: Get", "Update all"])] {
        change(&mut h, |l| drop(l.updating.insert(id.into(), Updating::Downloading("2.0".into()))));
        assert!(says(&h, WAIT), "{id}");
        assert!(says(&h, "Loading version 2.0 …"), "{id}");
        for name in others {
            assert!(disabled(&h, name), "{id}: {name}");
            click(&mut h, Role::Button, name);
        }
        assert_eq!(h.get_by_role_and_label(Role::Button, "Cube Game: Get").rect(), place, "{id}: nothing moves");
        change(&mut h, |l| l.updating.clear());
        assert!(!says(&h, WAIT) && !says(&h, "Loading version"), "{id}");
    }
    // None of those clicks was sent; now they count again.
    click(&mut h, Role::Button, "Cube Game: Get");
    assert_eq!([agent.read(), agent.read()], [Some(Ask::Catalog), Some(Ask::Get { id: "cube_game".into() })]);
}

/// Far down the page the line at the top is out of sight: the button itself says why it waits.
#[test]
fn a_waiting_button_says_why() {
    let (mut h, _agent) = open("get_why", SIZE, library(collection()), None);
    go(&mut h, "Get programs");
    answer(&mut h, Ok(vec![offer("new_one", "New one"), offer("cube_game", "Cube Game")]));
    change(&mut h, |l| drop(l.updating.insert("new_one".into(), Updating::Checking)));
    assert_eq!(h.query_all_by_label(WAIT).count(), 1);
    h.get_by_role_and_label(Role::Button, "Cube Game: Get").hover();
    h.run_steps(20);
    assert_eq!(h.query_all_by_label(WAIT).count(), 2);
}

#[test]
fn update_all_is_there_if_something_can_be_updated() {
    let (mut h, agent) = open("get_update", SIZE, library(collection()), None);
    go(&mut h, "Get programs");
    assert!(h.query_by_label("Update all").is_none());
    // Built here: it names its source, but its new version comes with build.ps1.
    change(&mut h, |l| {
        updatable(l, &["broken"]);
        l.programs[1].files.built = true;
    });
    assert!(h.query_by_label("Update all").is_none());
    // What the agent has seen counts: the window does not look at the disk, where this folder is one with sources.
    change(&mut h, |l| {
        l.programs[1].files.built = false;
        l.programs[1].home = env!("CARGO_MANIFEST_DIR").into();
    });
    click(&mut h, Role::Button, "Update all");
    assert_eq!([agent.read(), agent.read()], [Some(Ask::Catalog), Some(Ask::UpdateAll)]);
}

/// "Update all" goes from one program to the next, the Toolbox last. Each is named, also before the list is there and for
/// programs that are not on it.
#[test]
fn update_all_shows_how_far_each_program_is() {
    let mut library = library(collection());
    updatable(&mut library, &["game", "broken"]);
    let (mut h, _agent) = open("get_progress", SIZE, library, None);
    go(&mut h, "Get programs");
    for (id, step, text) in [
        ("game", Updating::Checking, "Game: Looking for updates …"),
        ("broken", Updating::Installing("1.1".into()), "Broken: Installing version 1.1 …"),
        ("toolbox", Updating::Downloading("2.0".into()), "Windows Toolbox: Loading version 2.0 …"),
    ] {
        change(&mut h, |l| l.updating = [(id.to_string(), step)].into());
        assert!(says(&h, text), "{text}");
        let steps = [": Looking for", ": Installing", ": Loading"].map(|step| h.query_all_by_label_contains(step).count());
        assert_eq!(steps.iter().sum::<usize>(), 1, "{text}");
    }
    change(&mut h, |l| l.updating.clear());
    assert!(!says(&h, "Loading version"));
}

/// Smallest window, text twice as large: the button goes below the text, and all of it is on the page.
#[test]
fn it_fits_a_narrow_window() {
    let mut library = library(vec![hardware_monitor()]);
    library.settings.zoom = 2.0;
    updatable(&mut library, &["hardware_monitor"]);
    let (mut h, _agent) = open("get_narrow", SMALLEST, library, None);
    go(&mut h, "Get programs");
    answer(&mut h, Ok(all_released()));
    change(&mut h, |l| drop(l.updating.insert("screen_zones".into(), Updating::Installing("10.10.10".into()))));
    let (screen, bar) = (h.ctx.content_rect(), h.get_by_role_and_label(Role::Tab, "Overview").rect().max.x);
    let page: Vec<_> = [Role::Label, Role::Button].into_iter().flat_map(|role| h.query_all_by_role(role)).map(|n| (n.rect(), words(&n))).filter(|(r, _)| r.min.x > bar).collect();
    assert!(page.len() > 20, "{}", page.len());
    assert!(page.iter().any(|(_, name)| name == "needs Claude Code and two Claude subscriptions"), "what a program needs is there");
    for (rect, name) in page {
        assert!(rect.max.x <= screen.max.x, "{name:?} at {rect:?}, the window ends at {}", screen.max.x);
    }
}

#[test]
fn pictures() {
    let mut results = egui_kittest::SnapshotResults::new();
    for theme in ["dark", "light"] {
        let mut library = themed(theme, library(vec![hardware_monitor(), collection().remove(2)]));
        updatable(&mut library, &["hardware_monitor"]);
        let mut shot = |name: &str, size, library: Library, list: Result<Vec<Offer>, String>| {
            let (mut h, _agent) = open(&format!("{name}-{theme}"), size, library, None);
            h.state_mut().place = Place::Get;
            h.state_mut().get.list = Some(list);
            h.run_steps(4);
            results.add(h.try_snapshot(format!("{name}_{theme}")));
        };
        shot("get", SIZE, library.clone(), Ok(first_list()));
        let mut busy = library.clone();
        busy.updating.insert("screen_zones".into(), Updating::Downloading("1.0.0".into()));
        shot("get_busy", SIZE, busy, Ok(first_list()));
        shot("get_failed", SIZE, library.clone(), Err("GitHub cannot be reached – is this PC online?".into()));
        library.settings.zoom = 2.0;
        // Higher than the smallest window, or only the first line of a program would be seen.
        shot("get_narrow", [SMALLEST[0], 900.0], library, Ok(first_list()));
    }
}
