//! The window in German, whose words are longer than the English ones every other test sees. The language belongs to the
//! whole process, so each of these tests runs once more in one of its own.

use super::*;

/// Set in the process that is German.
const GERMAN: &str = "TOOLBOX_TEST_GERMAN";

/// Runs this test (`name`) again in a German process and passes on how it ended. `true`: this is that process.
fn german(name: &str) -> bool {
    if std::env::var_os(GERMAN).is_some() {
        return true;
    }
    let name = format!("window::tests::german::{name}");
    let out = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", &name]).env(GERMAN, "1").output().unwrap();
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success() && said.contains("1 passed"), "{said}{}", String::from_utf8_lossy(&out.stderr));
    false
}

fn in_german(library: Library, zoom: f32) -> Library {
    Library { settings: Settings { language: "de".into(), zoom, ..library.settings.clone() }, ..library }
}

/// The Hardware Monitor with its German words, that can be updated.
fn monitor() -> Entry {
    let json = r#"{"id":"hardware_monitor","name":"Hardware Monitor","version":"1.0.3","category":{"de":"Allgemein","en":"General"},"description":{"de":"Temperaturen, Lüfter und Stromverbrauch in der Taskleiste und in einem eigenen Fenster","en":"-"},"exe":"HardwareMonitor.exe","protocol":1,"background":true,"repository":"o/r","update_key":"k"}"#;
    let files = crate::library::Files { looked: true, log: true, settings: true, ..Default::default() };
    Entry { files, ..entry("C:\\Nowhere\\HM", json, Run { running: Some(true), text: "CPU 54 °C · GPU 48 °C".into(), ..Default::default() }) }
}

/// Every place, filled with everything it can hold: nothing to click stands beside the page or over something else.
#[test]
fn every_place_fits() {
    if !german("every_place_fits") {
        return;
    }
    for (name, size, zoom) in [("de", SIZE, 1.0), ("de_150", SIZE, 1.5), ("de_small", SMALLEST, 1.0), ("de_small_200", SMALLEST, 2.0)] {
        let library = in_german(mixed(7), zoom);
        let programs: Vec<_> = library.programs.iter().map(|e| program_page(e.id())).collect();
        let (mut h, _agent) = open(name, size, library, None);
        assert!(says(&h, "Übersicht"), "it is German");
        for place in [vec![Place::Overview, Place::Get, Place::Settings], programs].concat() {
            h.state_mut().place = place.clone();
            h.run_steps(4);
            look_over(&h, &format!("{name}: {place:?}"));
            fill(&mut h);
            look_over(&h, &format!("{name}: {place:?}, filled"));
        }
    }
}

/// Everything there is to press since 2026-12-22, by its German name.
#[test]
fn the_whole_way() {
    if !german("the_whole_way") {
        return;
    }
    whole_way::at_every_size("de");
    let words = ["welcome.done", "home.recent.clear", "kit.frame.force", "kit.frame.fetch", "gear.tray.open"].map(|id| i18n::text(id));
    assert_eq!(words, ["Verstanden", "Leeren", "Beenden erzwingen", "Neu herunterladen", "Windows-Einstellungen öffnen"]);
}

/// At the size the window opens with, with the text at 150 % – and the smallest window as it is.
#[test]
fn pictures() {
    if !german("pictures") {
        return;
    }
    let mut results = egui_kittest::SnapshotResults::new();
    let mut shot = |name: &str, size, zoom, place: Place, prepare: &dyn Fn(&mut Window)| {
        let library = in_german(library([vec![monitor()], collection()].concat()), zoom);
        let (mut h, _agent) = open(&format!("german-{name}"), size, library, None);
        h.state_mut().place = place;
        h.run_steps(4);
        prepare(&mut h);
        results.add(h.try_snapshot(format!("german_{name}")));
    };
    let hardware_monitor = || program_page("hardware_monitor");
    let with_page = |h: &mut Window| {
        lock(&h.state().shared).page = PageLink { id: "hardware_monitor".into(), serial: 9, page: Some(page(PAGE)), connecting: true, ran: true, ..Default::default() };
        h.run_steps(4);
    };
    let updating = |h: &mut Window| {
        with_page(h);
        change(h, |l| drop(l.updating.insert("hardware_monitor".into(), Updating::Downloading("1.0.4".into()))));
    };
    shot("overview", SIZE, 1.5, Place::Overview, &|_| {});
    shot("get", SIZE, 1.5, Place::Get, &|h| {
        lock(&h.state().shared).catalog = Some(Ok(vec![offer("game", "Game"), offer("new_one", "New one"), offer("cube_game", "Cube Game")]));
        h.run_steps(4);
    });
    shot("settings", SIZE, 1.5, Place::Settings, &|_| {});
    shot("program", SIZE, 1.5, hardware_monitor(), &with_page);
    shot("program_updating", SIZE, 1.5, hardware_monitor(), &updating);
    shot("program_small", SMALLEST, 1.0, hardware_monitor(), &with_page);
    shot("program_small_updating", SMALLEST, 1.0, hardware_monitor(), &updating);
    shot("program_remove", SIZE, 1.5, hardware_monitor(), &|h| {
        with_page(h);
        click(h, Role::Button, &t!("kit.more"));
        click(h, Role::Button, &t!("kit.frame.remove"));
        h.run_steps(30);
    });
}
