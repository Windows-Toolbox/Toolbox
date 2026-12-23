//! The Overview: what needs attention, then every program with its main button (or the welcome while there is none), then
//! what the Toolbox had to say lately. At the first start the welcome's cards stand here too.

use std::collections::BTreeMap;
use std::path::PathBuf;

use egui::{Align, Id, Label, Layout, Rect, Role, Sense, StrokeKind, TextStyle, UiBuilder, pos2, vec2};
use kit::proto::Health;
use kit::ui::frame::{Host, Main, Run, describe};
use kit::ui::{Rank, Tone};

use super::*;
use crate::library::Missing;
use crate::recent::Message;
use crate::versions::updates_text;

/// How long a program has to warn without a break before the Overview speaks of it. The Hardware Monitor's state follows
/// the temperature: a short peak would make the whole page jump.
const LASTING: Duration = Duration::from_secs(5);

#[derive(Default)]
pub(super) struct State {
    /// "Add program…" found programs that are on the list already, from another folder.
    pub conflicts: Vec<Conflict>,
    /// Since when a running program has not been well, by id (`note`).
    pub unwell: BTreeMap<String, Instant>,
}

impl State {
    /// Notes who is not well. The window calls it also while another place is shown and while it is minimised: a break must
    /// not go unseen, and a warning that has lasted is there as soon as the Overview is opened. Something worse than a
    /// warning is no break in it.
    pub fn note(&mut self, library: &Library, now: Instant) {
        let unwell = |e: &Entry| e.run.running == Some(true) && matches!(e.run.state, Health::Warn | Health::Bad);
        self.unwell.retain(|id, _| library.programs.iter().any(|e| e.id() == id && unwell(e)));
        for entry in library.programs.iter().filter(|e| unwell(e)) {
            if !self.unwell.contains_key(entry.id()) {
                self.unwell.insert(entry.id().to_string(), now);
            }
        }
    }
}

/// What is wrong with a program.
#[derive(Clone, Debug, PartialEq)]
enum Trouble {
    /// It did not end when it was asked to. Its page has the button that ends it by force.
    Stuck,
    Crashed,
    GaveUp,
    /// The file that Start would run. A program that still runs can go on without it.
    Missing { file: PathBuf, running: bool },
    /// It is not well; what it says about it itself, "" if nothing.
    Bad(String),
    Warning(String),
}

impl Trouble {
    /// The lower number is the more urgent one.
    fn rank(&self) -> u8 {
        match self {
            Trouble::Stuck => 0,
            Trouble::Crashed => 1,
            Trouble::GaveUp => 2,
            Trouble::Missing { .. } => 3,
            Trouble::Bad(_) => 4,
            Trouble::Warning(_) => 5,
        }
    }

    fn tone(&self) -> Tone {
        match self {
            Trouble::Missing { running: true, .. } | Trouble::Warning(_) => Tone::Warn,
            _ => Tone::Bad,
        }
    }

    fn text(&self, name: &str) -> String {
        match self {
            Trouble::Stuck => t!("toast.did_not_stop", name = name),
            Trouble::Crashed => t!("home.crashed", name = name),
            Trouble::GaveUp => t!("toast.crash.gave_up", name = name),
            Trouble::Missing { file, .. } => format!("{name}: {}", t!("kit.frame.missing", file = file.display())),
            Trouble::Bad(says) if says.is_empty() => t!("home.problem", name = name),
            Trouble::Warning(says) if says.is_empty() => t!("home.warning", name = name),
            Trouble::Bad(says) | Trouble::Warning(says) => format!("{name}: {says}"),
        }
    }
}

/// One line under "Needs attention".
#[derive(Debug, PartialEq)]
enum Attention<'a> {
    Conflict(&'a Conflict),
    /// A folder on the list that shows no program.
    Folder(&'a Missing),
    Program(&'a Entry, Trouble),
}

impl Attention<'_> {
    /// What the line says.
    fn text(&self, language: &str) -> String {
        match self {
            Attention::Conflict(c) => t!("gear.conflict", name = c.name.get(language), listed = c.listed.display(), new = c.new.display()),
            Attention::Folder(lost) => developer::problem(lost),
            Attention::Program(entry, trouble) => trouble.text(entry.manifest.name.get(language)),
        }
    }
}

/// What the Toolbox had to say lately, without what stands under "Needs attention" right now (`lines`): a crash, a
/// program that did not stop – both places say it in the same words. Such a row is there once the line above is gone.
fn recent<'a>(library: &'a Library, lines: &[String]) -> Vec<&'a Message> {
    library.recent.iter().filter(|m| !lines.contains(&m.text)).collect()
}

