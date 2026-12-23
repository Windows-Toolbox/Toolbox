//! A settings page as data (DESIGN.md 4.4, 15.2): the program builds it from its settings, the Toolbox – or the
//! program's own settings window – draws it (`ui::PageView`).

use std::collections::BTreeMap;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::proto::Health;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(default)]
pub struct Page {
    #[serde(deserialize_with = "one_by_one")]
    pub blocks: Vec<Block>,
    /// Does the program show its icon in the taskbar while it runs? For the switch in the frame; the kit fills it in, never the
    /// program. Missing = a program of an older kit, which cannot do without: no switch. Added 2026-12-23.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<bool>,
}

/// Reads a list of blocks block by block: one that cannot be read becomes `Unknown`, its neighbours stay (15.2).
/// The kit of 1.0.x throws the whole page away instead.
fn one_by_one<'de, D: Deserializer<'de>>(from: D) -> Result<Vec<Block>, D::Error> {
    let blocks = Vec::<Value>::deserialize(from)?;
    Ok(blocks.into_iter().map(|block| serde_json::from_value(block).unwrap_or(Block::Unknown)).collect())
}

/// The building blocks. A `key` is a field of the program's settings struct; `value` is its current value.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Block {
    Section {
        title: String,
        #[serde(deserialize_with = "one_by_one")]
        blocks: Vec<Block>,
        /// Open when the page is first shown (the user may fold it either way). Missing = open – pages from before
        /// this field.
        #[serde(default = "yes", skip_serializing_if = "is_yes")]
        open: bool,
        /// The tab this section belongs to – an id, never shown; the tab is called like the first section with it
        /// (15.2). Counts only for sections that lie directly on the page. Added 2026-12-22; an older Toolbox shows
        /// the sections one below the other.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        tab: String,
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
        buttons: Vec<ActionButton>,
    },
    /// Many entries of one kind (Screen Zones: the games) – flat or in groups, opening under the row or beside the
    /// list, with a filter field, chips per group and sorting, all worked out by the renderer itself (DESIGN.md 15.2).
    List(List),
    /// Figures side by side, each in a tile: a caption, a big value, a line under it (the Hardware Monitor's tiles).
    /// Wraps into more rows when the window is narrow.
    Tiles {
        tiles: Vec<Tile>,
    },
    /// A screen to scale with areas on it (Screen Zones: where the zones lie, what is held right now). It only
    /// shows; nothing on it is clicked.
    Screen(Screen),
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
    /// A small picture in the row, before the tags (Screen Zones: where its zone lies on the screen).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub picture: Option<Picture>,
    /// A short grey text at the right end of the row (Screen Zones: "2 days ago").
    #[serde(skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// The title can be changed: with Detail by clicking it, without Detail with a button in the open entry. Set by
    /// `ListBuilder::item_renamed`, which checks the key.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rename: Option<Rename>,
    /// What opens under the row – or beside the list with Detail.
    #[serde(deserialize_with = "one_by_one")]
    pub blocks: Vec<Block>,
}

/// How an entry's title is changed: the setting that holds it, and one line about what stays (shown over the field).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(default)]
pub struct Rename {
    pub key: String,
    pub hint: String,
}

/// A rectangle inside a frame, both in the same units (pixels of a screen): drawn as a small frame with the
/// rectangle filled in.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Default)]
#[serde(default)]
pub struct Picture {
    /// Width and height of the whole.
    pub frame: [i32; 2],
    /// x, y, width, height of the part, from the frame's top left corner.
    pub rect: [i32; 4],
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(default)]
pub struct Tile {
    pub caption: String,
    pub value: String,
    pub text: String,
    /// Shown while the mouse is over the tile.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub hint: String,
}

