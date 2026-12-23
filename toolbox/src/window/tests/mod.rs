//! The window drawn into memory (DESIGN.md 13): what the tests of its pages share, and what concerns the whole window –
//! where it opens, the bar at the left, an agent of another build, its end.

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};

use egui::Role;

use super::*;
use crate::library::{Missing, Run, Settings};
use crate::recent::{Crash, Message};
use kit::manifest::Manifest;
use kit::page::Block;

mod german;
mod get;
mod home;
mod program;
mod settings;
mod whole_way;

type Window = Harness<'static, App>;

/// Every test of this exe runs in a sandbox (`kit::ipc::sandbox`), however it is started: a window here looks for programs
/// by their real ids, and must never find the ones that are in use – they would take over its language, theme and size.
/// The C runtime calls this before `main`, so before any test can have asked for the name of a pipe.
#[used]
#[unsafe(link_section = ".CRT$XCU")]
static SANDBOX: extern "C" fn() = {
    extern "C" fn enter() {
        // No other thread runs yet.
        unsafe { std::env::set_var("TOOLBOX_SANDBOX", format!("unit{}", std::process::id())) };
    }
    enter
};

#[test]
fn the_tests_are_in_a_sandbox() {
    assert_eq!(ipc::sandbox(), format!(".unit{}", std::process::id()));
}

pub(crate) fn entry(folder: &str, json: &str, run: Run) -> Entry {
    let manifest = Manifest::parse(json).unwrap();
    let kind = manifest.kind();
    Entry { stored: folder.into(), folder: folder.into(), home: folder.into(), manifest, kind, run, autostart: None, files: Default::default() }
}

/// A library with these programs. Every path in it is made up, so the pictures are the same in every run.
pub(crate) fn library(programs: Vec<Entry>) -> Library {
    Library {
        settings: Settings { language: "en".into(), theme: "dark".into(), zoom: 1.0, ..Default::default() },
        programs,
        folder: "C:\\Nowhere\\Toolbox".into(),
        data: "C:\\Nowhere\\Toolbox\\data".into(),
        pid: std::process::id(),
        ..Default::default()
    }
}

/// The window as it opens on `wanted`, and the agent's end of its pipe. `name`: another one for every window of a test.
fn open(name: &str, size: [f32; 2], library: Library, wanted: Option<&str>) -> (Window, Arc<Conn>) {
    start(name, size, Shared { library: Some(Arc::new(library)), ..Default::default() }, wanted)
}

/// Opens on the first program, whose page has arrived.
fn open_page(name: &str, size: [f32; 2], library: Library, page: Page) -> (Window, Arc<Conn>) {
    let id = library.programs[0].id().to_string();
    // `connecting` keeps the window from looking for the program, which does not exist.
    let link = PageLink { id: id.clone(), page: Some(page), connecting: true, ..Default::default() };
    start(name, size, Shared { library: Some(Arc::new(library)), page: link, ..Default::default() }, Some(&id))
}

fn start(name: &str, size: [f32; 2], shared: Shared, wanted: Option<&str>) -> (Window, Arc<Conn>) {
    assert!(!ipc::sandbox().is_empty(), "never the programs in use");
    let id = format!("toolbox-window-{name}-{}", std::process::id());
    let server = ipc::Server::bind(&id).unwrap();
    let agent = ipc::connect(&id).unwrap();
    let agent_side = server.accept().unwrap();
    i18n::load(include_str!("../../../assets/i18n.json"));
    let app = App::new(Arc::new(Mutex::new(shared)), agent, wanted.map(String::from));
    // The symbols (⌂, ⚙ …) come from the Windows fonts, as in the real window.
    let setup = |ctx: &egui::Context| {
        ctx.add_font_provider(Arc::new(egui_system_font_provider::SystemFontProvider::new()));
        ui::load_icons_directly(ctx);
    };
    let mut window = Harness::builder().renderer(in_turn()).with_size(size).with_pixels_per_point(1.0).with_context_setup(setup).with_accessibility_check(true).build_eframe(|_| app);
    window.run_steps(4);
    (window, agent_side)
}

/// What draws the pictures, made by one test after the other: several at the same moment crashed the graphics driver now and
/// then (an access violation in every fifth run, found 2026-12-22).
fn in_turn() -> egui_kittest::LazyRenderer {
    static TURN: Mutex<()> = Mutex::new(());
    egui_kittest::LazyRenderer::new(|| {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        egui_kittest::wgpu::WgpuTestRenderer::new()
    })
}

fn themed(theme: &str, mut library: Library) -> Library {
    library.settings.theme = theme.into();
    library
}

/// The agent sends the library again, changed.
fn change(h: &mut Window, change: impl FnOnce(&mut Library)) {
    change_library(&h.state().shared, change);
    h.run_steps(4);
}

fn change_library(shared: &Mutex<Shared>, change: impl FnOnce(&mut Library)) {
    change(Arc::make_mut(lock(shared).library.as_mut().unwrap()));
}

/// `show` from the agent.
fn show(h: &mut Window, id: Option<&str>) {
    lock(&h.state().shared).show = Some(id.map(String::from));
    h.run_steps(4);
}

fn click(h: &mut Window, role: Role, name: &str) {
    h.get_by_role_and_label(role, name).click();
    h.run_steps(4);
}

/// A click in the bar at the left.
fn go(h: &mut Window, name: &str) {
    click(h, Role::Tab, name);
}

fn program_page(id: &str) -> Place {
    Place::Program(id.into())
}

/// Is this text on the screen?
fn says(h: &Window, text: &str) -> bool {
    h.query_all_by_label_contains(text).next().is_some()
}

/// The last message.
fn toast(h: &mut Window, text: &str) -> bool {
    h.run_steps(1);
    says(h, text)
}

