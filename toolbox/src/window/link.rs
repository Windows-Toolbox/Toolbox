//! The connection to the program whose page is shown.

use kit::ui::frame::PageState;

use super::*;

/// The connection to the kit program whose page is shown.
#[derive(Default)]
pub(super) struct PageLink {
    /// The program's id; empty while no kit program's page is shown.
    pub id: String,
    /// Counts the connections made: a reader thread whose number is no longer the current one keeps quiet.
    pub serial: u64,
    pub conn: Option<Arc<Conn>>,
    pub page: Option<Page>,
    /// A thread waits for the program's pipe.
    pub connecting: bool,
    /// Language, theme and size as they are now: a program that is still waited for hears of them when it is there.
    pub look: Look,
    /// When the connection ended or could not be made.
    pub lost: Option<Instant>,
    /// Attempts in a row that brought no page.
    pub tries: u32,
    /// Why Windows did not start the program for its page, at the last attempt.
    pub why: Option<String>,
    /// The program ran when it was last looked at: it is looked for anew when it starts.
    pub ran: bool,
}

/// So many attempts in a row, then the window says that no page came.
const TRIES: u32 = 3;

/// How long a program that was just started may take until its pipe is there – as long as the agent waits for one
/// (`agent::lifecycle::PIPE_WAIT`): Windows holds some starts for a good five seconds.
const PIPE_WAIT: Duration = Duration::from_secs(20);

impl PageLink {
    /// The page of this program, as far as it is here. For one frame after another program was chosen the page is still
    /// the old one's and must not be drawn under the new one's name.
    pub fn shown(&self, id: &str) -> (PageState, Option<Page>) {
        if self.id != id {
            return (PageState::Loading, None);
        }
        match &self.page {
            Some(page) => (PageState::Here, Some(page.clone())),
            None if self.conn.is_none() && !self.connecting && self.tries >= TRIES => (PageState::Failed, None),
            None => (PageState::Loading, None),
        }
    }

    /// "Try again": `keep_page` connects in the next frame.
    pub fn retry(&mut self) {
        self.tries = 0;
        self.lost = None;
        self.why = None;
    }
}

pub(super) fn page_hello(look: &Look) -> ToolboxHello {
    ToolboxHello { protocol: PROTOCOL, language: look.language.clone(), theme: look.theme.clone(), zoom: look.zoom, want: vec![Want::Page], exe: String::new() }
}

