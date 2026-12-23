//! The formats that programs and Toolboxes of different versions exchange (DESIGN.md 15), held fast in golden files.
//!
//! **Never regenerate or edit the files in `golden/`.** They were recorded once, from the code of v1.0.1. A failing
//! test here does not mean that a file is out of date: it means that the format broke, and that programs and
//! Toolboxes already installed no longer understand it. Repair the code. There is no switch that writes the files, on
//! purpose.
//!
//! Each file holds one line of JSON. Its line ending does not count: git may change it.

mod old;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use kit::manifest::{Kind, Manifest, Text};
use kit::page::*;
use kit::proto::*;
use old::*;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use toolbox_kit as kit;

// ---- What was written into the files ----

const HALF: Picture = Picture { frame: [5120, 1440], rect: [0, 0, 2560, 1440] };

fn button(label: &str, action: &str) -> Button {
    Button { label: label.into(), action: action.into() }
}

fn action(label: &str, action: &str) -> ActionButton {
    ActionButton { label: label.into(), action: action.into(), ..ActionButton::default() }
}

fn option(value: Value, label: &str, state: Option<Health>) -> ChoiceOption {
    ChoiceOption { value, label: label.into(), state, picture: None, text: String::new() }
}

/// Every kind of block and every optional field – `tiles` and `screen` between others, on each level where blocks
/// can stand.
fn every_block() -> Page {
    let tiles = |hint: &str| Block::Tiles {
        tiles: vec![
            Tile { caption: "CPU".into(), value: "54 °C".into(), text: "max. 71 °C".into(), hint: hint.into() },
            Tile { caption: "GPU".into(), value: "48 °C".into(), ..Tile::default() },
        ],
    };
    let screen = Block::Screen(Screen {
        caption: "Bildschirm „1“".into(),
        size: [5120, 1440],
        taskbar: 60,
        areas: vec![
            Area { rect: [0, 0, 2560, 1440], label: "Left half".into(), text: "2560×1440".into(), look: Look::Plain, item: String::new() },
            Area { rect: [2560, 0, 2560, 1440], label: "Citrix".into(), text: "held".into(), look: Look::Active, item: String::new() },
            Area { rect: [-10, 20, 1280, 720], label: "A".into(), text: String::new(), look: Look::Chosen, item: "a.exe".into() },
        ],
        list: "games".into(),
        hint: "Where the zones lie".into(),
    });
    let list = Block::List(List {
        key: "games".into(),
        items: vec![
            Item {
                id: "a.exe".into(),
                title: "Rayman Legends".into(),
                subtitle: "a.exe".into(),
                state: Health::Warn,
                text: "waits for its window".into(),
                group: "on".into(),
                tags: vec!["Left half".into(), "60 Hz".into()],
                button: Some(button("Play", "play:a.exe")),
                order: BTreeMap::from([("last".into(), 1.5), ("played".into(), -3.0)]),
                picture: Some(HALF),
                note: "2 days ago".into(),
                rename: Some(Rename { key: "games.0.name".into(), hint: "Recognised by a.exe".into() }),
                blocks: vec![
                    Block::Text { text: "before".into() },
                    tiles("in an entry"),
                    Block::Choice {
                        label: "Zone".into(),
                        key: "games.0.zone".into(),
                        value: json!("left"),
                        options: vec![ChoiceOption { value: json!("left"), label: "Left half".into(), state: Some(Health::Ok), picture: Some(HALF), text: "2560×1440".into() }],
                    },
                ],
            },
            Item { id: "b.exe".into(), title: "B".into(), state: Health::Bad, ..Item::default() },
        ],
        groups: vec![
            Group { id: "on".into(), label: "On".into(), open: true },
            Group { id: "off".into(), label: "Off".into(), open: false },
        ],
        sorts: vec![Sort { id: "last".into(), label: "Last played".into() }, Sort { id: "played".into(), label: "Hours".into() }],
        add: Some(Add { label: "Add…".into(), blocks: vec![Block::Buttons { buttons: vec![action("Add C", "add:c.exe")] }, screen.clone(), Block::Text { text: "after".into() }] }),
        empty: "No game yet".into(),
    });
    Page {
        blocks: vec![
            Block::Text { text: "First line\nÄöü ß – \"quoted\" \\ and\ttab".into() },
            tiles("Shown on hover"),
            Block::Section {
                title: "Open".into(),
                blocks: vec![
                    Block::Status { text: "all well".into(), state: Health::Ok },
                    Block::Status { text: "look here".into(), state: Health::Warn },
                    screen.clone(),
                    Block::Status { text: "broken".into(), state: Health::Bad },
                    Block::Switch { label: "On".into(), key: "on".into(), value: true },
                ],
                open: true,
                tab: String::new(),
            },
            Block::Section {
                title: "Folded".into(),
                blocks: vec![
                    Block::Slider { label: "Rate".into(), key: "rate".into(), value: 2.5, min: 0.0, max: 10.0, step: 0.5, unit: "s".into() },
                    Block::Section { title: "Inside".into(), blocks: vec![Block::Switch { label: "Off".into(), key: "a.off".into(), value: false }], open: false, tab: String::new() },
                ],
                open: false,
                tab: String::new(),
            },
            Block::Choice {
                label: "Keys".into(),
                key: "keys".into(),
                value: json!("b"),
                options: vec![option(json!("a"), "A", None), option(json!("b"), "B", Some(Health::Bad)), option(json!("c"), "C", Some(Health::Warn))],
            },
            Block::Choice {
                label: "Values of other types".into(),
                key: "level".into(),
                value: json!(0.5),
                options: vec![option(json!(0.5), "half", None), option(json!(2), "two", None), option(json!(true), "yes", None), option(json!(null), "none", None)],
            },
            Block::Entry { label: "Name".into(), key: "name".into(), value: "Anna".into(), secret: false },
            screen,
            Block::Entry { label: "Token".into(), key: "token".into(), value: "s3cret".into(), secret: true },
            Block::Buttons { buttons: vec![action("Open log", "open_log"), action("Delete", "delete")] },
            list,
            Block::List(List { key: "empty".into(), ..List::default() }),
            Block::Text { text: "last".into() },
        ],
        ..Page::default()
    }
}

