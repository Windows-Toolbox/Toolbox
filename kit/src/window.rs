//! A program's settings page in a small window of its own (DESIGN.md 4.4) – for "Settings" in its tray menu when
//! there is no Toolbox to show it. Written once here, used by every program that switches on the kit's feature
//! `window`; no program writes egui code for it.
//!
//! The window is a second process of the same exe (`--page-window`): the program in the background stays without
//! egui in memory, and the window costs nothing once it is closed. It talks to the background over the program's
//! pipe exactly as the Toolbox's window does – `hello` wanting the page, `set` and `action` back, toasts shown –
//! and draws the page with the same renderer, `ui::PageView`.

use std::sync::{Arc, Mutex};

use crate::app::{self, Look};
use crate::ipc::{self, Conn};
use crate::page::Page;
use crate::proto::{Command, PROTOCOL, State, Status, ToolboxHello, Want};
use crate::ui::{self, PageView, Toast, WindowPlace};
use crate::t;

/// How large the window opens (points), at the bottom right over the tray, until it remembers a place of its own
/// (`ui::viewport_remembered`).
const SIZE: [f32; 2] = [560.0, 640.0];

/// What the background has said, collected by the reading thread.
#[derive(Default)]
struct News {
    page: Option<Page>,
    status: Option<Status>,
    /// Text, and whether it is an error.
    toasts: Vec<(String, bool)>,
    /// The background has ended (`bye`, or the pipe broke): the window closes.
    gone: bool,
}

/// The window's process: connects to the program running in the background (`id`) and shows its page until the
/// window is closed or the program ends. `name`: the program's name, for the title and the heading.
pub fn run(id: &str, name: &str, look: &Look) {
    let title = t!("kit.window.title", name = name);
    let conn = match ipc::connect(id) {
        Ok(c) => c,
        Err(e) => return app::log(&format!("the settings window found no program to talk to: {e}")),
    };
    let hello = ToolboxHello { protocol: PROTOCOL, language: look.language.clone(), theme: look.theme.clone(), zoom: look.zoom, want: vec![Want::Page, Want::Status], exe: String::new() };
    if conn.send(&Command::Hello(hello)).is_err() {
        return;
    }
    let (viewport, place) = ui::viewport_remembered(&title, SIZE, &app::data_dir().join("window.json"));
    let viewport = viewport.with_min_inner_size([360.0, 280.0]);
    let options = eframe::NativeOptions { viewport, renderer: eframe::Renderer::Glow, ..Default::default() };
    let (id, name, look) = (id.to_string(), name.to_string(), look.clone());
    let result = eframe::run_native(
        &title,
        options,
        Box::new(move |cc| {
            place.settle(&cc.egui_ctx);
            ui::theme(&cc.egui_ctx, &look.theme, look.zoom);
            let news = Arc::new(Mutex::new(News::default()));
            follow(conn.clone(), news.clone(), cc.egui_ctx.clone());
            Ok(Box::new(PageWindow { place, ..PageWindow::new(id, name, conn, news) }))
        }),
    );
    if let Err(e) = result {
        ui::no_window(&title, &e);
    }
}

/// Reads what the background sends, on a thread of its own; every message repaints the window.
fn follow(conn: Arc<Conn>, news: Arc<Mutex<News>>, ctx: egui::Context) {
    std::thread::spawn(move || {
        while let Some(state) = conn.read::<State>() {
            let mut n = lock(&news);
            match state {
                State::Page(page) => n.page = Some(page),
                State::Status(status) => n.status = Some(status),
                State::Toast { text, error } => n.toasts.push((text, error)),
                State::Bye => break,
                _ => continue,
            }
            drop(n);
            ctx.request_repaint();
        }
        lock(&news).gone = true;
        ctx.request_repaint();
    });
}

fn lock(news: &Mutex<News>) -> std::sync::MutexGuard<'_, News> {
    news.lock().unwrap_or_else(|e| e.into_inner())
}

struct PageWindow {
    id: String,
    name: String,
    conn: Arc<Conn>,
    news: Arc<Mutex<News>>,
    view: PageView,
    toast: Toast,
    place: WindowPlace,
    first_frame: bool,
}

impl PageWindow {
    fn new(id: String, name: String, conn: Arc<Conn>, news: Arc<Mutex<News>>) -> Self {
        Self { id, name, conn, news, view: PageView::default(), toast: Toast::default(), place: WindowPlace::default(), first_frame: true }
    }

    /// One frame. Needs no window – a test draws it into memory.
    fn frame(&mut self, ui: &mut egui::Ui) {
        if self.first_frame {
            self.first_frame = false;
            ui::use_program_icon();
        }
        ui::focus_frame(ui.ctx());
        let (page, status, gone) = {
            let mut n = lock(&self.news);
            for (text, error) in n.toasts.drain(..) {
                self.toast.show(text, error);
            }
            (n.page.clone(), n.status.clone(), n.gone)
        };
        if gone {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
        egui::CentralPanel::default().show(ui, |ui| {
            ui::page_scroll(ui, |ui| {
                ui::heading(ui, &self.name);
                if let Some(s) = status.filter(|s| s.running && !s.text.is_empty()) {
                    let (shape, tone) = ui::health_mark(s.state);
                    ui::status_line(ui, shape, tone, &s.text);
                }
                self.toast.ui(ui);
                ui.add_space(6.0);
                match &page {
                    Some(page) => {
                        let commands = ui.push_id(&self.id, |ui| self.view.show(ui, page)).inner;
                        self.send(commands);
                    }
                    None => {
                        ui.spinner();
                    }
                }
            });
        });
    }

    fn send(&self, commands: Vec<Command>) {
        for command in commands {
            let _ = self.conn.send(&command);
        }
    }
}

impl eframe::App for PageWindow {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.place.note(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.frame(ui);
    }