/// Waits until the program's pipe is there and connects. `None`: there is no use in waiting any longer – the page is not
/// `wanted` any more, the process that was started for it (`pid`) has ended, or the one that was there is gone.
fn wait_for_pipe(id: &str, pid: Option<u32>, wanted: impl Fn() -> bool) -> Option<Arc<Conn>> {
    let start = Instant::now();
    while wanted() {
        // Asked before the pipe: a process may hand over to another one, which serves the pipe, and end.
        let ended = match pid {
            Some(pid) => process::wait_exit(pid, Duration::ZERO),
            None => !ipc::exists(id),
        };
        if let Ok(conn) = ipc::connect(id) {
            return Some(conn);
        }
        if ended || start.elapsed() >= PIPE_WAIT {
            return None;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    None
}

/// Can the program send a page now? One that does not run is started for it, so its exe must be there – and must not be
/// taken into use while an update is swapping it.
fn can_come(entry: &Entry, library: &Library) -> bool {
    let swapping = matches!(library.updating.get(entry.id()), Some(Updating::Installing(_)));
    !swapping && !cannot_start(entry)
}

fn cannot_start(entry: &Entry) -> bool {
    entry.files.start_missing && entry.run.running != Some(true)
}

/// Connects to the program for its page – started with its workers off if it does not run (DESIGN.md 4.4) – and
/// follows the page on a thread of its own. When another page is shown (`PageLink::serial`) the thread ends.
pub(super) fn open_page(shared: &Arc<Mutex<Shared>>, ctx: &egui::Context, entry: &Entry, look: &Look) {
    let Some(exe) = entry.exe() else { return };
    let id = entry.id().to_string();
    let serial = {
        let mut s = lock(shared);
        s.page.serial += 1;
        s.page.connecting = true;
        s.page.look = look.clone();
        s.page.serial
    };
    let (shared, ctx) = (shared.clone(), ctx.clone());
    std::thread::spawn(move || {
        let start = Instant::now();
        let started = if ipc::exists(&id) { Ok(None) } else { process::spawn(&exe, &[WORKERS_OFF]).map(Some) };
        let (conn, why) = match started {
            Ok(pid) => (wait_for_pipe(&id, pid, || lock(&shared).page.serial == serial), None),
            Err(e) => (None, Some(e.to_string())),
        };
        // It is there, but does not open its pipe: starting it once more would only make two of them.
        let hangs = conn.is_none() && start.elapsed() >= PIPE_WAIT;
        if let Some(conn) = conn {
            {
                let mut s = lock(&shared);
                if s.page.serial != serial {
                    return;
                }
                // Under the lock: whoever changes the look finds the connection, or this finds the new look. If it cannot
                // be sent, the reading below ends at once.
                let _ = conn.send(&Command::Hello(page_hello(&s.page.look)));
                s.page.conn = Some(conn.clone());
                s.page.connecting = false;
                s.page.why = None;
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
            s.page.tries = if hangs { TRIES } else { s.page.tries + 1 };
            if s.page.why != why {
                // Once, not with every attempt.
                if let Some(why) = &why {
                    app::log(&format!("{} could not be started for its page: {why}", exe.display()));
                }
                s.page.why = why;
            }
        }
        drop(s);
        ctx.request_repaint();
    });
}

impl App {
    /// The page of a kit program, as far as it is here. Without its exe none can come, and the notice about that says it
    /// all.
    pub(super) fn page_of(&self, entry: &Entry) -> (PageState, Option<Page>) {
        match lock(&self.shared).page.shown(entry.id()) {
            (_, None) if cannot_start(entry) => (PageState::NotNeeded, None),
            shown => shown,
        }
    }

    /// Why no page came, if Windows would not even start the program.
    pub(super) fn page_error(&self, entry: &Entry) -> Option<String> {
        let s = lock(&self.shared);
        s.page.why.clone().filter(|_| s.page.id == entry.id())
    }

    /// Another page is about to be shown – this program's, or none (the Overview, the settings; the window closes): what is still
    /// being typed on the page before goes to the program it was typed for. Its connection is still there,
    /// `keep_page` closes it after this.
    pub(super) fn turn_to(&mut self, entry: Option<&Entry>) {
        if self.program.viewed.as_ref().map(|(id, _)| id.as_str()) == entry.map(|e| e.id()) {
            return;
        }
        let typed = self.program.view.leave();
        if let Some((id, kind)) = std::mem::replace(&mut self.program.viewed, entry.map(|e| (e.id().to_string(), e.kind))) {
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
        let runs = want.is_some_and(|e| e.run.running == Some(true));
        let mut s = lock(&self.shared);
        let can_come = want.is_some_and(|e| s.library.as_ref().is_none_or(|l| can_come(e, l)));
        if s.page.id != want_id {
            // Leaving a page: its program – if it only ran for the page – ends by itself.
            if let Some(conn) = s.page.conn.take() {
                conn.close();
            }
            s.page = PageLink { id: want_id.to_string(), serial: s.page.serial + 1, ran: runs, ..Default::default() };
            drop(s);
            if let Some(entry) = want.filter(|_| can_come) {
                open_page(&self.shared, ctx, entry, &look);
            }
            return;
        }
        s.page.look = look.clone();
        let starts = runs && !std::mem::replace(&mut s.page.ran, runs);
        // It runs now, so its pipe is open: what failed before says nothing any more.
        if !can_come || starts {
            // As soon as it can, it is looked for from the start.
            s.page.retry();
        } else if let (Some(entry), None, false, true) = (want, &s.page.conn, s.page.connecting, s.page.tries < TRIES) {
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
