//! The Overview: what needs attention, then every program with its main button – or the welcome while there is none.

use kit::ui::frame::{Host, Main, Run, describe};
use egui::Role;
use kit::ui::{Rank, Tone};

use super::*;

#[derive(Default)]
pub(super) struct State {
    /// "Add program…" found programs that are on the list already, from another folder.
    pub conflicts: Vec<Conflict>,
}

/// Why a program needs attention; `None`: it does not. The lower number is the more urgent one.
fn trouble(known: &facts::Known) -> Option<(u8, String)> {
    let facts = known.facts();
    let name = facts.name;
    Some(match (facts.run, facts.missing) {
        (Run::Crashed, _) => (0, t!("home.crashed", name = name)),
        (Run::GaveUp, _) => (1, t!("toast.crash.gave_up", name = name)),
        (_, Some(file)) => (2, format!("{name}: {}", t!("kit.frame.missing", file = file.display()))),
        (Run::Running, _) if facts.health == kit::proto::Health::Bad => match facts.status.trim() {
            "" => (3, t!("home.problem", name = name)),
            status => (3, format!("{name}: {status}")),
        },
        _ => return None,
    })
}

impl App {
    pub(super) fn overview(&mut self, ui: &mut egui::Ui, library: &Library) {
        ui::heading(ui, t!("place.overview"));
        if !library.programs.is_empty() {
            let running = library.programs.iter().filter(|e| e.run.running == Some(true)).count();
            muted_label(ui, t!("bar.running", running = running, all = library.programs.len()));
        }
        ui.add_space(6.0);
        self.attention(ui, library);
        if library.programs.is_empty() {
            return self.welcome(ui, library);
        }
        let language = i18n::language();
        for group in groups::programs(library) {
            ui.add_space(8.0);
            let heading = ui::caption(ui, &group.heading(&language));
            ui.label(heading);
            for entry in group.items {
                ui.push_id(entry.id(), |ui| self.card(ui, entry, library));
            }
        }
    }

    /// What needs attention, the most urgent first; nothing at all if nothing does.
    fn attention(&mut self, ui: &mut egui::Ui, library: &Library) {
        let language = i18n::language();
        let mut troubled: Vec<(u8, String, &Entry)> = library.programs.iter().filter_map(|e| trouble(&self.known(e, library)).map(|(rank, text)| (rank, text, e))).collect();
        troubled.sort_by_key(|(rank, ..)| *rank);
        if self.home.conflicts.is_empty() && library.missing.is_empty() && troubled.is_empty() {
            return;
        }
        let heading = ui::caption(ui, &t!("home.attention"));
        ui.label(heading);

        let mut answered = None;
        for (i, conflict) in self.home.conflicts.iter().enumerate() {
            let text = t!("gear.conflict", name = conflict.name.get(&language), listed = conflict.listed.display(), new = conflict.new.display());
            ui::notice(ui, Tone::Warn, &text, |ui| {
                if ui.button(t!("gear.conflict.keep")).clicked() {
                    answered = Some((i, false));
                }
                if ui.button(t!("gear.conflict.replace")).clicked() {
                    answered = Some((i, true));
                }
            });
        }
        if let Some((i, replace)) = answered {
            let conflict = self.home.conflicts.remove(i);
            if replace {
                self.ask(Ask::Replace { folder: conflict.new });
            }
        }
        for lost in &library.missing {
            ui::notice(ui, Tone::Warn, &developer::problem(lost), |ui| {
                if remove_button(ui, &lost.folder.to_string_lossy()).clicked() {
                    self.ask(Ask::Remove { stored: lost.stored.clone() });
                }
            });
        }
        for (_, text, entry) in troubled {
            ui::notice(ui, Tone::Bad, &text, |ui| self.page_link(ui, entry));
        }
        ui.add_space(6.0);
    }

    /// One program: icon, name, status, its main button and the way to its page.
    fn card(&mut self, ui: &mut egui::Ui, entry: &Entry, library: &Library) {
        let known = self.known(entry, library);
        let facts = known.facts();
        let frame = describe(&facts, Host::Toolbox);
        egui::Frame::new().fill(ui::card_fill(ui)).corner_radius(8.0).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui::program_icon_tile(ui, facts.id, facts.name, facts.exe, facts.stamp, 22.0);
                ui.add(egui::Label::new(RichText::new(facts.name).strong()).truncate());
            });
            ui::status_line(ui, frame.status.shape, frame.status.tone, &frame.status.line());
            ui.horizontal_wrapped(|ui| {
                match &frame.main {
                    Main::None => {}
                    Main::Step(step) => {
                        ui.spinner();
                        muted_label(ui, step);
                    }
                    Main::Button { label, event, link } => {
                        let button = ui::button(ui, label, Rank::Plain);
                        named(ui, &button, Role::Button, &format!("{}: {label}", facts.name));
                        if let Some(link) = link {
                            ui::link_target(&button, link);
                        }
                        if button.clicked() {
                            self.act(entry, *event);
                        }
                    }
                }
                self.page_link(ui, entry);
            });
        });
    }

    /// "Page ›"
    fn page_link(&mut self, ui: &mut egui::Ui, entry: &Entry) {
        let link = ui::button(ui, &t!("home.page"), Rank::Link);
        named(ui, &link, Role::Link, &format!("{}: {}", entry.manifest.name.get(&i18n::language()), t!("home.page")));
        if link.clicked() {
            self.place = Place::Program(entry.id().to_string());
        }
    }

    /// Nothing on the list yet.
    fn welcome(&mut self, ui: &mut egui::Ui, library: &Library) {
        let ctx = ui.ctx().clone();
        ui.add_space(20.0);
        ui::heading(ui, t!("welcome.title"));
        ui.add_space(4.0);
        muted_label(ui, t!("welcome.text"));
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            if ui.button(t!("get.open")).on_hover_text(t!("get.open.hint")).clicked() {
                self.open_catalog();
            }
            self.add_button(ui, &ctx, library);
        });
    }
}
