//! The window role (DESIGN.md 8): the bar at the left with the places to go – Overview, the programs in their groups,
//! "Get programs", settings – and the chosen place beside it. A process of its own that exists only while the window is
//! open.
//!
//! What it shows comes from the agent (the library, pushed on every change) and, for a kit program, from the
//! program itself (its page). What the user does goes back the same two ways. No code of any program runs here.

use std::path::Path;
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
use windows_sys::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};

use crate::backup::Plan;
use crate::catalog::Offer;
use crate::groups;
use crate::library::{self, Added, Conflict, Entry, Library, Problem, Target, Updatable, Updating};
use crate::system::Trace;
use crate::talk::{Ask, Tell};

mod developer;
mod facts;
mod get;
mod home;
mod import;
mod link;
mod program;
mod settings;
mod side;

use link::{PageLink, page_hello};

const TITLE: &str = crate::NAME;
/// How large the window opens (points) until it remembers a place of its own, and how small it can be made.
const SIZE: [f32; 2] = [1000.0, 660.0];
const SMALLEST: [f32; 2] = [640.0, 400.0];

/// What the window shows beside the bar at the left.
#[derive(Clone, Debug, PartialEq)]
enum Place {
    Overview,
    /// The page of the program with this id.
    Program(String),
    Get,
    Settings,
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
    /// "Copy diagnosis…": the text.
    diagnosis: Option<String>,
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
    place: Place,
    /// A program to go to as soon as a library is there (`show <id>`, a start with an id).
    wanted: Option<String>,
    /// The agent is of an older build than this window (`agent_is_older`) – looked at once, with the first library.
    older_agent: Option<bool>,
    toast: Toast,
    /// A file dialog is open.
    picking: Arc<AtomicBool>,
    side: side::State,
    home: home::State,
    program: program::State,
    get: get::State,
    settings: settings::State,
    import: import::State,
    developer: developer::State,
    first_frame: bool,
    /// The window lay in the taskbar when it was last looked at.
    minimised: bool,
}

/// Is the agent with this process id of an older build than the window, whose exe is `exe`? After `build.ps1` or an
/// update the old agent runs on from the exe that was put aside, and opens its windows with the new one (the head of
/// `talk.rs`). 0: an agent from before it said its id. A version would not tell: a rebuilt one has the same.
fn agent_is_older(pid: u32, exe: &Path) -> bool {
    pid == 0 || process::runs_from(pid, exe) == Some(false)
}

fn muted_label(ui: &mut egui::Ui, text: impl Into<String>) {
    let color = ui::muted(ui);
    ui.label(RichText::new(text).color(color));
}

/// Something to look after, in one line.
fn warning(ui: &mut egui::Ui, text: impl AsRef<str>) {
    ui::status_line(ui, ui::Shape::Diamond, ui::Tone::Warn, text.as_ref());
}

/// What a screen reader calls a button, where its label alone does not say enough: "✕", or "Start" on one of many cards.
fn named(ui: &egui::Ui, button: &egui::Response, role: egui::Role, name: &str) {
    button.widget_info(|| egui::WidgetInfo::labeled(role, ui.is_enabled() && button.enabled(), name));
}

/// The ✕ that takes `what` off the list. `hint` says what that means, and whether there is a way back.
fn remove_button(ui: &mut egui::Ui, what: &str, hint: String) -> egui::Response {
    let button = ui.small_button("✕").on_hover_text(hint);
    named(ui, &button, egui::Role::Button, &format!("{what}: {}", t!("page.remove")));
    button
}

/// "Cancel" for what the button `what` would do. An import and a clean-up may both wait in the settings at the same time.
fn cancel_button(ui: &mut egui::Ui, what: &str) -> egui::Response {
    let button = ui.button(t!("gear.cancel"));
    named(ui, &button, egui::Role::Button, &format!("{what}: {}", t!("gear.cancel")));
    button
}

/// A button that opens a file, a folder or an address – the bottom bar shows which while the mouse is over it.
fn open_button(ui: &mut egui::Ui, label: String, target: &str) {
    let button = ui.button(label);
    ui::link_target(&button, target);
    if button.clicked() {
        facts::open(target.into());
    }
}

impl App {
    /// `wanted`: the program whose page it opens on, else the Overview.
    fn new(shared: Arc<Mutex<Shared>>, agent: Arc<Conn>, wanted: Option<String>) -> Self {
        Self {
            shared,
            agent,
            look: None,
            zoom_changed: None,
            zoom_exact: 1.0,
            place: Place::Overview,
            wanted,
            older_agent: None,
            toast: Toast::default(),
            picking: Arc::default(),
            side: Default::default(),
            home: Default::default(),
            program: Default::default(),
            get: Default::default(),
            settings: Default::default(),
            import: Default::default(),
            developer: Default::default(),
            first_frame: true,
            minimised: false,
        }
    }

