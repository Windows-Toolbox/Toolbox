//! The settings, with everything they can show.

use super::*;

fn plan() -> Plan {
    Plan { file: "C:\\Nowhere\\Backup.zip".into(), toolbox: true, programs: vec!["Game".into()], skipped: vec!["Gone".into()] }
}

fn traces() -> Vec<Trace> {
    vec![Trace::Autostart { id: "gone".into(), target: Some("C:\\Nowhere\\Gone.exe".into()) }, Trace::Shortcut { path: "C:\\Nowhere\\S.lnk".into(), target: None }]
}

/// High enough for all of it.
const HIGH: [f32; 2] = [1000.0, 1300.0];

/// The settings of a window whose own switches are on, with "For developers" unfolded.
fn settings(name: &str, library: Library) -> (Window, Arc<Conn>) {
    let (mut h, agent) = open(name, HIGH, library, None);
    go(&mut h, "Settings");
    h.get_by_label("For developers").click();
    h.run_steps(30);
    (h, agent)
}

#[test]
fn every_button_reaches_the_agent() {
    let (mut h, agent) = settings("settings", library(collection()));
    let clicks = [
        (Role::CheckBox, "Start the Toolbox with Windows", Ask::OwnAutostart { on: true }),
        (Role::CheckBox, "Show in the Start menu", Ask::StartMenu { on: true }),
        (Role::Button, "Restart the Toolbox", Ask::RestartToolbox),
        (Role::Button, "Quit the Toolbox", Ask::Quit { all: false }),
        (Role::Button, "Quit the Toolbox and all programs", Ask::Quit { all: true }),
        (Role::Button, "Clean up…", Ask::Traces { everything: false }),
        (Role::Button, "Uninstall all…", Ask::Traces { everything: true }),
    ];
    for (role, name, ask) in clicks {
        click(&mut h, role, name);
        assert_eq!(agent.read::<Ask>(), Some(ask), "{name}");
    }
    for name in ["Open Windows settings", "Open folder", "Export…", "Import…", "Add program…", "Smaller", "Larger", "100 %"] {
        assert!(h.query_by_role_and_label(Role::Button, name).is_some(), "{name}");
    }
}

/// Nothing is imported or removed before its own button is pressed.
#[test]
fn import_and_clean_up_wait_for_their_button() {
    let (mut h, agent) = settings("settings_confirm", library(collection()));
    for (button, ask) in [("Cancel", None), ("Import", Some(Ask::Import { file: "C:\\Nowhere\\Backup.zip".into() }))] {
        lock(&h.state().shared).plan = Some(Ok(plan()));
        h.run_steps(4);
        assert!(says(&h, "Take over from C:\\Nowhere\\Backup.zip:"));
        click(&mut h, Role::Button, button);
        assert!(h.state().import.plan.is_none());
        if ask.is_some() {
            assert_eq!(agent.read::<Ask>(), ask, "the first thing it hears");
        }
    }
    for (everything, button, ask) in [(false, "Cancel", None), (false, "Remove", Some(Ask::CleanUp { traces: traces() })), (true, "Cancel", None), (true, "Uninstall and quit", Some(Ask::Uninstall))] {
        lock(&h.state().shared).traces = Some((everything, traces()));
        h.run_steps(4);
        assert!(says(&h, "C:\\Nowhere\\Gone.exe (gone)"));
        click(&mut h, Role::Button, button);
        assert!(h.state().settings.traces.is_none());
        if ask.is_some() {
            assert_eq!(agent.read::<Ask>(), ask);
        }
    }
}

/// The ✕ at a program asks; the ✕ at a folder without one acts at once.
#[test]
fn developers_take_programs_off_the_list() {
    let gone = Missing { stored: "..\\Gone".into(), folder: "C:\\Gone".into(), problem: Problem::NotFound };
    let (mut h, agent) = settings("settings_developer", Library { missing: vec![gone], ..library(collection()) });
    for answer in ["Cancel", "Remove from the list"] {
        click(&mut h, Role::Button, "Broken: Remove from the list");
        h.run_steps(4);
        assert!(says(&h, "Remove Broken from the list?"));
        click_slowly(&mut h, answer, false);
        assert!(!says(&h, "Remove Broken from the list?"));
    }
    click(&mut h, Role::Button, "C:\\Gone: Remove from the list");
    let removed = |stored: &str| Some(Ask::Remove { stored: stored.into() });
    assert_eq!([agent.read(), agent.read()], [removed("C:\\Nowhere\\Broken"), removed("..\\Gone")]);
}

/// After an import, language, theme and size come from the library again.
#[test]
fn an_import_brings_its_own_look() {
    let (mut h, agent) = open("settings_imported", HIGH, library(collection()), None);
    go(&mut h, "Settings");
    h.get_by_label("Light").click();
    h.run_steps(4);
    assert_eq!(agent.read::<Ask>(), Some(Ask::Look { language: "en".into(), theme: "light".into(), zoom: 1.0 }));
    change(&mut h, |l| l.settings.theme = "system".into());
    assert_eq!(h.state().look.as_ref().unwrap().theme, "light", "the window is where it is changed");
    lock(&h.state().shared).imported = true;
    h.run_steps(2);
    assert_eq!(h.state().look.as_ref().unwrap().theme, "system");
}

#[test]
fn pictures() {
    let mut results = egui_kittest::SnapshotResults::new();
    for theme in ["dark", "light"] {
        let mut library = themed(theme, library(collection()));
        library.missing = vec![Missing { stored: "..\\Gone".into(), folder: "C:\\Nowhere\\Gone".into(), problem: Problem::NotFound }];
        // Switched off by Windows, and a shortcut that starts another copy.
        library.own = crate::system::Own { exe: "C:\\Nowhere\\Toolbox.exe".into(), autostart: kit::autostart::Entry { state: Autostart::DisabledByWindows, target: Some("C:\\Nowhere\\Toolbox.exe".into()) }, shortcut: Some("C:\\Windows\\explorer.exe".into()) };
        let (mut h, _agent) = settings(&format!("settings-{theme}"), library);
        h.state_mut().import.plan = Some(Ok(plan()));
        h.state_mut().settings.traces = Some((false, traces()));
        h.run_steps(4);
        results.add(h.try_snapshot(format!("settings_{theme}")));
    }
}

/// How far the Toolbox's own update is stands where its button was.
#[test]
fn the_toolbox_s_own_update() {
    let (mut h, agent) = settings("settings_update", library(collection()));
    click(&mut h, Role::Button, "Update the Toolbox");
    assert_eq!(agent.read::<Ask>(), Some(Ask::Update { id: library::OWN_ID.into() }));
    change(&mut h, |l| drop(l.updating.insert(library::OWN_ID.into(), Updating::Checking)));
    assert!(says(&h, "Looking for updates …") && h.query_by_label("Update the Toolbox").is_none());
}
