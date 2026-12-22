//! A program's page: the Toolbox's frame around it, and what the program itself shows.

use super::*;

/// "Update" for one program (DESIGN.md 9) – while it runs, how far it is; for a copy built on this PC the hint to
/// run `build.ps1` instead; nothing for one that cannot be updated.
pub(super) fn update_button(ui: &mut egui::Ui, target: &Target, updating: Option<&Updating>, busy: bool) -> bool {
    match (target.updatable(), updating) {
        (_, Some(step)) => {
            ui.spinner();
            muted_label(ui, match step {
                Updating::Checking => t!("update.checking"),
                Updating::Downloading(version) => t!("update.downloading", version = version),
                Updating::Installing(version) => t!("update.installing", version = version),
            });
            false
        }
        (Updatable::Yes, None) => ui.add_enabled(!busy, egui::Button::new(t!("update.button"))).on_hover_text(t!("update.button.hint")).clicked(),
        (Updatable::Built, None) => {
            muted_label(ui, t!("update.built"));
            false
        }
        (Updatable::No, None) => false,
    }
}

impl App {
    pub(super) fn program_page(&mut self, ui: &mut egui::Ui, entry: &Entry, library: &Library, page: Option<&Page>, page_failed: bool) {
        let language = i18n::language();
        let m = &entry.manifest;
        let running = entry.run.running == Some(true);

        egui::Sides::new().show(
            ui,
            |ui| ui::heading(ui, m.name.get(&language)),
            |ui| {
                if !m.version.is_empty() {
                    muted_label(ui, format!("v{}", m.version));
                }
            },
        );
        if !m.description.is_empty() {
            ui::hint(ui, m.description.get(&language));
        }
        ui.add_space(6.0);

        ui.horizontal_wrapped(|ui| {
            if entry.run.crashed {
                ui.label(RichText::new(format!("⚠ {}", t!("status.crashed"))).color(ui::bad(ui)));
                let log = entry.log();
                if log.exists() {
                    open_button(ui, t!("page.open_log"), &log.to_string_lossy());
                }
            } else if running {
                ui.label(RichText::new(format!("● {}", t!("status.running"))).color(ui::health_color(ui, entry.run.state)));
                if !entry.run.text.is_empty() {
                    ui.label(&entry.run.text);
                }
            } else if entry.run.running == Some(false) {
                muted_label(ui, format!("○ {}", t!("status.stopped")));
            }
        });

        // What Start would run must be there.
        let target = entry.start_target();
        let missing = target.as_ref().filter(|t| !t.exists());
        if let Some(file) = missing {
            ui.label(RichText::new(format!("⚠ {}", t!("page.missing", file = file.display()))).color(ui::warn(ui)));
        }

        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            if let (Some(target), None, false) = (&target, missing, running) {
                let label = m.button.as_ref().map(|b| b.get(&language).to_string()).filter(|b| !b.is_empty()).unwrap_or_else(|| t!("page.start"));
                let button = ui.button(label);
                ui::link_target(&button, m.launch.clone().unwrap_or_else(|| target.to_string_lossy().into_owned()));
                if button.clicked() {
                    self.ask(Ask::Start { id: entry.id().into() });
                }
            }
            if running && entry.kind != Kind::Exe {
                if ui.button(t!("page.stop")).clicked() {
                    self.ask(Ask::Stop { id: entry.id().into() });
                }
                if ui.button(t!("page.restart")).clicked() {
                    self.ask(Ask::Restart { id: entry.id().into() });
                }
            }
            open_button(ui, t!("page.open_folder"), &entry.folder.to_string_lossy());
            if let Some(readme) = entry.readme() {
                open_button(ui, t!("page.readme"), &readme.to_string_lossy());
            }
            if ui.button(t!("page.remove")).on_hover_text(t!("page.remove.hint")).clicked() {
                self.ask(Ask::Remove { stored: entry.stored.clone() });
            }
            if update_button(ui, &entry.target(), library.updating.get(entry.id()), !library.updating.is_empty()) {
                self.ask(Ask::Update { id: entry.id().into() });
            }
        });
        if entry.has_autostart() {
            ui.add_space(2.0);
            let mut on = entry.autostart_on();
            if ui.checkbox(&mut on, t!("page.autostart")).changed() {
                self.ask(Ask::Autostart { id: entry.id().into(), on });
            }
            let noted = entry.autostart.as_ref().filter(|a| a.state != Autostart::Off);
            match noted.and_then(|a| a.target.as_ref().map(|t| (a.state, t))) {
                Some((Autostart::DisabledByWindows, _)) if entry.autostart_is_mine() => {
                    ui.label(RichText::new(format!("⚠ {}", t!("page.autostart.disabled"))).color(ui::warn(ui)));
                }
                Some((_, other)) if !entry.autostart_is_mine() => {
                    ui::hint(ui, t!("page.autostart.elsewhere", file = other.display()));
                }
                _ => {}
            }
            let mut again = entry.restart_after_crash(&library.settings);
            if ui.checkbox(&mut again, t!("page.restart_crash")).on_hover_text(t!("page.restart_crash.hint")).changed() {
                self.ask(Ask::RestartAfterCrash { id: entry.id().into(), on: again });
            }
            if entry.run.gave_up {
                ui.label(RichText::new(format!("⚠ {}", t!("status.gave_up"))).color(ui::warn(ui)));
            }
        }
        ui.add_space(6.0);
        ui.separator();

        match entry.kind {
            Kind::Kit => match page {
                Some(page) => {
                    let commands = self.view.show(ui, page);
                    if let Some(conn) = &lock(&self.shared).page.conn {
                        for command in commands {
                            let _ = conn.send(&command);
                        }
                    }
                }
                None if page_failed => {
                    ui.add_space(8.0);
                    ui.label(RichText::new(format!("⚠ {}", t!("page.no_page"))).color(ui::warn(ui)));
                    if ui.button(t!("page.retry")).clicked() {
                        let mut s = lock(&self.shared);
                        s.page.tries = 0;
                        s.page.lost = None;
                    }
                }
                None => {
                    ui.add_space(8.0);
                    ui.spinner();
                }
            },
            Kind::Script => {
                // The script's options, drawn like a program's page; a `set` from it is an option to save.
                for command in self.view.show(ui, &library::script_page(entry, &language)) {
                    if let Command::Set { key, value } = command {
                        self.ask(Ask::SetOption { id: entry.id().into(), name: key, value });
                    }
                }
            }
            Kind::Exe => {}
        }
    }
}
