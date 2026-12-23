//! The Overview: what needs attention, the cards, the welcome, "Recently". The list itself, its order and the five seconds
//! are tested beside it (`window/home.rs`).

use egui::{Rect, ViewportId};
use kit::proto::Health;

use super::*;
use crate::library::Files;
use crate::recent::Message;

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
    // "Add program…" refuses it, so its ✕ does not promise that way back.
    h.get_by_role_and_label(Role::Button, "C:\\Rayman: Remove from the list").hover();
    h.run_steps(20);
    assert!(h.query_by_label(&t!("page.remove.hint.script")).is_some() && h.query_by_label(&t!("page.remove.hint")).is_none());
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

// ---------- newer versions ----------

fn version(version: &str, notes: &str) -> crate::versions::Version {
    crate::versions::Version { version: version.into(), notes: notes.into() }
}

/// Two programs and the Toolbox itself can be updated, and the Toolbox just was.
fn newer() -> Library {
    let newer = [("game".to_string(), version("1.3", "")), ("rayman".to_string(), version("2.0", "")), (library::OWN_ID.to_string(), version("9.0", ""))].into();
    let news = [(library::OWN_ID.to_string(), version("8.9", "• The tray menu says problems first.\n• An export leaves logins behind."))].into();
    Library { newer, news, ..library(collection()) }
}

#[test]
fn what_is_newer_stands_in_one_line() {
    let (mut h, agent) = open("home_newer", SIZE, newer(), None);
    assert!(says(&h, "3 updates available: Game 1.3, Rayman 2.0, Windows Toolbox 9.0"));
    // The cards have a dot that says which version; "Broken" has none.
    assert_eq!(h.query_all_by_label_contains("Update to 1.3 available").count(), 1);
    assert_eq!(h.query_all_by_label_contains("Update to").count(), 2);
    click(&mut h, Role::Button, "Update all");
    assert_eq!(agent.read::<Ask>(), Some(Ask::UpdateAll));
    change(&mut h, |l| drop(l.updating.insert("game".into(), Updating::Checking)));
    assert!(h.get_by_role_and_label(Role::Button, "Update all").accesskit_node().is_disabled());
    change(&mut h, |l| {
        l.updating.clear();
        l.newer.retain(|id, _| id == "game");
    });
    assert!(says(&h, "1 update available: Game 1.3"));
    click(&mut h, Role::Button, "Update");
    assert_eq!(agent.read::<Ask>(), Some(Ask::Update { id: "game".into() }));

    assert!(says(&h, "New in version 8.9") && says(&h, "An export leaves logins behind."));
    click(&mut h, Role::Button, "Got it");
    assert_eq!(agent.read::<Ask>(), Some(Ask::NewsSeen { id: library::OWN_ID.into() }));
    change(&mut h, |l| (l.newer, l.news) = Default::default());
    assert!(!says(&h, "available") && !says(&h, "New in version"));
}

#[test]
fn pictures_of_what_is_newer() {
    let mut results = egui_kittest::SnapshotResults::new();
    for theme in ["dark", "light"] {
        for (name, size) in [("newer", SIZE), ("newer_small", SMALLEST)] {
            let (mut h, _agent) = open(&format!("{name}-{theme}"), size, themed(theme, newer()), None);
            results.add(h.try_snapshot(format!("overview_{name}_{theme}")));
        }
    }
}

// ---------- "Recently" ----------

const RECENTLY: &str = "RECENTLY";
const CLEAR: &str = "Recently: Clear";

fn message(at: &str, text: &str, error: bool) -> Message {
    Message { time: 1, at: at.into(), text: text.into(), error }
}

/// Newest first, every other one an error.
fn messages(count: usize) -> Vec<Message> {
    (1..=count).map(|i| message(&format!("2026-12-22 19:{:02}", 60 - i), &format!("Message {i:02}"), i % 2 == 1)).collect()
}

/// As long as the agent lets one be, with a path in it that no line can hold.
fn long_message() -> Message {
    let text = format!("Game crashed in C:\\{}. {}", "Nowhere".repeat(12), "Its log says more about it. ".repeat(12));
    message("2026-12-22 19:31", &text.chars().take(299).chain(['…']).collect::<String>(), true)
}

