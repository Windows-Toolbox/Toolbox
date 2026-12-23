//! "Get programs": the signed list of known programs, and "Update all".

use egui::{Align, Layout, Role, TextStyle, vec2};

use super::*;
use crate::known;

/// The side of a program's icon, and the room between it, the text and what stands at the right.
const ICON: f32 = 32.0;
const GAP: f32 = 12.0;
/// The button stands beside the text only if this much is left for it.
const TEXT: f32 = 200.0;

#[derive(Default)]
pub(super) struct State {
    /// The list, or why it could not be loaded – `None` while it loads.
    pub list: Option<Result<Vec<Offer>, String>>,
}

impl App {
    /// "Get programs": opens the page and loads the list (again). Only a click does this.
    pub(super) fn open_catalog(&mut self) {
        self.place = Place::Get;
        self.get.list = None;
        self.ask(Ask::Catalog);
    }

    pub(super) fn get_page(&mut self, ui: &mut egui::Ui, library: &Library) {
        // One at a time, whether it is got or updated. The agent sees to that as well.
        let busy = !library.updating.is_empty();
        ui::heading(ui, t!("place.get"));
        // In the same line: the buttons below do not move when one of them is pressed.
        ui::hint(ui, if busy { t!("get.wait") } else { t!("get.open.hint") });
        ui.add_space(6.0);
        self.updates(ui, library, busy);
        self.offers(ui, library, busy);
    }

    /// "Update all", if something can be updated, and how far each update is – also one that was started elsewhere.
    fn updates(&mut self, ui: &mut egui::Ui, library: &Library, busy: bool) {
        let language = i18n::language();
        let updatable = library.programs.iter().any(|e| e.updatable() == Updatable::Yes);
        // What is being got is not on the list yet; how far that is stands at its offer.
        let mut steps: Vec<String> = library.updating.iter().filter_map(|(id, step)| updated(library, id, &language).map(|name| format!("{name}: {}", facts::step_text(step)))).collect();
        steps.sort();
        if !updatable && steps.is_empty() {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            if updatable {
                let button = ui.add_enabled(!busy, egui::Button::new(t!("update.all")));
                if button.on_hover_text(t!("update.all.hint")).on_disabled_hover_text(t!("get.wait")).clicked() {
                    self.ask(Ask::UpdateAll);
                }
            }
            for step in steps {
                ui.spinner();
                muted_label(ui, step);
            }
        });
        ui.add_space(6.0);
    }

    /// The programs of the list in their groups – or what is in the way.
    fn offers(&mut self, ui: &mut egui::Ui, library: &Library, busy: bool) {
        let language = i18n::language();
        match &self.get.list {
            None => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    muted_label(ui, t!("get.loading"));
                });
            }
            Some(Err(why)) => {
                let mut again = false;
                ui::notice(ui, ui::Tone::Warn, &t!("get.list_failed", why = why), |ui| again = ui.button(t!("page.retry")).clicked());
                if again {
                    self.open_catalog();
                }
            }
            Some(Ok(offers)) if offers.is_empty() => muted_label(ui, t!("get.empty")),
            Some(Ok(offers)) => {
                let mut get = None;
                let room = state_width(ui, library);
                for group in groups::grouped(offers.iter().map(|o| (known::offer_group(&o.id, &library.programs), o))) {
                    ui.add_space(8.0);
                    let heading = ui::caption(ui, &group.heading(&language));
                    ui.label(heading);
                    for offer in group.items {
                        let row = OfferRow { offer, name: offer.name.get(&language), listed: library.programs.iter().find(|e| e.id() == offer.id), step: library.updating.get(&offer.id), busy };
                        if ui.push_id(&offer.id, |ui| row.show(ui, &language, room)).inner {
                            get = Some(offer.id.clone());
                        }
                        ui.add_space(2.0);
                    }
                }
                if let Some(id) = get {
                    self.ask(Ask::Get { id });
                }
            }
        }
    }
}

/// The name of what is updated under this id: a program on the list or the Toolbox itself. `None`: it is being got.
fn updated<'a>(library: &'a Library, id: &str, language: &str) -> Option<&'a str> {
    if id == library::OWN_ID {
        return Some(TITLE);
    }
    library.programs.iter().find(|e| e.id() == id).map(|e| e.manifest.name.get(language))
}

/// The room at the right of every program: enough for each word that can stand there, so that no text is wrapped anew
/// when "Get" becomes a step.
fn state_width(ui: &egui::Ui, library: &Library) -> f32 {
    let steps = facts::usual_steps().into_iter().chain(library.updating.values().map(facts::step_text));
    let font = TextStyle::Body.resolve(ui.style());
    let words = steps.map(|text| ui.painter().layout_no_wrap(text, font.clone(), egui::Color32::PLACEHOLDER).size().x).fold(0.0, f32::max);
    (words + ui.spacing().interact_size.y + ui.spacing().item_spacing.x).ceil()
}

