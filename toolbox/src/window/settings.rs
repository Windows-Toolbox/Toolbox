//! The settings of the Toolbox itself, with Clean up and Uninstall all.

use egui::{Align, Color32, Layout, Role, TextStyle};
use kit::ui::Rank;

use super::*;
use crate::known;
use crate::talk::Notify;

#[derive(Default)]
pub(super) struct State {
    /// Clean up (`false`) or Uninstall all (`true`) waiting to be confirmed, with what it would remove.
    pub traces: Option<(bool, Vec<Trace>)>,
    /// "Take logins along" for the next export. Off again whenever the window is opened.
    pub logins: bool,
    /// The diagnosis, while it is looked at.
    pub diagnosis: Option<String>,
}

/// How wide a text on a button is, without the button's edges.
fn text_width(ui: &egui::Ui, text: &str) -> f32 {
    ui.painter().layout_no_wrap(text.to_string(), TextStyle::Button.resolve(ui.style()), Color32::PLACEHOLDER).size().x
}

/// A name and what belongs to it, `width` wide: beside it, behind a column of `names` points – or below it, where the
/// window is too narrow.
fn row(ui: &mut egui::Ui, name: &str, names: f32, width: f32, add: impl FnOnce(&mut egui::Ui)) {
    let gap = ui.spacing().item_spacing.x;
    if names + gap + width > ui.available_width() {
        ui.label(name);
        ui.horizontal_wrapped(add);
        return;
    }
    // All rows are as high as a choice from the start, so that the names stand in their middle.
    let size = egui::vec2(ui.available_width(), TextStyle::Button.resolve(ui.style()).size + 16.0);
    ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
        let left = ui.cursor().min.x;
        ui.label(name);
        ui.add_space((left + names + gap - ui.cursor().min.x).max(0.0));
        add(ui);
    });
}

/// One of several values and their labels, side by side in one frame – or as single buttons that wrap, where the window is
/// too narrow for that.
fn choice(ui: &mut egui::Ui, name: &str, names: f32, values: &[(&str, String)], chosen: &mut String) {
    let width = values.iter().map(|(_, label)| text_width(ui, label) + 24.0).sum::<f32>() + 4.0;
    let fits = width <= ui.available_width();
    row(ui, name, names, width, |ui| {
        let now = values.iter().position(|(value, _)| value == chosen);
        if fits {
            let labels: Vec<_> = values.iter().map(|(_, label)| (label.clone(), None)).collect();
            // `usize::MAX`: a value that is none of these; then nothing is marked.
            if let Some(i) = ui::segmented(ui, values[0].0, &labels, now.unwrap_or(usize::MAX)).0 {
                *chosen = values[i].0.to_string();
            }
            return;
        }
        for (i, (value, label)) in values.iter().enumerate() {
            if ui.selectable_label(now == Some(i), label).clicked() {
                *chosen = value.to_string();
            }
        }
    });
}

/// "Report a problem": GitHub's form for a new issue, with the versions filled in. The browser opens it, and only there it is
/// sent – by the user.
fn report_address(library: &Library) -> Option<String> {
    let repository = kit::manifest::Manifest::parse(crate::META.manifest).ok()?.repository?;
    let body = t!("help.report.body", versions = crate::diagnosis::versions(library, &crate::system::windows_version()));
    Some(format!("https://github.com/{repository}/issues/new?body={}", kit::http::encode(&body)))
}