fn place(h: &Window, text: &str) -> Rect {
    h.query_by_label(text).unwrap_or_else(|| panic!("no {text:?}")).rect()
}

#[test]
fn recently_stands_below_the_cards() {
    let (mut h, agent) = open("recent", SIZE, library(collection()), None);
    assert!(!says(&h, RECENTLY) && h.query_by_label(CLEAR).is_none(), "nothing to tell: no heading, no button");
    for count in [1, 10] {
        change(&mut h, |l| l.recent = messages(count));
        let rows: Vec<Rect> = (1..=count).map(|i| place(&h, &format!("Message {i:02}"))).collect();
        assert!(rows.windows(2).all(|two| two[0].max.y <= two[1].min.y), "the newest first, one below the other: {rows:?}");
        let heading = place(&h, RECENTLY);
        assert!(page_links(&h).iter().all(|card| card.max.y < heading.min.y) && heading.max.y <= rows[0].min.y);
        // The time stands in the same line, before the text.
        let time = place(&h, "2026-12-22 19:59");
        assert!(time.max.x < rows[0].min.x && (time.center().y - rows[0].center().y).abs() < 1.0);
        assert_eq!(h.query_all_by_label_contains("Message ").count(), count);
    }
    h.get_by_role_and_label(Role::Button, CLEAR).scroll_to_me();
    h.run_steps(8);
    click(&mut h, Role::Button, CLEAR);
    assert_eq!(agent.read::<Ask>(), Some(Ask::ClearRecent), "and nothing before");
    change(&mut h, |l| l.recent.clear());
    assert!(!says(&h, RECENTLY));
}

/// The message is there in full, whatever the width; in a narrow window it stands below its time.
#[test]
fn a_long_message_is_not_cut() {
    for (name, size, zoom) in [("recent_long", SIZE, 1.0), ("recent_small", SMALLEST, 1.0), ("recent_large", SMALLEST, 2.0)] {
        let mut library = Library { recent: vec![long_message()], ..library(vec![demo("demo")]) };
        library.settings.zoom = zoom;
        let (mut h, _agent) = open(name, size, library, None);
        h.get_by_label(&long_message().text).scroll_to_me();
        h.run_steps(8);
        let (text, time) = (place(&h, &long_message().text), place(&h, "2026-12-22 19:31"));
        let bar = h.get_by_role_and_label(Role::Tab, "Overview").rect().max.x;
        assert!(text.min.x >= bar && text.max.x <= h.ctx.content_rect().max.x, "{name}: {text:?}");
        // So many lines that all of it has room, with letters no narrower than 4 points.
        let lines = (text.height() / 15.0).ceil();
        assert!(lines * text.width() > 300.0 * 4.0, "{name}: {text:?}");
        assert_eq!(text.min.y >= time.max.y, zoom == 2.0, "{name}: below its time");
        let galley = |s: &egui::epaint::ClippedShape| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == long_message().text && !t.galley.elided);
        assert!(h.output().shapes.iter().any(galley), "{name}: drawn with all its words");
    }
}

/// What stands under "Needs attention" is not told a second time; when it is gone from there, its row is there.
#[test]
fn nothing_stands_on_the_page_twice() {
    let crashed = Run { running: Some(false), crashed: true, ..Default::default() };
    let gave_up = Run { gave_up: true, ..crashed.clone() };
    let cases = [
        ("crashed", "Demo crashed.", crashed, false),
        ("gave_up", "Demo crashed three times in ten minutes – the Toolbox no longer starts it by itself. Its log says more.", gave_up, false),
        ("stuck", "Demo could not be stopped.", Run { running: Some(true), ..Default::default() }, true),
    ];
    for (name, text, run, stuck) in cases {
        let mut program = demo("demo");
        program.run = run;
        let stuck = if stuck { ["demo".to_string()].into() } else { Default::default() };
        let library = Library { recent: vec![message("2026-12-22 19:31", text, true)], stuck, ..library(vec![program]) };
        let (mut h, _agent) = open(&format!("once_{name}"), SIZE, library, None);
        assert!(says(&h, HEADING) && !says(&h, RECENTLY), "{name}: its only row stands above");
        assert_eq!(on_the_page(&h, text), 1, "{name}");
        // Another message brings the section back, but not this row.
        change(&mut h, |l| l.recent.insert(0, message("2026-12-22 19:40", "Something else", false)));
        assert!(says(&h, RECENTLY) && says(&h, "Something else") && !says(&h, "2026-12-22 19:31"), "{name}");
        assert_eq!(on_the_page(&h, text), 1, "{name}");
        change(&mut h, |l| {
            l.programs[0].run = Run { running: Some(false), ..Default::default() };
            l.stuck.clear();
        });
        assert!(!says(&h, HEADING) && says(&h, "2026-12-22 19:31"), "{name}");
        assert_eq!(on_the_page(&h, text), 1, "{name}: now as a row");
    }
}