/// The block `screen`. `size` is the screen in pixels; every rectangle is in the same pixels.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(default)]
pub struct Screen {
    pub caption: String,
    pub size: [i32; 2],
    /// The height of the taskbar at the bottom (0: none drawn).
    pub taskbar: i32,
    /// In their order, the later ones over the earlier ones.
    pub areas: Vec<Area>,
    /// The `key` of a list on the same page: an area with an `item` is drawn only while that entry is chosen,
    /// open or under the mouse there.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub list: String,
    /// While the mouse is over the screen.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub hint: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(default)]
pub struct Area {
    /// x, y, width, height.
    pub rect: [i32; 4],
    pub label: String,
    pub text: String,
    pub look: Look,
    /// The id of an entry of the screen's `list` – see `Screen::list`.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub item: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Look {
    /// A quiet area with its label in the lower left corner (Screen Zones: a zone that entries use).
    #[default]
    Plain,
    /// Framed in the accent colour, label and text in the middle (a window held right now).
    Active,
    /// A dashed frame with its label in a small box (the chosen entry's place).
    Chosen,
    /// A look this kit does not know yet – drawn like `Plain`. No new word may be sent as long as programs and
    /// Toolboxes of 1.0.x are in use: they cannot read it.
    #[serde(other)]
    Unknown,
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
    #[serde(deserialize_with = "one_by_one")]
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
    /// With a picture the options are drawn as picture buttons: the picture, the label, `text` under it in grey
    /// (Screen Zones: the zones, each a small screen with its part filled in, and its size).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<Picture>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
}

/// The button in the row of a list's entry. It gets no new field: programs write it as a literal (15, rule 8).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Button {
    pub label: String,
    pub action: String,
}

/// A button of the block `buttons`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct ActionButton {
    pub label: String,
    pub action: String,
    #[serde(default, skip_serializing_if = "ButtonLook::is_plain")]
    pub look: ButtonLook,
    /// The question asked before the action runs; empty: it runs at once. The program's own kit sees to it, too
    /// (`app::serve`), so it also holds in a Toolbox that does not know this field.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub confirm: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ButtonLook {
    #[default]
    Plain,
    /// What the page is there for – at most one per tab.
    Primary,
    /// It deletes or resets something.
    Danger,
    /// It only opens something: a folder, an address.
    Link,
    /// A look this kit does not know yet – drawn like `Plain`.
    #[serde(other)]
    Unknown,
}

impl ButtonLook {
    fn is_plain(&self) -> bool {
        *self == ButtonLook::Plain
    }
}

/// Builds a page. It knows the settings as JSON, so a block looks its value up by key.
pub struct Builder<'a> {
    settings: &'a Value,
    blocks: Vec<Block>,
    /// Every key named so far – for the test "every key is a settings field" (DESIGN.md 13).
    keys: Vec<String>,
}

impl<'a> Builder<'a> {
    pub fn new(settings: &'a Value) -> Self {
        Self { settings, blocks: vec![], keys: vec![] }
    }

    fn value(&mut self, key: &str) -> Value {
        self.keys.push(key.to_string());
        lookup(self.settings, key).cloned().unwrap_or(Value::Null)
    }

    pub fn section(&mut self, title: impl Into<String>, f: impl FnOnce(&mut Builder)) {
        let blocks = self.inner(f);
        self.blocks.push(Block::Section { title: title.into(), blocks, open: true, tab: String::new() });
    }

    /// A section that starts folded – for what is seldom needed.
    pub fn section_closed(&mut self, title: impl Into<String>, f: impl FnOnce(&mut Builder)) {
        let blocks = self.inner(f);
        self.blocks.push(Block::Section { title: title.into(), blocks, open: false, tab: String::new() });
    }

    /// A section that is a tab of the page: `p.tab("fans", t!("tab.fans"), true, |p| { … });`. Two or more ids make a
    /// tab bar; sections with the same id share a tab. `open: false` – a finished set-up, good to know –: not the
    /// tab the page starts with, and a folded section in a Toolbox that knows no tabs.
    pub fn tab(&mut self, id: &str, title: impl Into<String>, open: bool, f: impl FnOnce(&mut Builder)) {
        let blocks = self.inner(f);
        self.blocks.push(Block::Section { title: title.into(), blocks, open, tab: id.into() });
    }

    /// Blocks built apart (a section's, an entry's) – their keys still count for `check_keys`.
    fn inner(&mut self, f: impl FnOnce(&mut Builder)) -> Vec<Block> {
        let mut inner = Builder::new(self.settings);
        f(&mut inner);
        self.keys.append(&mut inner.keys);
        inner.blocks
    }

    /// A list of entries: `p.list("games", |l| { l.group(..); l.item(Item { .. }, |p| p.switch(..)); })`.
    pub fn list(&mut self, key: &str, f: impl FnOnce(&mut ListBuilder)) {
        let mut l = ListBuilder { page: Builder::new(self.settings), list: List { key: key.into(), ..List::default() } };
        f(&mut l);
        self.keys.append(&mut l.page.keys);
        self.blocks.push(Block::List(l.list));
    }

