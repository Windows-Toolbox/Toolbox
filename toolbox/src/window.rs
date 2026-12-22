//! The window role (DESIGN.md 8): tabs per category, the programs of the tab on the left, the chosen program's
//! page on the right – inside the Toolbox's frame (status, start/stop, folder). A process of its own that exists
//! only while the window is open.
//!
//! What it shows comes from the agent (the library, pushed on every change) and, for a kit program, from the
//! program itself (its page). What the user does goes back the same two ways. No code of any program runs here.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use eframe::egui::{self, RichText, ViewportCommand};
use kit::app::{Look, WORKERS_OFF};
use kit::autostart::State as Autostart;
use kit::ipc::{self, Conn};
use kit::manifest::Kind;
use kit::page::Page;
use kit::proto::{Command, PROTOCOL, State, ToolboxHello, Want};
use kit::ui::{self, PageView, Toast, WindowPlace};
use kit::{app, i18n, process, t};

use crate::backup::Plan;
use crate::catalog::Offer;
use crate::library::{self, Added, Conflict, Entry, Library, Problem, Target, Updatable, Updating};
use crate::system::Trace;
use crate::talk::{Ask, Tell};

mod catalog;
mod gear;
mod import;
mod link;
mod list;
mod program;

use link::page_hello;
use list::{category, category_label, tabs};
use program::update_button;

const TITLE: &str = crate::NAME;

/// The connection to the kit program whose page is shown.
#[derive(Default)]
struct PageLink {
    /// The program's id; empty while no kit program's page is shown.
    id: String,
    /// Counts the connections made: a reader thread whose number is no longer the current one keeps quiet.
    serial: u64,
    conn: Option<Arc<Conn>>,
    page: Option<Page>,
    connecting: bool,
    /// When the connection ended or could not be made.
    lost: Option<Instant>,
    /// Attempts in a row that brought no page.
    tries: u32,
}

/// What the reader threads hand to the window.
#[derive(Default)]
struct Shared {
    library: Option<Arc<Library>>,
    /// The agent asked the window to come to the front – on this program's page if given.
    show: Option<Option<String>>,
    toasts: Vec<(String, bool)>,
    added: Option<Added>,
    /// The list of "Get programs" arrived.
    catalog: Option<Result<Vec<Offer>, String>>,
    /// What an import would do.
    plan: Option<Result<Plan, String>>,
    /// What Clean up / Uninstall all found.
    traces: Option<(bool, Vec<Trace>)>,
    /// Settings were imported: language, theme and zoom come from the library again.
    imported: bool,
    /// The agent is gone or said `bye`.
    closed: bool,
    page: PageLink,
}

fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(|e| e.into_inner())
}

struct App {
    shared: Arc<Mutex<Shared>>,
    agent: Arc<Conn>,
    /// Language, theme and zoom. While the window is open it is the one place they are changed, so it never
    /// takes them back from the agent – only the first library sets them.
    look: Option<Look>,
    /// The zoom changed; the agent hears about it once it stands still (a file is written for it).
    zoom_changed: Option<Instant>,
    /// The zoom before rounding, while Ctrl + wheel turns it.
    zoom_exact: f32,
    /// The program whose page is shown.
    selected: Option<String>,
    /// A program to select as soon as the library knows it (`show <id>`, a start with an id).
    wanted: Option<String>,
    /// The category whose programs are listed.
    tab: String,
    /// The Toolbox's own settings are shown instead of a program's page.
    gear: bool,
    view: PageView,
    /// The program whose page `view` draws.
    viewed: Option<(String, Kind)>,
    toast: Toast,
    /// "Add program…" found programs that are on the list already, from another folder.
    conflicts: Vec<Conflict>,
    /// The folder dialog is open.
    picking: Arc<AtomicBool>,
    /// "Get programs" is open in the gear …
    catalog_open: bool,
    /// … with this list – `None` while it loads.
    catalog: Option<Result<Vec<Offer>, String>>,
    /// An import waiting to be confirmed (or why the chosen file cannot be imported).
    plan: Option<Result<Plan, String>>,
    /// Clean up (`false`) or Uninstall all (`true`) waiting to be confirmed, with what it would remove.
    traces: Option<(bool, Vec<Trace>)>,
    first_frame: bool,
}