/// What needs attention, in the order it is shown – and after how long a warning that is still too young will have lasted
/// (`None`: there is none). A program is there once, with what is most urgent. That Windows does not start it is no
/// reason: the user may have wanted that.
fn attention<'a>(state: &'a State, library: &'a Library, now: Instant) -> (Vec<Attention<'a>>, Option<Duration>) {
    let mut wait: Option<Duration> = None;
    let mut troubled = vec![];
    for entry in &library.programs {
        // Whether the agent can open its window makes no difference here.
        let known = facts::Known::of(entry, library, false);
        let facts = known.facts();
        let says = || describe(&facts, Host::Toolbox).status.text;
        let trouble = match (facts.run, facts.missing) {
            // Whatever it says about its workers: a process that hangs may only be serving its page, and is shown as "Not
            // running". The same condition as on its page, which has the button.
            _ if library.stuck.contains(entry.id()) => Trouble::Stuck,
            (Run::Crashed, _) => Trouble::Crashed,
            (Run::GaveUp, _) => Trouble::GaveUp,
            (run, Some(file)) => Trouble::Missing { file: file.into(), running: run == Run::Running },
            (Run::Running, _) if facts.health == Health::Bad => Trouble::Bad(says()),
            (Run::Running, _) if facts.health == Health::Warn => {
                let lasted = state.unwell.get(entry.id()).map_or(Duration::ZERO, |since| now.saturating_duration_since(*since));
                if lasted < LASTING {
                    let left = LASTING - lasted;
                    wait = Some(wait.map_or(left, |w| w.min(left)));
                    continue;
                }
                Trouble::Warning(says())
            }
            _ => continue,
        };
        troubled.push((entry, trouble));
    }
    // Stable: what is equally urgent stays in the order of the list.
    troubled.sort_by_key(|(_, trouble)| trouble.rank());
    let conflicts = state.conflicts.iter().map(Attention::Conflict);
    let folders = library.missing.iter().map(Attention::Folder);
    (conflicts.chain(folders).chain(troubled.into_iter().map(|(e, t)| Attention::Program(e, t))).collect(), wait)
}

/// Between two cards.
const GAP: f32 = 8.0;
/// Around the content of a card, between its lines, and its icon.
const PAD: egui::Vec2 = vec2(12.0, 10.0);
const LINES: f32 = 6.0;
const ICON: f32 = 22.0;

/// How many cards stand side by side: 1 to 3, none narrower than 240 points if there is more than one.
fn columns(width: f32) -> usize {
    const NARROWEST: f32 = 240.0;
    (((width + GAP) / (NARROWEST + GAP)) as usize).clamp(1, 3)
}

/// How high the three lines of a card are: icon and name, status, buttons. The same for every card, whatever is in it: each
/// is one line, and what does not fit is cut. So the cards of a row are equally high, and none grows while a program
/// tells its temperatures.
fn card_lines(ui: &egui::Ui) -> [f32; 3] {
    let line = |style| ui.text_style_height(&style);
    let button = line(TextStyle::Button) + 2.0 * ui.spacing().button_padding.y;
    [line(TextStyle::Body).max(ICON), line(TextStyle::Body), button.max(ui.spacing().interact_size.y)].map(f32::ceil)
}

fn card_height(ui: &egui::Ui) -> f32 {
    card_lines(ui).iter().sum::<f32>() + 2.0 * LINES + 2.0 * PAD.y
}

/// Shows `text` in full while the mouse is over `response`, if `room` was too narrow for it.
fn full_if_cut(ui: &egui::Ui, response: egui::Response, style: TextStyle, text: &str, room: f32) -> egui::Response {
    let font = style.resolve(ui.style());
    let width = ui.painter().layout_no_wrap(text.to_string(), font, egui::Color32::PLACEHOLDER).size().x;
    if width > room + 0.5 { response.on_hover_text(text) } else { response }
}