    pub fn text(&mut self, text: impl Into<String>) {
        self.blocks.push(Block::Text { text: text.into() });
    }

    pub fn status(&mut self, text: impl Into<String>, state: Health) {
        self.blocks.push(Block::Status { text: text.into(), state });
    }

    pub fn switch(&mut self, label: impl Into<String>, key: &str) {
        let value = self.value(key).as_bool().unwrap_or(false);
        self.blocks.push(Block::Switch { label: label.into(), key: key.into(), value });
    }

    /// NaN and infinite numbers do not exist in JSON and would make the page unreadable: such a value or `max`
    /// becomes `min`, such a `min` or `step` becomes 0 (a slider without steps).
    pub fn slider(&mut self, label: impl Into<String>, key: &str, min: f64, max: f64, step: f64, unit: &str) {
        let number = |v: f64, instead: f64| if v.is_finite() { v } else { instead };
        let min = number(min, 0.0);
        let (max, step) = (number(max, min), number(step, 0.0));
        let value = number(self.value(key).as_f64().unwrap_or(min), min);
        self.blocks.push(Block::Slider { label: label.into(), key: key.into(), value, min, max, step, unit: unit.into() });
    }

    /// One button per option: `p.choice("Refresh", "rate", &[(0.5, "0.5 s"), (1.0, "1 s")])`.
    pub fn choice<V: Serialize, L: AsRef<str>>(&mut self, label: impl Into<String>, key: &str, options: &[(V, L)]) {
        let marked: Vec<(&V, &L, Option<Health>)> = options.iter().map(|(v, l)| (v, l, None)).collect();
        self.choice_marked(label, key, &marked);
    }

    /// Like `choice`, with a mark per option (`Some(Health::Bad)`: a thin red frame around its button).
    pub fn choice_marked<V: Serialize, L: AsRef<str>>(&mut self, label: impl Into<String>, key: &str, options: &[(V, L, Option<Health>)]) {
        let value = self.value(key);
        let options = options
            .iter()
            .map(|(v, l, state)| ChoiceOption { value: serde_json::to_value(v).unwrap_or(Value::Null), label: l.as_ref().into(), state: *state, picture: None, text: String::new() })
            .collect();
        self.blocks.push(Block::Choice { label: label.into(), key: key.into(), value, options });
    }

    /// Like `choice`, each option a picture button: `(value, label, text under it, picture)`.
    pub fn choice_pictures<V: Serialize, L: AsRef<str>, T: AsRef<str>>(&mut self, label: impl Into<String>, key: &str, options: &[(V, L, T, Picture)]) {
        let value = self.value(key);
        let options = options
            .iter()
            .map(|(v, l, text, picture)| ChoiceOption { value: serde_json::to_value(v).unwrap_or(Value::Null), label: l.as_ref().into(), state: None, picture: Some(*picture), text: text.as_ref().into() })
            .collect();
        self.blocks.push(Block::Choice { label: label.into(), key: key.into(), value, options });
    }

    pub fn tiles(&mut self, tiles: Vec<Tile>) {
        self.blocks.push(Block::Tiles { tiles });
    }

    pub fn screen(&mut self, screen: Screen) {
        self.blocks.push(Block::Screen(screen));
    }

    /// A field for a line of text. The Toolbox sends `set` when the field is left or Enter is pressed – not per
    /// keystroke.
    pub fn entry(&mut self, label: impl Into<String>, key: &str) {
        let value = self.value(key).as_str().unwrap_or_default().to_string();
        self.blocks.push(Block::Entry { label: label.into(), key: key.into(), value, secret: false });
    }

    /// Like `entry`, but what is typed shows as dots.
    pub fn secret(&mut self, label: impl Into<String>, key: &str) {
        let value = self.value(key).as_str().unwrap_or_default().to_string();
        self.blocks.push(Block::Entry { label: label.into(), key: key.into(), value, secret: true });
    }

    /// A row of buttons: `p.buttons(|b| { b.button("Open log", "open_log"); });`
    pub fn buttons(&mut self, f: impl FnOnce(&mut ButtonRow)) {
        let mut row = ButtonRow { buttons: vec![] };
        f(&mut row);
        self.blocks.push(Block::Buttons { buttons: row.buttons });
    }

