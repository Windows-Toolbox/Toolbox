//! The connection to the program whose page is shown.

use super::*;

pub(super) fn page_hello(look: &Look) -> ToolboxHello {
    ToolboxHello { protocol: PROTOCOL, language: look.language.clone(), theme: look.theme.clone(), zoom: look.zoom, want: vec![Want::Page], exe: String::new() }
}

/// Connects to the program for its page – started with its workers off if it does not run (DESIGN.md 4.4) – and
/// follows the page on a thread of its own.
pub(super) fn open_page(shared: &Arc<Mutex<Shared>>, ctx: &egui::Context, entry: &Entry, look: &Look) {
    let Some(exe) = entry.exe() else { return };
    let (id, hello) = (entry.id().to_string(), Command::Hello(page_hello(look)));
    let serial = {
        let mut s = lock(shared);
        s.page.serial += 1;
        s.page.connecting = true;
        s.page.serial
    };
    let (shared, ctx) = (shared.clone(), ctx.clone());
    std::thread::spawn(move || {
        let there = ipc::exists(&id) || process::spawn(&exe, &[WORKERS_OFF]).is_ok();
        let conn = if there { ipc::connect_wait(&id, Duration::from_secs(5)).ok().filter(|c| c.send(&hello).is_ok()) } else { None };
        if let Some(conn) = conn {
            {
                let mut s = lock(&shared);
                if s.page.serial != serial {
                    return;
                }
                s.page.conn = Some(conn.clone());
                s.page.connecting = false;
            }
            while let Some(state) = conn.read::<State>() {
                let mut s = lock(&shared);
                if s.page.serial != serial {
                    return;
                }
                match state {
                    State::Page(page) => {
                        s.page.page = Some(page);
                        s.page.tries = 0;
                    }
                    State::Toast { text, error } => s.toasts.push((text, error)),
                    _ => continue,
                }
                drop(s);
                ctx.request_repaint();
            }
        }
        let mut s = lock(&shared);
        if s.page.serial == serial {
            s.page.conn = None;
            s.page.page = None;
            s.page.connecting = false;
            s.page.lost = Some(Instant::now());
            s.page.tries += 1;
        }
        drop(s);
        ctx.request_repaint();
    });
}

impl App {
    /// Another page is about to be shown – this program's, or none (the settings; the window closes): what is still
    /// being typed on the page before goes to the program it was typed for. Its connection is still there,
    /// `keep_page` closes it after this.
    pub(super) fn turn_to(&mut self, entry: Option<&Entry>) {
        if self.viewed.as_ref().map(|(id, _)| id.as_str()) == entry.map(|e| e.id()) {
            return;
        }
        let typed = self.view.leave();
        if let Some((id, kind)) = std::mem::replace(&mut self.viewed, entry.map(|e| (e.id().to_string(), e.kind))) {
            self.send_from_page(&id, kind, typed);
        }
    }

    /// Hands on what the user did on the page of `id`: to the program itself – or, for a script, to the agent, which
    /// saves its options.
    pub(super) fn send_from_page(&self, id: &str, kind: Kind, commands: Vec<Command>) {
        for command in commands {
            match (kind, command) {
                (Kind::Kit, command) => {
                    let s = lock(&self.shared);
                    if let Some(conn) = s.page.conn.as_ref().filter(|_| s.page.id == id) {
                        let _ = conn.send(&command);
                    }
                }
                (Kind::Script, Command::Set { key, value }) => self.ask(Ask::SetOption { id: id.into(), name: key, value }),
                _ => {}
            }
        }
    }

    /// Keeps the page connection in line with what is shown: only the visible page is connected to its program.
    pub(super) fn keep_page(&mut self, ctx: &egui::Context, want: Option<&Entry>) {
        let Some(look) = self.look.clone() else { return };
        let want_id = want.map_or("", |e| e.id());
        let mut s = lock(&self.shared);
        if s.page.id != want_id {
            // Leaving a page: its program – if it only ran for the page – ends by itself.
            if let Some(conn) = s.page.conn.take() {
                conn.close();
            }
            s.page = PageLink { id: want_id.to_string(), serial: s.page.serial + 1, ..Default::default() };
            drop(s);
            if let Some(entry) = want {
                open_page(&self.shared, ctx, entry, &look);
            }
        } else if let (Some(entry), None, false, true) = (want, &s.page.conn, s.page.connecting, s.page.tries < 3) {
            // The program ended (a restart, a crash): look for it again after a moment.
            const PAUSE: Duration = Duration::from_secs(1);
            let since = s.page.lost.map_or(PAUSE, |t| t.elapsed());
            drop(s);
            if since >= PAUSE {
                open_page(&self.shared, ctx, entry, &look);
            } else {
                ctx.request_repaint_after(PAUSE - since);
            }
        }
    }
}
