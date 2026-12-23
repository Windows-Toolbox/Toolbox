//! The page renderer (DESIGN.md 4.4): draws a program's page and hands back what the user did as commands. The
//! larger blocks have a file of their own: `list`, and `figures` for what shows rather than sets.

use std::time::{Duration, Instant};

use egui::{Color32, Id, RichText, TextStyle};
use serde_json::Value;

use super::{Question, Rank, Shape, Tone, ask, button, health_color, hint, muted, section_folded, segmented, status_line, tab_bar, text_field, toggle, warn};
use crate::page::{ActionButton, Block, ButtonLook, ChoiceOption, Page};
use crate::proto::{Command, Health};
use crate::t;

mod figures;
mod list;

/// What the renderer remembers between frames of one program's page. Another page is shown: `leave` first.
#[derive(Default)]
pub struct PageView {
    /// The slider the user is holding (4.3, the slider rule).
    held: Option<Held>,
    /// The text field the user is typing in: its key and what it holds now. The program hears of it when the
    /// field is left – until then pushed pages must not overwrite what is being typed.
    typing: Option<Typing>,
    /// What was typed in the fields left a moment ago.
    sent: Vec<Sent>,
    /// The question of a button that is open, and the button's action.
    asking: Option<(Question, String)>,
    /// The id scope the page is drawn in, the program's: the lists keep their state under it. Set by `show`.
    scope: Option<Id>,
}

struct Typing {
    /// The text field on the screen, and the setting it is for.
    id: Id,
    key: String,
    text: String,
    /// What the program's page held when the field was last drawn.
    value: String,
    /// The field was drawn in this frame.
    drawn: bool,
}

/// A text handed over to the program. Until its page shows it (or for half a second) the field keeps it – otherwise the
/// old value would flash up.
struct Sent {
    key: String,
    text: String,
    at: Instant,
}

struct Held {
    key: String,
    value: f64,
    /// Set when the mouse was released: the program's page may still show an older value for a moment.
    released: Option<Instant>,
}

impl PageView {
    /// Draws `page`; returns the commands the user's input caused (`set`, `action`) – the caller sends them to
    /// the program. Call it inside `ui.push_id(<the program's id>, …)`: the chosen tab, the folded sections and
    /// the state of the lists are remembered by it.
    pub fn show(&mut self, ui: &mut egui::Ui, page: &Page) -> Vec<Command> {
        let mut out = vec![];
        self.scope = Some(ui.scope_id());
        // A released slider waits for the program's page to show its value (or half a second) before pushed values
        // count again – otherwise the handle jumps back for one frame.
        if let Some(h) = &self.held {
            if let Some(t) = h.released {
                let echoed = find_slider(&page.blocks, &h.key).is_some_and(|v| (v - h.value).abs() < 1e-9);
                if echoed || t.elapsed() > Duration::from_millis(500) {
                    self.held = None;
                } else {
                    ui.ctx().request_repaint_after(Duration::from_millis(50));
                }
            }
        }
        if let Some(typing) = &mut self.typing {
            typing.drawn = false;
        }
        self.page(ui, &page.blocks, &mut out);
        // The field somebody was typing in is gone – another tab, a folded section, an entry of a list closed.
        if self.typing.as_ref().is_some_and(|t| !t.drawn) {
            out.extend(self.typed());
        }
        if let Some((question, action)) = &self.asking
            && let Some(yes) = ask(ui.ctx(), question)
        {
            if yes {
                out.push(Command::Action { name: action.clone(), confirmed: true });
            }
            self.asking = None;
        }
        out
    }

    /// The page is not shown any more – another one is, or the window closes. Returns what was typed and not sent
    /// yet: for the program whose page it was, so send it before its connection is closed. Everything else is
    /// forgotten, the view is ready for the next page.
    pub fn leave(&mut self) -> Vec<Command> {
        let typed = self.typed();
        *self = Self::default();
        typed.into_iter().collect()
    }

    /// The whole page: the blocks above the tabs, the tabs, and the one that is shown (15.2) – or just its blocks.
    fn page(&mut self, ui: &mut egui::Ui, blocks: &[Block], out: &mut Vec<Command>) {
        let tabs = tabs(blocks);
        let slot = ui.make_persistent_id("kit.page.tab");
        let chosen: Option<String> = ui.data(|d| d.get_temp(slot));
        let mut now = shown_tab(&tabs, chosen.as_deref());
        if tabs.len() < 2 {
            if chosen.is_some_and(|c| !tabs.iter().any(|t| t.id == c)) {
                ui.data_mut(|d| d.remove::<String>(slot));
            }
            return self.blocks(ui, blocks, out);
        }
        self.some_blocks(ui, blocks.iter().enumerate().filter(|(i, _)| !tabs.iter().any(|t| t.sections.contains(i))), out);
        let titles: Vec<String> = tabs.iter().map(|t| t.title.to_string()).collect();
        if let Some(clicked) = tab_bar(ui, &titles, now) {
            now = clicked;
        }
        ui.add_space(6.0);
        let tab = &tabs[now];
        // The start tab is remembered like a chosen one: a set-up that is finished must not take the page away from
        // under the user.
        ui.data_mut(|d| d.insert_temp(slot, tab.id.to_string()));
        ui.push_id(("kit.page.tab", tab.id), |ui| {
            if let Some(Block::Section { blocks: first, .. }) = tab.sections.first().map(|&i| &blocks[i]) {
                self.blocks(ui, first, out);
            }
            self.some_blocks(ui, tab.sections.iter().skip(1).map(|&i| (i, &blocks[i])), out);
        });
    }

