//! The Overview: what needs attention, the cards, the welcome. The list itself, its order and the five seconds are
//! tested beside it (`window/home.rs`).

use egui::{Rect, ViewportId};
use kit::proto::Health;

use super::*;
use crate::library::Files;

const HEADING: &str = "NEEDS ATTENTION";

/// A running program that warns.
fn warm() -> Entry {
    let mut entry = hardware_monitor();
    entry.run.state = Health::Warn;
    entry.run.text = "CPU 82 °C".into();
    entry
}

/// As if the warning had begun this long ago.
fn warns_since(h: &mut Window, id: &str, ago: Duration) {
    let since = Instant::now().checked_sub(ago).unwrap();
    assert!(h.state_mut().home.unwell.insert(id.into(), since).is_some(), "{id} does not warn");
    h.run_steps(2);
}

/// In how long the window wants to be drawn again, if nothing happens before.
fn next_repaint(h: &Window) -> Duration {
    h.output().viewport_output[&ViewportId::ROOT].repaint_delay
}

fn without_file(mut entry: Entry) -> Entry {
    entry.files = Files { looked: true, start_missing: true, ..Default::default() };
    entry
}

/// The buttons of a program's card: what a screen reader hears after its name. (The bar at the left has tabs.)
fn card_buttons(h: &Window, name: &str) -> Vec<String> {
    let label = |n: egui_kittest::Node| n.accesskit_node().label().unwrap_or_default();
    h.query_all_by_role(Role::Button).filter_map(|n| label(n).strip_prefix(&format!("{name}: ")).map(String::from)).collect()
}

/// How often the page says exactly this, the bar at the left left out.
fn on_the_page(h: &Window, text: &str) -> usize {
    h.query_all_by_label(text).filter(|n| n.rect().min.x > 228.0).count()
}

fn page_links(h: &Window) -> Vec<Rect> {
    h.query_all_by_role(Role::Link).filter(|n| n.accesskit_node().label().is_some_and(|l| l.ends_with(": Page ›"))).map(|n| n.rect()).collect()
}

/// Folders on the list that show no program, for each reason.
fn missing() -> Vec<Missing> {
    vec![
        Missing { stored: "..\\Gone".into(), folder: "C:\\Gone".into(), problem: Problem::NotFound },
        Missing { stored: "..\\Broken".into(), folder: "C:\\Broken".into(), problem: Problem::Broken("expected value at line 1".into()) },
        Missing { stored: "..\\Twice".into(), folder: "C:\\Twice".into(), problem: Problem::SameId("Monitor".into()) },
    ]
}

#[test]
fn a_conflict_is_answered_here() {
    let (mut h, agent) = open("home_conflict", SIZE, library(collection()), None);
    for button in ["Keep the listed one", "Use the new folder"] {
        h.state_mut().home.conflicts = vec![conflict()];
        h.run_steps(4);
        click(&mut h, Role::Button, &format!("Game (D:\\Copy\\Game): {button}"));
        assert!(h.state().home.conflicts.is_empty() && !says(&h, "D:\\Copy\\Game"));
    }
    assert_eq!(agent.read::<Ask>(), Some(Ask::Replace { folder: "D:\\Copy\\Game".into() }), "and nothing for Keep");
}

/// Every folder is gone: nothing is on the list, and the reasons still stand above the welcome.
#[test]
fn broken_folders_stand_above_the_welcome() {
    let (mut h, agent) = open("home_missing", SIZE, Library { missing: missing(), ..library(vec![]) }, None);
    for text in ["C:\\Gone – folder or program.json not found", "C:\\Broken – program.json cannot be read: expected value at line 1", "C:\\Twice – the same program as “Monitor”", "No programs yet"] {
        assert!(says(&h, text), "{text}");
    }
    let place = |h: &Window, text: &str| h.query_all_by_label_contains(text).next().unwrap().rect().min.y;
    assert!(place(&h, "C:\\Twice – ") < place(&h, "No programs yet"));
    click(&mut h, Role::Button, "C:\\Gone: Remove from the list");
    assert_eq!(agent.read::<Ask>(), Some(Ask::Remove { stored: "..\\Gone".into() }), "at once, as ever");
    click(&mut h, Role::Button, "Get programs …");
    assert_eq!((agent.read::<Ask>(), h.state().place.clone()), (Some(Ask::Catalog), Place::Get));
}

