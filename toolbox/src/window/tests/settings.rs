//! The settings, with everything they can show.

use crate::talk::Notify;
use super::*;

fn plan() -> Plan {
    Plan { file: "C:\\Nowhere\\Backup.zip".into(), toolbox: true, programs: vec!["Game".into()], skipped: vec!["Gone".into()], without_logins: true }
}

fn traces() -> Vec<Trace> {
    vec![Trace::Autostart { id: "gone".into(), target: Some("C:\\Nowhere\\Gone.exe".into()) }, Trace::Shortcut { path: "C:\\Nowhere\\S.lnk".into(), target: None }]
}

/// High enough for all of it.
const HIGH: [f32; 2] = [1000.0, 1700.0];

/// Has the agent heard nothing but this so far? What the window sent before would come first.
fn silent(h: &Window, agent: &Conn) -> bool {
    let marker = Ask::Remove { stored: "marker".into() };
    h.state().ask(marker.clone());
    agent.read::<Ask>() == Some(marker)
}

fn button(h: &Window, name: &str) -> bool {
    h.query_by_role_and_label(Role::Button, name).is_some()
}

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
    let (mut h, agent) = settings("settings", library([collection(), vec![demo("demo")]].concat()));
    let clicks = [
        (Role::Switch, "Start the Toolbox with Windows", Ask::OwnAutostart { on: true }),
        (Role::Switch, "Show in the Start menu", Ask::StartMenu { on: true }),
        (Role::Switch, "Look for updates", Ask::CheckByItself { on: true }),
        (Role::Switch, "The Toolbox's icon in the taskbar", Ask::OwnIcon { on: false }),
        (Role::Button, "Check now", Ask::Check),
        (Role::Button, "Copy diagnosis…", Ask::Diagnosis),
        (Role::Switch, "Answers to clicks", Ask::Notify { what: Notify::Answers, on: true }),
        (Role::Switch, "Alarms", Ask::Notify { what: Notify::Alarms, on: true }),
        (Role::Switch, "Demo", Ask::Notify { what: Notify::Program("demo".into()), on: true }),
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
    for name in ["Open Windows settings", "Open folder", "Export…", "Import…", "Add program…"] {
        assert!(button(&h, name), "{name}");
    }
    // A plain exe does not say how it ended: no switch for its crashes.
    assert!(h.query_by_role_and_label(Role::Switch, "Broken").is_none());
}

/// The sections stand in the order of the contract. "For developers" is folded at every start of the window, the others
/// are open; the version is the last line.
#[test]
fn the_sections_and_their_order() {
    let (mut h, _agent) = open("settings_sections", HIGH, library([collection(), vec![demo("demo")]].concat()), None);
    go(&mut h, "Settings");
    let order = [
        "Settings of the Toolbox",
        "Look and language",
        "Colours",
        "Language",
        "Size 100 %",
        "Start and updates",
        "Start the Toolbox with Windows",
        "Show in the Start menu",
        "Look for updates",
        "Check now",
        "Update the Toolbox",
        "The Toolbox's icon in the taskbar",
        "Open Windows settings",
        "Notifications",
        "Answers to clicks",
        "Alarms",
        "Crashes and restarts of:",
        "Back up settings",
        "Export…",
        "Import…",
        "Open folder",
        "Quit the Toolbox and all programs",
        "Help and privacy",
        "Copy diagnosis…",
        "Report a problem",
        "Clean up and uninstall",
        "Clean up…",
        "Uninstall all…",
        "For developers",
    ];
    let place = |h: &Window, name: &str| h.get_by_label(name).rect().center();
    for pair in order.windows(2) {
        let (a, b) = (place(&h, pair[0]), place(&h, pair[1]));
        assert!(a.y < b.y - 4.0 || ((a.y - b.y).abs() <= 4.0 && a.x < b.x), "{:?} at {a:?}, {:?} at {b:?}", pair[0], pair[1]);
    }
    let version = h.get_by_label_contains("You can simply close this window").rect();
    assert!(version.min.y > place(&h, "For developers").y);

    for name in ["Add program…", "Broken: Remove from the list"] {
        assert!(!button(&h, name), "{name}: folded");
    }
    h.get_by_label("For developers").click();
    h.run_steps(30);
    assert!(button(&h, "Add program…") && button(&h, "Broken: Remove from the list"));
}