    pub fn finish(self) -> Page {
        Page { blocks: self.blocks, icon: None }
    }
}

pub struct ListBuilder<'a> {
    page: Builder<'a>,
    list: List,
}

impl ListBuilder<'_> {
    pub fn group(&mut self, id: &str, label: impl Into<String>, open: bool) -> &mut Self {
        self.list.groups.push(Group { id: id.into(), label: label.into(), open });
        self
    }

    pub fn sort(&mut self, id: &str, label: impl Into<String>) -> &mut Self {
        self.list.sorts.push(Sort { id: id.into(), label: label.into() });
        self
    }

    pub fn empty(&mut self, text: impl Into<String>) -> &mut Self {
        self.list.empty = text.into();
        self
    }

    /// The button above the list and what it unfolds.
    pub fn add(&mut self, label: impl Into<String>, f: impl FnOnce(&mut Builder)) {
        let blocks = self.page.inner(f);
        self.list.add = Some(Add { label: label.into(), blocks });
    }

    /// One entry; `f` builds what opens with it. `item.blocks` is replaced by them.
    pub fn item(&mut self, item: Item, f: impl FnOnce(&mut Builder)) {
        let blocks = self.page.inner(f);
        self.list.items.push(Item { blocks, ..item });
    }

    /// Like `item`, and its title can be changed: it is the setting `key`; `hint` is a line about what stays.
    pub fn item_renamed(&mut self, item: Item, key: &str, hint: impl Into<String>, f: impl FnOnce(&mut Builder)) {
        self.page.keys.push(key.to_string());
        self.item(Item { rename: Some(Rename { key: key.into(), hint: hint.into() }), ..item }, f);
    }
}

pub struct ButtonRow {
    buttons: Vec<ActionButton>,
}
impl ButtonRow {
    fn push(&mut self, label: String, action: &str, look: ButtonLook, confirm: String) -> &mut Self {
        self.buttons.push(ActionButton { label, action: action.into(), look, confirm });
        self
    }

    pub fn button(&mut self, label: impl Into<String>, action: &str) -> &mut Self {
        self.push(label.into(), action, ButtonLook::Plain, String::new())
    }

    /// What the page is there for – at most one per tab.
    pub fn primary(&mut self, label: impl Into<String>, action: &str) -> &mut Self {
        self.push(label.into(), action, ButtonLook::Primary, String::new())
    }

    /// It deletes or resets something, so it always asks: `confirm` is the text of the question, its title is the
    /// label.
    pub fn danger(&mut self, label: impl Into<String>, action: &str, confirm: impl Into<String>) -> &mut Self {
        self.push(label.into(), action, ButtonLook::Danger, confirm.into())
    }

    /// It only opens something: a folder, an address.
    pub fn link(&mut self, label: impl Into<String>, action: &str) -> &mut Self {
        self.push(label.into(), action, ButtonLook::Link, String::new())
    }

    /// A plain button that asks first. A program that already asks by itself (a message box) does not use it: the
    /// user would be asked twice.
    pub fn ask(&mut self, label: impl Into<String>, action: &str, confirm: impl Into<String>) -> &mut Self {
        self.push(label.into(), action, ButtonLook::Plain, confirm.into())
    }
}

/// The value a key names. A key is a field of the settings – or a path into them, its parts joined by `.`: a
/// field of a field, or an element of a list by its number (`games.0.zone`: the field `zone` of the first entry of
/// the list `games`). So a program with a list of things gives each entry its own switches.
pub fn lookup<'v>(settings: &'v Value, key: &str) -> Option<&'v Value> {
    key.split('.').try_fold(settings, |v, part| match v {
        Value::Array(list) => list.get(part.parse::<usize>().ok()?),
        _ => v.get(part),
    })
}

fn lookup_mut<'v>(settings: &'v mut Value, key: &str) -> Option<&'v mut Value> {
    key.split('.').try_fold(settings, |v, part| match v {
        Value::Array(list) => list.get_mut(part.parse::<usize>().ok()?),
        _ => v.get_mut(part),
    })
}