/// Only what v1.0.0 knows, but all of that.
fn only_1_0_0() -> Page {
    let item = Item {
        id: "a.exe".into(),
        title: "A".into(),
        subtitle: "a.exe".into(),
        state: Health::Warn,
        text: "waits".into(),
        group: "on".into(),
        tags: vec!["Left".into()],
        button: Some(button("Play", "play:a.exe")),
        order: BTreeMap::from([("last".into(), 2.0)]),
        blocks: vec![Block::Switch { label: "On".into(), key: "games.0.on".into(), value: true }],
        ..Item::default()
    };
    Page {
        blocks: vec![
            Block::Section {
                title: "Open".into(),
                blocks: vec![Block::Text { text: "hello".into() }, Block::Status { text: "ok".into(), state: Health::Ok }, Block::Status { text: "bad".into(), state: Health::Bad }],
                open: true,
                tab: String::new(),
            },
            Block::Section {
                title: "Folded".into(),
                blocks: vec![Block::Slider { label: "Level".into(), key: "level".into(), value: 3.0, min: 0.0, max: 10.0, step: 1.0, unit: "%".into() }],
                open: false,
                tab: String::new(),
            },
            Block::Choice { label: "Rate".into(), key: "rate".into(), value: json!(1.0), options: vec![option(json!(0.5), "0.5 s", None), option(json!(1.0), "1 s", Some(Health::Warn))] },
            Block::Entry { label: "Name".into(), key: "name".into(), value: "Anna".into(), secret: false },
            Block::Entry { label: "Token".into(), key: "token".into(), value: String::new(), secret: true },
            Block::Buttons { buttons: vec![action("Open log", "open_log")] },
            Block::List(List {
                key: "games".into(),
                items: vec![item, Item { id: "b.exe".into(), title: "B".into(), ..Item::default() }],
                groups: vec![Group { id: "on".into(), label: "On".into(), open: true }],
                sorts: vec![Sort { id: "last".into(), label: "Last played".into() }],
                add: Some(Add { label: "Add…".into(), blocks: vec![Block::Text { text: "nothing open".into() }] }),
                empty: "No game yet".into(),
            }),
        ],
        ..Page::default()
    }
}

