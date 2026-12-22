//! The window drawn into memory (DESIGN.md 13): what the tests of its pages share, and what concerns the whole window –
//! where it opens, the bar at the left, an agent of another build, its end.

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};

use egui::Role;

use super::*;
use crate::library::{Missing, Run, Settings};
use kit::manifest::Manifest;
use kit::page::Block;

mod get;
mod home;
mod program;
mod settings;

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

pub(super) fn entry(folder: &str, json: &str, run: Run) -> Entry {
    let manifest = Manifest::parse(json).unwrap();
    let kind = manifest.kind();
    let options = manifest.options.iter().map(|(name, option)| (name.clone(), option.default.clone())).collect();
    Entry { stored: folder.into(), folder: folder.into(), home: folder.into(), manifest, kind, options, run, autostart: None, files: Default::default() }
}

/// A library with these programs. Every path in it is made up, so the pictures are the same in every run.
pub(super) fn library(programs: Vec<Entry>) -> Library {
    Library {
        settings: Settings { language: "en".into(), theme: "dark".into(), zoom: 1.0, ..Default::default() },
        programs,
        missing: vec![],
        folder: "C:\\Nowhere\\Toolbox".into(),
        data: "C:\\Nowhere\\Toolbox\\data".into(),
        updating: Default::default(),
        own: Default::default(),
        pid: std::process::id(),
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
    Offer { id: id.into(), name: name.into(), description: "What it does".into(), repository: "o/r".into(), update_key: kit::update::KEY.into() }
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

/// The Hardware Monitor as it is released: only the bridge table (`known.rs`) says that it has a window of its own.
fn hardware_monitor() -> Entry {
    let json = r#"{"id":"hardware_monitor","name":"Hardware Monitor","version":"1.0.3","category":{"de":"Allgemein","en":"General"},"exe":"HardwareMonitor.exe","protocol":1,"background":true}"#;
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
    assert!(says(&h, "C:\\Nowhere\\Rayman\\r.ps1") && !says(&h, "Saved"));
    assert_eq!(h.get_by_role_and_label(Role::Tab, "Settings").rect(), settings);
}
