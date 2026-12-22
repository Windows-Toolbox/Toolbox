//! A program's page: the kit's frame around it, and below what the program itself shows.

use kit::ui::frame::{self, Host, PageState};

use super::*;

#[derive(Default)]
pub(super) struct State {
    pub view: PageView,
    /// The program whose page `view` draws.
    pub viewed: Option<(String, Kind)>,
}

impl App {
    pub(super) fn program_page(&mut self, ui: &mut egui::Ui, entry: &Entry, library: &Library) {
        let (state, page) = match entry.kind {
            Kind::Kit => lock(&self.shared).page.shown(entry.id()),
            // The script's options, drawn like a program's page; a `set` from it is an option to save.
            Kind::Script => match library::script_page(entry, &i18n::language()) {
                page if page.blocks.is_empty() => (PageState::NotNeeded, None),
                page => (PageState::Here, Some(page)),
            },
            Kind::Exe => (PageState::NotNeeded, None),
        };
        let known = self.known(entry, library);
        for event in frame::show(ui, &known.on_page(library, state), Host::Toolbox) {
            self.act(entry, event);
        }
        if let Some(page) = &page {
            ui.add_space(4.0);
            let commands = ui.push_id(entry.id(), |ui| self.program.view.show(ui, page)).inner;
            self.send_from_page(entry.id(), entry.kind, commands);
        }
    }
}
