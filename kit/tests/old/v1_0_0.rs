//! The formats as v1.0.0 reads and writes them, copied word for word from that tag (`git show v1.0.0:kit/src/page.rs`,
//! `proto.rs`, `manifest.rs`, and `PROTOCOL` from `lib.rs`): the types, their serde attributes and what those need,
//! none of the other code. Frozen – this is what is installed out there. Never change it, not even to tidy up.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

// kit/src/lib.rs

/// The newest protocol this kit speaks (DESIGN.md 4.3). Both sides of a pipe use the smaller of their two numbers.
pub const PROTOCOL: u32 = 1;

// kit/src/page.rs

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(default)]
pub struct Page {
    pub blocks: Vec<Block>,
}

/// The building blocks. A `key` is a field of the program's settings struct; `value` is its current value.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Block {
    Section {
        title: String,
        blocks: Vec<Block>,
        /// Open when the page is first shown (the user may fold it either way). Missing = open – pages from before
        /// this field.
        #[serde(default = "yes", skip_serializing_if = "is_yes")]
        open: bool,
    },
    Text {
        text: String,
    },
    /// A line with a coloured dot: ok / warn / bad.
    Status {
        text: String,
        state: Health,
    },
    Switch {
        label: String,
        key: String,
        value: bool,
    },
    Slider {
        label: String,
        key: String,
        value: f64,
        min: f64,
        max: f64,
        step: f64,
        unit: String,
    },
    Choice {
        label: String,
        key: String,
        value: Value,
        options: Vec<ChoiceOption>,
    },
    /// A line of text to type in. `secret`: shown as dots (a password, a client secret).
    Entry {
        label: String,
        key: String,
        value: String,
        #[serde(default)]
        secret: bool,
    },
    Buttons {
        buttons: Vec<Button>,
    },
    /// Many entries of one kind (Screen Zones: the games) – flat or in groups, opening under the row or beside the
    /// list, with a filter field, chips per group and sorting, all worked out by the renderer itself (DESIGN.md 15.2).
    List(List),
    /// A block this kit does not know yet – drawn as "needs a newer Toolbox".
    #[serde(other)]
    Unknown,
}

fn yes() -> bool {
    true
}

fn is_yes(v: &bool) -> bool {
    *v
}

/// The list block. Everything but `items` may stay empty.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(default)]
pub struct List {
    /// Tells two lists apart – the renderer remembers view, filter, sort and the open entry under it.
    pub key: String,
    pub items: Vec<Item>,
    /// In their order: the sort "active first" goes by it, the chips and the view Group show it.
    pub groups: Vec<Group>,
    /// Sorts of the program's own, besides "active first" (with groups) and A–Z.
    pub sorts: Vec<Sort>,
    /// A button above the list that unfolds these blocks (Screen Zones: the open windows to add).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub add: Option<Add>,
    /// Shown while the list has no entry at all.
    pub empty: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(default)]
pub struct Item {
    /// Stable across pushes (Screen Zones: the exe) – the open entry and the chosen one are remembered by it.
    pub id: String,
    pub title: String,
    pub subtitle: String,
    /// The dot in front of the entry …
    pub state: Health,
    /// … and what it means: its tooltip, and the line under the title in the view Detail.
    pub text: String,
    /// The `id` of one of the list's `groups`.
    pub group: String,
    /// Short labels at the right of the row (Screen Zones: the zone); the filter searches them too.
    pub tags: Vec<String>,
    /// One button in the row itself (Screen Zones: Play).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub button: Option<Button>,
    /// The entry's place in each of the list's `sorts`, by sort id: smaller first; missing = last.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub order: BTreeMap<String, f64>,
    /// What opens under the row – or beside the list with Detail.
    pub blocks: Vec<Block>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(default)]
pub struct Group {
    pub id: String,
    pub label: String,
    /// Open when the list is first shown in groups.
    pub open: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(default)]
pub struct Sort {
    pub id: String,
    pub label: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(default)]
pub struct Add {
    pub label: String,
    pub blocks: Vec<Block>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct ChoiceOption {
    pub value: Value,
    pub label: String,
    /// A mark on the option: `warn` / `bad` draw a thin frame in that colour around its button (Screen Zones: a key
    /// combination another program has taken). Without it, a plain button.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<Health>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Button {
    pub label: String,
    pub action: String,
}

// kit/src/proto.rs

/// Sent to a program (from the agent or the window).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Command {
    Hello(ToolboxHello),
    Set { key: String, value: serde_json::Value },
    Action { name: String },
    Start,
    Stop,
    Show,
    Quit,
    #[serde(other)]
    Unknown,
}