/// It hangs with its workers off, so it is shown as not running – and still has to be ended.
#[test]
fn a_stuck_program_is_named_also_when_it_does_not_run() {
    let mut program = demo("demo");
    program.run.running = Some(false);
    let library = Library { stuck: ["demo".to_string()].into(), ..library(vec![collection().remove(1), program]) };
    let (mut h, _agent) = open("stuck", SIZE, library, None);
    assert_eq!(on_the_page(&h, "Not running"), 1, "its card");
    assert!(place(&h, "Demo could not be stopped.").max.y < place(&h, "Broken crashed.").min.y, "the most urgent first");
    click_first_link(&mut h, "Demo");
    assert_eq!(h.state().place, program_page("demo"));
}

/// The line on the Overview and the red button on the page go together, whatever else is known about the program: neither
/// is ever there without the other, and the line leads to the button.
#[test]
fn the_overview_and_the_page_agree_about_a_stuck_program() {
    const LINE: &str = "Demo could not be stopped.";
    let stopped = Run { running: Some(false), ..Default::default() };
    let runs = |state| Run { running: Some(true), state, text: "52 °C".into(), ..Default::default() };
    let states = [
        Run::default(),
        stopped.clone(),
        runs(Health::Ok),
        runs(Health::Warn),
        runs(Health::Bad),
        Run { crashed: true, ..stopped.clone() },
        Run { crashed: true, gave_up: true, ..stopped },
    ];
    let (mut h, agent) = open("agree", SIZE, library(vec![demo("demo")]), None);
    for run in states {
        for (there, stuck) in [(true, true), (true, false), (false, true), (false, false)] {
            let at = format!("{run:?}, its exe is there: {there}, stuck: {stuck}");
            change(&mut h, |l| {
                l.programs[0] = Entry { run: run.clone(), ..demo("demo") };
                if !there {
                    l.programs[0] = without_file(l.programs[0].clone());
                }
                l.stuck = if stuck { ["demo".to_string()].into() } else { Default::default() };
            });
            go(&mut h, "Overview");
            assert_eq!(on_the_page(&h, LINE), stuck as usize, "{at}: the line");
            click_first_link(&mut h, "Demo");
            assert_eq!(h.state().place, program_page("demo"), "{at}");
            assert_eq!(h.query_by_role_and_label(Role::Button, "End by force").is_some(), stuck, "{at}: the button");
            assert_eq!(says(&h, "Demo does not react to being stopped."), stuck, "{at}: the notice");
            if stuck {
                click(&mut h, Role::Button, "End by force");
                assert_eq!(agent.read::<Ask>(), Some(Ask::ForceEnd { id: "demo".into() }), "{at}");
            }
        }
    }
}

// ---------- the welcome ----------

const FIRST: &str = "Welcome to the Windows Toolbox";
const USUAL: &str = "No programs yet";
const CARDS: [&str; 3] = ["The icon in the taskbar at the bottom", "You can simply close this window", "Give the Toolbox a folder of its own"];
const DONE: &str = "Got it";
const TRAY: &str = "Open Windows settings";

fn first(programs: Vec<Entry>, awkward_place: bool) -> Library {
    Library { welcome: true, awkward_place, ..library(programs) }
}