/// A script on an old list: said in a sentence, with the ✕ every such folder has.
#[test]
fn a_script_stands_there_with_its_reason() {
    let rayman = kit::manifest::Text::PerLanguage([("de".to_string(), "Rayman (Skript)".to_string()), ("en".to_string(), "Rayman (script)".to_string())].into());
    let script = Missing { stored: "..\\Rayman".into(), folder: "C:\\Rayman".into(), problem: Problem::Script(rayman) };
    let (mut h, agent) = open("home_script", SIZE, Library { missing: vec![script], ..library(collection()) }, None);
    let sentence = "C:\\Rayman – the Toolbox can no longer start the script “Rayman (script)”; its folder stays as it is";
    assert!(says(&h, HEADING) && says(&h, sentence));
    click(&mut h, Role::Button, "C:\\Rayman: Remove from the list");
    assert_eq!(agent.read::<Ask>(), Some(Ask::Remove { stored: "..\\Rayman".into() }));
}

#[test]
fn programs_in_trouble_lead_to_their_page() {
    let mut programs = collection();
    programs[0].run.state = Health::Bad;
    programs[0].run.text = "no signal".into();
    programs[2] = without_file(programs[2].clone());
    let (mut h, _agent) = open("home_trouble", SIZE, library(programs), None);
    let places: Vec<f32> = ["Broken crashed.", "Rayman: C:\\Nowhere\\Rayman\\r.exe is missing.", "Game: no signal"].iter().map(|t| h.get_by_label(t).rect().min.y).collect();
    assert!(places.is_sorted(), "the most urgent first: {places:?}");
    // The first of the two: the notice, not the card.
    h.get_all_by_role_and_label(Role::Link, "Broken: Page ›").next().unwrap().click();
    h.run_steps(4);
    assert_eq!(h.state().place, program_page("broken"));
}

#[test]
fn the_cards_start_and_stop() {
    let programs = vec![demo("demo"), collection().remove(2)];
    let (mut h, agent) = open("home_cards", SIZE, library(programs), None);
    assert!(says(&h, "Running: 1 of 2") && !says(&h, HEADING));
    click(&mut h, Role::Button, "Demo: Stop");
    click(&mut h, Role::Button, "Rayman: Play");
    assert_eq!([agent.read(), agent.read()], [Some(Ask::Stop { id: "demo".into() }), Some(Ask::Start { id: "rayman".into() })]);
    click(&mut h, Role::Link, "Rayman: Page ›");
    assert_eq!(h.state().place, program_page("rayman"));
}

/// Nothing on the list, one folder that cannot be read and one question: both with their buttons, the welcome below.
#[test]
fn the_welcome_stands_below_what_needs_attention() {
    let lost = missing().remove(1);
    let (mut h, agent) = open("home_all_lost", SIZE, Library { missing: vec![lost], ..library(vec![]) }, None);
    h.state_mut().home.conflicts = vec![conflict()];
    h.run_steps(4);
    let y = |text: &str| h.query_all_by_label_contains(text).next().unwrap_or_else(|| panic!("no {text}")).rect().min.y;
    let places = [HEADING, "Use D:\\Copy\\Game instead?", "Keep the listed one", "C:\\Broken – ", "✕", "No programs yet", "Choose a program's folder", "Get programs …"];
    // "✕" is told as what it does.
    let places = places.map(|text| if text == "✕" { h.get_by_role_and_label(Role::Button, "C:\\Broken: Remove from the list").rect().min.y } else { y(text) });
    assert!(places.is_sorted(), "{places:?}");
    assert!(!says(&h, "Running: 0 of 0"));
    // Every button of the welcome; "Add program…" would open a real dialog here.
    assert!(!h.get_by_role_and_label(Role::Button, "Add program…").accesskit_node().is_disabled());
    h.get_by_role_and_label(Role::Button, "Get programs …").hover();
    h.run_steps(20);
    assert!(h.query_all_by_label(&t!("get.open.hint")).next().is_some(), "its hint");
    h.state().picking.store(true, Ordering::SeqCst);
    h.run_steps(2);
    assert!(h.get_by_role_and_label(Role::Button, "Add program…").accesskit_node().is_disabled(), "a dialog is open already");

    click(&mut h, Role::Button, "Game (D:\\Copy\\Game): Use the new folder");
    click(&mut h, Role::Button, "C:\\Broken: Remove from the list");
    assert_eq!([agent.read(), agent.read()], [Some(Ask::Replace { folder: "D:\\Copy\\Game".into() }), Some(Ask::Remove { stored: "..\\Broken".into() })]);
    change(&mut h, |l| l.missing.clear());
    assert!(!says(&h, HEADING) && says(&h, "No programs yet"));
}