/// The first message on a connection; sent again when language, look or `want` change.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(default)]
pub struct ToolboxHello {
    pub protocol: u32,
    pub language: String,
    pub theme: String,
    pub zoom: f32,
    pub want: Vec<Want>,
}

impl Default for ToolboxHello {
    fn default() -> Self {
        Self { protocol: PROTOCOL, language: "en".into(), theme: "dark".into(), zoom: 1.0, want: vec![] }
    }
}

/// The states a connection is interested in.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Want {
    Status,
    Page,
    Tray,
    #[serde(other)]
    Unknown,
}

/// Sent by a program: its `hello`, then states – once after `hello` and again on every change.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum State {
    Hello {
        protocol: u32,
        id: String,
        version: String,
        pid: u32,
    },
    Status(Status),
    Page(Page),
    Tray(Tray),
    Toast {
        text: String,
    },
    Bye,
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(default)]
pub struct Status {
    /// Are the workers switched on (DESIGN.md 5, roles)?
    pub running: bool,
    pub state: Health,
    /// What the Toolbox shows under the name; may be empty.
    pub text: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Health {
    #[default]
    Ok,
    Warn,
    Bad,
    #[serde(other)]
    Unknown,
}

/// What a program wants in the tray (DESIGN.md 6): a status line, its menu entries, optionally live displays.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(default)]
pub struct Tray {
    pub line: String,
    pub menu: Vec<MenuEntry>,
    /// At most 3; each becomes one extra tray icon of the Toolbox.
    pub live: Vec<Live>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(default)]
pub struct MenuEntry {
    pub label: String,
    pub action: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(default)]
pub struct Live {
    /// At most 3 characters.
    pub text: String,
    pub state: Health,
    /// A coloured stripe under the number (0xRRGGBB) – tells two displays apart, e.g. CPU (blue) and GPU (green).
    /// Added 2026-11-24; an older Toolbox shows the number without it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stripe: Option<u32>,
}

/// Sent to the agent's pipe `windows-toolbox.toolbox` (no `hello` needed).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AgentCommand {
    /// Open the window – on this program's page if given.
    Show {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
    },
    /// A program announces that its workers run; the agent then connects to it.
    Started { id: String },
    /// End the agent – with `all`, every background program first.
    Quit {
        #[serde(default)]
        all: bool,
    },
    #[serde(other)]
    Unknown,
}

// kit/src/manifest.rs

/// A text of the manifest: one string, or one per language (`{"de": "…", "en": "…"}`).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(untagged)]
pub enum Text {
    One(String),
    PerLanguage(BTreeMap<String, String>),
}

impl Default for Text {
    fn default() -> Self {
        Text::One(String::new())
    }
}

/// A choice on a script's page (`options` in the manifest).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(default, from = "RawOption")]
pub struct ScriptOption {
    pub values: Vec<Value>,
    /// Without it the first value.
    pub default: Value,
    pub label: Option<Text>,
    /// Label per value, keyed by the value as text.
    pub value_labels: BTreeMap<String, Text>,
}

/// An option as it stands in the file: without `default` the first value is the default.
#[derive(Deserialize)]
struct RawOption {
    values: Vec<Value>,
    #[serde(default)]
    default: Value,
    #[serde(default)]
    label: Option<Text>,
    #[serde(default)]
    value_labels: BTreeMap<String, Text>,
}

impl From<RawOption> for ScriptOption {
    fn from(RawOption { values, default, label, value_labels }: RawOption) -> Self {
        let default = if default.is_null() { values.first().cloned().unwrap_or(Value::Null) } else { default };
        ScriptOption { values, default, label, value_labels }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(default)]
pub struct Manifest {
    pub id: String,
    pub name: Text,
    pub version: String,
    pub category: Text,
    pub description: Text,
    /// What Start runs – an `.exe` relative to the manifest.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exe: Option<String>,
    /// A `.ps1` relative to the manifest, started without a window by the agent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run: Option<String>,
    /// An address or a path that is opened after `run` was started.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub launch: Option<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub options: BTreeMap<String, ScriptOption>,
    /// Explanation above a script's options.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<Text>,
    /// Label of the start button; without it "Start".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub button: Option<Text>,
    /// The program serves its pipe; this is the newest protocol it speaks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub protocol: Option<u32>,
    /// Keeps running without a window: its menu sits under the Toolbox's tray icon, "quit all" includes it.
    pub background: bool,
    /// `owner/name` on GitHub – for updates.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub update_key: Option<String>,
    /// Fields this kit does not know: those of a newer Toolbox.
    #[serde(flatten)]
    pub other: BTreeMap<String, Value>,
}