/// What a button is filled with.
fn fill_of(h: &Window, button: &str) -> egui::Color32 {
    let at = h.get_by_role_and_label(Role::Button, button).rect().center();
    let shapes = h.output().shapes.iter().rev();
    shapes.filter_map(|s| match &s.shape { egui::Shape::Rect(r) if r.rect.contains(at) => Some(r.fill), _ => None }).next().unwrap()
}

#[test]
fn the_first_start_without_a_program() {
    let (mut h, agent) = open("first_none", SIZE, first(vec![], true), None);
    let order = [FIRST, "Get programs …", CARDS[0], TRAY, CARDS[1], CARDS[2], DONE];
    let places = order.map(|text| match text {
        "Get programs …" => h.get_by_role_and_label(Role::Button, text).rect().min.y,
        _ => place(&h, text).min.y,
    });
    assert!(places.windows(2).all(|two| two[0] < two[1]), "{places:?}");
    assert!(says(&h, "Small tools for Windows in one place") && !says(&h, USUAL) && !says(&h, "Choose a program's folder"));
    assert!(says(&h, "The Toolbox is in C:\\Nowhere\\Toolbox right now."));
    assert_ne!(fill_of(&h, "Get programs …"), fill_of(&h, "Add program…"), "the main thing to do here");
    assert!(!h.get_by_role_and_label(Role::Button, "Add program…").accesskit_node().is_disabled());
    // The bottom bar tells what the button opens; a click would open it on this PC.
    h.get_by_role_and_label(Role::Button, TRAY).hover();
    h.run_steps(3);
    assert!(says(&h, "ms-settings:taskbar"));
    click(&mut h, Role::Button, "Get programs …");
    assert_eq!((agent.read::<Ask>(), h.state().place.clone()), (Some(Ask::Catalog), Place::Get), "the list is loaded with this click, not before");

    go(&mut h, "Overview");
    change(&mut h, |l| l.awkward_place = false);
    assert!(says(&h, CARDS[0]) && says(&h, CARDS[1]) && !says(&h, CARDS[2]), "only where it is good advice");
}

#[test]
fn the_first_start_with_programs() {
    for awkward in [false, true] {
        let (h, _agent) = open(&format!("first_some_{awkward}"), SIZE, first(collection(), awkward), None);
        assert!(says(&h, "Running: 1 of 3") && !says(&h, FIRST) && !says(&h, USUAL));
        assert!(h.query_by_role_and_label(Role::Button, "Get programs …").is_none());
        let below = page_links(&h).iter().map(|r| r.max.y).fold(0.0, f32::max);
        assert!(below < place(&h, CARDS[0]).min.y && place(&h, CARDS[1]).max.y < place(&h, DONE).min.y, "after the programs");
        assert_eq!(says(&h, CARDS[2]), awkward);
    }
}

/// Also where the folder would be worth a word: nobody is reminded of it later.
#[test]
fn without_the_welcome_all_is_as_before() {
    for programs in [vec![], collection()] {
        let none = programs.is_empty();
        let (h, _agent) = open(&format!("first_not_{none}"), SIZE, Library { awkward_place: true, ..library(programs) }, None);
        for text in CARDS.into_iter().chain([FIRST, DONE, TRAY]) {
            assert!(!says(&h, text), "{text}");
        }
        assert_eq!(says(&h, USUAL) && says(&h, "Choose a program's folder"), none);
        if none {
            assert_eq!(fill_of(&h, "Get programs …"), fill_of(&h, "Add program…"), "both alike");
        }
    }
}

/// It goes only when the agent has noted it.
#[test]
fn got_it_ends_the_welcome() {
    for programs in [vec![], collection()] {
        let none = programs.is_empty();
        let (mut h, agent) = open(&format!("first_done_{none}"), SIZE, first(programs, true), None);
        h.get_by_role_and_label(Role::Button, DONE).scroll_to_me();
        h.run_steps(8);
        click(&mut h, Role::Button, DONE);
        assert_eq!(agent.read::<Ask>(), Some(Ask::Welcomed));
        assert!(says(&h, DONE));
        change(&mut h, |l| l.welcome = false);
        assert!(!says(&h, DONE) && !says(&h, CARDS[0]) && says(&h, USUAL) == none);
    }
}