    fn ask(&self, ask: Ask) {
        let _ = self.agent.send(&ask);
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

    /// What must not wait for the window to be drawn: eframe does not draw a minimised one, it only calls `logic`. The
    /// agent has ended – or it asks the window to come back. And since when a program warns (`home::State::note`).
    fn hear(&mut self, ctx: &egui::Context) {
        let minimised = ctx.input(|i| i.viewport().minimized) == Some(true);
        if std::mem::replace(&mut self.minimised, minimised) != minimised {
            self.ask(Ask::Away { on: minimised });
        }
        let mut s = lock(&self.shared);
        if let Some(library) = &s.library {
            self.home.note(library, Instant::now());
        }
        if s.closed {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        if let Some(id) = s.show.take() {
            ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(ViewportCommand::Focus);
            self.wanted = id.or(self.wanted.take());
        }
    }

    /// Takes what the reader threads brought. `None` until the first library is there. `true`: language, theme and size
    /// were taken from it just now – with the first one, and after an import.
    fn take_news(&mut self, ctx: &egui::Context) -> Option<(Arc<Library>, bool)> {
        let mut s = lock(&self.shared);
        for (text, error) in s.toasts.drain(..) {
            self.toast.show(text, error);
        }
        let added = s.added.take();
        if let Some(catalog) = s.catalog.take() {
            self.get.list = Some(catalog);
        }
        if let Some(plan) = s.plan.take() {
            self.import.plan = Some(plan);
        }
        if let Some(traces) = s.traces.take() {
            self.settings.traces = Some(traces);
        }
        if let Some(text) = s.diagnosis.take() {
            self.settings.diagnosis = Some(text);
        }
        if std::mem::take(&mut s.imported) {
            self.look = None;
        }
        let Some(library) = s.library.clone() else {
            s.added = added;
            return None;
        };
        drop(s);

        let new_look = self.look.is_none();
        if new_look {
            let settings = &library.settings;
            self.look = Some(Look { language: settings.language.clone(), theme: settings.theme.clone(), zoom: settings.zoom });
            self.zoom_exact = settings.zoom;
            ui::theme(ctx, &settings.theme, settings.zoom);
            i18n::set_language(&settings.language);
        }
        if self.older_agent.is_none() {
            self.older_agent = Some(std::env::current_exe().is_ok_and(|exe| agent_is_older(library.pid, &exe)));
        }
        if let Some(added) = added {
            self.added(added);
        }
        let listed = |id: &str| library.programs.iter().any(|e| e.id() == id);
        if let Some(id) = self.wanted.take() {
            // Judged now, not kept: a program that comes later would take the page away from under the user.
            self.place = if listed(&id) {
                Place::Program(id)
            } else if id == library::OWN_ID {
                // The tray menu and a notification mean the Overview: what is new or wrong stands there.
                Place::Overview
            } else {
                self.toast.show(t!("toast.not_listed"), false);
                Place::Overview
            };
        }
        // The program that is shown was taken off the list.
        if matches!(&self.place, Place::Program(id) if !listed(id)) {
            self.place = Place::Overview;
        }
        Some((library, new_look))
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.hear(ctx);
    }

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
        let Some((library, new_look)) = self.take_news(&ctx) else {
            egui::CentralPanel::default().show(ui, |ui| ui.spinner());
            return;
        };
        // The size from the settings counts from the next frame on: until then it would look as if the user had changed it,
        // and "Size …" would take the place of the message that came along.
        if !new_look {
            self.zoom(&ctx);
        }

        // Like a browser's status bar: what the button under the mouse opens – otherwise the last message.
        egui::Panel::bottom("bar").show(ui, |ui| {
            // As high with a message as without.
            ui.set_min_height(ui.text_style_height(&egui::TextStyle::Body).ceil());
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
            match ui::hovered_target(&ctx) {
                Some(target) => muted_label(ui, target),
                None => self.toast.ui(ui),
            }
        });
        self.side_bar(ui, &library);

        // Only now: a click in the side bar has changed the place.
        let place = self.place.clone();
        let shown = match &place {
            Place::Program(id) => library.programs.iter().find(|e| e.id() == id),
            _ => None,
        };
        self.turn_to(shown);
        if place != Place::Settings {
            self.developer.leave();
        }
        egui::CentralPanel::default().show(ui, |ui| {
            // Every place keeps its own scroll position.
            ui.push_id(format!("{place:?}"), |ui| {
                ui::page_scroll(ui, |ui| {
                    if self.older_agent == Some(true) {
                        ui::notice(ui, ui::Tone::Accent, &t!("note.new_build"), |ui| {
                            if ui.button(t!("toolbox.restart")).clicked() {
                                self.ask(Ask::RestartToolbox);
                            }
                        });
                        ui.add_space(8.0);
                    }
                    match (&place, shown) {
                        (_, Some(entry)) => self.program_page(ui, entry, &library),
                        (Place::Get, _) => self.get_page(ui, &library),
                        (Place::Settings, _) => self.settings_page(ui, &library),
                        (Place::Overview | Place::Program(_), None) => self.overview(ui, &library),
                    }
                });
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
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.app.logic(ctx, frame);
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
    let (viewport, place) = ui::viewport_remembered(TITLE, SIZE, &app::data_dir().join("window.json"));
    let viewport = viewport.with_min_inner_size(SMALLEST);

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
                            Tell::Diagnosis { text } => s.diagnosis = Some(text),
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
            let app = App::new(shared, agent, wanted);
            Ok(Box::new(Placed { app, place }))
        }),
    );
    if let Err(e) = result {
        ui::no_window(TITLE, &e);
    }
}

#[cfg(test)]
pub(crate) mod tests;