    fn blocks(&mut self, ui: &mut egui::Ui, blocks: &[Block], out: &mut Vec<Command>) {
        self.some_blocks(ui, blocks.iter().enumerate(), out);
    }

    /// Blocks with their places among their siblings.
    fn some_blocks<'a>(&mut self, ui: &mut egui::Ui, blocks: impl Iterator<Item = (usize, &'a Block)>, out: &mut Vec<Command>) {
        let mut after_control = false;
        for (i, b) in blocks {
            match b {
                // What explains a control stands close under it, with a gap to what comes next.
                Block::Text { text } if after_control => {
                    ui.add_space(1.0 - ui.spacing().item_spacing.y);
                    hint(ui, text);
                    ui.add_space(4.0);
                }
                _ => self.block(ui, b, i, out),
            }
            after_control = matches!(b, Block::Switch { .. } | Block::Slider { .. } | Block::Choice { .. } | Block::Entry { .. });
        }
    }

    /// `i`: the block's place among its siblings – tells two sections with the same title apart.
    fn block(&mut self, ui: &mut egui::Ui, b: &Block, i: usize, out: &mut Vec<Command>) {
        match b {
            Block::Section { title, blocks, open, .. } => {
                section_folded(ui, title, (title, i), *open, |ui| self.blocks(ui, blocks, out));
            }
            Block::List(list) => self.list(ui, list, out),
            Block::Tiles { tiles } => figures::tiles(ui, tiles),
            Block::Screen(screen) => figures::screen(ui, screen, list::focus(ui.ctx(), self.scope, &screen.list)),
            Block::Text { text } => {
                ui.label(RichText::new(text).color(muted(ui)));
            }
            Block::Status { text, state } => {
                let (shape, tone) = health_mark(*state);
                status_line(ui, shape, tone, text);
            }
            Block::Switch { label, key, value } => {
                let mut v = *value;
                if toggle(ui, &mut v, label).changed() {
                    out.push(Command::Set { key: key.clone(), value: v.into() });
                }
            }
            Block::Slider { label, key, value, min, max, step, unit } => {
                let held = self.held.as_ref().filter(|h| &h.key == key).map(|h| h.value);
                let mut v = held.unwrap_or(*value);
                // In a narrow column (the view Detail of a list) the label goes above the slider – side by side
                // they would make the page wider than the window.
                let beside = fits_beside(ui, label, ui.spacing().slider_width + 80.0);
                let above = (!beside).then(|| ui.label(label));
                ui.horizontal(|ui| {
                    let name = above.unwrap_or_else(|| ui.label(label));
                    let suffix = if unit.is_empty() { String::new() } else { format!(" {unit}") };
                    let r = ui.add(egui::Slider::new(&mut v, *min..=*max).step_by(*step).suffix(suffix)).labelled_by(name.id);
                    if r.changed() {
                        out.push(Command::Set { key: key.clone(), value: v.into() });
                    }
                    if r.dragged() || r.changed() {
                        self.held = Some(Held { key: key.clone(), value: v, released: None });
                    }
                    if !r.dragged() {
                        if let Some(h) = self.held.as_mut().filter(|h| &h.key == key && h.released.is_none()) {
                            h.released = Some(Instant::now());
                        }
                    }
                });
            }
            Block::Choice { label, key, value, options } if options.iter().any(|o| o.picture.is_some()) => {
                self.picture_choice(ui, label, key, value, options, out);
            }
            Block::Choice { label, key, value, options } => choice(ui, label, key, value, options, i, out),
            Block::Entry { label, key, value, secret } => {
                let beside = fits_beside(ui, label, 280.0);
                let above = (!beside).then(|| ui.label(label));
                ui.horizontal(|ui| {
                    let name = above.unwrap_or_else(|| ui.label(label));
                    let width = 280.0_f32.min(ui.available_width());
                    self.line(ui, key, value, |t| egui::TextEdit::singleline(t).password(*secret).desired_width(width), out).labelled_by(name.id);
                });
            }
            Block::Buttons { buttons } => {
                ui.horizontal_wrapped(|ui| {
                    for b in buttons {
                        if button(ui, &b.label, rank(b.look)).clicked() {
                            self.press(b, out);
                        }
                    }
                });
            }
            Block::Unknown => {
                ui.label(RichText::new(format!("⚠ {}", t!("kit.page.newer_toolbox"))).color(warn(ui)));
            }
        }
    }
}

impl PageView {
    /// A button with a question asks it first; every other one acts at once.
    fn press(&mut self, button: &ActionButton, out: &mut Vec<Command>) {
        if button.confirm.is_empty() {
            out.push(Command::Action { name: button.action.clone(), confirmed: false });
        } else {
            let question = Question { title: button.label.clone(), text: button.confirm.clone(), yes: button.label.clone(), danger: button.look == ButtonLook::Danger };
            self.asking = Some((question, button.action.clone()));
        }
    }