/// Applies `set key value` to a settings struct – through JSON, so every field works without code per field.
/// Refused (`Err` with the reason) if the key is no field (a path: no field of that entry, or no such entry) or
/// the value does not fit the field's type.
pub fn apply_set<T: Serialize + DeserializeOwned>(settings: &T, key: &str, value: Value) -> Result<T, String> {
    let mut v = serde_json::to_value(settings).map_err(|e| e.to_string())?;
    if !v.is_object() {
        return Err("settings are no object".into());
    }
    let field = lookup_mut(&mut v, key).ok_or_else(|| format!("unknown setting '{key}'"))?;
    // A slider sends a float; an integer field takes it when it is whole.
    let value = match (&*field, &value) {
        (Value::Number(old), Value::Number(new)) if (old.is_i64() || old.is_u64()) && new.is_f64() => {
            let f = new.as_f64().unwrap_or(0.0);
            if f.fract() == 0.0 { Value::from(f as i64) } else { value }
        }
        _ => value,
    };
    *field = value;
    serde_json::from_value(v).map_err(|e| format!("'{key}': {e}"))
}

/// The test every program calls (DESIGN.md 13): every key the page names is a field of the settings –
/// a typo would otherwise be a switch that does nothing.
pub fn check_keys<T: Serialize + Default>(page: impl FnOnce(&mut Builder)) -> Result<(), String> {
    check_keys_with(&T::default(), page)
}

