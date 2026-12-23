//! Export and import of all settings.

use super::*;

#[derive(Default)]
pub(super) struct State {
    /// An import waiting to be confirmed (or why the chosen file cannot be imported).
    pub plan: Option<Result<Plan, String>>,
}

impl App {
    /// Export (`save`) or import: the file dialog, on a thread of its own so the window keeps drawing.
    pub(super) fn pick_file(&mut self, ctx: &egui::Context, library: &Library, save: bool) {
        if self.picking.swap(true, Ordering::SeqCst) {
            return;
        }
        self.import.plan = None;
        let start = library.folder.ancestors().nth(2).filter(|p| p.is_dir()).map(|p| p.to_path_buf());
        let title = if save { t!("gear.export.title") } else { t!("gear.import.title") };
        let (agent, picking, ctx, name, logins) = (self.agent.clone(), self.picking.clone(), ctx.clone(), t!("gear.export.file"), self.settings.logins);
        std::thread::spawn(move || {
            let mut dialog = rfd::FileDialog::new().set_title(title).add_filter("Zip", &["zip"]);
            if let Some(start) = start {
                dialog = dialog.set_directory(start);
            }
            let ask = if save { dialog.set_file_name(name).save_file().map(|file| Ask::Export { file, logins }) } else { dialog.pick_file().map(|file| Ask::ImportCheck { file }) };
            if let Some(ask) = ask {
                let _ = agent.send(&ask);
            }
            picking.store(false, Ordering::SeqCst);
            ctx.request_repaint();
        });
    }

    /// An import waiting to be confirmed: what it takes over, what it leaves out. This list is the question: no dialog on
    /// top of it.
    pub(super) fn import_plan(&mut self, ui: &mut egui::Ui) {
        let language = i18n::language();
        let names = |list: &[kit::manifest::Text]| list.iter().map(|n| n.get(&language).to_string()).collect::<Vec<_>>().join(", ");
        let mut answer = None;
        match &self.import.plan {
            None => return,
            Some(Err(why)) => {
                ui.add_space(4.0);
                warning(ui, t!("toast.import_failed", why = why));
                if cancel_button(ui, &t!("gear.import.do")).clicked() {
                    answer = Some(None);
                }
            }
            Some(Ok(plan)) => {
                ui.add_space(4.0);
                ui.label(t!("gear.import.plan", file = plan.file.display()));
                if plan.toolbox {
                    ui.label(format!("• {}", t!("gear.import.toolbox")));
                }
                if !plan.programs.is_empty() {
                    ui.label(format!("• {}", t!("gear.import.programs", names = names(&plan.programs))));
                }
                if !plan.skipped.is_empty() {
                    muted_label(ui, t!("gear.import.skipped", names = names(&plan.skipped)));
                }
                if plan.without_logins {
                    muted_label(ui, t!("gear.import.without_logins"));
                }
                let something = plan.toolbox || !plan.programs.is_empty();
                ui::hint(ui, if something { t!("gear.import.replace") } else { t!("gear.import.nothing") });
                ui.horizontal_wrapped(|ui| {
                    if something && ui.button(t!("gear.import.do")).clicked() {
                        answer = Some(Some(plan.file.clone()));
                    }
                    if cancel_button(ui, &t!("gear.import.do")).clicked() {
                        answer = Some(None);
                    }
                });
            }
        }
        if let Some(file) = answer {
            self.import.plan = None;
            if let Some(file) = file {
                self.ask(Ask::Import { file });
            }
        }
    }
}
