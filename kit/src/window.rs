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
use crate::ui::{self, PageView, Toast};
use crate::t;

/// How large the window opens (points), at the bottom right over the tray (`ui::viewport_in_corner`).
const SIZE: [f32; 2] = [560.0, 640.0];

/// What the background has said, collected by the reading thread.
#[derive(Default)]
struct News {
    page: Option<Page>,
    status: Option<Status>,
    toasts: Vec<String>,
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
    let viewport = ui::viewport_in_corner(&title, SIZE).with_min_inner_size([360.0, 280.0]);
    let options = eframe::NativeOptions { viewport, renderer: eframe::Renderer::Glow, ..Default::default() };
    let (name, look) = (name.to_string(), look.clone());
    let result = eframe::run_native(
        &title,
        options,
        Box::new(move |cc| {
            ui::theme(&cc.egui_ctx, &look.theme, look.zoom);
            let news = Arc::new(Mutex::new(News::default()));
            follow(conn.clone(), news.clone(), cc.egui_ctx.clone());
            Ok(Box::new(PageWindow::new(name, conn, news)))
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
                State::Toast { text, .. } => n.toasts.push(text),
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
    name: String,
    conn: Arc<Conn>,
    news: Arc<Mutex<News>>,
    view: PageView,
    toast: Toast,
    first_frame: bool,
}

impl PageWindow {
    fn new(name: String, conn: Arc<Conn>, news: Arc<Mutex<News>>) -> Self {
        Self { name, conn, news, view: PageView::default(), toast: Toast::default(), first_frame: true }
    }

    /// One frame. Needs no window – a test draws it into memory.
    fn frame(&mut self, ui: &mut egui::Ui) {
        if self.first_frame {
            self.first_frame = false;
            ui::use_program_icon();
        }
        let (page, status, gone) = {
            let mut n = lock(&self.news);
            for text in n.toasts.drain(..) {
                self.toast.show(text, false);
            }
            (n.page.clone(), n.status.clone(), n.gone)
        };
        if gone {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                ui::heading(ui, &self.name);
                if let Some(s) = status.filter(|s| s.running && !s.text.is_empty()) {
                    ui.label(egui::RichText::new(format!("●  {}", s.text)).color(ui::health_color(ui, s.state)));
                }
                self.toast.ui(ui);
                ui.add_space(6.0);
                match &page {
                    Some(page) => {
                        for command in self.view.show(ui, page) {
                            let _ = self.conn.send(&command);
                        }
                    }
                    None => {
                        ui.spinner();
                    }
                }
            });
        });
    }
}

impl eframe::App for PageWindow {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.frame(ui);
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
        let mut window = PageWindow::new("Demo".into(), conn, news.clone());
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
            n.toasts.push("Saved".into());
        }
        let out = draw(&mut window);
        assert!(lock(&news).toasts.is_empty(), "the toast was taken");
        let closes = |out: &egui::FullOutput| out.viewport_output.get(&egui::ViewportId::ROOT).is_some_and(|v| v.commands.contains(&egui::ViewportCommand::Close));
        assert!(!closes(&out));
        lock(&news).gone = true;
        assert!(closes(&draw(&mut window)), "the program has ended: the window closes");
    }
}