/// "Page ›"; `true`: it was clicked.
fn page_link(ui: &mut egui::Ui, name: &str) -> bool {
    let link = ui::button(ui, &t!("home.page"), Rank::Link);
    named(ui, &link, Role::Link, &format!("{name}: {}", t!("home.page")));
    link.clicked()
}

impl App {
    pub(super) fn overview(&mut self, ui: &mut egui::Ui, library: &Library) {
        ui::heading(ui, t!("place.overview"));
        if !library.programs.is_empty() {
            let running = library.programs.iter().filter(|e| e.run.running == Some(true)).count();
            muted_label(ui, t!("bar.running", running = running, all = library.programs.len()));
        }
        ui.add_space(6.0);
        let lines = self.attention(ui, library);
        self.versions(ui, library);
        // The parts below have ids of their own: the focus stays where it is when something comes or goes above it.
        let page = ui.scope_id();
        if library.programs.is_empty() {
            ui.scope_builder(UiBuilder::new().scope_id(page.with("welcome")), |ui| self.welcome(ui, library));
        }
        let language = i18n::language();
        for group in groups::programs(&library.programs) {
            ui.add_space(8.0);
            let heading = ui::caption(ui, &group.heading(&language));
            ui.label(heading);
            self.cards(ui, &group.items, library);
        }
        if library.welcome {
            ui.scope_builder(UiBuilder::new().scope_id(page.with("first")), |ui| self.first_start(ui, library));
        }
        ui.scope_builder(UiBuilder::new().scope_id(page.with("recent")), |ui| self.recent(ui, &recent(library, &lines)));
    }

    /// What needs attention, the most urgent first; nothing at all if nothing does. Returns what the lines say.
    fn attention(&mut self, ui: &mut egui::Ui, library: &Library) -> Vec<String> {
        let (items, wait) = attention(&self.home, library, Instant::now());
        if let Some(wait) = wait {
            // Nothing else may happen until then, and the warning has to come up all the same.
            ui.ctx().request_repaint_after(wait);
        }
        if items.is_empty() {
            return vec![];
        }
        let heading = ui::caption(ui, &t!("home.attention"));
        ui.label(heading);

        let language = i18n::language();
        let lines: Vec<String> = items.iter().map(|item| item.text(&language)).collect();
        let (mut answered, mut place) = (None, None);
        let page = ui.scope_id();
        for (i, (item, text)) in items.iter().zip(&lines).enumerate() {
            // An id of its own for each: a click and the focus stay with it when something comes or goes above it.
            let id = match item {
                Attention::Conflict(conflict) => page.with(("conflict", &conflict.new)),
                Attention::Folder(lost) => page.with(("folder", &lost.stored)),
                Attention::Program(entry, _) => page.with(("trouble", entry.id())),
            };
            ui.scope_builder(UiBuilder::new().scope_id(id), |ui| match item {
                Attention::Conflict(conflict) => {
                    // There may be several of them, even about the same program: a screen reader hears which one is meant.
                    let which = format!("{} ({})", conflict.name.get(&language), conflict.new.display());
                    ui::notice(ui, Tone::Warn, text, |ui| {
                        for (label, replace) in [(t!("gear.conflict.keep"), false), (t!("gear.conflict.replace"), true)] {
                            let button = ui.button(&label);
                            named(ui, &button, Role::Button, &format!("{which}: {label}"));
                            if button.clicked() {
                                // The conflicts stand first, so `i` is also their number.
                                answered = Some((i, replace));
                            }
                        }
                    });
                }
                // Not on the list as a program, so nothing is lost: at once.
                Attention::Folder(lost) => ui::notice(ui, Tone::Warn, text, |ui| {
                    if developer::remove_lost(ui, lost).clicked() {
                        self.ask(Ask::Remove { stored: lost.stored.clone() });
                    }
                }),
                Attention::Program(entry, trouble) => {
                    let name = entry.manifest.name.get(&language);
                    ui::notice(ui, trouble.tone(), text, |ui| {
                        if page_link(ui, name) {
                            place = Some(Place::Program(entry.id().to_string()));
                        }
                    });
                }
            });
        }
        ui.add_space(6.0);
        if let Some((i, replace)) = answered {
            let conflict = self.home.conflicts.remove(i);
            if replace {
                self.ask(Ask::Replace { folder: conflict.new });
            }
        }
        if let Some(place) = place {
            self.place = place;
        }
        lines
    }