/// Off until the user wants it; how it stands and when the last look was is said.
#[test]
fn looking_for_updates() {
    let (mut h, agent) = open("settings_updates", HIGH, library(collection()), None);
    go(&mut h, "Settings");
    let on = |h: &Window| h.get_by_role_and_label(Role::Switch, "Look for updates").accesskit_node().toggled() == Some(egui::accesskit::Toggled::True);
    let can_check = |h: &Window| !h.get_by_role_and_label(Role::Button, "Check now").accesskit_node().is_disabled();
    assert!(!on(&h) && can_check(&h) && !says(&h, "Last look"));
    change(&mut h, |l| (l.settings.update_check, l.looked) = (true, "2026-12-22 19:31".into()));
    assert!(on(&h) && says(&h, "Last look: 2026-12-22 19:31"));
    click(&mut h, Role::Switch, "Look for updates");
    assert_eq!(agent.read::<Ask>(), Some(Ask::CheckByItself { on: false }));
    change(&mut h, |l| l.checking = true);
    assert!(!can_check(&h) && says(&h, "Looking for updates …"));
    change(&mut h, |l| (l.checking, l.updating) = (false, [("game".to_string(), Updating::Checking)].into()));
    assert!(!can_check(&h), "one thing at a time");
    assert!(silent(&h, &agent));
}