    /// A text field for the setting `key` (now `value`), drawn as `look` says (its text is replaced). The program
    /// hears of it when the field is left – a click elsewhere, Tab, Enter –, once, and only if the text changed.
    fn line(&mut self, ui: &mut egui::Ui, key: &str, value: &str, look: impl for<'t> FnOnce(&'t mut String) -> egui::TextEdit<'t>, out: &mut Vec<Command>) -> egui::Response {
        self.sent.retain(|s| s.key != key || (s.text != value && s.at.elapsed() <= Duration::from_millis(500)));
        // A field that only has the focus still follows the page.
        let typed = self.typing.as_ref().filter(|t| t.key == key && t.text != t.value).map(|t| &t.text);
        let typed = typed.or_else(|| self.sent.iter().find(|s| s.key == key).map(|s| &s.text));
        let mut text = typed.cloned().unwrap_or_else(|| value.to_string());
        // Known by its setting, so that it keeps the focus when the page gets another block above it.
        let id = ui.make_persistent_id(("kit.page.line", key));
        let r = text_field(ui, look(&mut text).id(id));
        // Not `Response::has_focus`: that is also false while another window is in front, and the field is not left then.
        let focus = ui.memory(|m| m.has_focus(r.id));
        let mut left = None;
        if focus || r.changed() {
            // Straight from one field to another: with the mouse or Shift+Tab the new one has the focus before the old
            // one is drawn without it.
            if self.typing.as_ref().is_some_and(|t| t.id != r.id) {
                left = self.typed();
            }
            self.typing = Some(Typing { id: r.id, key: key.to_string(), text, value: value.to_string(), drawn: true });
        } else if let Some(typing) = self.typing.as_mut().filter(|t| t.id == r.id) {
            (typing.value, typing.drawn) = (value.to_string(), true);
        }
        if !focus && self.typing.as_ref().is_some_and(|t| t.id == r.id) {
            left = left.or(self.typed());
        }
        if let Some(set) = left {
            out.push(set);
            ui.ctx().request_repaint_after(Duration::from_millis(550));
        }
        r
    }

    /// The text field is left: the `set` for what was typed in it, if that is new and was not sent yet.
    fn typed(&mut self) -> Option<Command> {
        let Typing { key, text, .. } = self.typing.take().filter(|t| t.text != t.value)?;
        self.sent.retain(|s| s.key != key);
        self.sent.push(Sent { key: key.clone(), text: text.clone(), at: Instant::now() });
        Some(Command::Set { key, value: text.into() })
    }
}

/// A tab of a page: the sections with its id.
#[derive(Debug, PartialEq)]
struct Tab<'a> {
    id: &'a str,
    /// The first section's title; its heading is not drawn again.
    title: &'a str,
    /// Is the first section open? The page starts with a tab that is.
    open: bool,
    /// Their places on the page.
    sections: Vec<usize>,
}

/// Which sections of a page form which tab (15.2), in the order they come. Only what lies directly on the page counts.
/// Fewer than two are none: the page is drawn without tabs.
fn tabs(blocks: &[Block]) -> Vec<Tab<'_>> {
    let mut tabs: Vec<Tab> = vec![];
    for (i, block) in blocks.iter().enumerate() {
        let Block::Section { title, open, tab: id, .. } = block else { continue };
        if id.is_empty() {
            continue;
        }
        match tabs.iter_mut().find(|t| t.id == id) {
            Some(tab) => tab.sections.push(i),
            None => tabs.push(Tab { id, title, open: *open, sections: vec![i] }),
        }
    }
    tabs
}

/// The place of the tab to show: the chosen one – if there is none, or it is gone, the first that is open, else the
/// first.
fn shown_tab(tabs: &[Tab], chosen: Option<&str>) -> usize {
    let chosen = chosen.and_then(|id| tabs.iter().position(|t| t.id == id));
    chosen.or_else(|| tabs.iter().position(|t| t.open)).unwrap_or(0)
}

/// Choices side by side in one frame if they fit on one line and none is marked, else a button for each, wrapping.
/// `place`: the block's place among its siblings.
fn choice(ui: &mut egui::Ui, label: &str, key: &str, value: &Value, options: &[ChoiceOption], place: usize, out: &mut Vec<Command>) {
    let mark = |o: &ChoiceOption| o.state.filter(|s| matches!(s, Health::Warn | Health::Bad));
    let (width, height) = segmented_size(ui, options);
    if options.is_empty() || options.iter().any(|o| mark(o).is_some()) || width > ui.available_width() {
        ui.horizontal_wrapped(|ui| {
            if !label.is_empty() {
                ui.label(label);
            }
            for o in options {
                let r = ui.selectable_label(&o.value == value, &o.label);
                // A marked option (15.2): a thin frame in its colour.
                if let Some(state) = mark(o) {
                    let radius = ui.visuals().widgets.inactive.corner_radius;
                    ui.painter().rect_stroke(r.rect, radius, egui::Stroke::new(1.0, health_color(ui, state)), egui::StrokeKind::Inside);
                }
                if r.clicked() && &o.value != value {
                    out.push(Command::Set { key: key.to_string(), value: o.value.clone() });
                }
            }
        });
        return;
    }
    let beside = fits_beside(ui, label, width);
    if !beside {
        ui.label(label);
    }
    // As high as the choices from the start, so that the label stands in their middle.
    let row = egui::vec2(ui.available_width(), height);
    ui.allocate_ui_with_layout(row, egui::Layout::left_to_right(egui::Align::Center), |ui| {
        if beside && !label.is_empty() {
            ui.label(label);
        }
        let names: Vec<(String, Option<String>)> = options.iter().map(|o| (o.label.clone(), None)).collect();
        let now = options.iter().position(|o| &o.value == value).unwrap_or(usize::MAX);
        if let (Some(clicked), _) = segmented(ui, (key, place), &names, now) {
            out.push(Command::Set { key: key.to_string(), value: options[clicked].value.clone() });
        }
    });
}

/// How much room `segmented` takes for these options; a test compares the two.
fn segmented_size(ui: &egui::Ui, options: &[ChoiceOption]) -> (f32, f32) {
    let font = TextStyle::Button.resolve(ui.style());
    let height = font.size + 16.0;
    let name = |o: &ChoiceOption| ui.painter().layout_no_wrap(o.label.clone(), font.clone(), Color32::WHITE).size().x + 24.0;
    (options.iter().map(name).sum::<f32>() + 4.0, height)
}