/// No heading without something under it.
#[test]
fn only_sections_with_something_in_them() {
    let (mut h, _agent) = open("home_sections", SIZE, library(vec![demo("demo")]), None);
    let headings = |h: &Window| ["TOOLS", "GAMES", "EXTRAS", HEADING].map(|t| h.query_all_by_label(t).count());
    // Once at the left, once on the page.
    assert_eq!(headings(&h), [2, 0, 0, 0]);
    change(&mut h, |l| l.programs = vec![collection().remove(2)]);
    assert_eq!(headings(&h), [0, 2, 0, 0]);
    change(&mut h, |l| l.programs.clear());
    assert_eq!(headings(&h), [0; 4]);
}

/// The same entries on their cards and on their pages: the same button, and a click means the same.
#[test]
fn the_card_has_the_button_of_the_page() {
    let named = |id: &str, mut entry: Entry| {
        entry.manifest.id = id.into();
        entry.manifest.name = format!("P-{id}").as_str().into();
        entry
    };
    let mut all = collection();
    let (named_button, crashed, exe) = (all.remove(2), all.remove(1), all.remove(0));
    let mut stopped = demo("demo");
    stopped.run.running = Some(false);
    let mut gave_up = crashed.clone();
    gave_up.run.gave_up = true;
    let cases = [
        ("kit", demo("demo"), Some(("Stop", Ask::Stop { id: "kit".into() }))),
        ("new", stopped.clone(), Some(("Start", Ask::Start { id: "new".into() }))),
        ("hardware_monitor", hardware_monitor(), Some(("Open", Ask::Open { id: "hardware_monitor".into() }))),
        ("play", named_button.clone(), Some(("Play", Ask::Start { id: "play".into() }))),
        ("crashed", crashed, Some(("Restart", Ask::Start { id: "crashed".into() }))),
        ("gave_up", gave_up, Some(("Restart", Ask::Start { id: "gave_up".into() }))),
        ("exe", exe, None),
        ("lost", without_file(stopped), None),
        ("lost_runs", without_file(demo("demo")), Some(("Stop", Ask::Stop { id: "lost_runs".into() }))),
        ("lost_play", without_file(named_button), None),
        ("update", demo("demo"), None),
    ];
    let programs = cases.iter().map(|(id, entry, _)| named(id, entry.clone())).collect();
    let mut library = library(programs);
    library.updating.insert("update".into(), Updating::Downloading("2.1".into()));
    let (mut h, agent) = open("home_same", [1000.0, 1600.0], library, None);
    const MAIN: [&str; 5] = ["Start", "Stop", "Restart", "Open", "Play"];
    for (id, _, expected) in cases {
        let name = format!("P-{id}");
        go(&mut h, "Overview");
        let on_card = card_buttons(&h, &name);
        assert_eq!(on_the_page(&h, "Loading version 2.1 …"), 1, "instead of the button");
        if let Some((label, _)) = &expected {
            click(&mut h, Role::Button, &format!("{name}: {label}"));
        }
        click_first_link(&mut h, &name);
        assert_eq!(h.state().place, program_page(id));
        let on_page: Vec<&str> = MAIN.into_iter().filter(|l| h.query_by_role_and_label(Role::Button, l).is_some()).collect();
        assert_eq!(on_card, on_page, "{id}");
        assert_eq!(on_card, expected.iter().map(|(label, _)| label.to_string()).collect::<Vec<_>>(), "{id}");
        if let Some((label, ask)) = expected {
            click(&mut h, Role::Button, label);
            assert_eq!([agent.read(), agent.read()], [Some(ask.clone()), Some(ask)], "{id}");
        }
    }
}