/// The way programs make their page: every method of the builder.
fn built() -> Page {
    let settings = json!({
        "on": true, "level": 3, "rate": 2.0, "keys": "a", "name": "Anna", "token": "s3cret",
        "games": [{"name": "Rayman Legends", "zone": "left", "delay": 4}],
    });
    let mut b = Builder::new(&settings);
    b.section("Settings", |p| {
        p.text("hello");
        p.status("fine", Health::Ok);
        p.switch("On", "on");
        p.slider("Level", "level", 0.0, 10.0, 1.0, "x");
        p.choice("Rate", "rate", &[(0.5, "half"), (2.0, "two")]);
        p.choice_marked("Keys", "keys", &[("a", "A", None), ("b", "B", Some(Health::Bad))]);
    });
    b.section_closed("Account", |p| {
        p.entry("Name", "name");
        p.secret("Token", "token");
    });
    b.tiles(vec![Tile { caption: "Held".into(), value: "Citrix".into(), text: "Right half".into(), hint: String::new() }]);
    b.screen(Screen { size: [5120, 1440], areas: vec![Area { rect: HALF.rect, label: "Left half".into(), ..Area::default() }], ..Screen::default() });
    b.list("games", |l| {
        l.group("on", "On", true).group("off", "Off", false);
        l.sort("last", "Last played");
        l.empty("No game yet");
        l.add("Add…", |p| p.text("nothing open"));
        l.item_renamed(Item { id: "a.exe".into(), title: "Rayman Legends".into(), group: "on".into(), ..Item::default() }, "games.0.name", "Recognised by a.exe", |p| {
            p.choice_pictures("Zone", "games.0.zone", &[("left", "Left half", "2560×1440", HALF)]);
            p.slider("Delay", "games.0.delay", 0.0, 30.0, 1.0, "s");
        });
        l.item(Item { id: "b.exe".into(), title: "B".into(), group: "off".into(), ..Item::default() }, |_| {});
    });
    b.buttons(|r| {
        r.button("Open log", "open_log").button("Stop", "stop");
    });
    b.finish()
}

fn pages() -> Vec<(&'static str, Page)> {
    vec![
        ("page_every_block", every_block()),
        ("page_only_1_0_0", only_1_0_0()),
        ("page_built", built()),
        ("page_empty", Page::default()),
        // What a program of a newer kit sent, written again by this one.
        ("page_unknown", Page { blocks: vec![Block::Text { text: "a".into() }, Block::Unknown, Block::Status { text: "b".into(), state: Health::Unknown }], ..Page::default() }),
    ]
}

fn states() -> Vec<(&'static str, State)> {
    let hello = |own_icons| State::Hello { protocol: 1, id: "hardware_monitor".into(), version: "1.0.3".into(), pid: 4711, own_icons };
    let tray = Tray {
        line: "CPU 54 °C".into(),
        menu: vec![MenuEntry { label: "Reset".into(), action: "reset".into() }],
        live: vec![
            Live { text: "54".into(), state: Health::Warn, stripe: Some(0x4f9cf0), ..Live::default() },
            Live { text: "2".into(), state: Health::Ok, stripe: None, logo: true, click: Some("switch".into()) },
        ],
    };
    vec![
        ("state_hello", hello(true)),
        ("state_hello_plain", hello(false)),
        ("state_status", State::Status(Status { running: true, state: Health::Bad, text: "läuft – 3 Spiele".into() })),
        // On the pipe a page stands inside a state.
        ("state_page", State::Page(every_block())),
        ("state_tray", State::Tray(tray)),
        ("state_tray_empty", State::Tray(Tray::default())),
        ("state_toast", State::Toast { text: "Saved to C:\\Temp\\export.txt".into(), error: false }),
        ("state_bye", State::Bye),
        ("state_unknown", State::Unknown),
    ]
}

fn commands() -> Vec<(&'static str, Command)> {
    let hello = ToolboxHello {
        protocol: 1,
        language: "de".into(),
        theme: "system".into(),
        zoom: 1.25,
        want: vec![Want::Status, Want::Page, Want::Tray],
        exe: "C:\\Programs\\Windows Toolbox\\Toolbox.exe".into(),
    };
    vec![
        ("command_hello", Command::Hello(hello)),
        ("command_hello_plain", Command::Hello(ToolboxHello::default())),
        ("command_set", Command::Set { key: "games.0.zone".into(), value: json!("left") }),
        ("command_set_number", Command::Set { key: "rate".into(), value: json!(1.0) }),
        ("command_action", Command::Action { name: "open_log".into(), confirmed: false }),
        ("command_start", Command::Start),
        ("command_stop", Command::Stop),
        ("command_show", Command::Show),
        ("command_quit", Command::Quit),
        ("command_unknown", Command::Unknown),
    ]
}

