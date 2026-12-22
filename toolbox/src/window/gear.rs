//! The Toolbox's own settings, with Clean up and Uninstall all.

use super::*;

impl App {
    pub(super) fn gear_page(&mut self, ui: &mut egui::Ui, library: &Library) {
        let ctx = ui.ctx().clone();
        let language = i18n::language();
        let Some(mut look) = self.look.clone() else { return };

        ui::heading(ui, t!("gear.title"));
        ui.add_space(6.0);

        ui::section(ui, &t!("gear.look"), "look", |ui| {
            ui.horizontal(|ui| {
                ui.label(t!("gear.theme"));
                for (theme, label) in [("dark", t!("gear.theme.dark")), ("light", t!("gear.theme.light")), ("system", t!("gear.theme.system"))] {
                    if ui.selectable_label(look.theme == theme, label).clicked() {
                        look.theme = theme.to_string();
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label(t!("gear.language"));
                for (code, name) in i18n::LANGUAGES {
                    if ui.selectable_label(look.language == *code, *name).clicked() {
                        look.language = code.to_string();
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label(t!("gear.zoom", percent = (look.zoom * 100.0).round()));
                if ui.button("−").clicked() {
                    ctx.set_zoom_factor((look.zoom - 0.1).max(0.5));
                }
                if ui.button("+").clicked() {
                    ctx.set_zoom_factor((look.zoom + 0.1).min(3.0));
                }
                if ui.button(t!("gear.zoom.reset")).clicked() {
                    ctx.set_zoom_factor(1.0);
                }
            });
            ui::hint(ui, t!("gear.zoom.hint"));
        });
        if Some(&look) != self.look.as_ref() {
            self.look = Some(look);
            self.look_changed(&ctx);
        }

        ui::section(ui, &t!("gear.programs"), "programs", |ui| {
            ui::hint(ui, t!("gear.programs.text"));
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                if ui.button(t!("get.open")).on_hover_text(t!("get.open.hint")).clicked() {
                    self.open_catalog();
                }
                if ui.add_enabled(!self.picking.load(Ordering::SeqCst), egui::Button::new(t!("gear.add"))).clicked() {
                    self.add_program(&ctx, library);
                }
            });
            if self.catalog_open {
                ui.add_space(4.0);
                self.catalog_list(ui, library);
                ui.add_space(4.0);
                ui.separator();
            }
            let mut answered = None;
            for (i, conflict) in self.conflicts.iter().enumerate() {
                ui.add_space(6.0);
                let text = t!("gear.conflict", name = conflict.name.get(&language), listed = conflict.listed.display(), new = conflict.new.display());
                ui.label(RichText::new(format!("⚠ {text}")).color(ui::warn(ui)));
                ui.horizontal(|ui| {
                    if ui.button(t!("gear.conflict.keep")).clicked() {
                        answered = Some((i, false));
                    }
                    if ui.button(t!("gear.conflict.replace")).clicked() {
                        answered = Some((i, true));
                    }
                });
            }
            if let Some((i, replace)) = answered {
                let conflict = self.conflicts.remove(i);
                if replace {
                    self.ask(Ask::Replace { folder: conflict.new });
                }
            }
            let updatable = library.programs.iter().any(|e| e.target().updatable() == Updatable::Yes);
            if updatable {
                ui.add_space(2.0);
                let busy = !library.updating.is_empty();
                if ui.add_enabled(!busy, egui::Button::new(t!("update.all"))).on_hover_text(t!("update.all.hint")).clicked() {
                    self.ask(Ask::UpdateAll);
                }
            }
            ui.add_space(6.0);
            for entry in &library.programs {
                ui.horizontal(|ui| {
                    if ui.small_button("✕").on_hover_text(t!("page.remove.hint")).clicked() {
                        self.ask(Ask::Remove { stored: entry.stored.clone() });
                    }
                    ui.label(entry.manifest.name.get(&language));
                    muted_label(ui, entry.folder.to_string_lossy());
                });
            }
            for lost in &library.missing {
                ui.horizontal(|ui| {
                    if ui.small_button("✕").on_hover_text(t!("page.remove.hint")).clicked() {
                        self.ask(Ask::Remove { stored: lost.stored.clone() });
                    }
                    let why = match &lost.problem {
                        Problem::NotFound => t!("gear.problem.not_found"),
                        Problem::Broken(why) => t!("gear.problem.broken", why = why),
                        Problem::SameId(name) => t!("gear.problem.same_id", name = name),
                    };
                    ui.label(RichText::new(format!("⚠ {} – {why}", lost.folder.display())).color(ui::warn(ui)));
                });
            }
        });

        ui::section(ui, &t!("gear.tray"), "tray", |ui| {
            ui::hint(ui, t!("gear.tray.text"));
            ui.add_space(2.0);
            open_button(ui, t!("gear.tray.open"), "ms-settings:taskbar");
        });

        ui::section(ui, &t!("gear.toolbox"), "toolbox", |ui| {
            ui::hint(ui, t!("gear.version", version = crate::META.version));
            ui.add_space(2.0);
            self.own_switches(ui, library);
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                let own = kit::manifest::Manifest::parse(crate::META.manifest).ok().map(|m| Target::of(&m, &library.folder));
                if let Some(own) = own {
                    if update_button(ui, &own, library.updating.get(library::OWN_ID), !library.updating.is_empty()) {
                        self.ask(Ask::Update { id: library::OWN_ID.into() });
                    }
                }
                open_button(ui, t!("page.open_folder"), &library.folder.to_string_lossy());
                let log = library.data.join("log.txt");
                if log.exists() {
                    open_button(ui, t!("page.open_log"), &log.to_string_lossy());
                }
                if ui.button(t!("toolbox.restart")).clicked() {
                    self.ask(Ask::RestartToolbox);
                }
                if ui.button(t!("gear.quit")).clicked() {
                    self.ask(Ask::Quit { all: false });
                }
                if ui.button(t!("gear.quit.all")).clicked() {
                    self.ask(Ask::Quit { all: true });
                }
            });
        });
        ui::section(ui, &t!("gear.backup"), "backup", |ui| {
            ui::hint(ui, t!("gear.backup.text"));
            ui.add_space(2.0);
            let free = !self.picking.load(Ordering::SeqCst);
            ui.horizontal_wrapped(|ui| {
                if ui.add_enabled(free, egui::Button::new(t!("gear.export"))).clicked() {
                    self.pick_file(&ctx, library, true);
                }
                if ui.add_enabled(free, egui::Button::new(t!("gear.import"))).clicked() {
                    self.pick_file(&ctx, library, false);
                }
            });
            self.import_plan(ui);
        });

        ui::section(ui, &t!("gear.remove"), "remove", |ui| {
            ui::hint(ui, t!("gear.remove.text"));
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                if ui.button(t!("gear.clean_up")).clicked() {
                    self.traces = None;
                    self.ask(Ask::Traces { everything: false });
                }
                if ui.button(t!("gear.uninstall")).clicked() {
                    self.traces = None;
                    self.ask(Ask::Traces { everything: true });
                }
            });
            self.trace_list(ui, library);
        });
        ui.add_space(10.0);
    }

    /// The Toolbox's own "Start with Windows" and "Show in the Start menu" – each also says when Windows switched it
    /// off or when it belongs to another copy.
    pub(super) fn own_switches(&mut self, ui: &mut egui::Ui, library: &Library) {
        let own = &library.own;
        let mut on = own.autostart_on();
        if ui.checkbox(&mut on, t!("gear.autostart")).on_hover_text(t!("gear.autostart.hint")).changed() {
            self.ask(Ask::OwnAutostart { on });
        }
        match (own.autostart.state, own.autostart.target.as_ref()) {
            (Autostart::DisabledByWindows, Some(_)) if own.autostart_is_mine() => {
                ui.label(RichText::new(format!("⚠ {}", t!("page.autostart.disabled"))).color(ui::warn(ui)));
            }
            (Autostart::On | Autostart::DisabledByWindows, Some(other)) if !own.autostart_is_mine() => {
                ui::hint(ui, t!("page.autostart.elsewhere", file = other.display()));
            }
            _ => {}
        }
        let mut shown = own.shortcut_on();
        if ui.checkbox(&mut shown, t!("gear.start_menu")).changed() {
            self.ask(Ask::StartMenu { on: shown });
        }
        if let Some(other) = own.shortcut.as_ref().filter(|_| !own.shortcut_is_mine()) {
            ui::hint(ui, t!("gear.start_menu.elsewhere", file = other.display()));
        }
    }

    /// What Clean up or Uninstall all found – listed before anything is removed (DESIGN.md 9).
    pub(super) fn trace_list(&mut self, ui: &mut egui::Ui, library: &Library) {
        let Some((everything, traces)) = &self.traces else { return };
        let language = i18n::language();
        let target = |t: &Trace| match t.target() {
            Some(p) if p.exists() => p.display().to_string(),
            Some(p) => format!("{} {}", p.display(), t!("trace.gone")),
            None => t!("trace.gone"),
        };
        ui.add_space(4.0);
        if !everything && traces.is_empty() {
            ui.label(t!("gear.clean_up.none"));
        } else {
            ui.label(if *everything { t!("gear.uninstall.text") } else { t!("gear.clean_up.found") });
            for trace in traces {
                let line = match trace {
                    Trace::Autostart { id, .. } => {
                        let name = library.programs.iter().find(|e| e.id() == id).map(|e| e.manifest.name.get(&language).to_string());
                        let name = name.unwrap_or_else(|| if id == crate::PIPE { crate::NAME.into() } else { id.clone() });
                        t!("trace.autostart", name = name, target = target(trace))
                    }
                    Trace::Shortcut { path, .. } => t!("trace.shortcut", path = path.display(), target = target(trace)),
                    Trace::Setup { id } => {
                        let name = library.programs.iter().find(|e| e.id() == id).map(|e| e.manifest.name.get(&language).to_string());
                        t!("trace.setup", name = name.unwrap_or_else(|| id.clone()), task = kit::setup::task_name(id), folder = kit::setup::protected_dir(id).display())
                    }
                };
                ui.label(format!("• {line}"));
            }
            if *everything {
                ui::hint(ui, t!("gear.uninstall.kept"));
            }
        }
        let (mut close, mut go) = (false, false);
        ui.horizontal(|ui| {
            let label = if *everything { t!("gear.uninstall.do") } else { t!("gear.clean_up.do") };
            if (*everything || !traces.is_empty()) && ui.button(label).clicked() {
                go = true;
            }
            if ui.button(t!("gear.cancel")).clicked() {
                close = true;
            }
        });
        if go {
            let ask = if *everything { Ask::Uninstall } else { Ask::CleanUp { traces: traces.clone() } };
            self.ask(ask);
        }
        if go || close {
            self.traces = None;
        }
    }
}