fn click_first_link(h: &mut Window, name: &str) {
    h.get_all_by_role_and_label(Role::Link, &format!("{name}: Page ›")).next().unwrap().click();
    h.run_steps(4);
}

/// The warning comes up by itself, without a word from the agent – and until then the window sleeps.
#[test]
fn a_warning_comes_after_five_seconds() {
    let (mut h, _agent) = open("home_warning", SIZE, library(vec![warm(), collection().remove(0)]), None);
    assert!(!says(&h, HEADING));
    let wait = next_repaint(&h);
    assert!(wait > Duration::from_secs(3) && wait <= Duration::from_secs(5), "{wait:?}");
    warns_since(&mut h, "hardware_monitor", Duration::from_secs(3));
    assert!(!says(&h, HEADING) && next_repaint(&h) <= Duration::from_secs(2), "{:?}", next_repaint(&h));
    assert!(next_repaint(&h) > Duration::from_millis(500), "one repaint at that moment, not many before: {:?}", next_repaint(&h));
    warns_since(&mut h, "hardware_monitor", Duration::from_secs(5));
    assert!(says(&h, HEADING) && says(&h, "Hardware Monitor: CPU 82 °C"));
    assert_eq!(next_repaint(&h), Duration::MAX, "and then no more");

    change(&mut h, |l| l.programs[0].run.state = Health::Ok);
    assert!(!says(&h, HEADING));
    change(&mut h, |l| l.programs[0].run.state = Health::Warn);
    assert!(!says(&h, HEADING), "it begins anew");
}

/// The time also runs while another page is shown, and a break is seen there too.
#[test]
fn a_warning_is_noted_on_every_page() {
    let (mut h, _agent) = open("home_elsewhere", SIZE, library(vec![warm(), collection().remove(0)]), Some("game"));
    assert_eq!(next_repaint(&h), Duration::MAX, "nothing to show here");
    warns_since(&mut h, "hardware_monitor", Duration::from_secs(60));
    go(&mut h, "Overview");
    assert!(says(&h, "Hardware Monitor: CPU 82 °C"));
    go(&mut h, "Game");
    change(&mut h, |l| l.programs[0].run.state = Health::Ok);
    change(&mut h, |l| l.programs[0].run.state = Health::Warn);
    go(&mut h, "Overview");
    assert!(!says(&h, HEADING));
}

/// A window that shows nothing new is not drawn again.
#[test]
fn it_sleeps_while_nothing_changes() {
    let mut full = library(collection());
    full.programs[0].run.state = Health::Bad;
    full.missing = missing();
    for (name, library) in [("home_sleep", library(many(30))), ("home_sleep_none", library(vec![])), ("home_sleep_full", full)] {
        let (mut h, _agent) = open(name, SIZE, library, None);
        h.state_mut().home.conflicts = vec![conflict()];
        h.run_steps(4);
        for _ in 0..5 {
            h.run_steps(1);
            assert_eq!(next_repaint(&h), Duration::MAX, "{name}");
        }
    }
}

/// How many cards stand side by side, for each row, and how high they are.
#[test]
fn the_cards_stand_in_columns() {
    let mut programs = many(7);
    // Whatever is on them, the cards of a row end at the same height: a long status, no button, a step.
    programs[0].run.text = "a very long status that fits on no card, however wide, and is cut off somewhere ".repeat(4);
    programs[1].run = Run { crashed: true, running: Some(false), ..Default::default() };
    for (width, columns) in [(640.0, 1), (820.0, 2), (1000.0, 3), (1600.0, 3)] {
        let mut library = library(programs.clone());
        library.updating.insert("p3".into(), Updating::Downloading("2.1".into()));
        let (h, _agent) = open(&format!("home_columns_{width}"), [width, 900.0], library, None);
        let mut links = page_links(&h);
        // The crashed one is also under "Needs attention".
        assert_eq!(links.remove(0).min.x.round(), 248.0);
        assert_eq!(links.len(), 7);
        let rows: Vec<_> = links.chunks(columns).map(|row| row.iter().map(|r| r.center().y).collect::<Vec<_>>()).collect();
        for row in &rows {
            assert!(row.iter().all(|y| (y - row[0]).abs() < 0.5), "{width}: one row: {rows:?}");
        }
        let steps: Vec<f32> = rows.windows(2).map(|two| two[1][0] - two[0][0]).collect();
        assert!(steps.iter().all(|s| *s > 60.0 && (s - steps[0]).abs() < 0.5), "{width}: equally high: {steps:?}");
        assert!(links.iter().all(|r| r.max.x <= width - 8.0));
    }
}

