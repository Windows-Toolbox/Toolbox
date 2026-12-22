//! For developers: "Add program…", the folders on the list, which copies are built here.

use kit::manifest::Text;
use kit::ui::Question;

use super::*;
use crate::library::Missing;

#[derive(Default)]
pub(super) struct State {
    /// The program that is about to be taken off the list: its folder as it stands in the settings, its name. Asked
    /// about first.
    removing: Option<(String, String)>,
}

impl State {
    /// Another place is shown: an open question is not asked again when the user comes back.
    pub fn leave(&mut self) {
        self.removing = None;
    }
}

/// Why this folder shows no program.
pub(super) fn problem(lost: &Missing) -> String {
    let why = match &lost.problem {
        Problem::NotFound => t!("gear.problem.not_found"),
        Problem::Broken(why) => t!("gear.problem.broken", why = why),
        Problem::SameId(name) => t!("gear.problem.same_id", name = name),
        Problem::Script(name) => t!("gear.problem.script", name = name.get(&i18n::language())),
    };
    format!("{} – {why}", lost.folder.display())
}

/// The ✕ of such a folder. A script does not come back onto the list, so its ✕ names no way back.
pub(super) fn remove_lost(ui: &mut egui::Ui, lost: &Missing) -> egui::Response {
    let script = matches!(lost.problem, Problem::Script(_));
    let hint = if script { t!("page.remove.hint.script") } else { t!("page.remove.hint") };
    remove_button(ui, &lost.folder.to_string_lossy(), hint)
}

impl App {
    pub(super) fn developer_section(&mut self, ui: &mut egui::Ui, library: &Library) {
        let ctx = ui.ctx().clone();
        let language = i18n::language();
        ui::hint(ui, t!("gear.programs.text"));
        ui.add_space(2.0);
        self.add_button(ui, &ctx, library);
        ui.add_space(6.0);
        for entry in &library.programs {
            let name = entry.manifest.name.get(&language);
            ui.push_id(&entry.stored, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if remove_button(ui, name, t!("page.remove.hint")).clicked() {
                        self.developer.removing = Some((entry.stored.clone(), name.to_string()));
                    }
                    ui.label(name);
                    muted_label(ui, entry.folder.to_string_lossy());
                });
                if entry.updatable() == Updatable::Built {
                    ui::hint(ui, t!("update.built"));
                }
            });
        }
        // Not on the list as a program, so nothing is lost: at once.
        for lost in &library.missing {
            ui.push_id(&lost.stored, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if remove_lost(ui, lost).clicked() {
                        self.ask(Ask::Remove { stored: lost.stored.clone() });
                    }
                    warning(ui, problem(lost));
                });
            });
        }
        // Gone meanwhile, by another way: nothing is left to ask about.
        self.developer.removing.take_if(|(stored, _)| !library.programs.iter().any(|e| e.stored == *stored));
        if let Some((stored, name)) = &self.developer.removing {
            let question = Question { title: t!("kit.frame.remove.title", name = name), text: t!("kit.frame.remove.text"), yes: t!("kit.frame.remove.yes"), danger: true };
            if let Some(yes) = ui::ask(&ctx, &question) {
                if yes {
                    self.ask(Ask::Remove { stored: stored.clone() });
                }
                self.developer.removing = None;
            }
        }
    }

    /// "Add program…", grey while a file dialog is open.
    pub(super) fn add_button(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, library: &Library) {
        if ui.add_enabled(!self.picking.load(Ordering::SeqCst), egui::Button::new(t!("gear.add"))).clicked() {
            self.add_program(ctx, library);
        }
    }

    /// "Add program…": the folder dialog, on a thread of its own so the window keeps drawing.
    fn add_program(&mut self, ctx: &egui::Context, library: &Library) {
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

    /// What "Add program…" did, as a message – and the questions it left: they are asked on the Overview.
    pub(super) fn added(&mut self, added: Added) {
        let language = i18n::language();
        let names = |list: &[Text]| list.iter().map(|n| n.get(&language)).collect::<Vec<_>>().join(", ");
        let mut said = if !added.added.is_empty() {
            Some((t!("toast.added", names = names(&added.added)), false))
        } else if let Some(why) = added.broken.first() {
            Some((t!("toast.broken", why = why), true))
        } else if !added.conflicts.is_empty() {
            Some((t!("toast.conflict"), false))
        } else if added.known > 0 {
            Some((t!("toast.known"), false))
        } else if added.scripts.is_empty() {
            Some((t!("toast.nothing_found"), true))
        } else {
            None
        };
        if !added.scripts.is_empty() {
            let scripts = t!("toast.script", names = names(&added.scripts));
            // Both in one message: a second one would take the place of the first.
            said = Some(said.map_or_else(|| (scripts.clone(), true), |(text, error)| (format!("{text} · {scripts}"), error)));
        }
        if let Some((text, error)) = said {
            self.toast.show(text, error);
        }
        if !added.conflicts.is_empty() {
            self.home.conflicts = added.conflicts;
            self.place = Place::Overview;
        }
    }
}