    /// What can be updated, in one line for all, and what is new in the Toolbox after its own update. A program's news
    /// stands on its page.
    fn versions(&mut self, ui: &mut egui::Ui, library: &Library) {
        let page = ui.scope_id();
        let language = i18n::language();
        if !library.newer.is_empty() {
            let named = |(id, v): (&String, &crate::versions::Version)| {
                let name = library.programs.iter().find(|e| e.id() == id).map_or(TITLE, |e| e.manifest.name.get(&language));
                format!("{name} {}", v.version)
            };
            let names: Vec<String> = library.newer.iter().map(named).collect();
            let text = t!("updates.which", text = updates_text(names.len()), names = names.join(", "));
            ui.scope_builder(UiBuilder::new().scope_id(page.with("newer")), |ui| {
                ui::notice(ui, Tone::Accent, &text, |ui| {
                    let (label, ask) = match library.newer.keys().next() {
                        Some(id) if names.len() == 1 => (t!("kit.frame.update"), Ask::Update { id: id.clone() }),
                        _ => (t!("update.all"), Ask::UpdateAll),
                    };
                    let button = ui.add_enabled(library.updating.is_empty(), egui::Button::new(label));
                    if button.on_disabled_hover_text(t!("get.wait")).clicked() {
                        self.ask(ask);
                    }
                });
            });
        }
        if let Some(news) = library.news.get(library::OWN_ID) {
            ui.scope_builder(UiBuilder::new().scope_id(page.with("news")), |ui| {
                let text = t!("kit.frame.news", version = news.version);
                ui::notice_with(ui, Tone::Good, &text, |ui| drop(ui::hint(ui, news.notes.as_str())), |ui| {
                    if ui.button(t!("kit.frame.news.seen")).clicked() {
                        self.ask(Ask::NewsSeen { id: library::OWN_ID.into() });
                    }
                });
            });
        }
    }

    /// The programs of one group, side by side as far as there is room.
    fn cards(&mut self, ui: &mut egui::Ui, programs: &[&Entry], library: &Library) {
        let width = ui.available_width();
        let columns = columns(width);
        let size = vec2((width - GAP * (columns - 1) as f32) / columns as f32, card_height(ui));
        let page = ui.scope_id();
        for (i, row) in programs.chunks(columns).enumerate() {
            if i > 0 {
                ui.add_space(GAP - ui.spacing().item_spacing.y);
            }
            let (place, _) = ui.allocate_exact_size(vec2(width, size.y), Sense::hover());
            for (i, entry) in row.iter().enumerate() {
                let at = pos2(place.min.x + i as f32 * (size.x + GAP), place.min.y);
                self.card(ui, page.with(("card", entry.id())), Rect::from_min_size(at, size), entry, library);
            }
        }
    }