/// What is cut off on a card is shown while the mouse is over it.
#[test]
fn a_cut_status_is_shown_in_full() {
    let mut programs = collection();
    let long = "all is well and this is a sentence that no card has room for";
    programs[0].run.text = long.into();
    let (mut h, _agent) = open("home_cut", SIZE, library(programs), None);
    let line = format!("Running · {long}");
    assert_eq!(on_the_page(&h, &line), 1, "the card's line, read in full");
    h.get_all_by_label(&line).last().unwrap().hover();
    h.run_steps(20);
    assert_eq!(on_the_page(&h, &line), 2, "and the hint");
}

/// The focus stays where it is when something comes up above it, and when the button beside it goes.
#[test]
fn the_focus_stays_on_its_card() {
    let (mut h, _agent) = open("home_focus", SIZE, library(vec![demo("demo"), collection().remove(2)]), None);
    h.get_by_role_and_label(Role::Link, "Rayman: Page ›").focus();
    h.run_steps(2);
    let focused = |h: &Window| h.query_all_by_role_and_label(Role::Link, "Rayman: Page ›").last().unwrap().accesskit_node().is_focused();
    assert!(focused(&h));
    change(&mut h, |l| l.missing = missing());
    assert!(focused(&h), "folders above");
    change(&mut h, |l| l.programs.insert(0, collection().remove(1)));
    assert!(focused(&h), "another program, and a line for it");
    change(&mut h, |l| l.programs[2] = without_file(l.programs[2].clone()));
    assert!(card_buttons(&h, "Rayman").is_empty() && focused(&h), "its button is gone");
}

/// Seven programs in every state a card can show without moving.
fn seven() -> Vec<Entry> {
    let mut programs = collection();
    programs[0].run.text = "a status that is too long for its card".into();
    let mut kit = demo("demo");
    kit.run.text = "3 zones".into();
    let mut lost = without_file(demo("lost"));
    lost.manifest.name = "Lost".into();
    lost.run = Run { running: Some(false), ..Default::default() };
    let discord = r#"{"id":"discord_plus","name":"Discord Plus","category":{"de":"Allgemein","en":"General"},"exe":"D.exe","protocol":1}"#;
    programs.extend([warm(), kit, lost, entry("C:\\Nowhere\\Discord", discord, Run { running: Some(false), ..Default::default() })]);
    programs
}

#[test]
fn pictures() {
    let mut results = egui_kittest::SnapshotResults::new();
    for theme in ["dark", "light"] {
        let (mut h, _agent) = open(&format!("overview-{theme}"), SIZE, themed(theme, Library { missing: missing(), ..library(collection()) }), None);
        h.state_mut().home.conflicts = vec![conflict()];
        h.run_steps(4);
        results.add(h.try_snapshot(format!("overview_{theme}")));
        let (mut h, _agent) = open(&format!("welcome-{theme}"), SIZE, themed(theme, library(vec![])), None);
        results.add(h.try_snapshot(format!("welcome_{theme}")));

        let one = || vec![demo("demo")];
        for (name, size, zoom, programs) in [("1", SIZE, 1.0, one()), ("7", SIZE, 1.0, seven()), ("30", SIZE, 1.0, many(30)), ("small", SMALLEST, 1.0, seven()), ("large", SIZE, 2.0, seven())] {
            let warns = programs.iter().any(|e| e.id() == "hardware_monitor");
            let mut library = themed(theme, library(programs));
            library.settings.zoom = zoom;
            let (mut h, _agent) = open(&format!("overview-{name}-{theme}"), size, library, None);
            if warns {
                warns_since(&mut h, "hardware_monitor", Duration::from_secs(60));
            }
            results.add(h.try_snapshot(format!("overview_{name}_{theme}")));
        }
    }
}