/// One program of the list.
struct OfferRow<'a> {
    offer: &'a Offer,
    name: &'a str,
    /// The program itself, if it is on the list of the Toolbox.
    listed: Option<&'a Entry>,
    /// How far getting or updating it is.
    step: Option<&'a Updating>,
    /// Something is being got or updated, this or another one.
    busy: bool,
}

impl OfferRow<'_> {
    /// Icon, name, description and what the program needs, at the right – or below, where it is too narrow – what can be
    /// done; `room`: how wide that can be. `true`: "Get" was clicked.
    fn show(&self, ui: &mut egui::Ui, language: &str, room: f32) -> bool {
        let card = egui::Frame::new().fill(ui::card_fill(ui)).corner_radius(8.0).inner_margin(egui::Margin::symmetric(12, 8));
        let inside = card.show(ui, |ui| {
            ui.set_width(ui.available_width());
            let beside = ui.available_width() - ICON - 2.0 * GAP - room >= TEXT;
            let column = (ui.available_width() - ICON - GAP - if beside { GAP + room } else { 0.0 }).max(1.0);
            let mut clicked = false;
            ui.horizontal_top(|ui| {
                let spacing = ui.spacing().item_spacing;
                ui.spacing_mut().item_spacing.x = GAP;
                let exe = self.listed.and_then(Entry::exe);
                ui::program_icon_tile(ui, &self.offer.id, self.name, exe.as_deref(), self.listed.and_then(|e| e.files.exe), ICON);
                ui.allocate_ui_with_layout(vec2(column, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing = vec2(spacing.x, 1.0);
                    ui.set_width(column);
                    ui.label(RichText::new(self.name).strong());
                    if !self.offer.description.is_empty() {
                        ui::hint(ui, self.offer.description.get(language));
                    }
                    // Also for a program that is on the list already: it needs it all the same.
                    ui.style_mut().override_text_style = Some(TextStyle::Small);
                    for need in self.offer.badges() {
                        ui::status_line(ui, ui::Shape::Diamond, ui::Tone::Warn, &need);
                    }
                });
                if beside {
                    ui.spacing_mut().item_spacing = spacing;
                    clicked = ui.allocate_ui_with_layout(vec2(room, ICON), Layout::right_to_left(Align::Center), |ui| self.state(ui)).inner;
                }
            });
            if !beside {
                // As high as the button and as the longest step, or what stands below would move when one becomes the
                // other. In the smallest window at 200 % that step needs two lines.
                let lines = (room / ui.available_width().max(1.0)).ceil().max(1.0);
                let button = ui.text_style_height(&TextStyle::Button) + 2.0 * ui.spacing().button_padding.y;
                let height = button.max(ui.spacing().interact_size.y) + (lines - 1.0) * ui.text_style_height(&TextStyle::Body);
                let below = ui.vertical(|ui| {
                    ui.set_min_height(height);
                    ui.horizontal_wrapped(|ui| self.state(ui)).inner
                });
                clicked = below.inner;
            }
            clicked
        });
        inside.inner
    }

    /// "Get", how far it is, "on the list", or that it is not released yet. `true`: "Get" was clicked.
    fn state(&self, ui: &mut egui::Ui) -> bool {
        if let Some(step) = self.step {
            let text = facts::step_text(step);
            // The circle stands before the words, from whichever side the row is filled.
            if ui.layout().prefer_right_to_left() {
                muted_label(ui, text);
                ui.spinner();
            } else {
                ui.spinner();
                muted_label(ui, text);
            }
            false
        } else if self.listed.is_some() {
            muted_label(ui, format!("✔ {}", t!("get.listed")));
            false
        } else if self.offer.soon {
            // In the place of the button, and just as large: "Get" will stand there.
            let label = t!("get.soon");
            let button = ui.add_enabled(false, egui::Button::new(&label));
            named(ui, &button, Role::Button, &format!("{}: {label}", self.name));
            button.on_disabled_hover_text(t!("get.soon.hint"));
            false
        } else {
            let label = t!("get.button");
            let button = ui.add_enabled(!self.busy, egui::Button::new(&label));
            named(ui, &button, Role::Button, &format!("{}: {label}", self.name));
            button.on_hover_text(t!("get.button.hint")).on_disabled_hover_text(t!("get.wait")).clicked()
        }
    }
}