/// Everything the page can hold: the lines above, the welcome, the last messages.
fn full(programs: Vec<Entry>) -> Library {
    let mut recent = messages(9);
    recent.insert(0, long_message());
    Library { missing: missing(), recent, ..first(programs, true) }
}

/// Everything to click has a name of its own and stands on the page, Tab reaches it, and no text is wider than the page.
#[test]
fn it_fits_and_the_keyboard_reaches_it() {
    for (name, size, zoom) in [("full", SIZE, 1.0), ("full_small", SMALLEST, 1.0), ("full_200", SIZE, 2.0), ("full_small_200", SMALLEST, 2.0)] {
        for programs in [vec![], collection()] {
            let name = format!("{name}_{}", programs.len());
            let mut library = full(programs);
            library.settings.zoom = zoom;
            let (mut h, _agent) = open(&name, size, library, None);
            h.state_mut().home.conflicts = vec![conflict()];
            h.run_steps(4);
            look_over(&h, &name);
            let screen = h.ctx.content_rect();
            for label in h.query_all_by_role(Role::Label) {
                assert!(label.rect().max.x <= screen.max.x + 0.5, "{name}: {:?} at {:?}", label.accesskit_node().label(), label.rect());
            }
            let things = things(&h);
            for button in [TRAY, DONE, CLEAR] {
                assert!(things.iter().any(|t| t.name == button && t.role == Role::Button && t.enabled), "{name}: {button}");
            }
            let reached = tab_round(&mut h);
            let left_out: Vec<_> = things.iter().filter(|t| t.enabled && !reached.contains(&t.id)).map(|t| &t.name).collect();
            assert!(left_out.is_empty(), "{name}: Tab does not reach {left_out:?}");
        }
    }
}

/// By keyboard alone, and while lines come and go above.
#[test]
fn the_keyboard_presses_the_new_buttons() {
    let (mut h, agent) = open("first_keys", SIZE, full(vec![]), None);
    for (button, ask) in [(DONE, Ask::Welcomed), (CLEAR, Ask::ClearRecent)] {
        h.get_by_role_and_label(Role::Button, button).focus();
        h.run_steps(8);
        change(&mut h, |l| l.missing = if l.missing.is_empty() { missing() } else { vec![] });
        change(&mut h, |l| l.programs = if l.programs.is_empty() { collection() } else { vec![] });
        assert!(h.get_by_role_and_label(Role::Button, button).accesskit_node().is_focused(), "{button}");
        h.key_press(egui::Key::Enter);
        h.run_steps(4);
        assert_eq!(agent.read::<Ask>(), Some(ask));
    }
}

/// Nothing on it moves by itself.
#[test]
fn the_welcome_and_the_messages_sleep() {
    let (mut h, _agent) = open("first_sleep", SIZE, full(collection()), None);
    for _ in 0..5 {
        h.run_steps(1);
        assert_eq!(next_repaint(&h), Duration::MAX);
    }
}

#[test]
fn pictures_of_the_first_start() {
    let mut results = egui_kittest::SnapshotResults::new();
    for theme in ["dark", "light"] {
        let some = || Library { recent: vec![long_message(), message("2026-12-22 18:02", "Screen Zones crashed and was started again (1 of 3).", false)], ..library(vec![demo("demo")]) };
        let cases = [
            ("first", [1000.0, 760.0], 1.0, first(vec![], true)),
            ("first_some", [1000.0, 760.0], 1.0, Library { welcome: true, ..some() }),
            ("recent", SIZE, 1.0, some()),
            ("recent_large", [640.0, 1200.0], 2.0, some()),
        ];
        for (name, size, zoom, library) in cases {
            let mut library = themed(theme, library);
            library.settings.zoom = zoom;
            let (mut h, _agent) = open(&format!("{name}-{theme}"), size, library, None);
            results.add(h.try_snapshot(format!("overview_{name}_{theme}")));
        }
    }
}