/// The same for given settings – for a page whose keys point into a list (`games.0.zone`): with an empty list
/// the default settings would not show them.
pub fn check_keys_with<T: Serialize>(settings: &T, page: impl FnOnce(&mut Builder)) -> Result<(), String> {
    let v = serde_json::to_value(settings).map_err(|e| e.to_string())?;
    let mut b = Builder::new(&v);
    page(&mut b);
    let missing: Vec<_> = b.keys.iter().filter(|k| lookup(&v, k).is_none()).cloned().collect();
    if missing.is_empty() { Ok(()) } else { Err(format!("the page names keys that are no settings field: {missing:?}")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Serialize, Deserialize, Default)]
    #[serde(default)]
    struct S {
        on: bool,
        level: u32,
        rate: f32,
    }

    #[test]
    fn a_page_is_plain_data() {
        let v = serde_json::json!({"on": true, "level": 3, "rate": 2.0});
        let mut b = Builder::new(&v);
        b.section("A", |p| {
            p.text("hello");
            p.switch("On", "on");
            p.slider("Level", "level", 0.0, 10.0, 1.0, "x");
            p.choice("Rate", "rate", &[(0.5, "half"), (2.0, "two")]);
            p.buttons(|r| {
                r.button("Go", "go").button("Stop", "stop");
            });
        });
        let json = serde_json::to_value(b.finish()).unwrap();
        let blocks = &json["blocks"][0]["blocks"];
        assert_eq!(json["blocks"][0]["type"], "section");
        assert_eq!(blocks[1], serde_json::json!({"type": "switch", "label": "On", "key": "on", "value": true}));
        assert_eq!(blocks[2]["value"], 3.0);
        assert_eq!(blocks[3]["options"][1], serde_json::json!({"value": 2.0, "label": "two"}), "no mark, no field");
        assert_eq!(blocks[4]["buttons"][1]["action"], "stop");

        let v = serde_json::json!({"name": "Anna", "token": "s3cret"});
        let mut b = Builder::new(&v);
        b.entry("Name", "name");
        b.secret("Token", "token");
        let json = serde_json::to_value(b.finish()).unwrap();
        assert_eq!(json["blocks"][0], serde_json::json!({"type": "entry", "label": "Name", "key": "name", "value": "Anna", "secret": false}));
        assert_eq!(json["blocks"][1]["secret"], true);
    }

    #[test]
    fn a_choice_can_mark_an_option() {
        let v = serde_json::json!({"keys": "a"});
        let mut b = Builder::new(&v);
        b.choice_marked("Keys", "keys", &[("a", "A", None), ("b", "B", Some(Health::Bad))]);
        let json = serde_json::to_value(b.finish()).unwrap();
        assert_eq!(json["blocks"][0]["options"][1], serde_json::json!({"value": "b", "label": "B", "state": "bad"}));
        // A page from an older program, without marks, still reads.
        let p: Page = serde_json::from_str(r#"{"blocks":[{"type":"choice","label":"","key":"k","value":1,"options":[{"value":1,"label":"x"}]}]}"#).unwrap();
        assert!(matches!(&p.blocks[0], Block::Choice { options, .. } if options[0].state.is_none()));
    }

    #[test]
    fn an_unknown_block_does_not_break_the_page() {
        let json = r#"{"blocks":[{"type":"text","text":"a"},{"type":"graph","points":[1,2]}]}"#;
        let p: Page = serde_json::from_str(json).unwrap();
        assert_eq!(p.blocks[1], Block::Unknown);
    }

    #[test]
    fn set_converts_and_refuses() {
        let s = S::default();
        assert_eq!(apply_set(&s, "level", serde_json::json!(3.0)).unwrap().level, 3);
        assert!(apply_set(&s, "level", serde_json::json!(2.5)).is_err());
        assert!(apply_set(&s, "level", serde_json::json!(-1.0)).is_err());
        assert!(apply_set(&s, "nope", serde_json::json!(1)).is_err());
        assert!(apply_set(&s, "on", serde_json::json!(true)).unwrap().on);
        assert_eq!(apply_set(&s, "rate", serde_json::json!(1)).unwrap().rate, 1.0);
    }

    #[derive(Serialize, Deserialize, Default, Debug, PartialEq)]
    #[serde(default)]
    struct Game {
        zone: String,
        delay: u32,
    }
    #[derive(Serialize, Deserialize, Default)]
    #[serde(default)]
    struct WithList {
        games: Vec<Game>,
    }

    #[test]
    fn a_key_can_point_into_a_list() {
        let s = WithList { games: vec![Game { zone: "left".into(), delay: 3 }, Game { zone: "right".into(), delay: 0 }] };
        let v = serde_json::to_value(&s).unwrap();
        let mut b = Builder::new(&v);
        b.choice("Zone", "games.1.zone", &[("left", "Left"), ("right", "Right")]);
        assert_eq!(serde_json::to_value(b.finish()).unwrap()["blocks"][0]["value"], "right");

        let s = apply_set(&s, "games.1.zone", serde_json::json!("left")).unwrap();
        assert_eq!(s.games[1].zone, "left");
        // The slider rule holds inside a list too.
        assert_eq!(apply_set(&s, "games.0.delay", serde_json::json!(5.0)).unwrap().games[0].delay, 5);
        assert!(apply_set(&s, "games.2.zone", serde_json::json!("left")).is_err(), "no such entry");
        assert!(apply_set(&s, "games.x.zone", serde_json::json!("left")).is_err());
        assert!(apply_set(&s, "games.0.nope", serde_json::json!(1)).is_err());
        assert!(apply_set(&s, "games.0.delay", serde_json::json!("soon")).is_err());

        assert!(check_keys_with(&s, |p| p.switch("x", "games.1.zone")).is_ok());
        assert!(check_keys_with(&s, |p| p.switch("x", "games.2.zone")).is_err());
        assert!(check_keys::<WithList>(|p| p.switch("x", "games.0.zone")).is_err(), "the default list is empty");
    }

    #[test]
    fn a_list_is_plain_data() {
        let s = WithList { games: vec![Game { zone: "left".into(), delay: 3 }] };
        let v = serde_json::to_value(&s).unwrap();
        let mut b = Builder::new(&v);
        b.list("games", |l| {
            l.group("active", "Active", true).group("other", "Others", false).sort("last", "Last played").empty("None yet");
            l.add("Add", |p| p.text("pick one"));
            let item = Item { id: "a.exe".into(), title: "A".into(), group: "active".into(), tags: vec!["left".into()], order: [("last".to_string(), 1.0)].into(), ..Item::default() };
            l.item(item, |p| p.choice("Zone", "games.0.zone", &[("left", "Left")]));
        });
        b.section_closed("More", |p| p.text("x"));
        let page = b.finish();
        let json = serde_json::to_value(&page).unwrap();
        let list = &json["blocks"][0];
        assert_eq!((list["type"].as_str(), list["key"].as_str()), (Some("list"), Some("games")));
        assert_eq!(list["items"][0]["blocks"][0]["value"], "left", "an entry's blocks know their values");
        assert_eq!(list["items"][0]["order"]["last"], 1.0);
        assert_eq!(json["blocks"][1]["open"], false);
        assert_eq!(serde_json::from_value::<Page>(json).unwrap(), page, "and back");
        // The keys inside entries and inside `add` are checked.
        assert!(check_keys_with(&s, |p| p.list("g", |l| l.item(Item::default(), |p| p.switch("x", "games.1.zone")))).is_err());
        assert!(check_keys_with(&s, |p| p.list("g", |l| l.add("+", |p| p.switch("x", "nope")))).is_err());
        // A section from an older program is open; an open one is sent as before.
        let p: Page = serde_json::from_str(r#"{"blocks":[{"type":"section","title":"S","blocks":[]}]}"#).unwrap();
        assert!(matches!(p.blocks[0], Block::Section { open: true, .. }));
        assert!(serde_json::to_value(&p).unwrap()["blocks"][0].get("open").is_none());
    }

    #[test]
    fn tiles_screen_and_pictures_are_plain_data() {
        let s = WithList { games: vec![Game { zone: "left".into(), delay: 0 }] };
        let v = serde_json::to_value(&s).unwrap();
        let mut b = Builder::new(&v);
        b.tiles(vec![Tile { caption: "Held".into(), value: "Citrix".into(), text: "Right half".into(), hint: String::new() }]);
        let area = Area { rect: [0, 0, 2560, 1440], label: "Left half".into(), item: "a.exe".into(), look: Look::Chosen, ..Area::default() };
        b.screen(Screen { size: [5120, 1440], taskbar: 60, areas: vec![area], list: "games".into(), ..Screen::default() });
        let half = Picture { frame: [5120, 1440], rect: [0, 0, 2560, 1440] };
        b.list("games", |l| {
            let item = Item { id: "a.exe".into(), title: "A".into(), picture: Some(half), note: "yesterday".into(), ..Item::default() };
            l.item_renamed(item, "games.0.zone", "Recognised by a.exe", |p| p.choice_pictures("Zone", "games.0.zone", &[("left", "Left half", "2560×1440", half)]));
        });
        let page = b.finish();
        let json = serde_json::to_value(&page).unwrap();
        assert_eq!(json["blocks"][0], serde_json::json!({"type": "tiles", "tiles": [{"caption": "Held", "value": "Citrix", "text": "Right half"}]}));
        assert_eq!(json["blocks"][1]["areas"][0]["look"], "chosen");
        let item = &json["blocks"][2]["items"][0];
        assert_eq!((item["note"].as_str(), item["rename"]["key"].as_str()), (Some("yesterday"), Some("games.0.zone")));
        assert_eq!(item["blocks"][0]["options"][0]["picture"]["rect"], serde_json::json!([0, 0, 2560, 1440]));
        assert_eq!(item["blocks"][0]["options"][0]["text"], "2560×1440");
        assert_eq!(serde_json::from_value::<Page>(json).unwrap(), page, "and back");
        // The name's key is checked like any other.
        assert!(check_keys_with(&s, |p| p.list("g", |l| l.item_renamed(Item::default(), "games.0.name", "", |_| {}))).is_err());
    }

    /// Tabs, looks and questions: what goes over the pipe, field by field (`tests/formats.rs` has the older readers).
    #[test]
    fn tabs_and_buttons_are_plain_data() {
        let v = serde_json::json!({"on": true});
        let mut b = Builder::new(&v);
        b.tab("setup", "Set up", false, |p| p.switch("On", "on"));
        b.tab("fans", "Fans", true, |p| {
            p.buttons(|b| {
                b.primary("Apply", "apply").danger("Delete", "delete", "Delete it all?").link("Folder", "folder").ask("Reset", "reset", "Reset?").button("Test", "test");
            });
        });
        let page = b.finish();
        let json = serde_json::to_value(&page).unwrap();
        assert_eq!((&json["blocks"][0]["tab"], &json["blocks"][0]["open"]), (&"setup".into(), &false.into()));
        assert_eq!(json["blocks"][1]["tab"], "fans");
        assert_eq!(
            json["blocks"][1]["blocks"][0]["buttons"],
            serde_json::json!([
                {"label": "Apply", "action": "apply", "look": "primary"},
                {"label": "Delete", "action": "delete", "look": "danger", "confirm": "Delete it all?"},
                {"label": "Folder", "action": "folder", "look": "link"},
                {"label": "Reset", "action": "reset", "confirm": "Reset?"},
                {"label": "Test", "action": "test"},
            ])
        );
        assert_eq!(serde_json::from_value::<Page>(json).unwrap(), page, "and back");
        assert!(check_keys::<S>(|p| p.tab("t", "T", true, |p| p.switch("x", "onn"))).is_err(), "the keys in a tab are checked");
    }

    #[test]
    fn a_look_of_a_newer_kit_is_unknown() {
        let p: Page = serde_json::from_str(r#"{"blocks":[{"type":"buttons","buttons":[{"label":"a","action":"a","look":"glowing"}]},{"type":"screen","areas":[{"look":"dotted"}]}]}"#).unwrap();
        assert!(matches!(&p.blocks[0], Block::Buttons { buttons } if buttons[0].look == ButtonLook::Unknown));
        assert!(matches!(&p.blocks[1], Block::Screen(s) if s.areas[0].look == Look::Unknown));
    }

    /// Block by block, wherever blocks can stand: what cannot be read is one unknown block, and all around it stays.
    #[test]
    fn a_broken_block_leaves_its_neighbours_alone() {
        const AROUND: &str = r#"[{"type":"text","text":"before"}, BROKEN, {"type":"text","text":"after"}]"#;
        let text = |t: &str| Block::Text { text: t.into() };
        for broken in [r#"{"type":"text"}"#, r#"{"type":"switch","label":"x","key":"x","value":"no bool"}"#, r#"{"type":"slider","label":"x","key":"x","value":null,"min":0,"max":1,"step":1,"unit":""}"#, r#"{"no":"type"}"#, "7", "null"] {
            let around = AROUND.replace("BROKEN", broken);
            let json = format!(r#"{{"blocks":[{{"type":"section","title":"S","blocks":{around}}},{{"type":"list","items":[{{"id":"i","blocks":{around}}}],"add":{{"label":"+","blocks":{around}}}}},{}]}}"#, &around[1..around.len() - 1]);
            let page: Page = serde_json::from_str(&json).unwrap_or_else(|e| panic!("{broken}: {e}"));
            let expected = [text("before"), Block::Unknown, text("after")];
            assert_eq!(page.blocks[2..], expected, "{broken}: on the page");
            let Block::Section { blocks, .. } = &page.blocks[0] else { panic!() };
            assert_eq!(blocks[..], expected, "{broken}: in a section");
            let Block::List(list) = &page.blocks[1] else { panic!() };
            assert_eq!(list.items[0].blocks[..], expected, "{broken}: in an entry");
            assert_eq!(list.add.as_ref().unwrap().blocks[..], expected, "{broken}: under the add button");
        }
        // A list that is no list is no page at all, as before.
        assert!(serde_json::from_str::<Page>(r#"{"blocks":7}"#).is_err());
    }

    /// NaN becomes `null` in JSON, and one `null` in a slider makes the page unreadable for a Toolbox of 1.0.x.
    #[test]
    fn a_slider_holds_only_real_numbers() {
        #[derive(Serialize)]
        struct Odd {
            level: f64,
        }
        let slider = |level: f64, min: f64, max: f64, step: f64| {
            let v = serde_json::to_value(Odd { level }).unwrap();
            let mut b = Builder::new(&v);
            b.slider("Level", "level", min, max, step, "");
            let page = b.finish();
            let json = serde_json::to_string(&page).unwrap();
            assert!(!json.contains("null"), "{json}");
            assert_eq!(serde_json::from_str::<Page>(&json).unwrap(), page);
            let Block::Slider { value, min, max, step, .. } = page.blocks[0] else { panic!() };
            (value, min, max, step)
        };
        assert_eq!(slider(5.0, 1.0, 10.0, 0.5), (5.0, 1.0, 10.0, 0.5));
        for odd in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(slider(odd, 1.0, 10.0, 0.5), (1.0, 1.0, 10.0, 0.5), "{odd} as value");
            assert_eq!(slider(5.0, 1.0, odd, 0.5), (5.0, 1.0, 1.0, 0.5), "{odd} as max");
            assert_eq!(slider(5.0, odd, 10.0, odd), (5.0, 0.0, 10.0, 0.0), "{odd} as min and step");
        }
    }

    #[test]
    fn keys_are_checked() {
        assert!(check_keys::<S>(|p| p.switch("x", "on")).is_ok());
        assert!(check_keys::<S>(|p| p.section("s", |p| p.switch("x", "onn"))).is_err());
    }
}
