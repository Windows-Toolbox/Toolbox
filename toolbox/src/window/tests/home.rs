//! The Overview: what needs attention, the cards, the welcome.

use super::*;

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
        click(&mut h, Role::Button, button);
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

#[test]
fn programs_in_trouble_lead_to_their_page() {
    let mut programs = collection();
    programs[0].run.state = kit::proto::Health::Bad;
    programs[0].run.text = "no signal".into();
    programs[2].files = library::Files { looked: true, start_missing: true, ..Default::default() };
    let (mut h, _agent) = open("home_trouble", SIZE, library(programs), None);
    let places: Vec<f32> = ["Broken crashed.", "Rayman: C:\\Nowhere\\Rayman\\r.ps1 is missing.", "Game: no signal"].iter().map(|t| h.get_by_label(t).rect().min.y).collect();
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
    assert!(says(&h, "Running: 1 of 2") && !says(&h, "NEEDS ATTENTION"));
    click(&mut h, Role::Button, "Demo: Stop");
    click(&mut h, Role::Button, "Rayman: Play");
    assert_eq!([agent.read(), agent.read()], [Some(Ask::Stop { id: "demo".into() }), Some(Ask::Start { id: "rayman".into() })]);
    click(&mut h, Role::Link, "Rayman: Page ›");
    assert_eq!(h.state().place, program_page("rayman"));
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
    }
}