    /// One program: icon, name, status, its main button and the way to its page.
    fn card(&mut self, ui: &mut egui::Ui, id: Id, card: Rect, entry: &Entry, library: &Library) {
        let known = self.known(entry, library);
        let facts = known.facts();
        let frame = describe(&facts, Host::Toolbox);
        let edge = ui.visuals().widgets.noninteractive.bg_stroke;
        ui.painter().rect(card, 8.0, ui::card_fill(ui), edge, StrokeKind::Inside);

        let inside = card.shrink2(PAD);
        let [head, status, buttons] = card_lines(ui);
        let line = |y: f32, height: f32| Rect::from_min_size(pos2(inside.min.x, y), vec2(inside.width(), height));
        // Ids of their own again: the focus stays on "Page ›" when the button beside it goes.
        let mut part = |name: &str, place: Rect| {
            let mut ui = ui.new_child(UiBuilder::new().scope_id(id.with(name)).max_rect(place).layout(Layout::left_to_right(Align::Center)));
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
            ui
        };

        let top = line(inside.min.y, head);
        let mut ui = part("head", top);
        ui::program_icon_tile(&mut ui, facts.id, facts.name, facts.exe, facts.stamp, ICON);
        let badge = side::badge(library, entry.id());
        // The dot has its room at the right edge.
        let name = vec2(ui.available_width() - if badge.is_some() { 18.0 } else { 0.0 }, head);
        ui.allocate_ui_with_layout(name, Layout::left_to_right(Align::Center), |ui| ui.add(Label::new(RichText::new(facts.name).strong()).truncate()));
        if let Some(text) = badge {
            let square = Rect::from_center_size(pos2(top.max.x - 4.0, top.center().y), vec2(16.0, 16.0));
            ui.painter().circle_filled(square.center(), 4.0, ui::accent(&ui));
            let dot = ui.interact(square, id.with("badge"), Sense::hover());
            dot.widget_info(|| egui::WidgetInfo::labeled(Role::Label, true, &text));
            dot.on_hover_text(text);
        }

        let middle = line(top.max.y + LINES, status);
        let mut ui = part("status", middle);
        let text = frame.status.line();
        let shown = ui::status_line(&mut ui, frame.status.shape, frame.status.tone, &text);
        // The shape and the space after it.
        let mark = (TextStyle::Body.resolve(ui.style()).size * 0.7).round() + 5.0;
        full_if_cut(&ui, shown, TextStyle::Body, &text, middle.width() - mark);

        // "Page ›" always has its room; the button gets the rest.
        let bottom = line(middle.max.y + LINES, buttons);
        let space = ui.spacing().item_spacing.x;
        let link = ui.painter().layout_no_wrap(t!("home.page"), TextStyle::Button.resolve(ui.style()), egui::Color32::PLACEHOLDER).size().x.ceil();
        let room = Rect::from_min_max(bottom.min, pos2((bottom.max.x - link - space).max(bottom.min.x), bottom.max.y));
        let mut ui = part("main", room);
        match &frame.main {
            Main::None => {}
            Main::Step(step) => {
                ui.spinner();
                let color = ui::muted(&ui);
                ui.add(Label::new(RichText::new(step).color(color)).truncate());
            }
            Main::Button { label, event, link } => {
                let button = ui::button(&mut ui, label, Rank::Plain);
                named(&ui, &button, Role::Button, &format!("{}: {label}", facts.name));
                if let Some(link) = link {
                    ui::link_target(&button, link);
                }
                let padding = 2.0 * ui.spacing().button_padding.x;
                if full_if_cut(&ui, button, TextStyle::Button, label, room.width() - padding).clicked() {
                    self.act(entry, *event);
                }
            }
        }
        let used = ui.min_rect().width();
        let left = if used > 0.0 { room.min.x + used + space } else { room.min.x };
        let mut ui = part("page", Rect::from_min_max(pos2(left, bottom.min.y), bottom.max));
        if page_link(&mut ui, facts.name) {
            self.place = Place::Program(entry.id().to_string());
        }
    }

    /// Nothing on the list yet. At the very first start it says what the Toolbox is, and where to begin.
    fn welcome(&mut self, ui: &mut egui::Ui, library: &Library) {
        let ctx = ui.ctx().clone();
        let (title, text, get) = match library.welcome {
            true => (t!("welcome.first.title"), t!("welcome.first.text"), Rank::Primary),
            false => (t!("welcome.title"), t!("welcome.text"), Rank::Plain),
        };
        ui.add_space(20.0);
        ui::heading(ui, title);
        ui.add_space(4.0);
        muted_label(ui, text);
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            if ui::button(ui, &t!("get.open"), get).on_hover_text(t!("get.open.hint")).clicked() {
                self.open_catalog();
            }
            self.add_button(ui, &ctx, library);
        });
    }

    /// What is good to know at the start, until "Got it" – also when there are programs already.
    fn first_start(&self, ui: &mut egui::Ui, library: &Library) {
        ui.add_space(12.0);
        advice(ui, &t!("welcome.clock.title"), &t!("welcome.clock.text"), |ui| {
            ui.add_space(LINES);
            open_button(ui, t!("gear.tray.open"), "ms-settings:taskbar");
        });
        advice(ui, &t!("welcome.close.title"), &t!("welcome.close.text"), |_| {});
        if library.awkward_place {
            advice(ui, &t!("welcome.place.title"), &t!("welcome.place.text", folder = library.folder.display()), |_| {});
        }
        if ui.button(t!("welcome.done")).clicked() {
            self.ask(Ask::Welcomed);
        }
    }

    /// What the Toolbox had to say lately, the newest first; nothing at all without a row.
    fn recent(&self, ui: &mut egui::Ui, rows: &[&Message]) {
        if rows.is_empty() {
            return;
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let heading = ui::caption(ui, &t!("home.recent"));
            ui.label(heading);
            let clear = ui.small_button(t!("home.recent.clear"));
            named(ui, &clear, Role::Button, &format!("{}: {}", t!("home.recent"), t!("home.recent.clear")));
            if clear.clicked() {
                self.ask(Ask::ClearRecent);
            }
        });
        for message in rows {
            message_row(ui, message);
        }
    }
}