fn muted_label(ui: &mut egui::Ui, text: impl Into<String>) {
    let color = ui::muted(ui);
    ui.label(RichText::new(text).color(color));
}

/// A button that opens a file, a folder or an address – the bottom bar shows which while the mouse is over it.
fn open_button(ui: &mut egui::Ui, label: String, target: &str) {
    let button = ui.button(label);
    ui::link_target(&button, target);
    if button.clicked() {
        process::open(target);
    }
}

impl App {
    fn ask(&self, ask: Ask) {
        let _ = self.agent.send(&ask);
    }

    fn select(&mut self, entry: &Entry) {
        self.selected = Some(entry.id().to_string());
        self.tab = category(entry).to_string();
        self.gear = false;
    }

    /// A new language, theme or zoom: applied here at once, told to the agent (which tells every running
    /// program) and to the program whose page is shown.
    fn look_changed(&mut self, ctx: &egui::Context) {
        let Some(look) = &self.look else { return };
        ui::theme(ctx, &look.theme, look.zoom);
        i18n::set_language(&look.language);
        self.ask(Ask::Look { language: look.language.clone(), theme: look.theme.clone(), zoom: look.zoom });
        if let Some(conn) = &lock(&self.shared).page.conn {
            let _ = conn.send(&Command::Hello(page_hello(look)));
        }
    }

    /// Ctrl + wheel and Ctrl + plus / minus / 0 change the zoom.
    fn zoom(&mut self, ctx: &egui::Context) {
        let Some(look) = &mut self.look else { return };
        let turned = ctx.input(|i| i.zoom_delta());
        if turned != 1.0 {
            self.zoom_exact = (self.zoom_exact * turned).clamp(0.5, 3.0);
            // In steps of 5 %, so the number is one a person would choose.
            let step = (self.zoom_exact * 20.0).round() / 20.0;
            if (step - ctx.zoom_factor()).abs() > 0.001 {
                ctx.set_zoom_factor(step);
            }
        }
        let now = ctx.zoom_factor();
        if (now - look.zoom).abs() > 0.001 {
            look.zoom = now;
            self.zoom_changed = Some(Instant::now());
            self.toast.show(t!("toast.zoom", percent = (now * 100.0).round()), false);
        }
        if turned == 1.0 {
            self.zoom_exact = now;
        }
        const STILL: Duration = Duration::from_millis(400);
        match self.zoom_changed {
            Some(at) if at.elapsed() >= STILL => {
                self.zoom_changed = None;
                self.look_changed(ctx);
            }
            Some(at) => ctx.request_repaint_after(STILL - at.elapsed()),
            None => {}
        }
    }

    /// Takes what the reader threads brought. `None` until the first library is there.
    fn take_news(&mut self, ctx: &egui::Context) -> Option<(Arc<Library>, Option<(String, Page)>, bool)> {
        let mut s = lock(&self.shared);
        if s.closed {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        for (text, error) in s.toasts.drain(..) {
            self.toast.show(text, error);
        }
        let show = s.show.take();
        let added = s.added.take();
        if let Some(catalog) = s.catalog.take() {
            self.catalog = Some(catalog);
        }
        if let Some(plan) = s.plan.take() {
            self.plan = Some(plan);
        }
        if let Some(traces) = s.traces.take() {
            self.traces = Some(traces);
        }
        if std::mem::take(&mut s.imported) {
            self.look = None;
        }
        let library = s.library.clone()?;
        // The page together with the program it belongs to: for one frame after another program was chosen, the
        // old one's page is still here and must not be drawn under the new one's name.
        let page = s.page.page.clone().map(|page| (s.page.id.clone(), page));
        let page_failed = s.page.conn.is_none() && !s.page.connecting && s.page.tries >= 3;
        drop(s);

        if self.look.is_none() {
            let settings = &library.settings;
            self.look = Some(Look { language: settings.language.clone(), theme: settings.theme.clone(), zoom: settings.zoom });
            self.zoom_exact = settings.zoom;
            ui::theme(ctx, &settings.theme, settings.zoom);
            i18n::set_language(&settings.language);
        }
        if let Some(id) = show {
            ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(ViewportCommand::Focus);
            self.wanted = id.or(self.wanted.take());
        }
        if let Some(added) = added {
            self.added(added);
        }
        if let Some(entry) = self.wanted.as_ref().and_then(|id| library.programs.iter().find(|e| e.id() == id)) {
            self.select(entry);
            self.wanted = None;
        }
        // The selection must be a program of the shown tab; the tab must exist.
        let in_tab = |e: &&Entry| category(e) == self.tab;
        if !self.selected.as_ref().is_some_and(|id| library.programs.iter().filter(in_tab).any(|e| e.id() == id)) {
            let first_tab = tabs(&library).first().map(|t| t.to_string());
            let in_first_tab = |e: &&Entry| Some(category(e)) == first_tab.as_deref();
            match library.programs.iter().find(in_tab).or_else(|| library.programs.iter().find(in_first_tab)) {
                Some(entry) => {
                    self.selected = Some(entry.id().to_string());
                    self.tab = category(entry).to_string();
                }
                None => self.selected = None,
            }
        }
        Some((library, page, page_failed))
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.frame(ui);
    }

    /// The window closes: what is still being typed goes where it belongs.
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.turn_to(None);
    }
}

