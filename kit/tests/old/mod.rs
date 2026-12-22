//! The readers that are installed out there: programs and Toolboxes built with the kit of v1.0.0 and v1.0.1. What
//! today's kit writes must be read by both (DESIGN.md 15). They cannot be a dependency: the programs' cargo patch would
//! turn the old kit into today's.

pub mod v1_0_0;
pub mod v1_0_1;

use std::collections::BTreeSet;

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Result, Value, json};

/// What v1.0.0 and v1.0.1 make of the same text, in this order.
pub type Both<A, B> = (Result<A>, Result<B>);

fn both<A: DeserializeOwned, B: DeserializeOwned>(json: &str) -> Both<A, B> {
    (serde_json::from_str(json), serde_json::from_str(json))
}

pub fn old_reads_page(json: &str) -> Both<v1_0_0::Page, v1_0_1::Page> {
    both(json)
}

pub fn old_reads_state(json: &str) -> Both<v1_0_0::State, v1_0_1::State> {
    both(json)
}

pub fn old_reads_command(json: &str) -> Both<v1_0_0::Command, v1_0_1::Command> {
    both(json)
}

pub fn old_reads_agent_command(json: &str) -> Both<v1_0_0::AgentCommand, v1_0_1::AgentCommand> {
    both(json)
}

pub fn old_reads_manifest(json: &str) -> Both<v1_0_0::Manifest, v1_0_1::Manifest> {
    both(json)
}

/// What a reader found, as JSON: written again by its own types, so a value it lost or changed shows.
pub fn found(read: &impl Serialize) -> Value {
    serde_json::to_value(read).unwrap()
}

/// Takes out of a message or page of v1.0.1 what v1.0.0 cannot know: the fields that came later are gone, the blocks
/// that came later are unknown. Everything else stays, so what v1.0.0 finds must be equal to the result.
/// `taken` collects the name of each thing taken out.
pub struct Without101 {
    pub taken: BTreeSet<&'static str>,
}

/// Everything that came with v1.0.1 – `git diff v1.0.0 v1.0.1 -- kit/src/page.rs kit/src/proto.rs`.
pub const NEW_IN_1_0_1: [&str; 11] = [
    "block tiles",
    "block screen",
    "item picture",
    "item note",
    "item rename",
    "option picture",
    "option text",
    "hello own_icons",
    "toolbox hello exe",
    "live logo",
    "live click",
];

impl Without101 {
    pub fn new() -> Self {
        Self { taken: BTreeSet::new() }
    }

    fn take(&mut self, from: &mut Value, field: &str, name: &'static str) {
        if from.as_object_mut().unwrap().remove(field).is_some() {
            self.taken.insert(name);
        }
    }

    pub fn page(&mut self, page: &mut Value) {
        for block in list(page, "blocks") {
            self.block(block);
        }
    }

    fn block(&mut self, block: &mut Value) {
        match block["type"].as_str().unwrap() {
            "tiles" => {
                self.taken.insert("block tiles");
                *block = json!({"type": "unknown"});
            }
            "screen" => {
                self.taken.insert("block screen");
                *block = json!({"type": "unknown"});
            }
            "section" => self.page(block),
            "choice" => {
                for option in list(block, "options") {
                    self.take(option, "picture", "option picture");
                    self.take(option, "text", "option text");
                }
            }
            "list" => {
                for item in list(block, "items") {
                    self.take(item, "picture", "item picture");
                    self.take(item, "note", "item note");
                    self.take(item, "rename", "item rename");
                    self.page(item);
                }
                if let Some(add) = block.get_mut("add") {
                    self.page(add);
                }
            }
            _ => {}
        }
    }

    pub fn state(&mut self, state: &mut Value) {
        match state["type"].as_str().unwrap() {
            "hello" => self.take(state, "own_icons", "hello own_icons"),
            "page" => self.page(state),
            "tray" => {
                for live in list(state, "live") {
                    self.take(live, "logo", "live logo");
                    self.take(live, "click", "live click");
                }
            }
            _ => {}
        }
    }

    pub fn command(&mut self, command: &mut Value) {
        if command["type"] == "hello" {
            self.take(command, "exe", "toolbox hello exe");
        }
    }
}

fn list<'v>(of: &'v mut Value, field: &str) -> &'v mut Vec<Value> {
    of[field].as_array_mut().unwrap()
}