/// One of the welcome's cards, as wide as the page and as high as its text; `add`: what can be done about it.
fn advice(ui: &mut egui::Ui, title: &str, text: &str, add: impl FnOnce(&mut egui::Ui)) {
    let edge = ui.visuals().widgets.noninteractive.bg_stroke;
    // The edge has a room of its own here; around a program's card it lies inside.
    let pad = PAD - egui::Vec2::splat(edge.width);
    let card = egui::Frame::new().fill(ui::card_fill(ui)).stroke(edge).corner_radius(8.0);
    card.inner_margin(egui::Margin::symmetric(pad.x as i8, pad.y as i8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(title).strong());
        muted_label(ui, text);
        add(ui);
    });
    ui.add_space(GAP - ui.spacing().item_spacing.y);
}

/// One line under "Recently": whether something went wrong, when, and all of the text – beside the time, or below it where
/// that leaves too little room.
fn message_row(ui: &mut egui::Ui, message: &Message) {
    const NARROWEST: f32 = 160.0;
    let text = |ui: &mut egui::Ui| ui.add(Label::new(&message.text).wrap());
    let beside = ui.horizontal_top(|ui| {
        let (shape, tone) = if message.error { (ui::Shape::Triangle, Tone::Bad) } else { (ui::Shape::Ring, Tone::Muted) };
        let mark = ui::status_line(ui, shape, tone, "");
        // A screen reader would stop at it and have nothing to read.
        ui.ctx().accesskit_node_builder(mark.id, |node| node.set_hidden());
        let color = ui::muted(ui);
        ui.add(Label::new(RichText::new(&message.at).color(color)).wrap());
        let beside = ui.available_width() >= NARROWEST;
        if beside {
            text(ui);
        }
        beside
    });
    if !beside.inner {
        text(ui);
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{entry, library};
    use super::*;
    use crate::library::{Files, Run as Runs};

    fn program(id: &str, run: Runs) -> Entry {
        entry("C:\\Nowhere\\P", &format!(r#"{{"id":"{id}","name":"{id}","exe":"P.exe","protocol":1,"background":true}}"#), run)
    }

    fn running(state: Health, text: &str) -> Runs {
        Runs { running: Some(true), state, text: text.into(), ..Default::default() }
    }

    fn without_file(mut entry: Entry) -> Entry {
        entry.files = Files { looked: true, start_missing: true, ..Default::default() };
        entry
    }

    fn lost(folder: &str) -> Missing {
        Missing { stored: folder.into(), folder: folder.into(), problem: Problem::NotFound }
    }

    fn conflict(new: &str) -> Conflict {
        Conflict { name: "Game".into(), listed: "C:\\Game".into(), new: new.into() }
    }

    /// The items in short: what they are and about what.
    fn short(items: &[Attention]) -> Vec<String> {
        let one = |item: &Attention| match item {
            Attention::Conflict(c) => format!("conflict {}", c.new.display()),
            Attention::Folder(m) => format!("folder {}", m.stored),
            Attention::Program(e, t) => format!("{} {t:?}", e.id()),
        };
        items.iter().map(one).collect()
    }

    /// Everything at once, on the list in the wrong order.
    #[test]
    fn the_most_urgent_first() {
        let crashed = Runs { running: Some(false), crashed: true, ..Default::default() };
        let gave_up = Runs { gave_up: true, ..crashed.clone() };
        // Switched off by Windows: not our business.
        let off = kit::autostart::Entry { state: Autostart::DisabledByWindows, target: Some("C:\\Nowhere\\P\\P.exe".into()) };
        let library = Library {
            missing: vec![lost("Gone"), lost("Away")],
            stuck: ["hung".to_string(), "deaf".to_string()].into(),
            ..library(vec![
                program("well", running(Health::Ok, "all fine")),
                program("warm", running(Health::Warn, "82 °C")),
                program("hot", running(Health::Bad, "99 °C")),
                without_file(program("lost", Runs::default())),
                program("odd", running(Health::Unknown, "")),
                program("again", gave_up.clone()),
                // Two reasons: only the more urgent one is said.
                without_file(program("fell", crashed)),
                Entry { autostart: Some(off), ..program("off", Runs::default()) },
                program("mute", running(Health::Bad, " Running ")),
                program("tired", gave_up),
                program("hung", running(Health::Ok, "")),
                // It hangs while it only serves its page, and its file is gone too.
                without_file(program("deaf", Runs { running: Some(false), ..Default::default() })),
            ])
        };
        let mut state = State { conflicts: vec![conflict("D:\\A"), conflict("D:\\B")], ..Default::default() };
        let start = Instant::now();
        state.note(&library, start);
        let (items, wait) = attention(&state, &library, start + LASTING);
        let expected = [
            "conflict D:\\A",
            "conflict D:\\B",
            "folder Gone",
            "folder Away",
            "hung Stuck",
            "deaf Stuck",
            "fell Crashed",
            "again GaveUp",
            "tired GaveUp",
            r#"lost Missing { file: "C:\\Nowhere\\P\\P.exe", running: false }"#,
            r#"hot Bad("99 °C")"#,
            // It only repeats that it runs: then we say it in our words.
            r#"mute Bad("")"#,
            r#"warm Warning("82 °C")"#,
        ];
        assert_eq!(short(&items), expected);
        assert_eq!(wait, None);
    }

    #[test]
    fn nothing_wrong_nothing_said() {
        let state = State::default();
        for library in [library(vec![]), library(vec![program("well", running(Health::Ok, "")), program("new", Runs::default())])] {
            assert_eq!(attention(&state, &library, Instant::now()), (vec![], None));
        }
    }

    /// Whatever else is known about it – and only as long as the agent says so.
    #[test]
    fn stuck_counts_in_every_state() {
        let stopped = Runs { running: Some(false), ..Default::default() };
        let states = [
            Runs::default(),
            stopped.clone(),
            running(Health::Ok, ""),
            running(Health::Warn, "82 °C"),
            running(Health::Bad, ""),
            Runs { crashed: true, ..stopped.clone() },
            Runs { crashed: true, gave_up: true, ..stopped },
        ];
        for run in states {
            let mut library = Library { stuck: ["p".to_string()].into(), ..library(vec![program("p", run.clone()), program("other", Runs::default())]) };
            let state = State::default();
            let (items, wait) = attention(&state, &library, Instant::now());
            assert_eq!((short(&items), wait), (vec!["p Stuck".into()], None), "{run:?}");
            let Attention::Program(_, trouble) = &items[0] else { unreachable!() };
            assert_eq!(trouble.tone(), Tone::Bad);
            library.stuck = ["gone".to_string()].into();
            assert!(!short(&attention(&state, &library, Instant::now()).0).contains(&"p Stuck".into()), "{run:?}");
        }
    }

    /// Only what stands there word for word is left out, and the rest keeps its order.
    #[test]
    fn a_row_that_stands_above_is_left_out() {
        let message = |text: &str| Message { text: text.into(), ..Default::default() };
        let library = Library { recent: ["Game crashed.", "a", "Game crashed", "b"].map(message).into(), ..library(vec![]) };
        let rows = |lines: &[&str]| {
            let lines: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
            recent(&library, &lines).iter().map(|m| m.text.clone()).collect::<Vec<_>>()
        };
        assert_eq!(rows(&[]), ["Game crashed.", "a", "Game crashed", "b"]);
        assert_eq!(rows(&["Game crashed.", "ab"]), ["a", "Game crashed", "b"]);
        assert_eq!(rows(&["b", "Game crashed", "a", "Game crashed."]), Vec::<String>::new());
    }

    #[test]
    fn a_program_that_runs_without_its_file_is_only_a_warning() {
        let library = library(vec![without_file(program("p", running(Health::Ok, "")))]);
        let state = State::default();
        let (items, _) = attention(&state, &library, Instant::now());
        let [Attention::Program(_, trouble)] = &items[..] else { panic!("{items:?}") };
        assert_eq!(trouble.tone(), Tone::Warn);
        assert_eq!(Trouble::Missing { file: "P.exe".into(), running: false }.tone(), Tone::Bad);
    }

    /// Lets time pass and looks at one program: what is said about it, and in how many milliseconds to look again.
    struct Clock {
        state: State,
        start: Instant,
    }

    impl Clock {
        fn new() -> Self {
            Self { state: State::default(), start: Instant::now() }
        }

        /// `at`: milliseconds since the start.
        fn at(&mut self, at: u64, run: Runs) -> (Vec<String>, Option<u64>) {
            let now = self.start + Duration::from_millis(at);
            let library = library(vec![program("p", run)]);
            self.state.note(&library, now);
            let (items, wait) = attention(&self.state, &library, now);
            (short(&items), wait.map(|w| w.as_millis() as u64))
        }
    }

    #[test]
    fn a_warning_counts_after_five_seconds() {
        let warn = |text| running(Health::Warn, text);
        let mut clock = Clock::new();
        assert_eq!(clock.at(0, warn("a")), (vec![], Some(5000)));
        assert_eq!(clock.at(4000, warn("b")), (vec![], Some(1000)), "other words are no break");
        assert_eq!(clock.at(4999, warn("b")), (vec![], Some(1)));
        assert_eq!(clock.at(5000, warn("c")), (vec![r#"p Warning("c")"#.into()], None));
        assert_eq!(clock.at(60_000, warn("d")), (vec![r#"p Warning("d")"#.into()], None));
    }

    #[test]
    fn a_break_starts_the_five_seconds_again() {
        let warn = || running(Health::Warn, "");
        let breaks = [running(Health::Ok, ""), running(Health::Unknown, ""), Runs { running: Some(false), ..warn() }, Runs { running: None, ..warn() }];
        for pause in breaks {
            let mut clock = Clock::new();
            clock.at(0, warn());
            assert_eq!(clock.at(4000, pause.clone()), (vec![], None), "{pause:?}");
            assert_eq!(clock.at(4100, warn()), (vec![], Some(5000)), "{pause:?}");
            assert_eq!(clock.at(9000, warn()), (vec![], Some(100)));
            assert_eq!(clock.at(9100, warn()).0.len(), 1);
            // And one that is on the page goes at once.
            assert_eq!(clock.at(9200, pause), (vec![], None));
        }
    }

    /// Bad is said at once. When it gets a little better the line stays as a warning, it does not go for five seconds.
    #[test]
    fn worse_is_no_break() {
        let mut clock = Clock::new();
        clock.at(0, running(Health::Warn, ""));
        assert_eq!(clock.at(2000, running(Health::Bad, "")), (vec![r#"p Bad("")"#.into()], None));
        assert_eq!(clock.at(6000, running(Health::Warn, "")), (vec![r#"p Warning("")"#.into()], None));
    }

    /// Of several warnings the next one to come up sets the time.
    #[test]
    fn it_waits_for_the_next_warning() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let (first, second) = (program("a", running(Health::Warn, "")), program("b", running(Health::Warn, "")));
        let mut state = State::default();
        state.note(&library(vec![first.clone()]), at(0));
        let both = library(vec![second, first]);
        state.note(&both, at(3000));
        assert_eq!(attention(&state, &both, at(3000)), (vec![], Some(Duration::from_secs(2))));
        let (items, wait) = attention(&state, &both, at(5000));
        assert_eq!((short(&items), wait), (vec![r#"a Warning("")"#.into()], Some(Duration::from_secs(3))));
        // What is no longer on the list is forgotten.
        state.note(&library(vec![]), at(6000));
        assert!(state.unwell.is_empty());
    }

    #[test]
    fn one_to_three_columns() {
        assert_eq!([0.0, 200.0, 487.0, 488.0, 735.0, 736.0, 5000.0].map(columns), [1, 1, 1, 2, 2, 3, 3]);
    }
}
