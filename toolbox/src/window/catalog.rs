//! How programs get on the list: "Get programs", "Add program…" and the empty list.

use super::*;

impl App {
    /// What "Add program…" did, as a message – and the questions it left.
    pub(super) fn added(&mut self, added: Added) {
        let language = i18n::language();
        if !added.added.is_empty() {
            let names: Vec<&str> = added.added.iter().map(|n| n.get(&language)).collect();
            self.toast.show(t!("toast.added", names = names.join(", ")), false);
        } else if let Some(why) = added.broken.first() {
            self.toast.show(t!("toast.broken", why = why), true);
        } else if !added.conflicts.is_empty() {
            self.toast.show(t!("toast.conflict"), false);
        } else if added.known > 0 {
            self.toast.show(t!("toast.known"), false);
        } else {
            self.toast.show(t!("toast.nothing_found"), true);
        }
        if !added.conflicts.is_empty() {
            self.conflicts = added.conflicts;
            self.gear = true;
        }
    }

    /// "Add program…": the folder dialog, on a thread of its own so the window keeps drawing.
    pub(super) fn add_program(&mut self, ctx: &egui::Context, library: &Library) {
        if self.picking.swap(true, Ordering::SeqCst) {
            return;
        }
        // Starts where programs usually lie: the folder that holds the Toolbox's folder.
        let start = library.folder.ancestors().nth(2).filter(|p| p.is_dir()).map(|p| p.to_path_buf());
        let (agent, picking, ctx, title) = (self.agent.clone(), self.picking.clone(), ctx.clone(), t!("gear.add.title"));
        std::thread::spawn(move || {
            let mut dialog = rfd::FileDialog::new().set_title(title);
            if let Some(start) = start {
                dialog = dialog.set_directory(start);
            }
            if let Some(folder) = dialog.pick_folder() {
                let _ = agent.send(&Ask::Add { folder });
            }
            picking.store(false, Ordering::SeqCst);
            ctx.request_repaint();
        });
    }

    /// "Get programs…": opens the list in the gear and loads it (again).
    pub(super) fn open_catalog(&mut self) {
        self.gear = true;
        self.catalog_open = true;
        self.catalog = None;
        self.ask(Ask::Catalog);
    }

    /// The list of "Get programs": each program with its description and a button – or what is in the way.
    pub(super) fn catalog_list(&mut self, ui: &mut egui::Ui, library: &Library) {
        let language = i18n::language();
        let busy = !library.updating.is_empty();
        match &self.catalog {
            None => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    muted_label(ui, t!("get.loading"));
                });
            }
            Some(Err(why)) => {
                ui.label(RichText::new(format!("⚠ {}", t!("get.list_failed", why = why))).color(ui::warn(ui)));
                if ui.button(t!("page.retry")).clicked() {
                    self.open_catalog();
                }
            }
            Some(Ok(offers)) => {
                let mut get = None;
                for offer in offers {
                    ui.add_space(4.0);
                    egui::Sides::new().show(
                        ui,
                        |ui| {
                            ui.vertical(|ui| {
                                ui.label(RichText::new(offer.name.get(&language)).strong());
                                if !offer.description.is_empty() {
                                    ui::hint(ui, offer.description.get(&language));
                                }
                            });
                        },
                        |ui| {
                            if let Some(step) = library.updating.get(&offer.id) {
                                muted_label(ui, match step {
                                    Updating::Checking => t!("update.checking"),
                                    Updating::Downloading(v) => t!("update.downloading", version = v),
                                    Updating::Installing(v) => t!("update.installing", version = v),
                                });
                                ui.spinner();
                            } else if library.programs.iter().any(|e| e.id() == offer.id) {
                                muted_label(ui, format!("✔ {}", t!("get.listed")));
                            } else if ui.add_enabled(!busy, egui::Button::new(t!("get.button"))).on_hover_text(t!("get.button.hint")).clicked() {
                                get = Some(offer.id.clone());
                            }
                        },
                    );
                }
                if let Some(id) = get {
                    self.ask(Ask::Get { id });
                }
            }
        }
    }

    /// Nothing on the list yet.
    pub(super) fn welcome(&mut self, ui: &mut egui::Ui, library: &Library) {
        let ctx = ui.ctx().clone();
        ui.add_space(30.0);
        ui::heading(ui, t!("welcome.title"));
        ui.add_space(4.0);
        muted_label(ui, t!("welcome.text"));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.button(t!("get.open")).on_hover_text(t!("get.open.hint")).clicked() {
                self.open_catalog();
            }
            if ui.add_enabled(!self.picking.load(Ordering::SeqCst), egui::Button::new(t!("gear.add"))).clicked() {
                self.add_program(&ctx, library);
            }
        });
    }
}