impl App {
    /// One frame: everything the window shows. Needs no window – a test draws it into memory.
    fn frame(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        if self.first_frame {
            self.first_frame = false;
            ui::use_program_icon();
        }
        ui::focus_frame(&ctx);
        let Some((library, page, page_failed)) = self.take_news(&ctx) else {
            egui::CentralPanel::default().show(ui, |ui| ui.spinner());
            return;
        };
        self.zoom(&ctx);
        let language = i18n::language();

        let tabs = tabs(&library);

        // Like the editor's module bar: the categories on the left, the Toolbox's own settings on the right.
        egui::Panel::top("tabs").show(ui, |ui| {
            ui.add_space(3.0);
            ui.spacing_mut().item_spacing.x = 4.0;
            let (gear, tab) = (self.gear, self.tab.clone());
            let (tab_clicked, gear_clicked) = egui::Sides::new().show(
                ui,
                |ui| {
                    let mut clicked = None;
                    for key in &tabs {
                        if ui::bar_button(ui, category_label(key, &library, &language), !gear && tab == *key).clicked() {
                            clicked = Some(key.to_string());
                        }
                    }
                    clicked
                },
                |ui| ui::bar_button(ui, t!("tray.settings"), gear).on_hover_text(t!("gear.title")).clicked(),
            );
            if let Some(key) = tab_clicked {
                self.tab = key;
                self.gear = false;
            }
            if gear_clicked {
                self.gear = !self.gear;
            }
            ui.add_space(3.0);
        });

        // Like the editor's status line. Left, like a browser's status bar: what the button under the mouse opens –
        // otherwise the last message. Right: how many programs run, the size, the version.
        egui::Panel::bottom("bar").show(ui, |ui| {
            egui::Sides::new().shrink_left().truncate().show(
                ui,
                |ui| match ui::hovered_target(&ctx) {
                    Some(target) => muted_label(ui, target),
                    None => self.toast.ui(ui),
                },
                |ui| {
                    // From the right edge leftwards.
                    muted_label(ui, format!("v{}", crate::META.version));
                    ui.separator();
                    ui.label(t!("gear.zoom", percent = (ctx.zoom_factor() * 100.0).round()));
                    if !library.programs.is_empty() {
                        ui.separator();
                        let running = library.programs.iter().filter(|e| e.run.running == Some(true)).count();
                        ui.label(t!("bar.running", running = running, all = library.programs.len()));
                    }
                },
            );
        });

        if !library.programs.is_empty() {
            egui::Panel::left("programs").default_size(210.0).show(ui, |ui| {
                egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    ui.add_space(4.0);
                    let mut clicked = None;
                    for entry in library.programs.iter().filter(|e| category(e) == self.tab) {
                        let (dot, color) = match (entry.run.crashed, entry.run.running) {
                            (true, _) => ("⚠", ui::bad(ui)),
                            (_, Some(true)) => ("●", ui::health_color(ui, entry.run.state)),
                            _ => ("○", ui::muted(ui)),
                        };
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(dot).color(color));
                            let chosen = !self.gear && self.selected.as_deref() == Some(entry.id());
                            if ui.selectable_label(chosen, entry.manifest.name.get(&language)).clicked() {
                                clicked = Some(entry);
                            }
                        });
                    }
                    if let Some(entry) = clicked {
                        self.select(entry);
                    }
                });
            });
        }

        let shown = if self.gear { None } else { self.selected.as_ref().and_then(|id| library.programs.iter().find(|e| e.id() == id)) };
        self.turn_to(shown);
        egui::CentralPanel::default().show(ui, |ui| {
            ui::page_scroll(ui, |ui| match shown {
                _ if self.gear => self.gear_page(ui, &library),
                Some(entry) => self.program_page(ui, entry, &library, page.as_ref().filter(|(id, _)| id == entry.id()).map(|(_, page)| page), page_failed),
                None => self.welcome(ui, &library),
            });
        });

        self.keep_page(&ctx, shown.filter(|e| e.kind == Kind::Kit));
    }
}