/// A question comes up unseen in its first pass, so clicks after one take longer.
fn click_slowly(h: &mut Window, name: &str, last: bool) {
    let nodes: Vec<_> = h.get_all_by_role_and_label(Role::Button, name).collect();
    if last { nodes.last().unwrap().click() } else { nodes[0].click() }
    drop(nodes);
    h.run_steps(8);
}

fn offer(id: &str, name: &str) -> Offer {
    Offer { id: id.into(), name: name.into(), description: "What it does".into(), repository: "o/r".into(), update_key: kit::update::KEY.into(), needs: None, soon: false }
}

/// The list of "Get programs" as it is for the first release. A copy, so that the list in this repo – signed with the
/// release key – can change without a test or a picture changing with it.
fn first_list() -> Vec<Offer> {
    let list: serde_json::Value = serde_json::from_str(include_str!("../../../tests/programs.json")).unwrap();
    serde_json::from_value(list["programs"].clone()).unwrap()
}

/// The same list once everything on it is released.
fn all_released() -> Vec<Offer> {
    first_list().into_iter().map(|offer| Offer { soon: false, ..offer }).collect()
}

/// Programs without a page of their own – a kit program's would show a spinner, and every picture would differ.
fn collection() -> Vec<Entry> {
    let stopped = Run { running: Some(false), ..Default::default() };
    vec![
        entry("C:\\Nowhere\\Game", r#"{"id":"game","name":"Game","version":"1.2","description":"A plain exe","exe":"G.exe"}"#, Run { running: Some(true), ..Default::default() }),
        entry("C:\\Nowhere\\Broken", r#"{"id":"broken","name":"Broken","exe":"B.exe"}"#, Run { crashed: true, ..stopped.clone() }),
        entry("C:\\Nowhere\\Rayman", r#"{"id":"rayman","name":"Rayman","category":"Games","exe":"r.exe","button":{"de":"Spielen","en":"Play"}}"#, stopped),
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

/// The Hardware Monitor: its manifest says that it has a window of its own.
fn hardware_monitor() -> Entry {
    let json = r#"{"id":"hardware_monitor","name":"Hardware Monitor","version":"1.0.3","category":"Tools","exe":"HardwareMonitor.exe","protocol":1,"background":true,"window":true}"#;
    entry("C:\\Nowhere\\HM", json, Run { running: Some(true), ..Default::default() })
}

// ---------- where it opens ----------

const SIZE: [f32; 2] = super::SIZE;
const NOT_LISTED: &str = "This program is not on the Toolbox's list.";

#[test]
fn it_opens_on_the_overview_or_on_the_program_asked_for() {
    let (h, _agent) = open("start", SIZE, library(collection()), None);
    assert_eq!(h.state().place, Place::Overview);
    let (h, _agent) = open("start_id", SIZE, library(collection()), Some("rayman"));
    assert_eq!(h.state().place, program_page("rayman"));
    let (mut h, _agent) = open("start_unknown", SIZE, library(collection()), Some("gone"));
    assert_eq!(h.state().place, Place::Overview);
    assert!(toast(&mut h, NOT_LISTED));
}

#[test]
fn show_goes_to_a_program_and_keeps_the_place_without_one() {
    let (mut h, _agent) = open("show", SIZE, library(collection()), None);
    show(&mut h, Some("broken"));
    assert_eq!(h.state().place, program_page("broken"));
    show(&mut h, None);
    assert_eq!(h.state().place, program_page("broken"));
    go(&mut h, "Settings");
    show(&mut h, None);
    assert_eq!(h.state().place, Place::Settings);
    assert!(!says(&h, NOT_LISTED));

    show(&mut h, Some("later"));
    assert_eq!(h.state().place, Place::Overview);
    assert!(toast(&mut h, NOT_LISTED));
    // The Toolbox itself: the Overview.
    show(&mut h, Some("broken"));
    show(&mut h, Some(library::OWN_ID));
    assert_eq!(h.state().place, Place::Overview);
    // It is not remembered: when the program comes, the page under the user stays.
    change(&mut h, |l| l.programs.push(demo("later")));
    assert_eq!(h.state().place, Place::Overview);
}

/// The size from the settings is no change: "Size 150 %" would hide the message.
#[test]
fn the_message_is_seen_at_another_size() {
    let mut library = library(collection());
    library.settings.zoom = 1.5;
    let (mut h, _agent) = open("start_size", SIZE, library, Some("gone"));
    assert_eq!(h.ctx.zoom_factor(), 1.5);
    assert!(toast(&mut h, NOT_LISTED) && !says(&h, "Size 150 %"));
}

/// Before the first library nothing can be said about an id.
#[test]
fn an_id_waits_for_the_first_library() {
    let (mut h, _agent) = start("wait", SIZE, Shared::default(), Some("rayman"));
    assert_eq!((h.state().place.clone(), h.state().wanted.as_deref()), (Place::Overview, Some("rayman")));
    lock(&h.state().shared).library = Some(Arc::new(library(collection())));
    h.run_steps(4);
    assert_eq!((h.state().place.clone(), h.state().wanted.as_deref()), (program_page("rayman"), None));
}

#[test]
fn a_program_that_is_taken_off_the_list_leaves_the_overview() {
    let (mut h, _agent) = open("removed", SIZE, library(collection()), Some("broken"));
    change(&mut h, |l| l.programs.retain(|e| e.id() != "game"));
    assert_eq!(h.state().place, program_page("broken"), "another one was removed");
    change(&mut h, |l| l.programs.retain(|e| e.id() != "broken"));
    assert_eq!(h.state().place, Place::Overview);
    assert!(!says(&h, NOT_LISTED), "the user knows what he did");
}

#[test]
fn a_conflict_is_asked_about_on_the_overview() {
    let (mut h, _agent) = open("conflict", SIZE, library(collection()), None);
    go(&mut h, "Settings");
    lock(&h.state().shared).added = Some(Added { conflicts: vec![conflict()], ..Default::default() });
    h.run_steps(4);
    assert_eq!(h.state().place, Place::Overview);
    assert!(says(&h, "Use D:\\Copy\\Game instead?"));
}

/// Scripts cannot be started any more. Whatever else "Add program…" did is said in the same message.
#[test]
fn what_adding_a_script_says() {
    let (mut h, _agent) = open("added_script", SIZE, library(collection()), None);
    go(&mut h, "Settings");
    let scripts = || vec!["Rayman (script)".into(), "Other".into()];
    let sentence = "The Toolbox can no longer start scripts: Rayman (script), Other";
    for (added, text) in [
        (Added { scripts: scripts(), ..Default::default() }, sentence.to_string()),
        (Added { added: vec!["Game".into()], scripts: scripts(), ..Default::default() }, format!("Added: Game · {sentence}")),
        (Added { known: 1, scripts: scripts(), ..Default::default() }, format!("Already on the list. · {sentence}")),
        (Added::default(), "There is no program in this folder or one level below it (no program.json).".into()),
    ] {
        lock(&h.state().shared).added = Some(added);
        h.run_steps(2);
        assert!(h.query_by_label(&text).is_some(), "{text}");
    }
    assert_eq!(h.state().place, Place::Settings);
}

fn conflict() -> Conflict {
    Conflict { name: "Game".into(), listed: "C:\\Nowhere\\Game".into(), new: "D:\\Copy\\Game".into() }
}

// ---------- the bar at the left ----------

#[test]
fn the_bar_leads_everywhere() {
    let (mut h, agent) = open("bar", SIZE, library(collection()), None);
    for (name, place) in [("Broken", program_page("broken")), ("Settings", Place::Settings), ("Rayman", program_page("rayman")), ("Overview", Place::Overview), ("Get programs", Place::Get)] {
        go(&mut h, name);
        assert_eq!(h.state().place, place);
        let row = h.get_by_role_and_label(Role::Tab, name);
        assert_eq!(row.accesskit_node().is_selected(), Some(true), "{name}");
        assert_eq!(h.get_all_by_role(Role::Tab).filter(|n| n.accesskit_node().is_selected() == Some(true)).count(), 1);
    }
    assert_eq!(agent.read::<Ask>(), Some(Ask::Catalog), "the list is loaded with the click, and nothing was sent before");
    // The status is under the name; a screen reader hears it with the row.
    assert_eq!(h.get_by_role_and_label(Role::Tab, "Broken").accesskit_node().description().as_deref(), Some("Crashed"));
}

/// A dot where something new waits, and what it means – at the settings for the Toolbox itself.
#[test]
fn the_bar_marks_what_is_newer() {
    let (mut h, _agent) = open("bar_newer", SIZE, library(collection()), None);
    let newer = |version: &str| crate::versions::Version { version: version.into(), notes: String::new() };
    change(&mut h, |l| l.newer = [("game".to_string(), newer("1.3")), (library::OWN_ID.to_string(), newer("9.0"))].into());
    let description = |name: &str| h.get_by_role_and_label(Role::Tab, name).accesskit_node().description().unwrap_or_default();
    assert_eq!([description("Game"), description("Settings"), description("Broken")], ["Running · Update to 1.3 available", "Update to 9.0 available", "Crashed"]);
}

/// The agent hears when the window goes into the taskbar and when it comes back, once each.
#[test]
fn away_and_back_is_told() {
    let (mut h, agent) = open("back", SIZE, library(collection()), None);
    let minimised = |h: &mut Window, on: bool| {
        h.input_mut().viewports.entry(egui::ViewportId::ROOT).or_default().minimized = Some(on);
        let ctx = h.ctx.clone();
        h.run_steps(1);
        h.state_mut().hear(&ctx);
    };
    for on in [false, true, true, false, false] {
        minimised(&mut h, on);
    }
    h.state().ask(Ask::UpdateAll);
    assert_eq!([(); 3].map(|()| agent.read::<Ask>()), [Some(Ask::Away { on: true }), Some(Ask::Away { on: false }), Some(Ask::UpdateAll)]);
}

/// An update that is under way stands there instead of the status.
#[test]
fn the_bar_shows_an_update() {
    let (mut h, _agent) = open("bar_update", SIZE, library(collection()), None);
    change(&mut h, |l| drop(l.updating.insert("game".into(), Updating::Downloading("2.1".into()))));
    assert_eq!(h.get_by_role_and_label(Role::Tab, "Game").accesskit_node().description().as_deref(), Some("Loading version 2.1 …"));
}

fn many(count: usize) -> Vec<Entry> {
    let program = |i: usize| {
        let json = format!(r#"{{"id":"p{i}","name":"Program {i:02} with a name that is too long for the bar","exe":"P.exe"}}"#);
        entry("C:\\Nowhere\\P", &json, Run { running: Some(i % 2 == 0), ..Default::default() })
    };
    (1..=count).map(program).collect()
}

/// In the smallest window, also with the text twice as large, the two rows at the bottom stay in sight; the programs
/// between scroll.
#[test]
fn thirty_programs_scroll_and_the_bottom_stays() {
    for (name, zoom) in [("many", 1.0), ("many_large", 2.0)] {
        let mut library = library(many(30));
        library.settings.zoom = zoom;
        let (mut h, _agent) = open(name, SMALLEST, library, None);
        let screen = h.ctx.content_rect();
        assert_eq!(screen.width(), SMALLEST[0] / zoom, "points");
        let place = |h: &Window, name: &str| h.get_by_role_and_label(Role::Tab, name).rect();
        let program = |i: usize| format!("Program {i:02} with a name that is too long for the bar");
        let fixed = ["Overview", "Get programs", "Settings"].map(|n| place(&h, n));
        assert!(fixed.iter().all(|r| screen.contains_rect(*r)), "{name}: {fixed:?}");
        assert!(place(&h, &program(1)).min.y >= fixed[0].max.y, "under the Overview");
        assert!(place(&h, &program(30)).min.y > fixed[1].min.y, "the last one is out of sight");

        // By keyboard: the focus takes the list along.
        h.get_by_role_and_label(Role::Tab, &program(30)).focus();
        h.run_steps(4);
        h.get_by_role_and_label(Role::Tab, &program(30)).scroll_to_me();
        h.run_steps(8);
        let last = place(&h, &program(30));
        assert!(last.min.y >= fixed[0].max.y && last.max.y <= fixed[1].min.y, "{name}: {last:?} between {fixed:?}");
        assert_eq!(["Overview", "Get programs", "Settings"].map(|n| place(&h, n)), fixed, "nothing else moves");
        go(&mut h, &program(30));
        assert_eq!(h.state().place, program_page("p30"));
    }
}

/// The bar says where one is, also when the program was not chosen in it: its row is brought into sight. After that the
/// list can be scrolled away from it.
#[test]
fn the_chosen_program_comes_into_sight() {
    for (name, size, zoom) in [("sight", SIZE, 1.0), ("sight_150", SIZE, 1.5), ("sight_small", SMALLEST, 1.0), ("sight_200", SMALLEST, 2.0)] {
        let mut library = library(many(30));
        library.settings.zoom = zoom;
        let program = |i: usize| format!("Program {i:02} with a name that is too long for the bar");
        let seen = |h: &Window, i: usize| {
            let row = |name: &str| h.get_by_role_and_label(Role::Tab, name).rect();
            let row = (row(&program(i)), row("Overview").max.y, row("Get programs").min.y);
            row.0.min.y >= row.1 - 0.5 && row.0.max.y <= row.2 + 0.5
        };
        let (mut h, _agent) = open(name, size, library.clone(), Some("p30"));
        assert!(seen(&h, 30) && !seen(&h, 1), "{name}: at the start");
        show(&mut h, Some("p1"));
        assert!(seen(&h, 1) && !seen(&h, 30), "{name}: `show`");
        h.state_mut().place = program_page("p17");
        h.run_steps(4);
        assert!(seen(&h, 17), "{name}: a card on the Overview");

        show(&mut h, Some("p1"));
        h.get_by_role_and_label(Role::Tab, &program(30)).scroll_to_me();
        h.run_steps(8);
        assert!(seen(&h, 30) && !seen(&h, 1), "{name}: scrolled by the user");
        // Text of another size: another room.
        let other = if zoom < 2.0 { zoom + 0.5 } else { 1.75 };
        h.state_mut().look.as_mut().unwrap().zoom = other;
        h.ctx.set_zoom_factor(other);
        h.run_steps(4);
        assert!(seen(&h, 1), "{name}: at another size");
    }
}

/// What is cut off is shown while the mouse is over the row; a name that fits needs no hint.
#[test]
fn a_cut_name_is_shown_in_full() {
    let (mut h, _agent) = open("cut", SIZE, library([many(1), collection()].concat()), None);
    let long = "Program 01 with a name that is too long for the bar";
    for (name, hint) in [(long, format!("{long}\nNot running")), ("Broken", "Broken\nCrashed".to_string())] {
        h.get_by_role_and_label(Role::Tab, name).hover();
        h.run_steps(20);
        assert_eq!(h.query_by_label(&hint).is_some(), name == long, "{name}");
    }
}

/// With the text twice as large the smallest window leaves little room: nothing on a page may stand beside it.
#[test]
fn every_page_fits_the_smallest_window_at_200_percent() {
    let mut library = library(vec![hardware_monitor(), collection().remove(2)]);
    library.settings.zoom = 2.0;
    library.programs[0].manifest.description = "Temperatures, fans and power in the taskbar, with a long description".into();
    let (mut h, _agent) = open("narrow", SMALLEST, library, None);
    let screen = h.ctx.content_rect();
    for name in ["Overview", "Hardware Monitor", "Rayman", "Settings", "Get programs"] {
        go(&mut h, name);
        h.run_steps(2);
        let bar = h.get_by_role_and_label(Role::Tab, "Overview").rect().max.x;
        for role in [Role::Button, Role::Switch, Role::CheckBox] {
            for button in h.query_all_by_role(role) {
                let rect = button.rect();
                assert!(rect.min.x >= bar && rect.max.x <= screen.max.x, "{name}: {:?} at {rect:?}, the bar ends at {bar}", button.accesskit_node().label());
            }
        }
    }
}

// ---------- an agent of an older build ----------

const NEW_BUILD: &str = "A new version of the Toolbox is already here.";

/// Another program that runs until it is dropped.
struct Other(std::process::Child);

impl Other {
    fn start() -> Other {
        use std::os::windows::process::CommandExt;
        const NO_WINDOW: u32 = 0x0800_0000;
        // It waits for a line that never comes.
        Other(std::process::Command::new("cmd.exe").args(["/d", "/c", "set /p x="]).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).creation_flags(NO_WINDOW).spawn().unwrap())
    }
}

impl Drop for Other {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn an_older_agent_is_told_by_its_process() {
    let me = std::env::current_exe().unwrap();
    let other = Other::start();
    assert!(agent_is_older(0, &me), "an agent from before the field");
    assert!(agent_is_older(other.0.id(), &me));
    assert!(!agent_is_older(std::process::id(), &me));
    assert!(!agent_is_older(u32::MAX - 3, &me), "what cannot be known is no reason for a notice");
}

#[test]
fn an_older_agent_is_named_on_every_page() {
    let other = Other::start();
    for (name, pid) in [("old_none", 0), ("old_other", other.0.id())] {
        let library = Library { pid, ..library(vec![hardware_monitor()]) };
        let (mut h, agent) = open(name, SIZE, library, None);
        // It does not know "Open", so the button is one that works.
        assert!(h.query_by_label("Hardware Monitor: Stop").is_some() && h.query_by_label("Hardware Monitor: Open").is_none());
        for place in ["Overview", "Hardware Monitor", "Settings"] {
            go(&mut h, place);
            assert!(says(&h, NEW_BUILD), "{name}: {place}");
        }
        go(&mut h, "Hardware Monitor");
        assert!(h.query_by_role_and_label(Role::Button, "Stop").is_some() && h.query_by_role_and_label(Role::Button, "Open").is_none());
        click(&mut h, Role::Button, "Restart the Toolbox");
        assert_eq!(agent.read::<Ask>(), Some(Ask::RestartToolbox));
    }
}

#[test]
fn an_agent_of_the_same_build_is_not_mentioned() {
    let (mut h, agent) = open("same_build", SIZE, library(vec![hardware_monitor()]), None);
    assert!(!says(&h, NEW_BUILD));
    click(&mut h, Role::Button, "Hardware Monitor: Open");
    go(&mut h, "Hardware Monitor");
    assert!(!says(&h, NEW_BUILD));
    click(&mut h, Role::Button, "Open");
    let open = Some(Ask::Open { id: "hardware_monitor".into() });
    assert_eq!([agent.read(), agent.read()], [open.clone(), open]);
}

// ---------- the end, and a minimised window ----------

/// eframe calls only `logic` while the window is minimised. That alone closes it when the agent has ended, and brings it
/// back when the agent asks for it.
#[test]
fn logic_alone_hears_the_agent() {
    let (h, _agent) = open("logic", SIZE, library(collection()), None);
    let shared = h.state().shared.clone();
    let app = App::new(shared.clone(), h.state().agent.clone(), None);
    let mut placed = Placed { app, place: WindowPlace::default() };
    let ctx = egui::Context::default();
    let mut frame = eframe::Frame::_new_kittest();
    let mut commands = || {
        let out = ctx.run_logic(&egui::RawInput::default(), |ctx| eframe::App::logic(&mut placed, ctx, &mut frame));
        out.viewport_commands.into_values().flatten().collect::<Vec<_>>()
    };
    assert_eq!(commands(), []);
    lock(&shared).show = Some(Some("game".into()));
    assert_eq!(commands(), [ViewportCommand::Minimized(false), ViewportCommand::Focus]);
    assert_eq!(commands(), []);
    lock(&shared).closed = true;
    assert_eq!(commands(), [ViewportCommand::Close]);
    drop(commands);
    assert_eq!(placed.app.wanted.as_deref(), Some("game"), "the page follows with the next frame");
}

/// Tab shows where the focus is.
#[test]
fn the_focus_has_a_frame() {
    let (mut h, _agent) = open("focus", SIZE, library(collection()), None);
    let framed = |h: &Window| h.output().shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(r) if r.stroke.width == 2.0 && r.stroke_kind == egui::StrokeKind::Outside));
    assert!(!framed(&h));
    h.key_press(egui::Key::Tab);
    h.run_steps(4);
    assert!(framed(&h));
}

/// The bar at the bottom: what the button under the mouse opens, else the last message; it does not change its height.
#[test]
fn the_footer_shows_the_target_or_the_last_message() {
    let (mut h, _agent) = open("footer", SIZE, library(collection()), Some("rayman"));
    let settings = h.get_by_role_and_label(Role::Tab, "Settings").rect();
    lock(&h.state().shared).toasts.push(("Saved".into(), false));
    h.run_steps(2);
    assert!(says(&h, "Saved"));
    h.get_by_role_and_label(Role::Button, "Play").hover();
    h.run_steps(3);
    assert!(says(&h, "C:\\Nowhere\\Rayman\\r.exe") && !says(&h, "Saved"));
    assert_eq!(h.get_by_role_and_label(Role::Tab, "Settings").rect(), settings);
}

// ---------- the whole window: every place, every size, with the mouse and by keyboard ----------

/// Every program that needs one has a page with this: something of every kind that can be clicked or typed into.
const PAGE: &str = r#"{"blocks":[
    {"type":"section","title":"First","tab":"first","blocks":[
        {"type":"switch","label":"A switch","key":"on","value":true},
        {"type":"slider","label":"A slider","key":"rate","value":2.5,"min":0,"max":10,"step":0.5,"unit":"s"},
        {"type":"choice","label":"A choice","key":"size","value":"m","options":[{"value":"s","label":"Small"},{"value":"m","label":"Medium"}]},
        {"type":"choice","label":"Pictures","key":"zone","value":"l","options":[{"value":"l","label":"Left","text":"","picture":{"frame":[5120,1440],"rect":[0,0,2560,1440]}},{"value":"r","label":"Right","text":"","picture":{"frame":[5120,1440],"rect":[2560,0,2560,1440]}}]},
        {"type":"entry","label":"Text","key":"name","value":"Anna"},
        {"type":"buttons","buttons":[{"label":"Test","action":"a","look":"primary"},{"label":"Delete","action":"c","look":"danger","confirm":"Sure?"},{"label":"Help","action":"d","look":"link"}]}
    ]},
    {"type":"section","title":"Second","tab":"second","blocks":[]},
    {"type":"list","key":"games","groups":[{"id":"on","label":"Active","open":true}],"sorts":[],"empty":"None","items":[
        {"id":"a","title":"One","subtitle":"a.exe","state":"ok","text":"held","group":"on","button":{"label":"Play","action":"play"}},
        {"id":"b","title":"Two","subtitle":"b.exe","state":"warn","text":"waits","group":"on"}
    ]}
]}"#;

/// So many programs: first one of every kind in a state of its own, then plain ones. In a Toolbox that is started for the
/// first time, lies in a bad place and has something to tell.
fn mixed(count: usize) -> Library {
    let message = |text: &str, error| Message { time: 1, at: "2026-12-22 19:31".into(), text: text.into(), error };
    let recent = vec![message("Whole was ended by force. Then came a sentence that is too long for one line of a small window.", true), message("Tired crashed and was started again (1 of 3).", false)];
    let news = Library { welcome: true, awkward_place: true, recent, ..library(vec![]) };
    if count == 0 {
        return news;
    }
    let kit = |id: &str, name: &str, background: bool, run: Run, start_missing: bool| {
        let json = format!(
            r#"{{"id":"{id}","name":"{name}","version":"1.0.3","description":"What it does, in a line that is too long for a small window with large text","exe":"P.exe","protocol":1,"background":{background},"repository":"o/r","update_key":"k"}}"#
        );
        let files = crate::library::Files { looked: true, readme: Some("C:\\Nowhere\\README.md".into()), log: true, settings: true, start_missing, ..Default::default() };
        Entry { files, ..entry(&format!("C:\\Nowhere\\{name}"), &json, run) }
    };
    let running = |text: &str| Run { running: Some(true), text: text.into(), ..Default::default() };
    let mut programs = collection();
    programs.push(kit("hardware_monitor", "Hardware Monitor", true, running("CPU 54 °C · GPU 48 °C · 3 fans at 2150 rpm"), false));
    programs.push(kit("window_whole", "Whole", true, running(""), false));
    programs.push(kit("window_tired", "Tired", true, Run { running: Some(false), crashed: true, gave_up: true, ..Default::default() }, false));
    programs.push(kit("window_lost", "Lost", false, Run { running: Some(false), ..Default::default() }, true));
    programs.extend(many(count.saturating_sub(programs.len())));
    let missing = vec![
        Missing { stored: "..\\Gone".into(), folder: "C:\\Gone".into(), problem: Problem::NotFound },
        Missing { stored: "..\\Old".into(), folder: "C:\\Old".into(), problem: Problem::Script("Old script".into()) },
    ];
    // One that runs and one that is shown as not running did not end when they were asked to.
    let stuck = ["window_whole".to_string(), "window_tired".to_string()].into();
    let crashes = [("window_tired".to_string(), Crash { time: 1, at: "2026-12-22 19:31".into() })].into();
    Library { programs, missing, stuck, crashes, ..news }
}

/// Fills the place that is shown with everything it can hold.
fn fill(h: &mut Window) {
    match h.state().place.clone() {
        Place::Overview => h.state_mut().home.conflicts = vec![conflict(), Conflict { new: "D:\\Other\\Game".into(), ..conflict() }],
        Place::Get => lock(&h.state().shared).catalog = Some(Ok(vec![offer("game", "Game"), offer("new_one", "New one"), offer("cube_game", "Cube Game"), offer("hardware_monitor", "Hardware Monitor"), offer("discord_plus", "Discord Plus")])),
        Place::Settings => {
            h.state_mut().import.plan = Some(Ok(Plan { file: "C:\\Nowhere\\Backup.zip".into(), toolbox: true, programs: vec!["Game".into()], skipped: vec!["Gone".into()], without_logins: false }));
            h.state_mut().settings.traces = Some((true, vec![Trace::Shortcut { path: "C:\\Nowhere\\S.lnk".into(), target: None }]));
            if h.query_by_label(&t!("gear.add")).is_none() {
                h.get_by_label(&t!("settings.developer")).scroll_to_me();
                h.run_steps(20);
                h.get_by_label(&t!("settings.developer")).click();
                h.run_steps(30);
            }
        }
        Place::Program(id) => {
            let shared = h.state().shared.clone();
            let mut s = lock(&shared);
            if s.library.as_ref().unwrap().programs.iter().any(|e| e.id() == id && e.kind == Kind::Kit && !e.files.start_missing) {
                // Another number than the thread that looks for the program: it does not exist.
                s.page = PageLink { id, serial: s.page.serial + 1, page: Some(page(PAGE)), connecting: true, ..Default::default() };
            }
        }
    }
    h.run_steps(4);
}

/// A window with so many programs, and the names of all rows in its bar.
fn whole(name: &str, size: [f32; 2], zoom: f32, count: usize, theme: &str) -> (Window, Arc<Conn>, Vec<String>) {
    let mut library = themed(theme, mixed(count));
    library.settings.zoom = zoom;
    let (h, agent) = open(name, size, library, None);
    let rows: Vec<String> = h.get_all_by_role(Role::Tab).map(|n| n.accesskit_node().label().unwrap_or_default()).collect();
    assert_eq!(rows.len(), count + 3, "the programs, the Overview, \"Get programs\" and the settings");
    (h, agent, rows)
}

/// Which place a row of the bar opens.
fn place_of(h: &Window, row: &str) -> Place {
    match row {
        "Overview" => Place::Overview,
        "Get programs" => Place::Get,
        "Settings" => Place::Settings,
        name => program_page(lock(&h.state().shared).library.as_ref().unwrap().programs.iter().find(|e| e.manifest.name.get("en") == name).unwrap().id()),
    }
}

/// Something to click, to drag or to type into, as a screen reader hears it.
struct Thing {
    id: egui::accesskit::NodeId,
    role: Role,
    name: String,
    enabled: bool,
}

fn things(h: &Window) -> Vec<Thing> {
    let nodes = h.root().children_recursive().map(|n| n.accesskit_node());
    let input = nodes.filter(|n| egui::accessibility::is_input(n.role()) && !n.is_hidden() && !n.data().is_read_only());
    input.map(|n| Thing { id: n.locate().0, role: n.role(), name: n.label().unwrap_or_default(), enabled: !n.is_disabled() }).collect()
}

/// These stand twice on a page and mean the same both times: a program's page (its notice and its card), its log and
/// "Restart the Toolbox" (the notice and the usual place).
fn may_stand_twice(name: &str) -> bool {
    name.ends_with(&format!(": {}", t!("home.page"))) || [t!("kit.frame.log"), t!("toolbox.restart")].iter().any(|t| t == name)
}

/// What must hold on every page: everything that reacts to a click has a name, no two of them the same one, and nothing
/// stands beside the page or over something else.
fn look_over(h: &Window, at: &str) {
    let things = things(h);
    let widgets: Vec<egui::WidgetRect> = h.ctx.viewport(|v| v.prev_pass.widgets.layers().flat_map(|(_, w)| w.to_vec()).collect());
    // Not a scroll bar or a text that can be marked: those take a click, but never the focus.
    let widgets: Vec<_> = widgets.into_iter().filter(|w| w.sense.senses_click() && w.sense.is_focusable() && w.rect.is_positive()).collect();
    let nodes = h.root().children_recursive().map(|n| n.accesskit_node());
    let names: std::collections::HashMap<_, _> = nodes.map(|n| (n.locate().0, n.label().unwrap_or_default())).collect();
    let name = |w: &egui::WidgetRect| names.get(&w.id.accesskit_id()).cloned().unwrap_or_default();
    let screen = h.ctx.content_rect();
    for (i, widget) in widgets.iter().enumerate() {
        assert!(!name(widget).trim().is_empty(), "{at}: no name at {:?}", widget.rect);
        assert!(widget.rect.min.x >= -0.5 && widget.rect.max.x <= screen.max.x + 0.5, "{at}: {:?} stands beside the page at {:?}", name(widget), widget.rect);
        // A row of a list holds its own button.
        let holds = |a: &egui::WidgetRect, b: &egui::WidgetRect| a.rect.contains_rect(b.rect);
        for other in widgets[..i].iter().filter(|o| o.layer_id == widget.layer_id && !holds(o, widget) && !holds(widget, o)) {
            let both = other.interact_rect.intersect(widget.interact_rect);
            assert!(both.width() < 1.0 || both.height() < 1.0, "{at}: {:?} and {:?} overlap at {both:?}", name(other), name(widget));
        }
    }
    for (i, thing) in things.iter().enumerate() {
        assert!(!thing.name.trim().is_empty(), "{at}: a {:?} without a name", thing.role);
        let twice = things[..i].iter().any(|t| t.role == thing.role && t.name == thing.name);
        assert!(!twice || may_stand_twice(&thing.name), "{at}: two {:?} are called {:?}", thing.role, thing.name);
    }
}

/// Clicks on the rows of the bar with 0, 7 and 30 programs, in both themes.
fn with_the_mouse(name: &str, size: [f32; 2], zoom: f32) {
    for (count, theme) in [0, 7, 30].into_iter().flat_map(|count| [(count, "dark"), (count, "light")]) {
        let (mut h, _agent, mut rows) = whole(&format!("{name}_{count}_{theme}"), size, zoom, count, theme);
        // The plain ones among thirty are all alike: the first and the last of them will do.
        if count == 30 {
            let plain: Vec<_> = rows.iter().filter(|r| r.starts_with("Program ")).cloned().collect();
            rows.retain(|r| !plain[1..plain.len() - 1].contains(r));
        }
        for row in &rows {
            let at = format!("{row}, {size:?} at {zoom}, {count} programs, {theme}");
            h.get_by_role_and_label(Role::Tab, row).scroll_to_me();
            h.run_steps(8);
            go(&mut h, row);
            assert_eq!(h.state().place, place_of(&h, row), "{at}");
            look_over(&h, &at);
            fill(&mut h);
            look_over(&h, &at);
        }
    }
}

#[test]
fn every_place_with_the_mouse() {
    with_the_mouse("mouse", SIZE, 1.0);
}

#[test]
fn every_place_with_the_mouse_in_the_smallest_window() {
    with_the_mouse("mouse_small", SMALLEST, 1.0);
}

#[test]
fn every_place_with_the_mouse_at_200_percent() {
    with_the_mouse("mouse_large", SMALLEST, 2.0);
}

/// The widget with the focus, and whether all of it that has room is in sight.
fn focused(h: &Window) -> Option<(egui::accesskit::NodeId, bool)> {
    let id = h.ctx.memory(|m| m.focused())?;
    let widget = h.ctx.read_response(id)?;
    let room = h.ctx.content_rect().height() / 4.0;
    Some((id.accesskit_id(), widget.interact_rect.height() >= widget.rect.height().min(room) - 0.5))
}

/// One press of Tab, until the page has followed.
fn tab(h: &mut Window) -> Option<egui::accesskit::NodeId> {
    h.key_press(egui::Key::Tab);
    h.run_steps(3);
    for _ in 0..12 {
        if focused(h).is_none_or(|(_, seen)| seen) {
            break;
        }
        h.run_steps(1);
    }
    focused(h).map(|(id, seen)| {
        let name = || things(h).into_iter().find(|t| t.id == id).map(|t| t.name);
        assert!(seen, "{:?}: the focus is on {:?}, out of sight", h.state().place, name());
        id
    })
}

/// Everything Tab reaches until it comes round again.
fn tab_round(h: &mut Window) -> Vec<egui::accesskit::NodeId> {
    let mut reached = vec![];
    for _ in 0..200 {
        match tab(h) {
            Some(id) if reached.contains(&id) => return reached,
            Some(id) => reached.push(id),
            None => {}
        }
    }
    panic!("Tab does not come round");
}

/// Without a mouse: Tab reaches everything on every page and never leaves the focus out of sight, and Enter on a row of
/// the bar opens its place.
fn by_keyboard(name: &str, size: [f32; 2], zoom: f32) {
    for count in [0, 7] {
        let (mut h, _agent, rows) = whole(&format!("{name}_{count}"), size, zoom, count, "dark");
        for row in &rows {
            let at = format!("{row}, {size:?} at {zoom}, {count} programs");
            let target = h.get_by_role_and_label(Role::Tab, row).accesskit_node().locate().0;
            let mut presses = 0;
            while tab(&mut h) != Some(target) {
                presses += 1;
                assert!(presses < 200, "{at}: Tab never comes to it");
            }
            h.key_press(egui::Key::Enter);
            h.run_steps(4);
            assert_eq!(h.state().place, place_of(&h, row), "{at}");
            assert_eq!(focused(&h).map(|(id, _)| id), Some(target), "{at}: the focus stays on the row");
            fill(&mut h);
            let reached = tab_round(&mut h);
            let left_out: Vec<_> = things(&h).into_iter().filter(|t| t.enabled && !reached.contains(&t.id)).map(|t| (t.role, t.name)).collect();
            assert!(left_out.is_empty(), "{at}: Tab does not reach {left_out:?}");
        }
    }
}

#[test]
fn every_place_by_keyboard() {
    by_keyboard("keys", SIZE, 1.0);
}

#[test]
fn every_place_by_keyboard_in_the_smallest_window() {
    by_keyboard("keys_small", SMALLEST, 1.0);
}

#[test]
fn every_place_by_keyboard_at_200_percent() {
    by_keyboard("keys_large", SMALLEST, 2.0);
}

/// Thirty programs in the bar do not keep the keyboard from the page beside it.
#[test]
fn thirty_programs_by_keyboard() {
    let (mut h, _agent, _) = whole("keys_thirty", SMALLEST, 2.0, 30, "light");
    go(&mut h, "Settings");
    fill(&mut h);
    let reached = tab_round(&mut h);
    assert!(things(&h).iter().all(|t| !t.enabled || reached.contains(&t.id)));
}

/// The focus is on a program in the bar, by keyboard. It stays there when another program comes above it or goes.
#[test]
fn the_focus_stays_on_its_program() {
    let (mut h, _agent) = open("focus_stays", SIZE, library(collection()), None);
    h.get_by_role_and_label(Role::Tab, "Broken").focus();
    h.run_steps(4);
    let focused = |h: &Window| h.get_by_role_and_label(Role::Tab, "Broken").accesskit_node().is_focused();
    assert!(focused(&h));
    change(&mut h, |l| l.programs.insert(0, demo("above")));
    assert!(focused(&h), "one came");
    change(&mut h, |l| drop(l.programs.drain(..2)));
    assert!(focused(&h), "two are gone");
}

/// Whoever takes a program off the list is told where to bring it back – with the words that stand there, in every language.
#[test]
fn the_way_back_onto_the_list_is_named() {
    type Texts = std::collections::BTreeMap<String, std::collections::BTreeMap<String, String>>;
    let toolbox: Texts = serde_json::from_str(include_str!("../../../assets/i18n.json")).unwrap();
    let kit: Texts = serde_json::from_str(include_str!("../../../../kit/assets/i18n.json")).unwrap();
    for (language, quoted) in [("de", ["„", "“"]), ("en", ["“", "”"])] {
        let word = |id: &str| toolbox[id][language].as_str();
        let way = format!("{} → {} → {}{}{}", word("place.settings"), word("settings.developer"), quoted[0], word("gear.add"), quoted[1]);
        for text in [&kit["kit.frame.remove.text"][language], &toolbox["page.remove.hint"][language]] {
            assert!(text.contains(&way), "{way:?} in {text:?}");
        }
        // A script does not come back that way.
        assert!(!toolbox["page.remove.hint.script"][language].contains(word("gear.add")));
        // Before the folder is moved, the programs in it have to end too: the button for that is named.
        for name in [word("place.settings"), word("gear.quit.all")] {
            let name = format!("{}{name}{}", quoted[0], quoted[1]);
            assert!(toolbox["welcome.place.text"][language].contains(&name), "{name:?} is missing");
        }
    }
}

/// No text without a use: every id in the Toolbox's own `i18n.json` stands somewhere in its code. (`check_ids` finds the
/// opposite: an id without a text.)
#[test]
fn every_text_is_used() {
    fn read(dir: &Path, code: &mut String) {
        for file in std::fs::read_dir(dir).unwrap().map(|f| f.unwrap().path()) {
            if file.is_dir() {
                // The tests name texts too.
                if !file.ends_with("tests") {
                    read(&file, code);
                }
            } else {
                *code += &std::fs::read_to_string(&file).unwrap();
            }
        }
    }
    let mut code = String::new();
    read(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut code);
    let texts: std::collections::BTreeMap<String, serde_json::Value> = serde_json::from_str(include_str!("../../../assets/i18n.json")).unwrap();
    let unused: Vec<_> = texts.keys().filter(|id| !code.contains(&format!("\"{id}\""))).collect();
    assert!(unused.is_empty(), "{unused:?}");
}