    /// The window closes, also because the program has ended: what is still being typed goes to the program, and the
    /// place is remembered.
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        let typed = self.view.leave();
        self.send(typed);
        self.place.write();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::page::Block;
    use crate::proto::Health;

    /// The window drawn into memory: before the page, with page, status and a toast, and closing when the program
    /// has ended.
    #[test]
    fn the_window_shows_the_page_and_closes_with_the_program() {
        let id = "kit_window_test";
        let server = ipc::Server::bind(id).unwrap();
        let accept = std::thread::spawn(move || server.accept().unwrap());
        let conn = ipc::connect(id).unwrap();
        let _program = accept.join().unwrap();
        let news = Arc::new(Mutex::new(News::default()));
        let mut window = PageWindow::new("demo".into(), "Demo".into(), conn, news.clone());
        let ctx = egui::Context::default();
        let draw = |w: &mut PageWindow| {
            let mut out = ctx.run_ui(Default::default(), |ui| w.frame(ui));
            out.textures_delta.clear();
            out
        };

        draw(&mut window);
        {
            let mut n = lock(&news);
            n.page = Some(Page { blocks: vec![Block::Switch { label: "On".into(), key: "on".into(), value: false }] });
            n.status = Some(Status { running: true, state: Health::Ok, text: "fine".into() });
            n.toasts.push(("Saved".into(), false));
        }
        let out = draw(&mut window);
        assert!(lock(&news).toasts.is_empty(), "the toast was taken");
        let closes = |out: &egui::FullOutput| out.viewport_output.get(&egui::ViewportId::ROOT).is_some_and(|v| v.commands.contains(&egui::ViewportCommand::Close));
        assert!(!closes(&out));
        lock(&news).gone = true;
        assert!(closes(&draw(&mut window)), "the program has ended: the window closes");
    }

    /// A window with this page, and the program's end of its pipe.
    fn window(id: &str, page: Page) -> (PageWindow, Arc<Conn>) {
        let server = ipc::Server::bind(id).unwrap();
        let accept = std::thread::spawn(move || server.accept().unwrap());
        let conn = ipc::connect(id).unwrap();
        let news = Arc::new(Mutex::new(News { page: Some(page), ..News::default() }));
        (PageWindow::new("demo".into(), "Demo".into(), conn, news), accept.join().unwrap())
    }

    fn draw(ctx: &egui::Context, window: &mut PageWindow, events: Vec<egui::Event>) -> egui::FullOutput {
        let mut out = ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| window.frame(ui));
        out.textures_delta.clear();
        out
    }

    fn tab() -> Vec<egui::Event> {
        [true, false].map(|pressed| egui::Event::Key { key: egui::Key::Tab, physical_key: None, pressed, repeat: false, modifiers: Default::default() }).into()
    }

    /// Reached with Tab, the text field has the focus frame; what was typed reaches the program when the window
    /// closes.
    #[test]
    fn typed_text_is_sent_when_the_window_closes() {
        let (mut window, program) = window("kit_window_typed_test", Page { blocks: vec![Block::Entry { label: "Name".into(), key: "name".into(), value: String::new(), secret: false }] });
        let ctx = egui::Context::default();
        let framed = |out: &egui::FullOutput| out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(r) if r.stroke.width == 2.0 && r.stroke_kind == egui::StrokeKind::Outside));
        assert!(!framed(&draw(&ctx, &mut window, vec![])));
        draw(&ctx, &mut window, tab());
        assert!(framed(&draw(&ctx, &mut window, vec![])), "the focus frame");
        draw(&ctx, &mut window, vec![egui::Event::Text("Anna".into())]);
        eframe::App::on_exit(&mut window, None);
        drop(window);
        assert_eq!(program.read::<Command>(), Some(Command::Set { key: "name".into(), value: "Anna".into() }));
        assert_eq!(program.read::<Command>(), None, "once, and nothing else");
    }

    #[test]
    fn a_refused_setting_is_shown_as_an_error() {
        let (mut window, program) = window("kit_window_toast_test", Page::default());
        let ctx = egui::Context::default();
        follow(window.conn.clone(), window.news.clone(), ctx.clone());
        for error in [false, true] {
            program.send(&State::Toast { text: "Text".into(), error }).unwrap();
            let start = std::time::Instant::now();
            while lock(&window.news).toasts.is_empty() {
                assert!(start.elapsed().as_secs() < 10, "the toast does not arrive");
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            let out = draw(&ctx, &mut window, vec![]);
            let red = out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "Text" && t.galley.job.sections[0].format.color == ui::BAD));
            assert_eq!(red, error);
        }
    }
}
