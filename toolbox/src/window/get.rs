//! "Get programs": the signed list of known programs, and "Update all".

use egui::Role;

use super::*;
use crate::known;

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
        ui::heading(ui, t!("place.get"));
        ui::hint(ui, t!("get.open.hint"));
        ui.add_space(6.0);
        let busy = !library.updating.is_empty();
        if library.programs.iter().any(|e| e.target().updatable() == Updatable::Yes) {
            if ui.add_enabled(!busy, egui::Button::new(t!("update.all"))).on_hover_text(t!("update.all.hint")).clicked() {
                self.ask(Ask::UpdateAll);
            }
            ui.add_space(6.0);
        }
        self.catalog_list(ui, library, busy);
    }

    /// Each program with its description and a button – or what is in the way.
    fn catalog_list(&mut self, ui: &mut egui::Ui, library: &Library, busy: bool) {
        let language = i18n::language();
        match &self.get.list {
            None => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    muted_label(ui, t!("get.loading"));
                });
            }
            Some(Err(why)) => {
                warning(ui, t!("get.list_failed", why = why));
                if ui.button(t!("page.retry")).clicked() {
                    self.open_catalog();
                }
            }
            Some(Ok(offers)) if offers.is_empty() => muted_label(ui, t!("get.empty")),
            Some(Ok(offers)) => {
                let mut get = None;
                for group in groups::grouped(offers.iter().map(|o| (known::offer_group(&o.id, &library.programs), o))) {
                    ui.add_space(8.0);
                    let heading = ui::caption(ui, &group.heading(&language));
                    ui.label(heading);
                    for offer in group.items {
                        ui.add_space(4.0);
                        ui.push_id(&offer.id, |ui| {
                            if offer_row(ui, offer, library, busy, &language) {
                                get = Some(offer.id.clone());
                            }
                        });
                    }
                }
                if let Some(id) = get {
                    self.ask(Ask::Get { id });
                }
            }
        }
    }
}

/// One program of the list; `true`: "Get" was clicked.
fn offer_row(ui: &mut egui::Ui, offer: &Offer, library: &Library, busy: bool, language: &str) -> bool {
    let name = offer.name.get(language);
    ui.label(RichText::new(name).strong());
    if !offer.description.is_empty() {
        ui::hint(ui, offer.description.get(language));
    }
    let mut clicked = false;
    ui.horizontal_wrapped(|ui| {
        if let Some(step) = library.updating.get(&offer.id) {
            ui.spinner();
            muted_label(ui, facts::step_text(step));
        } else if library.programs.iter().any(|e| e.id() == offer.id) {
            muted_label(ui, format!("✔ {}", t!("get.listed")));
        } else {
            let label = t!("get.button");
            let button = ui.add_enabled(!busy, egui::Button::new(&label)).on_hover_text(t!("get.button.hint"));
            named(ui, &button, Role::Button, &format!("{name}: {label}"));
            clicked = button.clicked();
        }
    });
    clicked
}