fn agent_commands() -> Vec<(&'static str, AgentCommand)> {
    vec![
        ("agent_show", AgentCommand::Show { id: None }),
        ("agent_show_program", AgentCommand::Show { id: Some("screen_zones".into()) }),
        ("agent_started", AgentCommand::Started { id: "screen_zones".into() }),
        ("agent_quit", AgentCommand::Quit { all: false }),
        ("agent_quit_all", AgentCommand::Quit { all: true }),
        ("agent_unknown", AgentCommand::Unknown),
    ]
}

fn manifests() -> Vec<(&'static str, Manifest)> {
    let two = |de: &str, en: &str| Text::PerLanguage(BTreeMap::from([("de".into(), de.into()), ("en".into(), en.into())]));
    let kit_program = Manifest {
        id: "cube_game".into(),
        name: "Cube Game".into(),
        version: "1.0.0".into(),
        category: two("Spiele", "Games"),
        description: two("Das Spielfenster selbst ist die Arena.", "The game window itself is the arena."),
        exe: Some("CubeGame.exe".into()),
        button: Some(two("Spielen", "Play")),
        protocol: Some(1),
        background: true,
        repository: Some("Windows-Toolbox/Cube-Game".into()),
        update_key: Some("03P/g6dXQTOEWT4LCAhPitblYen9X+e3RW/UTLgHheM=".into()),
        ..Manifest::default()
    };
    let exe = Manifest {
        id: "last_bastion".into(),
        name: "Last Bastion".into(),
        category: "Games".into(),
        exe: Some("LastBastion.exe".into()),
        // Fields of a newer Toolbox are kept.
        other: BTreeMap::from([("later".into(), json!({"x": [1, 2.5, "three"]}))]),
        ..Manifest::default()
    };
    vec![("manifest_kit", kit_program), ("manifest_exe", exe)]
}

// ---- The files ----

/// Every golden file whose name starts like this: name without `.json`, and its line.
fn golden(kind: &str) -> BTreeMap<String, String> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("golden");
    let mut files = BTreeMap::new();
    for entry in std::fs::read_dir(&dir).unwrap() {
        let file = entry.unwrap().path();
        let name = file.file_stem().unwrap().to_string_lossy().into_owned();
        if name.starts_with(kind) {
            files.insert(name, std::fs::read_to_string(&file).unwrap().trim_end_matches(['\r', '\n']).to_string());
        }
    }
    files
}

const BROKE: &str = "the format broke – repair the code, never the golden file";

/// The file nobody writes any more: until 2026-12-22 a manifest could also be that of a script. Old lists still hold
/// some, so it is still read (`the_golden_manifest_of_a_script_loses_nothing`) – but today's `Manifest` has no fields of
/// its own for what only a script had, and writes it in another order.
const NOT_WRITTEN: &str = "manifest_script";

