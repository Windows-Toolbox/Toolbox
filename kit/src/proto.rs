//! The messages on the pipe (DESIGN.md 4.3, 15.1). Every message is one JSON object with a `type`. Unknown types
//! and unknown fields are ignored by both sides, so old and new programs and Toolboxes can talk to each other – as long
//! as what is added here keeps to the rules at the start of section 15.
//! Nothing is ever answered: a program sends its state whenever it changes, the other side sends commands.

use serde::{Deserialize, Serialize};

use crate::page::Page;

pub use crate::PROTOCOL;

/// The action that lets the program look for a newer version of itself, as "Check for updates" in its own tray menu
/// does. The kit carries it out; the program never hears of it. A program whose background process has an older kit does
/// not know it and passes it on to the program.
pub const KIT_UPDATE: &str = "kit.update";

/// The actions of the frame's switch "Icon in the taskbar" (DESIGN.md 6). The kit carries them out and remembers the choice;
/// the program never hears of them. Only for a program whose page says that it knows them (`Page::icon`). Added 2026-12-23.
pub const KIT_ICON_ON: &str = "kit.icon.on";
pub const KIT_ICON_OFF: &str = "kit.icon.off";

/// Sent to a program (from the agent or the window).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Command {
    Hello(ToolboxHello),
    Set { key: String, value: serde_json::Value },
    Action {
        name: String,
        /// The user was asked the button's question (`page::ActionButton::confirm`) and said yes. Added 2026-12-22; an
        /// older Toolbox never sends it, and the program's kit then wants the button pressed twice (15.2).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        confirmed: bool,
    },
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
    /// Where the Toolbox's exe lies – a program remembers it, so that "Settings" in its own tray menu can start the
    /// Toolbox when none runs (DESIGN.md 6). Empty from the window, which leaves the remembered one alone.
    /// Added 2026-12-09; an older Toolbox sends none.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub exe: String,
}
impl Default for ToolboxHello {
    fn default() -> Self {
        Self { protocol: PROTOCOL, language: "en".into(), theme: "dark".into(), zoom: 1.0, want: vec![], exe: String::new() }
    }
}

/// The states a connection is interested in.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Want {
    Status,
    Page,
    Tray,
    /// Language, theme and zoom, whenever somebody else on the pipe changes them. Only the program's own window asks for it
    /// (`kit::window`). Added 2026-12-22; an older kit does not know the word and sends nothing for it.
    Look,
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
        /// The program draws its tray icons itself, with and without a Toolbox (DESIGN.md 6, 2026-12-09): the
        /// Toolbox shows its line and menu, but no live displays of it. A program of an older kit sends none, and
        /// the Toolbox draws its live displays as before.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        own_icons: bool,
    },
    Status(Status),
    Page(Page),
    Tray(Tray),
    Toast {
        text: String,
        /// A `set` was refused – set for nothing else, the result of an action is never an error. Added 2026-12-22.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        error: bool,
    },
    /// Another connection – a Toolbox – has changed the look: what holds now. Only to who wants it (`Want::Look`).
    /// Added 2026-12-22.
    Look { language: String, theme: String, zoom: f32 },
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
    /// At most 3; each becomes one extra tray icon.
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
    /// At most 3 characters. Empty: this display is not shown, and the ones after it keep their icons (since 2026-12-23).
    pub text: String,
    pub state: Health,
    /// A coloured stripe under the number (0xRRGGBB) – tells two displays apart, e.g. CPU (blue) and GPU (green).
    /// Added 2026-11-24; an older Toolbox shows the number without it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stripe: Option<u32>,
    /// The program's icon small in the top left corner, the text (one character) large beside it –
    /// Multiclaude: its logo with the active account's number. Without a stripe. Added 2026-12-20; only the program's
    /// own icons draw it (an older Toolbox, which draws the displays of an older kit's program, shows the text alone).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub logo: bool,
    /// What a left click on the display does: this action (like a menu entry's) instead of `show`. Added 2026-12-20;
    /// only the program's own icons know it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub click: Option<String>,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_examples_of_the_design() {
        let hello: Command =
            serde_json::from_str(r#"{"type":"hello","protocol":1,"language":"de","theme":"dark","zoom":1.0,"want":["status","page"]}"#).unwrap();
        let Command::Hello(h) = hello else { panic!() };
        assert_eq!((h.language.as_str(), h.want), ("de", vec![Want::Status, Want::Page]));
        assert_eq!(
            serde_json::from_str::<Command>(r#"{"type":"set","key":"icon_interval","value":1.0}"#).unwrap(),
            Command::Set { key: "icon_interval".into(), value: 1.0.into() }
        );
        assert_eq!(serde_json::to_string(&Command::Start).unwrap(), r#"{"type":"start"}"#);
        let action = |confirmed| serde_json::to_string(&Command::Action { name: "delete".into(), confirmed }).unwrap();
        assert_eq!((action(false).as_str(), action(true).as_str()), (r#"{"type":"action","name":"delete"}"#, r#"{"type":"action","name":"delete","confirmed":true}"#));
        let toast = |error| serde_json::to_string(&State::Toast { text: "x".into(), error }).unwrap();
        assert_eq!((toast(false).as_str(), toast(true).as_str()), (r#"{"type":"toast","text":"x"}"#, r#"{"type":"toast","text":"x","error":true}"#));
        assert_eq!(serde_json::to_string(&State::Bye).unwrap(), r#"{"type":"bye"}"#);
        assert_eq!(serde_json::from_str::<AgentCommand>(r#"{"type":"show"}"#).unwrap(), AgentCommand::Show { id: None });
        assert_eq!(serde_json::from_str::<AgentCommand>(r#"{"type":"quit"}"#).unwrap(), AgentCommand::Quit { all: false });
    }

    #[test]
    fn what_is_unknown_is_ignored() {
        // A newer Toolbox: an unknown command, an unknown field, an unknown thing to want.
        assert_eq!(serde_json::from_str::<Command>(r#"{"type":"dance","fast":true}"#).unwrap(), Command::Unknown);
        let hello: Command = serde_json::from_str(r#"{"type":"hello","protocol":7,"want":["status","smell"],"extra":1}"#).unwrap();
        let Command::Hello(h) = hello else { panic!() };
        assert_eq!(h.want, vec![Want::Status, Want::Unknown]);
        // A newer program: an unknown state, an unknown health.
        assert_eq!(serde_json::from_str::<State>(r#"{"type":"mood","value":3}"#).unwrap(), State::Unknown);
        let s: State = serde_json::from_str(r#"{"type":"status","running":true,"state":"purple","text":"x","more":1}"#).unwrap();
        assert_eq!(s, State::Status(Status { running: true, state: Health::Unknown, text: "x".into() }));
    }
}