fn rank(look: ButtonLook) -> Rank {
    match look {
        ButtonLook::Plain | ButtonLook::Unknown => Rank::Plain,
        ButtonLook::Primary => Rank::Primary,
        ButtonLook::Danger => Rank::Danger,
        ButtonLook::Link => Rank::Link,
    }
}

/// How a status of a running program looks.
pub(crate) fn health_mark(state: Health) -> (Shape, Tone) {
    match state {
        Health::Ok => (Shape::Dot, Tone::Good),
        Health::Warn => (Shape::Diamond, Tone::Warn),
        Health::Bad => (Shape::Triangle, Tone::Bad),
        Health::Unknown => (Shape::Dot, Tone::Muted),
    }
}

/// Does `label` fit on one line with a control `control` wide next to it?
fn fits_beside(ui: &egui::Ui, label: &str, control: f32) -> bool {
    let font = TextStyle::Body.resolve(ui.style());
    let text = ui.painter().layout_no_wrap(label.to_string(), font, Color32::WHITE).size().x;
    text + ui.spacing().item_spacing.x + control <= ui.available_width()
}

fn find_slider(blocks: &[Block], key: &str) -> Option<f64> {
    blocks.iter().find_map(|b| match b {
        Block::Slider { key: k, value, .. } if k == key => Some(*value),
        Block::Section { blocks, .. } => find_slider(blocks, key),
        Block::List(list) => list.items.iter().find_map(|i| find_slider(&i.blocks, key)),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use egui::{Event, Key, Role};
    use serde_json::json;

    use super::super::widgets::testing::{Screen, click, key, shift_tab};
    use super::*;

    /// DESIGN.md 7, 13: the symbols our pages use must be there – in egui's fonts or, through eframe's
    /// `system_fonts`, in the Windows fonts.
    #[test]
    fn symbols_in_font() {
        let ctx = egui::Context::default();
        ctx.add_font_provider(std::sync::Arc::new(egui_system_font_provider::SystemFontProvider::new()));
        ctx.run_ui(Default::default(), |_| {}).textures_delta.clear();
        let font = egui::FontId::proportional(15.0);
        let missing: String = ctx.fonts_mut(|f| "●○⚠⚒⚙✓▸°·…".chars().filter(|&c| !f.has_glyph(&font, c)).collect());
        assert!(missing.is_empty(), "missing in egui's fonts: {missing}");
    }

    /// The renderer needs no window: a page is drawn into an egui context, and what the user did comes back as
    /// commands.
    #[test]
    fn a_page_is_drawn_without_a_window() {
        use crate::page::{Area, Look, Picture, Screen, Tile};
        let page = Page {
            blocks: vec![Block::Section {
                open: true,
                tab: String::new(),
                title: "S".into(),
                blocks: vec![
                    Block::Switch { label: "On".into(), key: "on".into(), value: false },
                    Block::Entry { label: "Name".into(), key: "name".into(), value: "x".into(), secret: true },
                    Block::Unknown,
                    Block::Text { text: "t".into() },
                ],
            }],
            ..Page::default()
        };
        let mut page = page;
        let half = Picture { frame: [5120, 1440], rect: [0, 0, 2560, 1440] };
        let option = |v: &str| ChoiceOption { value: v.into(), label: v.into(), state: None, picture: Some(half), text: "2560×1440".into() };
        let area = |look| Area { rect: [0, 0, 2560, 1440], label: "Left".into(), text: "held".into(), look, item: String::new() };
        page.blocks.extend([
            Block::Tiles { tiles: vec![Tile { caption: "A".into(), value: "1".into(), ..Tile::default() }; 5] },
            Block::Screen(Screen { size: [5120, 1440], taskbar: 60, areas: vec![area(Look::Plain), area(Look::Active), area(Look::Chosen)], ..Screen::default() }),
            Block::Choice { label: "Zone".into(), key: "zone".into(), value: "a".into(), options: vec![option("a"), option("b")] },
        ]);
        let ctx = egui::Context::default();
        crate::ui::theme(&ctx, "light", 1.25);
        let mut view = PageView::default();
        let mut commands = vec![];
        ctx.run_ui(Default::default(), |ui| commands = view.show(ui, &page)).textures_delta.clear();
        assert!(commands.is_empty(), "nothing was clicked");
    }

    // ---------- tabs ----------

    fn page(blocks: Value) -> Page {
        let page: Page = serde_json::from_value(json!({ "blocks": blocks })).unwrap();
        assert!(!page.blocks.contains(&Block::Unknown), "the test's page is wrong");
        page
    }

    fn text(text: &str) -> Value {
        json!({ "type": "text", "text": text })
    }

    fn section(title: &str, tab: &str, open: bool, blocks: Value) -> Value {
        json!({ "type": "section", "title": title, "tab": tab, "open": open, "blocks": blocks })
    }

    /// The tab ids of a page and the one it shows.
    fn shows(page: &Page, chosen: Option<&str>) -> (Vec<String>, String) {
        let tabs = tabs(&page.blocks);
        (tabs.iter().map(|t| t.id.to_string()).collect(), tabs[shown_tab(&tabs, chosen)].id.to_string())
    }

    #[test]
    fn sections_with_the_same_id_share_a_tab() {
        let p = page(json!([text("above"), section("Set up", "setup", true, json!([])), section("Plain", "", true, json!([])), section("Fans", "fans", false, json!([])), section("More", "setup", true, json!([]))]));
        let tabs = tabs(&p.blocks);
        assert_eq!(tabs, [Tab { id: "setup", title: "Set up", open: true, sections: vec![1, 4] }, Tab { id: "fans", title: "Fans", open: false, sections: vec![3] }]);
    }

    #[test]
    fn the_page_starts_with_the_first_open_tab() {
        let p = |setup: bool, fans: bool| page(json!([section("Set up", "setup", setup, json!([])), section("Fans", "fans", fans, json!([])), section("Info", "info", false, json!([]))]));
        assert_eq!(shows(&p(true, true), None).1, "setup");
        assert_eq!(shows(&p(false, true), None).1, "fans", "a finished set-up is folded");
        assert_eq!(shows(&p(false, false), None).1, "setup", "none is open: the first");
        // Only the first section of a tab counts.
        let p2 = page(json!([section("A", "a", false, json!([])), section("A2", "a", true, json!([])), section("B", "b", true, json!([]))]));
        assert_eq!(shows(&p2, None).1, "b");
        assert_eq!(shows(&p(true, true), Some("info")).1, "info", "the user's choice counts");
        assert_eq!(shows(&p(false, true), Some("gone")).1, "fans", "the chosen tab is gone: as at the start");
    }

    #[test]
    fn a_nested_tab_is_an_ordinary_section() {
        let p = page(json!([section("Outside", "", true, json!([section("A", "a", true, json!([])), section("B", "b", true, json!([]))]))]));
        assert!(tabs(&p.blocks).is_empty());
        let p = page(json!([section("A", "a", true, json!([section("B", "b", true, json!([]))]))]));
        assert_eq!(tabs(&p.blocks).len(), 1);
    }

    /// Draws the page as a window does, under a program's id.
    fn draw(screen: &mut Screen, view: &mut PageView, page: &Page, events: Vec<Event>) -> Vec<Command> {
        let mut commands = vec![];
        screen.draw(events, |ui| commands.extend(ui.push_id("demo", |ui| view.show(ui, page)).inner));
        commands
    }

    /// A click on the widget with this name, and what it caused.
    fn click_on(screen: &mut Screen, view: &mut PageView, page: &Page, name: &str) -> Vec<Command> {
        let at = screen.place(name).center();
        click(at).into_iter().flat_map(|events| draw(screen, view, page, events)).collect()
    }

    fn set(key: &str, value: &str) -> Command {
        Command::Set { key: key.into(), value: value.into() }
    }

    fn is_spoken(screen: &Screen, name: &str) -> bool {
        screen.spoken().iter().any(|s| s == name)
    }

    #[test]
    fn tabs_are_drawn_with_the_rest_above_them() {
        let p = page(json!([
            section("Fans", "fans", true, json!([text("in fans")])),
            text("above"),
            section("Power", "power", true, json!([text("in power")])),
            section("More fans", "fans", true, json!([text("in more fans")])),
        ]));
        let (mut screen, mut view) = (Screen::default(), PageView::default());
        draw(&mut screen, &mut view, &p, vec![]);
        assert_eq!(screen.named("Fans").role(), Role::Tab);
        assert_eq!(screen.spoken().iter().filter(|s| *s == "Fans").count(), 1, "the heading is not drawn again");
        assert_eq!(screen.named("More fans").role(), Role::DisclosureTriangle, "further sections keep theirs");
        assert!(screen.place("above").max.y < screen.place("Fans").min.y);
        assert!(is_spoken(&screen, "in fans") && is_spoken(&screen, "in more fans") && !is_spoken(&screen, "in power"));

        click_on(&mut screen, &mut view, &p, "Power");
        assert!(is_spoken(&screen, "in power") && !is_spoken(&screen, "in fans"));
        // Another program's page in between: the choice is still there.
        assert_eq!(view.leave(), []);
        draw(&mut screen, &mut view, &p, vec![]);
        assert!(is_spoken(&screen, "in power"));

        // The chosen tab goes: the start rule again. It comes back: the page stays where it is.
        let two = page(json!([section("Fans", "fans", false, json!([text("in fans")])), section("Info", "info", true, json!([text("in info")]))]));
        draw(&mut screen, &mut view, &two, vec![]);
        assert!(is_spoken(&screen, "in info"));
        let three = page(json!([section("Power", "power", true, json!([text("in power")])), section("Info", "info", true, json!([text("in info")]))]));
        draw(&mut screen, &mut view, &three, vec![]);
        assert!(is_spoken(&screen, "in info"));
    }

    /// The set-up is finished while the user looks at it: the page does not jump away.
    #[test]
    fn the_page_never_switches_by_itself() {
        let p = |setup: bool| page(json!([section("Set up", "setup", setup, json!([text("in setup")])), section("Fans", "fans", true, json!([text("in fans")]))]));
        let (mut screen, mut view) = (Screen::default(), PageView::default());
        draw(&mut screen, &mut view, &p(true), vec![]);
        draw(&mut screen, &mut view, &p(false), vec![]);
        assert!(is_spoken(&screen, "in setup"));
        // Opened when it was finished already, it starts with the content.
        let mut fresh = Screen::default();
        draw(&mut fresh, &mut view, &p(false), vec![]);
        assert!(is_spoken(&fresh, "in fans"));
    }

    #[test]
    fn one_id_makes_no_tabs() {
        let p = page(json!([section("Fans", "fans", true, json!([text("in fans")])), section("More", "fans", true, json!([]))]));
        let (mut screen, mut view) = (Screen::default(), PageView::default());
        draw(&mut screen, &mut view, &p, vec![]);
        assert_eq!(screen.named("Fans").role(), Role::DisclosureTriangle);
        assert!(is_spoken(&screen, "in fans"));
    }

    // ---------- typed text ----------

    fn entry(key: &str, value: &str) -> Value {
        json!({ "type": "entry", "label": "Name", "key": key, "value": value })
    }

    /// Clicks into the text field and types.
    fn type_into(screen: &mut Screen, view: &mut PageView, page: &Page, typed: &str) {
        let field = screen.place_of(Role::TextInput).center();
        for events in click(field) {
            assert_eq!(draw(screen, view, page, events), []);
        }
        draw(screen, view, page, key(Key::End));
        assert_eq!(draw(screen, view, page, vec![Event::Text(typed.into())]), [], "not at every key");
    }

    #[test]
    fn typed_text_is_sent_when_the_tab_changes() {
        let p = page(json!([section("A", "a", true, json!([entry("name", "Anna")])), section("B", "b", true, json!([text("in b")]))]));
        let (mut screen, mut view) = (Screen::default(), PageView::default());
        draw(&mut screen, &mut view, &p, vec![]);
        type_into(&mut screen, &mut view, &p, "x");
        assert_eq!(click_on(&mut screen, &mut view, &p, "B"), [set("name", "Annax")]);
        assert!(is_spoken(&screen, "in b"));

        // Without a click that takes the focus away: a screen reader presses the tab.
        click_on(&mut screen, &mut view, &p, "A");
        draw(&mut screen, &mut view, &p, vec![]);
        type_into(&mut screen, &mut view, &p, "y");
        screen.ctx.data_mut(|d| d.clear());
        let b_first = page(json!([section("B", "b", true, json!([text("in b")])), section("A", "a", true, json!([entry("name", "Anna")]))]));
        let sent = draw(&mut screen, &mut view, &b_first, vec![]);
        assert_eq!(sent.len(), 1, "{sent:?}");
        assert!(is_spoken(&screen, "in b"));
        assert_eq!(draw(&mut screen, &mut view, &b_first, vec![]), [], "once");
        assert_eq!(view.leave(), [], "and not again at the end");
    }

    #[test]
    fn typed_text_is_sent_when_the_field_disappears() {
        let with = page(json!([entry("name", "Anna")]));
        let (mut screen, mut view) = (Screen::default(), PageView::default());
        draw(&mut screen, &mut view, &with, vec![]);
        type_into(&mut screen, &mut view, &with, "x");
        assert_eq!(draw(&mut screen, &mut view, &page(json!([])), vec![]), [set("name", "Annax")]);

        // Only the focus was in it: there is nothing to send.
        let mut view = PageView::default();
        draw(&mut screen, &mut view, &with, vec![]);
        type_into(&mut screen, &mut view, &with, "");
        assert_eq!(draw(&mut screen, &mut view, &page(json!([])), vec![]), []);
    }

    #[test]
    fn leaving_the_page_gives_the_typed_text_once() {
        let p = page(json!([entry("name", "Anna")]));
        let (mut screen, mut view) = (Screen::default(), PageView::default());
        draw(&mut screen, &mut view, &p, vec![]);
        assert_eq!(view.leave(), []);
        type_into(&mut screen, &mut view, &p, "x");
        assert_eq!(view.leave(), [set("name", "Annax")]);
        assert_eq!(view.leave(), []);
    }

    /// Straight from one field into the other: with the mouse and with Tab and Shift+Tab, down and up the page.
    #[test]
    fn typed_text_is_sent_when_the_next_field_gets_the_focus() {
        let named = |label: &str, key: &str| json!({ "type": "entry", "label": label, "key": key, "value": "old" });
        let p = page(json!([named("A", "a"), named("B", "b")]));
        for (from, to, by_key) in [("a", 1, None), ("b", 0, None), ("a", 1, Some(key(Key::Tab))), ("b", 0, Some(shift_tab()))] {
            let (mut screen, mut view) = (Screen::default(), PageView::default());
            draw(&mut screen, &mut view, &p, vec![]);
            let fields: Vec<egui::Pos2> = screen.places_of(Role::TextInput).iter().map(|r| r.center()).collect();
            for events in click(fields[1 - to]) {
                assert_eq!(draw(&mut screen, &mut view, &p, events), []);
            }
            draw(&mut screen, &mut view, &p, key(Key::End));
            assert_eq!(draw(&mut screen, &mut view, &p, vec![Event::Text("x".into())]), []);

            let steps = by_key.clone().map_or_else(|| click(fields[to]).to_vec(), |k| vec![k, vec![], vec![]]);
            let sent: Vec<Command> = steps.into_iter().flat_map(|events| draw(&mut screen, &mut view, &p, events)).collect();
            assert_eq!(sent, [set(from, "oldx")], "from {from}, {by_key:?}");
            // The program's page still has the old value, but it does not flash up.
            assert!(screen.texts().iter().any(|(t, _)| t == "oldx"), "from {from}, {by_key:?}");
            // The focus is in the other field: what is typed there is another text.
            draw(&mut screen, &mut view, &p, key(Key::End));
            draw(&mut screen, &mut view, &p, vec![Event::Text("y".into())]);
            assert_eq!(view.leave(), [set(if from == "a" { "b" } else { "a" }, "oldy")]);
        }
    }

    /// A pushed page with another block above the field: the focus and the text stay, and Enter sends it.
    #[test]
    fn a_new_block_above_does_not_disturb_typing() {
        let p = page(json!([entry("name", "Anna")]));
        let more = page(json!([{ "type": "status", "text": "news", "state": "ok" }, entry("name", "Anna")]));
        let (mut screen, mut view) = (Screen::default(), PageView::default());
        draw(&mut screen, &mut view, &p, vec![]);
        type_into(&mut screen, &mut view, &p, "x");
        assert_eq!(draw(&mut screen, &mut view, &more, vec![]), []);
        assert_eq!(draw(&mut screen, &mut view, &more, vec![Event::Text("y".into())]), []);
        assert_eq!(draw(&mut screen, &mut view, &more, key(Key::Enter)), [set("name", "Annaxy")]);
        assert_eq!(draw(&mut screen, &mut view, &more, vec![]), []);
    }

    /// The field has the focus, nothing was typed, and the program changes the value: leaving the field must not
    /// send the old one back.
    #[test]
    fn a_field_with_the_focus_follows_the_page() {
        let (old, new) = (page(json!([entry("name", "Anna")])), page(json!([entry("name", "Berta")])));
        let (mut screen, mut view) = (Screen::default(), PageView::default());
        draw(&mut screen, &mut view, &old, vec![]);
        type_into(&mut screen, &mut view, &old, "");
        draw(&mut screen, &mut view, &new, vec![]);
        assert!(screen.texts().iter().any(|(t, _)| t == "Berta"));
        assert_eq!(draw(&mut screen, &mut view, &new, key(Key::Enter)), []);
    }

    // ---------- buttons ----------

    #[test]
    fn a_button_with_a_question_acts_only_after_yes() {
        let p = page(json!([{ "type": "buttons", "buttons": [
            { "label": "Delete", "action": "delete", "look": "danger", "confirm": "Delete all values?" },
            { "label": "Reset", "action": "reset", "confirm": "Back to the start?" },
            { "label": "Log", "action": "log", "look": "link" },
            { "label": "Go", "action": "go", "look": "primary" },
            { "label": "New", "action": "new", "look": "sparkling" },
        ] }]));
        let (mut screen, mut view) = (Screen::default(), PageView::default());
        draw(&mut screen, &mut view, &p, vec![]);
        for (name, action) in [("Log", "log"), ("Go", "go"), ("New", "new")] {
            assert_eq!(click_on(&mut screen, &mut view, &p, name), [Command::Action { name: action.into(), confirmed: false }]);
        }
        assert_eq!(screen.named("Log").role(), Role::Link);

        for (name, action, danger) in [("Delete", "delete", true), ("Reset", "reset", false)] {
            // No: with Esc, and with Cancel, which has the focus.
            for no in [Key::Escape, Key::Enter] {
                assert_eq!(click_on(&mut screen, &mut view, &p, name), []);
                assert_eq!(view.asking.as_ref().map(|(q, _)| (q.title.as_str(), q.danger)), Some((name, danger)));
                assert_eq!(screen.focused_name(), t!("kit.cancel"));
                assert_eq!(draw(&mut screen, &mut view, &p, key(no)), []);
                assert!(view.asking.is_none());
                draw(&mut screen, &mut view, &p, vec![]);
            }
            // Yes: Tab to the button in the dialog, Enter.
            assert_eq!(click_on(&mut screen, &mut view, &p, name), []);
            let mut sent = draw(&mut screen, &mut view, &p, key(Key::Tab));
            sent.extend(draw(&mut screen, &mut view, &p, vec![]));
            assert_eq!((sent.as_slice(), screen.focused_name().as_str()), (&[][..], name));
            sent.extend(draw(&mut screen, &mut view, &p, key(Key::Enter)));
            sent.extend((0..3).flat_map(|_| draw(&mut screen, &mut view, &p, vec![])));
            assert_eq!(sent, [Command::Action { name: action.into(), confirmed: true }]);
        }
    }

    /// Opened by keyboard, the question gives the focus back to its button – after yes and after no.
    #[test]
    fn after_the_question_the_focus_is_on_its_button_again() {
        let p = page(json!([{ "type": "buttons", "buttons": [
            { "label": "Go", "action": "go" },
            { "label": "Delete", "action": "delete", "look": "danger", "confirm": "Delete all values?" },
            { "label": "Log", "action": "log" },
        ] }]));
        let (mut screen, mut view) = (Screen::default(), PageView::default());
        draw(&mut screen, &mut view, &p, vec![]);
        for k in [Key::Tab, Key::Tab] {
            draw(&mut screen, &mut view, &p, key(k));
            draw(&mut screen, &mut view, &p, vec![]);
        }
        for answer in [vec![Key::Enter], vec![Key::Escape], vec![Key::Tab, Key::Enter]] {
            assert_eq!(screen.focused_name(), "Delete");
            draw(&mut screen, &mut view, &p, key(Key::Enter));
            draw(&mut screen, &mut view, &p, vec![]);
            assert_eq!(screen.focused_name(), t!("kit.cancel"));
            for k in answer {
                draw(&mut screen, &mut view, &p, key(k));
                draw(&mut screen, &mut view, &p, vec![]);
            }
            assert!(view.asking.is_none());
        }
        draw(&mut screen, &mut view, &p, vec![]);
        draw(&mut screen, &mut view, &p, key(Key::Tab));
        draw(&mut screen, &mut view, &p, vec![]);
        assert_eq!(screen.focused_name(), "Log", "Tab goes on from there");
    }

    // ---------- controls ----------

    #[test]
    fn a_choice_is_one_frame_unless_marked_or_too_wide() {
        let choice = |names: &[&str], state: Option<&str>| {
            let options: Vec<Value> = names.iter().map(|n| json!({ "value": n, "label": n, "state": state })).collect();
            page(json!([{ "type": "choice", "label": "Size", "key": "size", "value": names[0], "options": options }]))
        };
        let role = |p: &Page| {
            let mut screen = Screen::default();
            draw(&mut screen, &mut PageView::default(), p, vec![]);
            screen.named("Small").role()
        };
        let p = choice(&["Small", "Large"], None);
        assert_eq!(role(&p), Role::RadioButton);
        assert_ne!(role(&choice(&["Small", "Large"], Some("warn"))), Role::RadioButton, "a mark needs the frame around one button");
        assert_ne!(role(&choice(&["Small", &"x".repeat(200)], None)), Role::RadioButton, "too wide for one line");

        let (mut screen, mut view) = (Screen::default(), PageView::default());
        draw(&mut screen, &mut view, &p, vec![]);
        assert!((screen.place("Size").center().y - screen.place("Small").center().y).abs() < 1.5, "the label stands in the middle");
        assert_eq!(click_on(&mut screen, &mut view, &p, "Large"), [set("size", "Large")]);
        assert_eq!(click_on(&mut screen, &mut view, &p, "Small"), [], "it is chosen already");
    }

    #[test]
    fn the_room_for_a_choice_is_what_it_takes() {
        let options: Vec<ChoiceOption> = ["One", "A longer one", "3"].map(|l| ChoiceOption { value: l.into(), label: l.into(), state: None, picture: None, text: String::new() }).into();
        Screen::default().draw(vec![], |ui| {
            let names: Vec<_> = options.iter().map(|o| (o.label.clone(), None)).collect();
            let size = ui.scope(|ui| segmented(ui, "s", &names, 0)).response.rect.size();
            let (width, height) = segmented_size(ui, &options);
            assert!((size - egui::vec2(width, height)).length() < 0.5, "{size:?} instead of {width} x {height}");
        });
    }

    #[test]
    fn controls_have_their_label_as_name() {
        for label in ["Rate".to_string(), "x".repeat(150)] {
            let p = page(json!([
                { "type": "slider", "label": label, "key": "rate", "value": 1.0, "min": 0.0, "max": 2.0, "step": 1.0, "unit": "s" },
                { "type": "entry", "label": label, "key": "name", "value": "" },
                { "type": "switch", "label": "On", "key": "on", "value": true },
            ]));
            let mut screen = Screen::default();
            draw(&mut screen, &mut PageView::default(), &p, vec![]);
            for role in [Role::Slider, Role::TextInput] {
                assert_eq!(screen.node(role).labelled_by().len(), 1, "{role:?}");
            }
            assert_eq!(screen.named("On").role(), Role::Switch);
        }
    }

    #[test]
    fn an_explanation_stands_close_under_its_control() {
        let p = page(json!([{ "type": "switch", "label": "On", "key": "on", "value": true }, text("explains"), text("a paragraph")]));
        let mut screen = Screen::default();
        draw(&mut screen, &mut PageView::default(), &p, vec![]);
        let [switch, explains, paragraph] = ["On", "explains", "a paragraph"].map(|n| screen.place(n));
        assert!(explains.min.y - switch.max.y < 2.0 && paragraph.min.y - explains.max.y > 6.0);
        assert!(explains.height() < paragraph.height(), "small");
    }

    // ---------- a page of a 1.0.x program ----------

    /// Every text painted on a very large screen, after these clicks – each on a text painted before.
    fn painted(page: &Page, clicks: &[&str]) -> Vec<String> {
        let ctx = egui::Context::default();
        crate::ui::theme(&ctx, "dark", 1.0);
        let mut view = PageView::default();
        let mut time = 0.0;
        let mut frame = |events: Vec<Event>| {
            time += 0.1;
            let screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 5000.0)));
            let mut out = ctx.run_ui(egui::RawInput { screen_rect, time: Some(time), events, ..Default::default() }, |ui| {
                view.show(ui, page);
            });
            out.textures_delta.clear();
            let mut texts: Vec<(String, egui::Rect)> = vec![];
            let mut todo: Vec<egui::Shape> = out.shapes.into_iter().map(|s| s.shape).collect();
            while let Some(shape) = todo.pop() {
                match shape {
                    egui::Shape::Vec(more) => todo.extend(more),
                    egui::Shape::Text(t) => texts.push((t.galley.text().to_string(), t.visual_bounding_rect())),
                    _ => {}
                }
            }
            texts
        };
        let mut texts = frame(vec![]);
        for name in clicks {
            let at = texts.iter().find(|(t, _)| t == name).unwrap_or_else(|| panic!("no {name:?} in {texts:?}")).1.center();
            for events in click(at) {
                frame(events);
            }
            texts = frame(vec![]);
        }
        texts.into_iter().map(|(t, _)| t).collect()
    }

    /// Every section unfolded.
    fn unfold(blocks: &mut [Block]) {
        for b in blocks {
            if let Block::Section { open, blocks, .. } = b {
                *open = true;
                unfold(blocks);
            }
        }
    }

    #[test]
    fn a_page_of_a_1_0_program_is_drawn_completely() {
        let golden = |json: &str| {
            let mut page: Page = serde_json::from_str(json).unwrap();
            assert!(tabs(&page.blocks).is_empty());
            unfold(&mut page.blocks);
            page
        };
        let every = golden(include_str!("../../tests/golden/page_every_block.json"));
        let texts = painted(&every, &["Rayman Legends", "Add…"]);
        let has = |want: &str| texts.iter().any(|t| t.to_lowercase().contains(&want.to_lowercase()));
        for want in [
            "First line", "54 °C", "max. 71 °C", "Open", "all well", "look here", "broken", "Left half", "Citrix", "On", "Folded", "Rate", "Inside", "Off", "Keys", "Values of other types", "half", "two", "yes", "none", "Name",
            "Anna", "Token", "Open log", "Delete", "Rayman Legends", "60 Hz", "Play", "2 days ago", "before", "Zone", "2560×1440", "Add C", "after", "last",
        ] {
            assert!(has(want), "{want:?} is missing in {texts:?}");
        }
        assert!(!has("s3cret"), "a secret is not shown");
        assert!(!has(&t!("kit.page.newer_toolbox")));

        let texts = painted(&golden(include_str!("../../tests/golden/page_only_1_0_0.json")), &[]);
        assert!(texts.len() > 5 && !texts.iter().any(|t| t.contains(&t!("kit.page.newer_toolbox"))));
    }
}
