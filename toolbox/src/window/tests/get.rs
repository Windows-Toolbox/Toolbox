//! "Get programs". Nothing here loads anything: the test plays the agent.

use super::*;

#[test]
fn the_list_loads_fails_and_comes() {
    let (mut h, agent) = open("get", SIZE, library(collection()), None);
    go(&mut h, "Get programs");
    assert!(says(&h, "Loading the list from GitHub …"));
    lock(&h.state().shared).catalog = Some(Err("GitHub cannot be reached".into()));
    h.run_steps(4);
    assert!(says(&h, "The list could not be loaded: GitHub cannot be reached"));
    click(&mut h, Role::Button, "Try again");
    assert!(says(&h, "Loading the list from GitHub …"));
    lock(&h.state().shared).catalog = Some(Ok(vec![offer("game", "Game"), offer("new_one", "New one"), offer("cube_game", "Cube Game")]));
    h.run_steps(4);
    assert!(says(&h, "on the list") && h.query_by_label("Game: Get").is_none());
    click(&mut h, Role::Button, "New one: Get");
    assert_eq!([agent.read(), agent.read(), agent.read()], [Some(Ask::Catalog), Some(Ask::Catalog), Some(Ask::Get { id: "new_one".into() })]);

    // While one is under way the others wait.
    change(&mut h, |l| drop(l.updating.insert("new_one".into(), Updating::Installing("1.0".into()))));
    assert!(says(&h, "Installing version 1.0 …"));
    assert!(h.get_by_label("Cube Game: Get").accesskit_node().is_disabled());
    // It is on the list now; the agent says `show`, and the window goes to its page.
    change(&mut h, |l| {
        l.updating.clear();
        l.programs.push(entry("C:\\Nowhere\\New", r#"{"id":"new_one","name":"New one","exe":"N.exe"}"#, Run::default()));
    });
    show(&mut h, Some("new_one"));
    assert_eq!(h.state().place, program_page("new_one"));
}

#[test]
fn update_all_is_there_if_something_can_be_updated() {
    let (mut h, agent) = open("get_update", SIZE, library(collection()), None);
    go(&mut h, "Get programs");
    assert!(h.query_by_label("Update all").is_none());
    change(&mut h, |l| {
        l.programs[1].manifest.repository = Some("Windows-Toolbox/Broken".into());
        l.programs[1].manifest.update_key = Some(kit::update::KEY.into());
    });
    click(&mut h, Role::Button, "Update all");
    assert_eq!([agent.read(), agent.read()], [Some(Ask::Catalog), Some(Ask::UpdateAll)]);
}

#[test]
fn pictures() {
    let mut results = egui_kittest::SnapshotResults::new();
    for theme in ["dark", "light"] {
        let (mut h, _agent) = open(&format!("get-{theme}"), SIZE, themed(theme, library(collection())), None);
        h.state_mut().place = Place::Get;
        h.state_mut().get.list = Some(Ok(vec![offer("game", "Game"), offer("new_one", "New one"), offer("cube_game", "Cube Game"), offer("multiclaude", "Multiclaude")]));
        h.run_steps(4);
        results.add(h.try_snapshot(format!("get_{theme}")));
    }
}