/// Taking logins along is asked only where there are some, and it is off.
#[test]
fn logins_go_along_only_when_wanted() {
    let label = "Take logins along (Discord Plus)";
    let (mut h, _agent) = open("settings_logins", HIGH, library(collection()), None);
    go(&mut h, "Settings");
    assert!(!says(&h, "Take logins along"));
    let discord = entry("C:\\Nowhere\\DP", r#"{"id":"discord_plus","name":"Discord Plus","exe":"D.exe","protocol":1}"#, Run::default());
    change(&mut h, |l| l.programs.push(discord));
    assert!(!h.state().settings.logins);
    click(&mut h, Role::Switch, label);
    assert!(h.state().settings.logins);
    // An agent of the build before would take them along without a word.
    h.state_mut().older_agent = Some(true);
    h.run_steps(4);
    assert!(h.get_by_role_and_label(Role::Button, "Export…").accesskit_node().is_disabled());
}

/// The diagnosis is shown first and copied by a button of its own; the address of a report holds versions, nothing else.
#[test]
fn diagnosis_and_report() {
    let (mut h, agent) = open("settings_help", HIGH, library(collection()), None);
    go(&mut h, "Settings");
    assert!(says(&h, "The Toolbox sends nothing about you"));
    click(&mut h, Role::Button, "Copy diagnosis…");
    assert_eq!(agent.read::<Ask>(), Some(Ask::Diagnosis));
    assert!(!button(&h, "Copy"));
    lock(&h.state().shared).diagnosis = Some("Windows Toolbox 1\nLog".into());
    h.run_steps(4);
    assert!(says(&h, "Windows Toolbox 1\nLog"));
    h.get_by_role_and_label(Role::Button, "Copy").click();
    let mut copied = None;
    for _ in 0..4 {
        h.step();
        copied = copied.or(h.output().platform_output.commands.iter().find_map(|c| if let egui::OutputCommand::CopyText(text) = c { Some(text.clone()) } else { None }));
    }
    assert_eq!(copied.as_deref(), Some("Windows Toolbox 1\nLog"));
    assert!(says(&h, "Copied."));
    click(&mut h, Role::Button, "Close");
    assert!(!says(&h, "Windows Toolbox 1\nLog"));

    facts::OPENED.with_borrow_mut(|o| o.clear());
    click(&mut h, Role::Button, "Report a problem");
    let opened = facts::OPENED.with_borrow(|o| o.clone());
    let [address] = &opened[..] else { panic!("{opened:?}") };
    let address = address.to_string_lossy();
    assert!(address.starts_with("https://github.com/Windows-Toolbox/Toolbox/issues/new?body=") && address.contains("Game%201.2") && address.contains("Windows%2010.0."), "{address}");
    assert!(!address.contains("Nowhere"), "no folders");
    assert!(silent(&h, &agent));
}

/// A release brings the licences of the libraries in it: then there is a button for them.
#[test]
fn licences_of_a_release() {
    let folder = std::env::temp_dir().join(format!("toolbox-licences-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("THIRD-PARTY-NOTICES.txt"), "MIT").unwrap();
    let (mut h, _agent) = open("settings_licences", HIGH, Library { folder: folder.clone(), ..library(collection()) }, None);
    go(&mut h, "Settings");
    click(&mut h, Role::Button, "Licences");
    assert_eq!(facts::OPENED.take(), [folder.join("THIRD-PARTY-NOTICES.txt")]);
    std::fs::remove_dir_all(&folder).ok();
}

/// Quitting is no question: the first click does it, as in the tray menu.
#[test]
fn quit_all_acts_at_once() {
    let (mut h, agent) = open("settings_quit", HIGH, library(collection()), None);
    go(&mut h, "Settings");
    click(&mut h, Role::Button, "Quit the Toolbox and all programs");
    assert_eq!(agent.read::<Ask>(), Some(Ask::Quit { all: true }), "the first thing it hears");
    assert!(h.query_by_role(Role::Dialog).is_none() && silent(&h, &agent));
}

/// The look: one click counts at once, and the chosen one is marked.
#[test]
fn colours_language_and_size() {
    // A language that does not exist: "Deutsch" would switch the language of every test of this process.
    let mut library = library(collection());
    library.settings.language = "xx".into();
    let (mut h, agent) = open("settings_look", HIGH, library, None);
    go(&mut h, "Settings");
    let chosen = |h: &Window| -> Vec<String> {
        let on = h.query_all_by_role(Role::RadioButton).filter(|n| n.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True));
        on.map(|n| n.accesskit_node().label().unwrap_or_default().to_string()).collect()
    };
    assert_eq!(chosen(&h), ["Dark"], "none is marked for a value that is none of them");
    let look = |language: &str, theme: &str, zoom: f32| Some(Ask::Look { language: language.into(), theme: theme.into(), zoom });
    click(&mut h, Role::RadioButton, "Like Windows");
    assert_eq!(agent.read::<Ask>(), look("xx", "system", 1.0));
    click(&mut h, Role::RadioButton, "English");
    assert_eq!(agent.read::<Ask>(), look("en", "system", 1.0));
    assert_eq!(chosen(&h), ["Like Windows", "English"]);
    // The one that is chosen already is no change.
    click(&mut h, Role::RadioButton, "English");
    assert!(silent(&h, &agent));

    // The agent hears of a size once it stands still.
    for (name, zoom) in [("Larger", 1.1), ("100 %", 1.0), ("Smaller", 0.9)] {
        click(&mut h, Role::Button, name);
        std::thread::sleep(Duration::from_millis(450));
        h.run_steps(2);
        assert_eq!(h.ctx.zoom_factor(), zoom, "{name}");
        assert_eq!(agent.read::<Ask>(), look("en", "system", zoom), "{name}");
    }
}

/// With the text twice as large the choices do not fit side by side in the smallest window: they wrap, and all of them
/// stay in sight and work.
#[test]
fn the_choices_wrap_in_a_narrow_window() {
    let mut library = library(collection());
    library.settings.zoom = 2.0;
    let (mut h, agent) = open("settings_narrow", [SMALLEST[0], 1400.0], library, None);
    go(&mut h, "Settings");
    let screen = h.ctx.content_rect();
    let bar = h.get_by_role_and_label(Role::Tab, "Overview").rect().max.x;
    for name in ["Dark", "Light", "Like Windows", "Deutsch", "English", "Smaller", "Larger", "100 %"] {
        let rect = h.get_by_label(name).rect();
        assert!(rect.min.x >= bar && rect.max.x <= screen.max.x, "{name} at {rect:?} between {bar} and {screen:?}");
    }
    assert!(h.get_by_label("Like Windows").rect().min.y > h.get_by_label("Dark").rect().max.y, "wrapped");
    h.get_by_label("Like Windows").click();
    h.run_steps(4);
    assert_eq!(agent.read::<Ask>(), Some(Ask::Look { language: "en".into(), theme: "system".into(), zoom: 2.0 }));
}

/// A switch says when Windows switched it off, and when it belongs to another copy. Switching it on is then the way out.
#[test]
fn the_own_switches_say_what_holds() {
    let mut library = library(collection());
    let mine = std::path::PathBuf::from("C:\\Nowhere\\Toolbox.exe");
    library.own = crate::system::Own { exe: mine.clone(), autostart: kit::autostart::Entry { state: Autostart::On, target: Some(mine.clone()) }, shortcut: Some(mine.clone()) };
    let (mut h, agent) = open("settings_own", HIGH, library, None);
    go(&mut h, "Settings");
    let on = |h: &Window, name: &str| h.get_by_role_and_label(Role::Switch, name).accesskit_node().toggled() == Some(egui::accesskit::Toggled::True);
    let (autostart, menu) = ("Start the Toolbox with Windows", "Show in the Start menu");
    assert!(on(&h, autostart) && on(&h, menu) && !says(&h, "Switched off in Windows") && !says(&h, "starts another copy"));
    for (name, ask) in [(autostart, Ask::OwnAutostart { on: false }), (menu, Ask::StartMenu { on: false })] {
        click(&mut h, Role::Switch, name);
        assert_eq!(agent.read::<Ask>(), Some(ask));
        assert!(on(&h, name), "it shows what holds until the agent says otherwise");
    }

    change(&mut h, |l| l.own.autostart.state = Autostart::DisabledByWindows);
    assert!(!on(&h, autostart) && says(&h, "Switched off in Windows"));
    click(&mut h, Role::Switch, autostart);
    assert_eq!(agent.read::<Ask>(), Some(Ask::OwnAutostart { on: true }));

    // Another file that exists: an entry whose file is gone counts as this copy's.
    let other = std::path::PathBuf::from("C:\\Windows\\explorer.exe");
    change(&mut h, |l| (l.own.autostart.target, l.own.shortcut) = (Some(other.clone()), Some(other.clone())));
    assert!(!on(&h, autostart) && !on(&h, menu) && !says(&h, "Switched off in Windows"));
    assert_eq!(h.query_all_by_label_contains("C:\\Windows\\explorer.exe").count(), 2, "both name the other copy");
}

/// Nothing is imported or removed before its own button is pressed, and Cancel sends nothing.
#[test]
fn import_and_clean_up_wait_for_their_button() {
    let (mut h, agent) = settings("settings_confirm", library(collection()));
    for (button, ask) in [("Import: Cancel", None), ("Import", Some(Ask::Import { file: "C:\\Nowhere\\Backup.zip".into() }))] {
        lock(&h.state().shared).plan = Some(Ok(plan()));
        h.run_steps(4);
        assert!(says(&h, "Take over from C:\\Nowhere\\Backup.zip:") && says(&h, "Not on the list, left out: Gone"));
        assert!(silent(&h, &agent) && h.query_by_role(Role::Dialog).is_none());
        click(&mut h, Role::Button, button);
        assert!(h.state().import.plan.is_none());
        if ask.is_some() {
            assert_eq!(agent.read::<Ask>(), ask);
        }
        assert!(silent(&h, &agent), "{button}");
    }
    for (everything, button, ask) in [(false, "Remove: Cancel", None), (false, "Remove", Some(Ask::CleanUp { traces: traces() })), (true, "Uninstall and quit: Cancel", None), (true, "Uninstall and quit", Some(Ask::Uninstall))] {
        lock(&h.state().shared).traces = Some((everything, traces()));
        h.run_steps(4);
        assert!(says(&h, "C:\\Nowhere\\Gone.exe (gone)"));
        assert!(silent(&h, &agent) && h.query_by_role(Role::Dialog).is_none());
        click(&mut h, Role::Button, button);
        assert!(h.state().settings.traces.is_none());
        if ask.is_some() {
            assert_eq!(agent.read::<Ask>(), ask);
        }
        assert!(silent(&h, &agent), "{button}");
    }
}

/// Where there is nothing to do there is no button that does it.
#[test]
fn nothing_to_import_or_to_clean_up() {
    let (mut h, agent) = settings("settings_nothing", library(collection()));
    let nothing = Plan { toolbox: false, programs: vec![], ..plan() };
    for (plan, text) in [(Ok(nothing), "Nothing in the file fits here."), (Err("no zip file".to_string()), "Importing did not work – no zip file")] {
        lock(&h.state().shared).plan = Some(plan);
        h.run_steps(4);
        assert!(says(&h, text) && !button(&h, "Import"));
        click(&mut h, Role::Button, "Import: Cancel");
        assert!(!says(&h, text));
    }
    lock(&h.state().shared).traces = Some((false, vec![]));
    h.run_steps(4);
    assert!(says(&h, "Nothing to clean up") && !button(&h, "Remove"));
    click(&mut h, Role::Button, "Remove: Cancel");
    assert!(!says(&h, "Nothing to clean up") && silent(&h, &agent));
    // Uninstall all also ends the programs and the Toolbox, so there is something to do without a single entry.
    lock(&h.state().shared).traces = Some((true, vec![]));
    h.run_steps(4);
    assert!(button(&h, "Uninstall and quit"));
}

/// Only what takes something away is red.
#[test]
fn only_the_two_confirm_buttons_are_red() {
    let (mut h, _agent) = settings("settings_red", library(collection()));
    h.state_mut().import.plan = Some(Ok(plan()));
    for (everything, confirm) in [(false, "Remove"), (true, "Uninstall and quit")] {
        h.state_mut().settings.traces = Some((everything, traces()));
        h.run_steps(4);
        let red = egui::Color32::from_rgb(0x5a, 0x23, 0x23);
        let grounds: Vec<egui::Rect> = h.output().shapes.iter().filter_map(|s| if let egui::Shape::Rect(r) = &s.shape { (r.fill == red).then_some(r.rect) } else { None }).collect();
        let button = h.get_by_role_and_label(Role::Button, confirm).rect();
        assert!(grounds.len() == 1 && grounds[0].contains(button.center()), "{confirm} at {button:?}: {grounds:?}");
    }
}

/// The preview's agent answers with the reason (`the_preview_leaves_windows_alone` in agent.rs): it is shown, and there is
/// nothing to confirm.
#[test]
fn the_preview_s_refusal_is_shown() {
    let (mut h, agent) = settings("settings_preview", library(collection()));
    for (name, confirm, everything) in [("Clean up…", "Remove", false), ("Uninstall all…", "Uninstall and quit", true)] {
        click(&mut h, Role::Button, name);
        assert_eq!(agent.read::<Ask>(), Some(Ask::Traces { everything }));
        lock(&h.state().shared).toasts.push((t!("toast.next.not_here"), false));
        h.run_steps(2);
        assert!(says(&h, "This is the preview") && !button(&h, confirm), "{name}");
    }
}

/// The ✕ at a program asks once, and only the red button takes it off the list; the ✕ at a folder without one acts at
/// once.
#[test]
fn developers_take_programs_off_the_list() {
    let gone = Missing { stored: "..\\Gone".into(), folder: "C:\\Gone".into(), problem: Problem::NotFound };
    let (mut h, agent) = settings("settings_developer", Library { missing: vec![gone], ..library(collection()) });
    let question = "Remove Broken from the list?";
    let removed = |stored: &str| Some(Ask::Remove { stored: stored.into() });
    for answer in ["Cancel", "Escape", "Remove from the list"] {
        click(&mut h, Role::Button, "Broken: Remove from the list");
        h.run_steps(4);
        assert!(says(&h, question) && silent(&h, &agent));
        if answer == "Escape" {
            h.key_press(egui::Key::Escape);
            h.run_steps(8);
        } else {
            click_slowly(&mut h, answer, false);
        }
        assert!(!says(&h, question), "{answer}: asked once");
        if answer == "Remove from the list" {
            assert_eq!(agent.read::<Ask>(), removed("C:\\Nowhere\\Broken"));
        }
        assert!(silent(&h, &agent), "{answer}");
    }
    click(&mut h, Role::Button, "C:\\Gone: Remove from the list");
    assert_eq!(agent.read::<Ask>(), removed("..\\Gone"));
    assert!(h.query_by_role(Role::Dialog).is_none() && silent(&h, &agent));
}

/// A question ends with its reason: the program left the list by another way, or another place is shown.
#[test]
fn a_question_does_not_outlive_its_program_or_its_place() {
    let (mut h, agent) = settings("settings_question", library(collection()));
    let question = "Remove Broken from the list?";
    click(&mut h, Role::Button, "Broken: Remove from the list");
    h.run_steps(4);
    assert!(says(&h, question));
    show(&mut h, Some("game"));
    h.run_steps(4);
    assert!(!says(&h, question));
    go(&mut h, "Settings");
    h.run_steps(4);
    assert!(!says(&h, question));

    click(&mut h, Role::Button, "Broken: Remove from the list");
    h.run_steps(4);
    assert!(says(&h, question));
    change(&mut h, |l| l.programs.retain(|e| e.id() != "broken"));
    h.run_steps(4);
    assert!(!says(&h, question) && silent(&h, &agent));
}

/// "Add program…" is grey while a file dialog is open – so are export and import, which open one too. Where each program
/// lies is said, why a folder shows none, and which copy is built here.
#[test]
fn the_folders_of_the_list() {
    let json = r#"{"id":"built","name":"Built","exe":"B.exe","repository":"o/r","update_key":"k"}"#;
    let mut built = entry("C:\\Nowhere\\Built\\dist", json, Run { running: Some(false), ..Default::default() });
    (built.files.looked, built.files.built) = (true, true);
    let lost = |folder: &str, problem| Missing { stored: folder.into(), folder: folder.into(), problem };
    let missing = vec![lost("C:\\Gone", Problem::NotFound), lost("C:\\Bad", Problem::Broken("line 3".into())), lost("C:\\Twice", Problem::SameId("Game".into())), lost("C:\\Script", Problem::Script("Old".into()))];
    let (mut h, _agent) = settings("settings_folders", Library { missing, ..library([collection(), vec![built]].concat()) });
    for text in [
        "C:\\Nowhere\\Rayman",
        "C:\\Gone – folder or program.json not found",
        "C:\\Bad – program.json cannot be read: line 3",
        "C:\\Twice – the same program as “Game”, which is on the list already",
        "C:\\Script – the Toolbox can no longer start the script “Old”; its folder stays as it is",
    ] {
        assert!(says(&h, text), "{text}");
    }
    // The Toolbox of the test lies in no folder of sources, so the line can only be the program's.
    let line = h.get_by_label("Built here – a new version comes with build.ps1").rect();
    assert!(line.min.y >= h.get_by_role_and_label(Role::Button, "Built: Remove from the list").rect().max.y);

    let grey = |h: &Window| ["Add program…", "Export…", "Import…"].map(|n| h.get_by_role_and_label(Role::Button, n).accesskit_node().is_disabled());
    assert_eq!(grey(&h), [false; 3]);
    h.state().picking.store(true, Ordering::SeqCst);
    h.run_steps(2);
    assert_eq!(grey(&h), [true; 3]);
}

/// The agent says what did not work, and right after it that the settings are others now. "Size 150 %" would take the place
/// of that message: the new size counts from the next frame on.
#[test]
fn what_an_import_says_stays_when_the_size_changes() {
    const FAILED: &str = "Game could not be restored";
    let (mut h, agent) = open("settings_import_size", HIGH, library(collection()), None);
    {
        let shared = h.state().shared.clone();
        let mut s = lock(&shared);
        s.toasts.push((FAILED.into(), true));
        Arc::make_mut(s.library.as_mut().unwrap()).settings.zoom = 1.5;
        s.imported = true;
    }
    for _ in 0..4 {
        h.run_steps(1);
        assert!(says(&h, FAILED) && !says(&h, "Size 1"));
    }
    assert_eq!((h.ctx.zoom_factor(), h.state().look.as_ref().unwrap().zoom), (1.5, 1.5));
    std::thread::sleep(Duration::from_millis(450));
    h.run_steps(2);
    assert!(says(&h, FAILED) && silent(&h, &agent), "nobody has changed anything");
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
        let mut library = themed(theme, library([collection(), vec![demo("demo")]].concat()));
        library.missing = vec![Missing { stored: "..\\Gone".into(), folder: "C:\\Nowhere\\Gone".into(), problem: Problem::NotFound }];
        // Switched off by Windows, and a shortcut that starts another copy.
        library.own = crate::system::Own { exe: "C:\\Nowhere\\Toolbox.exe".into(), autostart: kit::autostart::Entry { state: Autostart::DisabledByWindows, target: Some("C:\\Nowhere\\Toolbox.exe".into()) }, shortcut: Some("C:\\Windows\\explorer.exe".into()) };
        let (mut h, _agent) = settings(&format!("settings-{theme}"), library);
        h.state_mut().import.plan = Some(Ok(plan()));
        // Clean up in the one, Uninstall all in the other.
        h.state_mut().settings.traces = Some((theme == "light", traces()));
        h.run_steps(4);
        results.add(h.try_snapshot(format!("settings_{theme}")));

        // The smallest window with the text twice as large.
        let mut library = themed(theme, self::library(collection()));
        library.settings.zoom = 2.0;
        let (mut h, _agent) = open(&format!("settings-large-{theme}"), SMALLEST, library, None);
        go(&mut h, "Settings");
        results.add(h.try_snapshot(format!("settings_large_{theme}")));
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