impl App {
    pub(super) fn settings_page(&mut self, ui: &mut egui::Ui, library: &Library) {
        let ctx = ui.ctx().clone();
        let language = i18n::language();
        ui::heading(ui, t!("gear.title"));
        ui.add_space(6.0);

        ui::section(ui, &t!("gear.look"), "look", |ui| self.look_section(ui));

        ui::section(ui, &t!("settings.start"), "start", |ui| {
            self.own_switches(ui, library);
            ui.add_space(6.0);
            self.updates_part(ui, library);
            ui.add_space(6.0);
            let mut icon = library.settings.tray_icon;
            if ui::toggle(ui, &mut icon, &t!("gear.tray")).changed() {
                self.ask(Ask::OwnIcon { on: icon });
            }
            ui::hint(ui, t!("gear.tray.text"));
            ui::hint(ui, t!("gear.tray.off"));
            ui.add_space(2.0);
            open_button(ui, t!("gear.tray.open"), "ms-settings:taskbar");
        });

        ui::section(ui, &t!("notify.title"), "notify", |ui| self.notify_section(ui, library));

        ui::section(ui, &t!("gear.backup"), "backup", |ui| {
            ui::hint(ui, t!("gear.backup.text"));
            ui.add_space(2.0);
            // Only if there is one to take along. An older agent would not ask and take them all: first the restart.
            let with: Vec<&str> = library.programs.iter().filter(|e| known::logins(e.id()).is_some()).map(|e| e.manifest.name.get(&language)).collect();
            if !with.is_empty() {
                ui::toggle(ui, &mut self.settings.logins, &t!("gear.backup.logins", names = with.join(", ")));
                ui::hint(ui, t!("gear.backup.logins.hint"));
                ui.add_space(2.0);
            }
            let free = !self.picking.load(Ordering::SeqCst);
            ui.horizontal_wrapped(|ui| {
                if ui.add_enabled(free && self.older_agent != Some(true), egui::Button::new(t!("gear.export"))).clicked() {
                    self.pick_file(&ctx, library, true);
                }
                if ui.add_enabled(free, egui::Button::new(t!("gear.import"))).clicked() {
                    self.pick_file(&ctx, library, false);
                }
            });
            self.import_plan(ui);
        });

        ui::section(ui, &t!("gear.toolbox"), "toolbox", |ui| {
            ui.horizontal_wrapped(|ui| {
                open_button(ui, t!("page.open_folder"), &library.folder.to_string_lossy());
                let log = library.data.join("log.txt");
                if log.exists() {
                    open_button(ui, t!("page.open_log"), &log.to_string_lossy());
                }
                if ui.button(t!("toolbox.restart")).clicked() {
                    self.ask(Ask::RestartToolbox);
                }
                // Both at once, like the entries of the tray menu.
                if ui.button(t!("gear.quit")).clicked() {
                    self.ask(Ask::Quit { all: false });
                }
                if ui.button(t!("gear.quit.all")).clicked() {
                    self.ask(Ask::Quit { all: true });
                }
            });
        });

        ui::section(ui, &t!("help.title"), "help", |ui| self.help_section(ui, library));

        ui::section(ui, &t!("gear.remove"), "remove", |ui| {
            ui::hint(ui, t!("gear.remove.text"));
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                if ui.button(t!("gear.clean_up")).clicked() {
                    self.settings.traces = None;
                    self.ask(Ask::Traces { everything: false });
                }
                if ui.button(t!("gear.uninstall")).clicked() {
                    self.settings.traces = None;
                    self.ask(Ask::Traces { everything: true });
                }
            });
            self.trace_list(ui, library);
        });

        ui::section_folded(ui, &t!("settings.developer"), "developer", false, |ui| self.developer_section(ui, library));

        ui.add_space(10.0);
        ui::hint(ui, t!("gear.version", version = crate::META.version));
        ui.add_space(10.0);
    }

    /// Theme, language and size; a change counts at once, everywhere.
    fn look_section(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let Some(mut look) = self.look.clone() else { return };
        let (theme, language, size) = (t!("gear.theme"), t!("gear.language"), t!("gear.zoom", percent = (look.zoom * 100.0).round()));
        // Measured with 100 %, so that nothing moves while the size changes.
        let names = [&theme, &language, &t!("gear.zoom", percent = 100)].map(|name| text_width(ui, name)).into_iter().fold(0.0, f32::max).ceil();

        let themes = [("dark", t!("gear.theme.dark")), ("light", t!("gear.theme.light")), ("system", t!("gear.theme.system"))];
        choice(ui, &theme, names, &themes, &mut look.theme);
        let languages: Vec<_> = i18n::LANGUAGES.iter().map(|(code, name)| (*code, name.to_string())).collect();
        choice(ui, &language, names, &languages, &mut look.language);

        let spacing = ui.spacing();
        let (edges, gaps) = (6.0 * spacing.button_padding.x, 2.0 * spacing.item_spacing.x);
        let buttons = ["−", "+", &t!("gear.zoom.reset")].map(|label| text_width(ui, label)).iter().sum::<f32>() + edges + gaps;
        row(ui, &size, names, buttons, |ui| {
            let (smaller, larger) = (ui.button("−"), ui.button("+"));
            named(ui, &smaller, Role::Button, &t!("settings.smaller"));
            named(ui, &larger, Role::Button, &t!("settings.larger"));
            if smaller.clicked() {
                ctx.set_zoom_factor((look.zoom - 0.1).max(0.5));
            }
            if larger.clicked() {
                ctx.set_zoom_factor((look.zoom + 0.1).min(3.0));
            }
            if ui.button(t!("gear.zoom.reset")).clicked() {
                ctx.set_zoom_factor(1.0);
            }
        });
        ui::hint(ui, t!("gear.zoom.hint"));
        if Some(&look) != self.look.as_ref() {
            self.look = Some(look);
            self.look_changed(&ctx);
        }
    }

    /// "Update" for the Toolbox itself (DESIGN.md 9) – while it runs, how far it is; for a copy built on this PC the hint
    /// to run `build.ps1` instead; nothing if its manifest names no source.
    fn own_update(&mut self, ui: &mut egui::Ui, library: &Library) {
        let Ok(manifest) = kit::manifest::Manifest::parse(crate::META.manifest) else { return };
        ui.horizontal_wrapped(|ui| match (Target::of(&manifest, &library.folder).updatable(), library.updating.get(library::OWN_ID)) {
            (_, Some(step)) => {
                ui.spinner();
                muted_label(ui, facts::step_text(step));
            }
            (Updatable::Yes, None) => {
                let free = library.updating.is_empty();
                if ui.add_enabled(free, egui::Button::new(t!("settings.update"))).on_hover_text(t!("update.button.hint")).clicked() {
                    self.ask(Ask::Update { id: library::OWN_ID.into() });
                }
            }
            (Updatable::Built, None) => muted_label(ui, t!("update.built")),
            (Updatable::No, None) => {}
        });
    }

    /// "Look for updates", "Check now", and updating the Toolbox itself.
    fn updates_part(&mut self, ui: &mut egui::Ui, library: &Library) {
        let mut on = library.settings.update_check;
        if ui::toggle(ui, &mut on, &t!("updates.switch")).changed() {
            self.ask(Ask::CheckByItself { on });
        }
        ui::hint(ui, t!("updates.switch.hint"));
        ui.add_space(2.0);
        ui.horizontal_wrapped(|ui| {
            let free = !library.checking && library.updating.is_empty();
            if ui.add_enabled(free, egui::Button::new(t!("updates.check"))).on_hover_text(t!("updates.check.hint")).clicked() {
                self.ask(Ask::Check);
            }
            if library.checking {
                ui.spinner();
                muted_label(ui, t!("updates.checking"));
            } else if !library.looked.is_empty() {
                muted_label(ui, t!("updates.looked", at = library.looked));
            }
        });
        self.own_update(ui, library);
    }

    /// The switches for Windows notifications, all off by themselves.
    fn notify_section(&mut self, ui: &mut egui::Ui, library: &Library) {
        let s = &library.settings;
        let switch = |ui: &mut egui::Ui, on: bool, text: String, what: Notify| {
            let mut on = on;
            if ui::toggle(ui, &mut on, &text).changed() {
                self.ask(Ask::Notify { what, on });
            }
        };
        ui::hint(ui, t!("notify.text"));
        ui.add_space(4.0);
        switch(ui, s.notify_answers, t!("notify.answers"), Notify::Answers);
        ui::hint(ui, t!("notify.answers.hint"));
        ui.add_space(4.0);
        switch(ui, s.notify_alarms, t!("notify.alarms"), Notify::Alarms);
        ui::hint(ui, t!("notify.alarms.hint"));
        // A plain exe does not say how it ended.
        let programs: Vec<&Entry> = library.programs.iter().filter(|e| e.kind == Kind::Kit).collect();
        if !programs.is_empty() {
            ui.add_space(4.0);
            ui.label(t!("notify.programs"));
            for e in programs {
                let on = s.notify_programs.iter().any(|id| id == e.id());
                switch(ui, on, e.manifest.name.get(&i18n::language()).to_string(), Notify::Program(e.id().into()));
            }
        }
    }

    /// What the Toolbox sends (nothing), and the two ways to get help.
    fn help_section(&mut self, ui: &mut egui::Ui, library: &Library) {
        ui::hint(ui, t!("help.privacy"));
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            if ui.button(t!("help.diagnosis")).on_hover_text(t!("help.diagnosis.hint")).clicked() {
                self.ask(Ask::Diagnosis);
            }
            if let Some(address) = report_address(library) {
                let button = ui.button(t!("help.report"));
                ui::link_target(&button, address.split('?').next().unwrap_or_default());
                if button.on_hover_text(t!("help.report.hint")).clicked() {
                    facts::open(address.into());
                }
            }
            // Only in a release: a build of one's own has none.
            let licenses = library.folder.join("THIRD-PARTY-NOTICES.txt");
            if licenses.is_file() {
                open_button(ui, t!("help.licenses"), &licenses.to_string_lossy());
            }
        });
        let Some(text) = &self.settings.diagnosis else { return };
        ui.add_space(4.0);
        ui.label(t!("help.diagnosis.look"));
        ui.add_space(2.0);
        egui::Frame::new().fill(ui::card_fill(ui)).corner_radius(5.0).inner_margin(8.0).show(ui, |ui| {
            egui::ScrollArea::both().id_salt("diagnosis").max_height(220.0).auto_shrink([false, true]).show(ui, |ui| {
                ui.add(egui::Label::new(RichText::new(text).small().monospace()).extend());
            });
        });
        let mut close = false;
        ui.horizontal_wrapped(|ui| {
            if ui::button(ui, &t!("help.copy"), Rank::Primary).clicked() {
                ui.ctx().copy_text(text.clone());
                self.toast.show(t!("toast.copied"), false);
            }
            close = ui.button(t!("help.close")).clicked();
        });
        if close {
            self.settings.diagnosis = None;
        }
    }

    /// The Toolbox's own "Start with Windows" and "Show in the Start menu" – each also says when Windows switched it
    /// off or when it belongs to another copy.
    fn own_switches(&mut self, ui: &mut egui::Ui, library: &Library) {
        let own = &library.own;
        let mut on = own.autostart_on();
        if ui::toggle(ui, &mut on, &t!("gear.autostart")).on_hover_text(t!("gear.autostart.hint")).changed() {
            self.ask(Ask::OwnAutostart { on });
        }
        match (own.autostart.state, own.autostart.target.as_ref()) {
            (Autostart::DisabledByWindows, Some(_)) if own.autostart_is_mine() => {
                warning(ui, t!("page.autostart.disabled"));
            }
            (Autostart::On | Autostart::DisabledByWindows, Some(other)) if !own.autostart_is_mine() => {
                ui::hint(ui, t!("page.autostart.elsewhere", file = other.display()));
            }
            _ => {}
        }
        let mut shown = own.shortcut_on();
        if ui::toggle(ui, &mut shown, &t!("gear.start_menu")).changed() {
            self.ask(Ask::StartMenu { on: shown });
        }
        if let Some(other) = own.shortcut.as_ref().filter(|_| !own.shortcut_is_mine()) {
            ui::hint(ui, t!("gear.start_menu.elsewhere", file = other.display()));
        }
    }

    /// What Clean up or Uninstall all found – listed before anything is removed (DESIGN.md 9).
    fn trace_list(&mut self, ui: &mut egui::Ui, library: &Library) {
        let Some((everything, traces)) = &self.settings.traces else { return };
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
        // This list is the question: no dialog on top of it.
        let (mut close, mut go) = (false, false);
        ui.horizontal_wrapped(|ui| {
            let label = if *everything { t!("gear.uninstall.do") } else { t!("gear.clean_up.do") };
            if (*everything || !traces.is_empty()) && ui::button(ui, &label, Rank::Danger).clicked() {
                go = true;
            }
            if cancel_button(ui, &label).clicked() {
                close = true;
            }
        });
        if go {
            let ask = if *everything { Ask::Uninstall } else { Ask::CleanUp { traces: traces.clone() } };
            self.ask(ask);
        }
        if go || close {
            self.settings.traces = None;
        }
    }
}