/// Today's types write exactly the files, and there is no file nobody writes. They read them too: to the same values.
fn write_and_read<T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug>(kind: &str, today: Vec<(&'static str, T)>) {
    let files = golden(kind);
    let names: BTreeSet<&str> = files.keys().map(String::as_str).filter(|name| *name != NOT_WRITTEN).collect();
    assert_eq!(names, today.iter().map(|(name, _)| *name).collect(), "the files {kind}*");
    for (name, value) in today {
        let line = &files[name];
        assert_eq!(&serde_json::to_string(&value).unwrap(), line, "{name}: written – {BROKE}");
        assert_eq!(serde_json::from_str::<T>(line).unwrap_or_else(|e| panic!("{name}: {e} – {BROKE}")), value, "{name}: read – {BROKE}");
    }
}

/// v1.0.1 finds the same values, down to the byte when it writes them again; v1.0.0 finds the same without what came
/// later (`without`, which also notes what it took out).
fn old_find_the_same<A: Serialize, B: Serialize>(kind: &str, read: fn(&str) -> Both<A, B>, mut without: impl FnMut(&mut Value)) {
    let files = golden(kind);
    assert!(!files.is_empty(), "the files {kind}*");
    for (name, line) in files {
        let (v1_0_0, v1_0_1) = read(&line);
        let v1_0_1 = v1_0_1.unwrap_or_else(|e| panic!("{name}: v1.0.1 cannot read it: {e}"));
        assert_eq!(serde_json::to_string(&v1_0_1).unwrap(), line, "{name}: v1.0.1");
        let v1_0_0 = v1_0_0.unwrap_or_else(|e| panic!("{name}: v1.0.0 cannot read it: {e}"));
        let mut known: Value = serde_json::from_str(&line).unwrap();
        without(&mut known);
        assert_eq!(found(&v1_0_0), known, "{name}: v1.0.0");
    }
}

// ---- The tests ----

#[test]
fn today_writes_and_reads_the_golden_files() {
    write_and_read("page_", pages());
    write_and_read("state_", states());
    write_and_read("command_", commands());
    write_and_read("agent_", agent_commands());
    write_and_read("manifest_", manifests());
    let known = ["page_", "state_", "command_", "agent_", "manifest_"].iter().map(|kind| golden(kind).len()).sum::<usize>();
    assert_eq!(golden("").len(), known, "a file of no kind is tested by nobody");
}

#[test]
fn the_old_versions_read_the_golden_files() {
    let mut rest = Without101::new();
    old_find_the_same("page_", old_reads_page, |v| rest.page(v));
    old_find_the_same("state_", old_reads_state, |v| rest.state(v));
    old_find_the_same("command_", old_reads_command, |v| rest.command(v));
    // These did not change between the two versions.
    old_find_the_same("agent_", old_reads_agent_command, |_| {});
    old_find_the_same("manifest_", old_reads_manifest, |_| {});
    assert_eq!(rest.taken, BTreeSet::from(NEW_IN_1_0_1), "the files hold everything that came with v1.0.1");
}

/// The same once more, spelled out: where v1.0.0 has no block for it, and that what stands around it is there.
#[test]
fn v1_0_0_knows_all_but_tiles_and_screen() {
    use old::v1_0_0::Block as Old;
    let page = old_reads_page(&golden("page_every_block")["page_every_block"]).0.unwrap();
    let today = every_block();
    assert_eq!(page.blocks.len(), today.blocks.len());
    for (old, new) in page.blocks.iter().zip(&today.blocks) {
        assert_eq!(*old == Old::Unknown, matches!(new, Block::Tiles { .. } | Block::Screen(_)), "{new:?}");
    }
    assert!(matches!(&page.blocks[0], Old::Text { text } if text.starts_with("First line")));
    let Old::Section { blocks, open: true, .. } = &page.blocks[2] else { panic!() };
    assert_eq!(blocks[2], Old::Unknown);
    assert!(matches!(&blocks[3], Old::Status { text, state: v1_0_0::Health::Bad } if text == "broken"));
    let Old::List(list) = &page.blocks[10] else { panic!() };
    let [Old::Text { .. }, Old::Unknown, Old::Choice { options, .. }] = &list.items[0].blocks[..] else { panic!() };
    assert_eq!((list.items[0].title.as_str(), options[0].label.as_str()), ("Rayman Legends", "Left half"));
    assert!(matches!(&list.add.as_ref().unwrap().blocks[..], [Old::Buttons { .. }, Old::Unknown, Old::Text { .. }]));
}

/// A page without anything new is the same to all three, down to the byte.
#[test]
fn a_page_of_1_0_0_is_read_completely_by_both() {
    let line = &golden("page_only_1_0_0")["page_only_1_0_0"];
    let (v1_0_0, v1_0_1) = old_reads_page(line);
    assert_eq!(&serde_json::to_string(&v1_0_0.unwrap()).unwrap(), line);
    assert_eq!(&serde_json::to_string(&v1_0_1.unwrap()).unwrap(), line);
}

/// A `hello` that leaves everything out means the same to all versions.
#[test]
fn a_hello_without_fields_is_the_default() {
    let bare = r#"{"type":"hello"}"#;
    let (v1_0_0, v1_0_1) = old_reads_command(bare);
    let default = found(&Command::Hello(ToolboxHello::default()));
    assert_eq!(found(&serde_json::from_str::<Command>(bare).unwrap()), default);
    assert_eq!((found(&v1_0_0.unwrap()), found(&v1_0_1.unwrap())), (default.clone(), default));
}

#[test]
fn the_golden_manifests_are_of_the_two_kinds() {
    let kind = |line: &String| Manifest::parse(line).map(|m| (!m.is_script()).then(|| m.kind())).unwrap();
    let kinds: Vec<Option<Kind>> = golden("manifest_").values().map(kind).collect();
    assert_eq!(kinds, [Some(Kind::Exe), Some(Kind::Kit), None], "exe, kit, and the script is neither");
}

/// `NOT_WRITTEN`: a script's manifest is told apart, and written again no field is lost.
#[test]
fn the_golden_manifest_of_a_script_loses_nothing() {
    let line = &golden(NOT_WRITTEN)[NOT_WRITTEN];
    let script = Manifest::parse(line).unwrap();
    assert!(script.is_script());
    assert_eq!((script.id.as_str(), script.name.get("de"), &script.button), ("rayman_legends", "Rayman Legends", &None));
    assert_eq!(script.other.keys().collect::<Vec<_>>(), ["hint", "launch", "options", "run"]);
    let before: Value = serde_json::from_str(line).unwrap();
    assert_eq!(serde_json::to_value(&script).unwrap(), before);

    // This one has no `button`; with one it is read as ever.
    let mut named = before;
    named["button"] = json!({"de": "Spielen", "en": "Play"});
    let script = Manifest::parse(&named.to_string()).unwrap();
    assert_eq!(script.button.as_ref().map(|b| b.get("de")), Some("Spielen"));
    assert_eq!(serde_json::to_value(&script).unwrap(), named);
}

/// The files hold every variant v1.0.1 has. Without `_` in the lists: a new variant does not compile until it is named
/// here – then add a test of its own below, under "What came after v1.0.1", and leave the files alone.
#[test]
fn the_golden_files_hold_every_variant() {
    fn blocks(list: &[Block], seen: &mut BTreeSet<&'static str>) {
        for block in list {
            let name = match block {
                Block::Section { blocks: inner, .. } => {
                    blocks(inner, seen);
                    "section"
                }
                Block::Text { .. } => "text",
                Block::Status { .. } => "status",
                Block::Switch { .. } => "switch",
                Block::Slider { .. } => "slider",
                Block::Choice { .. } => "choice",
                Block::Entry { .. } => "entry",
                Block::Buttons { .. } => "buttons",
                Block::List(_) => "list",
                Block::Tiles { .. } => "tiles",
                Block::Screen(_) => "screen",
                Block::Unknown => "unknown",
            };
            seen.insert(name);
        }
    }
    let mut seen = BTreeSet::new();
    for line in golden("page_").values() {
        blocks(&serde_json::from_str::<Page>(line).unwrap().blocks, &mut seen);
    }
    assert_eq!(seen.len(), 12, "blocks: {seen:?}");

    let states: BTreeSet<&str> = golden("state_")
        .values()
        .map(|line| match serde_json::from_str(line).unwrap() {
            State::Hello { .. } => "hello",
            State::Status(_) => "status",
            State::Page(_) => "page",
            State::Tray(_) => "tray",
            State::Toast { .. } => "toast",
            State::Look { .. } => panic!("v1.0.1 did not know it"),
            State::Bye => "bye",
            State::Unknown => "unknown",
        })
        .collect();
    assert_eq!(states.len(), 7, "states: {states:?}");

    let commands: BTreeSet<&str> = golden("command_")
        .values()
        .map(|line| match serde_json::from_str(line).unwrap() {
            Command::Hello(_) => "hello",
            Command::Set { .. } => "set",
            Command::Action { .. } => "action",
            Command::Start => "start",
            Command::Stop => "stop",
            Command::Show => "show",
            Command::Quit => "quit",
            Command::Unknown => "unknown",
        })
        .collect();
    assert_eq!(commands.len(), 8, "commands: {commands:?}");
}

// ---- What came after v1.0.1 ----
//
// Not in golden files: those hold what v1.0.1 writes, and it must write them again byte for byte. Here each line is
// spelled out, so a changed name or order of the new fields shows as well.

/// A page with everything that is new, on every level – made the way a program makes it.
fn new_page() -> Page {
    let settings = json!({"on": true, "level": 3});
    let mut b = Builder::new(&settings);
    b.text("above the tabs");
    b.tab("setup", "Set up", false, |p| p.switch("On", "on"));
    b.tab("content", "Content", true, |p| {
        p.buttons(|b| {
            b.primary("Apply", "apply").danger("Delete", "delete", "Delete everything?").link("Folder", "folder").ask("Reset", "reset", "Reset it?").button("Log", "log");
        });
        p.slider("Level", "level", 0.0, 10.0, 1.0, "");
        p.section("Inside", |p| p.status("fine", Health::Ok));
    });
    b.list("games", |l| {
        l.add("Add…", |p| {
            p.buttons(|b| {
                b.ask("Add all", "add_all", "Really all?");
            })
        });
        l.item(Item { id: "a.exe".into(), title: "A".into(), button: Some(button("Play", "play:a.exe")), ..Item::default() }, |p| {
            p.buttons(|b| {
                b.danger("Forget", "forget:a.exe", "Forget it?");
            })
        });
    });
    b.finish()
}

/// Takes the fields that came after v1.0.1 out of a page; what is left is what an old reader must find. Counts them.
fn without_new(v: &mut Value, taken: &mut BTreeMap<&'static str, usize>) {
    match v {
        Value::Array(all) => all.iter_mut().for_each(|v| without_new(v, taken)),
        Value::Object(o) => {
            for (field, of) in [("tab", "title"), ("look", "action"), ("confirm", "action")] {
                if o.contains_key(of) && o.remove(field).is_some() {
                    *taken.entry(field).or_default() += 1;
                }
            }
            o.values_mut().for_each(|v| without_new(v, taken));
        }
        _ => {}
    }
}

#[test]
fn the_old_versions_read_a_page_with_tabs_looks_and_questions() {
    let line = serde_json::to_string(&new_page()).unwrap();
    assert_eq!(serde_json::from_str::<Page>(&line).unwrap(), new_page(), "today");
    let mut expected: Value = serde_json::from_str(&line).unwrap();
    let mut taken = BTreeMap::new();
    without_new(&mut expected, &mut taken);
    assert_eq!(taken, BTreeMap::from([("tab", 2), ("look", 4), ("confirm", 4)]), "the page holds everything new");
    let (v1_0_0, v1_0_1) = old_reads_page(&line);
    assert_eq!(found(&v1_0_1.unwrap()), expected, "v1.0.1");
    assert_eq!(found(&v1_0_0.unwrap()), expected, "v1.0.0");
    // The same page on the pipe.
    let line = serde_json::to_string(&State::Page(new_page())).unwrap();
    expected["type"] = json!("page");
    let (v1_0_0, v1_0_1) = old_reads_state(&line);
    assert_eq!((found(&v1_0_0.unwrap()), found(&v1_0_1.unwrap())), (expected.clone(), expected));
}

/// What an old Toolbox makes of it: tabs are sections, a finished set-up is folded, buttons are plain buttons.
#[test]
fn an_old_toolbox_shows_tabs_as_sections() {
    use old::v1_0_1::Block as Old;
    let page = old_reads_page(&serde_json::to_string(&new_page()).unwrap()).1.unwrap();
    let [Old::Text { .. }, Old::Section { title: setup, open: false, .. }, Old::Section { title: content, open: true, blocks }, Old::List(_)] = &page.blocks[..] else { panic!("{page:?}") };
    assert_eq!((setup.as_str(), content.as_str()), ("Set up", "Content"));
    let Old::Buttons { buttons } = &blocks[0] else { panic!() };
    assert_eq!(buttons.iter().map(|b| b.action.as_str()).collect::<Vec<_>>(), ["apply", "delete", "folder", "reset", "log"]);
}

#[test]
fn the_new_fields_as_they_are_written() {
    let page = Page {
        blocks: vec![Block::Section {
            title: "Fans".into(),
            blocks: vec![Block::Buttons { buttons: vec![ActionButton { look: ButtonLook::Danger, confirm: "Delete?".into(), ..action("Delete", "delete") }] }],
            open: false,
            tab: "fans".into(),
        }],
        ..Page::default()
    };
    assert_eq!(
        serde_json::to_string(&page).unwrap(),
        r#"{"blocks":[{"type":"section","title":"Fans","blocks":[{"type":"buttons","buttons":[{"label":"Delete","action":"delete","look":"danger","confirm":"Delete?"}]}],"open":false,"tab":"fans"}]}"#
    );
    for (icon, text) in [(true, r#"{"blocks":[],"icon":true}"#), (false, r#"{"blocks":[],"icon":false}"#)] {
        let page = Page { icon: Some(icon), ..Page::default() };
        assert_eq!(serde_json::to_string(&page).unwrap(), text);
        assert_eq!(serde_json::from_str::<Page>(text).unwrap(), page);
        assert!(old_reads_page(text).1.is_ok(), "v1.0.1 leaves it out");
    }
}

#[test]
fn the_old_versions_read_a_toast_with_an_error() {
    let line = serde_json::to_string(&State::Toast { text: "refused".into(), error: true }).unwrap();
    assert_eq!(line, r#"{"type":"toast","text":"refused","error":true}"#);
    let (v1_0_0, v1_0_1) = old_reads_state(&line);
    let plain = json!({"type": "toast", "text": "refused"});
    assert_eq!((found(&v1_0_0.unwrap()), found(&v1_0_1.unwrap())), (plain.clone(), plain));
}

/// A program of 1.0.x in the new Toolbox: the question was asked there, and the action runs as always.
#[test]
fn the_old_versions_read_a_confirmed_action() {
    let line = serde_json::to_string(&Command::Action { name: "delete".into(), confirmed: true }).unwrap();
    assert_eq!(line, r#"{"type":"action","name":"delete","confirmed":true}"#);
    let (v1_0_0, v1_0_1) = old_reads_command(&line);
    let plain = json!({"type": "action", "name": "delete"});
    assert_eq!((found(&v1_0_0.unwrap()), found(&v1_0_1.unwrap())), (plain.clone(), plain));
}

/// The program's own window asks for the look and is told; a kit and a Toolbox of 1.0.x read past both.
#[test]
fn the_old_versions_read_past_the_look() {
    let line = serde_json::to_string(&State::Look { language: "de".into(), theme: "light".into(), zoom: 1.5 }).unwrap();
    assert_eq!(line, r#"{"type":"look","language":"de","theme":"light","zoom":1.5}"#);
    let (v1_0_0, v1_0_1) = old_reads_state(&line);
    let unknown = json!({"type": "unknown"});
    assert_eq!((found(&v1_0_0.unwrap()), found(&v1_0_1.unwrap())), (unknown.clone(), unknown));

    let hello = |want| Command::Hello(ToolboxHello { want, ..ToolboxHello::default() });
    let line = serde_json::to_string(&hello(vec![Want::Page, Want::Look])).unwrap();
    assert!(line.contains(r#""want":["page","look"]"#), "{line}");
    let (v1_0_0, v1_0_1) = old_reads_command(&line);
    let rest = found(&hello(vec![Want::Page, Want::Unknown]));
    assert_eq!((found(&v1_0_0.unwrap()), found(&v1_0_1.unwrap())), (rest.clone(), rest));
}

/// `window` is a field like any later one to the old versions: kept, without effect.
#[test]
fn the_old_versions_read_a_manifest_with_a_window() {
    let manifest = manifests().into_iter().find(|(name, _)| *name == "manifest_kit").unwrap().1;
    let line = serde_json::to_string(&Manifest { window: true, ..manifest.clone() }).unwrap();
    assert_eq!(line, golden("manifest_kit")["manifest_kit"].replace(r#""background":true"#, r#""background":true,"window":true"#));
    let today = Manifest::parse(&line).unwrap();
    assert!(today.window && today.other.is_empty());
    let (v1_0_0, v1_0_1) = old_reads_manifest(&line);
    let (v1_0_0, v1_0_1) = (v1_0_0.unwrap(), v1_0_1.unwrap());
    assert_eq!((v1_0_0.other.get("window"), v1_0_1.other.get("window")), (Some(&json!(true)), Some(&json!(true))));
    let all: Value = serde_json::from_str(&line).unwrap();
    assert_eq!((found(&v1_0_0), found(&v1_0_1)), (all.clone(), all));
}