/// The app as eframe runs it: it also remembers the window's place, in `data\window.json`. That file is the window's
/// alone; `settings.json` belongs to the agent.
struct Placed {
    app: App,
    place: WindowPlace,
}

impl eframe::App for Placed {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.place.note(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.app.ui(ui, frame);
    }

    /// The window closes, also because the agent has ended.
    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        self.app.on_exit(gl);
        self.place.write();
    }
}

/// Runs the window until it is closed. `wanted`: the program whose page it opens on.
pub fn run(wanted: Option<String>) {
    // The window lives on what the agent tells it; the agent started it.
    let Ok(agent) = ipc::connect(crate::PIPE) else {
        return app::log("the window was started without an agent");
    };
    let (viewport, place) = ui::viewport_remembered(TITLE, [980.0, 640.0], &app::data_dir().join("window.json"));
    let viewport = viewport.with_min_inner_size([640.0, 400.0]);

    let options = eframe::NativeOptions { viewport, renderer: eframe::Renderer::Glow, ..Default::default() };
    let result = eframe::run_native(
        TITLE,
        options,
        Box::new(move |cc| {
            let ctx = cc.egui_ctx.clone();
            place.settle(&ctx);
            let shared = Arc::new(Mutex::new(Shared::default()));
            let (first, has_first) = std::sync::mpsc::channel::<()>();
            let _ = agent.send(&Ask::Window);
            {
                let (agent, shared, ctx) = (agent.clone(), shared.clone(), ctx.clone());
                std::thread::spawn(move || {
                    while let Some(tell) = agent.read::<Tell>() {
                        let mut s = lock(&shared);
                        match tell {
                            Tell::Library(library) => {
                                s.library = Some(Arc::new(library));
                                let _ = first.send(());
                            }
                            Tell::Toast { text, error } => s.toasts.push((text, error)),
                            Tell::Added(added) => s.added = Some(added),
                            Tell::Catalog { offers } => s.catalog = Some(offers),
                            Tell::Plan(plan) => s.plan = Some(plan),
                            Tell::Traces { everything, traces } => s.traces = Some((everything, traces)),
                            Tell::Imported => s.imported = true,
                            Tell::Show { id } => s.show = Some(id),
                            Tell::Bye => break,
                            Tell::Unknown => continue,
                        }
                        drop(s);
                        ctx.request_repaint();
                    }
                    lock(&shared).closed = true;
                    ctx.request_repaint();
                });
            }
            // The library arrives within milliseconds; waiting for it lets the very first frame have the right
            // theme, instead of a dark flash in a light window.
            let _ = has_first.recv_timeout(Duration::from_millis(500));
            ui::theme(&ctx, "dark", 1.0);
            let app = App {
                shared,
                agent,
                look: None,
                zoom_changed: None,
                zoom_exact: 1.0,
                selected: None,
                wanted,
                tab: String::new(),
                gear: false,
                view: PageView::default(),
                viewed: None,
                toast: Toast::default(),
                conflicts: vec![],
                picking: Arc::new(AtomicBool::new(false)),
                catalog_open: false,
                catalog: None,
                plan: None,
                traces: None,
                first_frame: true,
            };
            Ok(Box::new(Placed { app, place }))
        }),
    );
    if let Err(e) = result {
        ui::no_window(TITLE, &e);
    }
}

#[cfg(test)]
mod tests;
