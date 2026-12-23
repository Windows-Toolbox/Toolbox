//! A program's page: the kit's frame around it, and below what the program itself shows.

use kit::ui::frame::{self, Event, Facts, Host, PageState};

use super::*;

#[derive(Default)]
pub(super) struct State {
    pub view: PageView,
    /// The program whose page `view` draws.
    pub viewed: Option<String>,
}

impl App {
    pub(super) fn program_page(&mut self, ui: &mut egui::Ui, entry: &Entry, library: &Library) {
        let (state, page) = match entry.kind {
            Kind::Kit => self.page_of(entry),
            Kind::Exe => (PageState::NotNeeded, None),
        };
        let known = self.known(entry, library);
        let why = self.page_error(entry);
        for event in frame::show(ui, &Facts { page_error: why.as_deref(), icon: page.as_ref().and_then(|p| p.icon), ..known.on_page(library, state) }, Host::Toolbox) {
            match event {
                // The program itself does this, not the agent.
                Event::Icon(on) => self.send_from_page(entry.id(), vec![frame::icon_command(on)]),
                _ => self.act(entry, event),
            }
        }
        if let Some(page) = &page {
            ui.add_space(4.0);
            let commands = ui.push_id(entry.id(), |ui| self.program.view.show(ui, page)).inner;
            self.send_from_page(entry.id(), commands);
        }
    }
}
