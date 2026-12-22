//! What every exe of ours does first (`init`), and the background role of a kit program (`run`, DESIGN.md 5):
//! single instance through the pipe, `hello`, pushing states to every connection that wants them, applying `set`,
//! saving with a short delay, ending when the workers are off and nobody looks at the page any more.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{SyncSender, sync_channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use windows_sys::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};

use crate::ipc::{self, Conn};
use crate::page::{self, Builder, Page};
use crate::proto::{AgentCommand, Command, PROTOCOL, State, Status, ToolboxHello, Tray, Want};
use crate::settings::Settings;
use crate::{Meta, i18n, tray};

mod icon;
mod message;
mod place;
mod serve;

use icon::{own_icon, page_window};
pub use icon::open_in_toolbox;
pub use message::{confirm, message_box, tell};
pub use place::{data_dir, data_dir_variable, init, log, program_dir, wrong_place};
use serve::serve;

/// Internal argument between our own processes (never typed by a user): start with the workers off, only to
/// serve the settings page (DESIGN.md 4.4).
pub const WORKERS_OFF: &str = "--workers-off";

/// A kit program: its settings struct, its page, its status – everything else is the kit's job.
pub trait Program: Send + 'static {
    type Settings: Serialize + DeserializeOwned + Default + Send;
    /// `const META: kit::Meta = kit::meta!();`
    const META: Meta;

    /// The settings page (4.4). Called again after every change.
    fn page(&self, p: &mut Builder, s: &Self::Settings);
    /// What the Toolbox shows under the name. `running`: are the workers on?
    fn status(&self, running: bool) -> Status;
    /// What the program wants in the tray: status line, menu entries, live displays (section 6).
    fn tray(&self) -> Tray {
        Tray::default()
    }
    /// Called with the new settings after a `set` – and once at the start with the loaded ones.
    fn applied(&mut self, _s: &Self::Settings) {}
    /// A button of the page or an entry of the tray menu. It may change settings (a reset, a switch in the tray
    /// menu) – they are applied and saved like after a `set`. The returned text is shown as a toast.
    fn action(&mut self, _name: &str, _s: &mut Self::Settings) -> Option<String> {
        None
    }
    /// The user has dragged the live displays into another order in the taskbar (section 6): `order` holds their
    /// indices in `tray().live`, from left to right. It may change settings – they are applied and saved like
    /// after a `set` (the Hardware Monitor orders its status line by it).
    fn arranged(&mut self, _order: &[usize], _s: &mut Self::Settings) {}
    /// `show` – a second start of the exe, a click on a live display: open the program's own window and bring it to
    /// the front. A program without one shows its settings: its page in the running Toolbox, else in a window of its
    /// own (feature `window`; built without it, nothing happens). Called with the runtime locked – an own `show`
    /// must neither use the `Runtime` nor wait for the user (a message box: `tell`).
    fn show(&mut self) {
        if cfg!(feature = "window") {
            let _shown = open_in_toolbox(Self::META.id) || page_window();
        }
    }
    /// The program is about to end on purpose (`quit`, or nobody needs it any more).
    fn shutdown(&mut self) {}
}

// ---------- the background role ----------

/// The Toolbox's language and look, as the last `hello` told them. A program remembers them (in its
/// `settings.json`, under `_toolbox`), so a window it opens itself looks like the Toolbox (4.3).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(default)]
pub struct Look {
    pub language: String,
    pub theme: String,
    pub zoom: f32,
}
impl Default for Look {
    fn default() -> Self {
        Self { language: i18n::system_language().to_string(), theme: "dark".into(), zoom: 1.0 }
    }
}

const LOOK_KEY: &str = "_toolbox";
/// Where the Toolbox's exe lay at its last `hello` – "Settings" in the own tray menu starts it from there.
const TOOLBOX_EXE_KEY: &str = "_toolbox_exe";

/// The look a program starts with, read from its settings – the same for the background, the settings window and a
/// second start. Only a program without a settings file, a new one, follows Windows (`system`); a missing or invalid
/// theme in a file that is there means `dark`, as ever.
///
/// The `system` of a new program is noted for the next save (nothing is saved for it alone): the first changed
/// setting writes a file, and without the note the next start would take it for an old one and turn dark. The
/// language is not noted – it goes on following Windows until a Toolbox names one.
fn remembered_look<T: Serialize + DeserializeOwned + Default>(settings: &mut Settings<T>) -> Look {
    let default = Look::default();
    if let Some(noted) = settings.extra(LOOK_KEY) {
        let look: Look = serde_json::from_value(noted.clone()).unwrap_or_default();
        let known = crate::ui::THEMES.contains(&look.theme.as_str());
        return if known { look } else { Look { theme: default.theme, ..look } };
    }
    if settings.existed {
        return default;
    }
    settings.set_extra(LOOK_KEY, serde_json::json!({"theme": "system"}));
    Look { theme: "system".into(), ..default }
}

struct Client {
    conn: Arc<Conn>,
    /// Lines for this connection. A thread of its own writes them, so a Toolbox that has stopped reading can
    /// never make the program wait.
    tx: SyncSender<String>,
    want: Vec<Want>,
}

impl Client {
    fn send(&self, state: &State) -> bool {
        match serde_json::to_string(state) {
            Ok(line) => self.tx.try_send(line).is_ok(),
            Err(_) => true,
        }
    }
}

struct Inner<P: Program> {
    program: P,
    settings: Settings<P::Settings>,
    look: Look,
    running: bool,
    clients: Vec<Client>,
    save_due: Option<Instant>,
    last_status: Option<Status>,
    last_page: Option<Page>,
    last_tray: Option<Tray>,
    /// The program shows its tray icons: while its workers run, with and without a Toolbox (section 6).
    own_icon: bool,
    /// Counts what should wake a worker from `Runtime::sleep`: a `set`, an action, start and stop.
    nudges: u64,
    /// `nudges` as the last `sleep` ended – one that came while the worker was busy ends the next sleep at once.
    slept: u64,
    /// Wakes the thread of that icon.
    waker: Option<tray::Waker>,
    /// The worker waits with the workers off (`sleep`, `wait_running`) or has returned: its work is put away. What
    /// `finish` waits for.
    resting: bool,
    /// Whether the workers ran when the worker last looked (the end of its last `sleep` or `wait_running`). A
    /// `sleep` with the workers off while this is still true means they were switched off during a round: the
    /// worker has not seen it yet, let alone put its work away – so that `sleep` is no rest.
    seen_running: bool,
}

/// What wakes the worker, seen from another thread ([`Runtime::news`]).
pub struct News<P: Program> {
    rt: Runtime<P>,
    nudges: u64,
    running: bool,
}

impl<P: Program> News<P> {
    /// Waits – without using the CPU – until there is news since the last `wait` (or since `Runtime::news`), or
    /// until the time is over. Returns whether there was news.
    pub fn wait(&mut self, time: Duration) -> bool {
        let until = Instant::now() + time;
        let mut g = self.rt.lock();
        while g.nudges == self.nudges && g.running == self.running {
            let Some(left) = until.checked_duration_since(Instant::now()).filter(|d| !d.is_zero()) else { break };
            g = self.rt.inner.1.wait_timeout(g, left).unwrap_or_else(|e| e.into_inner()).0;
        }
        let news = g.nudges != self.nudges || g.running != self.running;
        (self.nudges, self.running) = (g.nudges, g.running);
        news
    }
}

/// The running program, as its worker sees it.
pub struct Runtime<P: Program> {
    inner: Arc<(Mutex<Inner<P>>, Condvar)>,
}
impl<P: Program> Clone for Runtime<P> {
    fn clone(&self) -> Self {
        Self { inner: self.inner.clone() }
    }
}

impl<P: Program> Runtime<P> {
    fn lock(&self) -> MutexGuard<'_, Inner<P>> {
        self.inner.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Something the program shows has changed: status, page and tray are built again and sent to whoever wants
    /// them – only what really differs from what was sent last.
    pub fn changed(&self) {
        push(&mut self.lock(), false, None);
    }

    /// Are the workers switched on?
    pub fn running(&self) -> bool {
        self.lock().running
    }

    /// The worker has ended its work by itself (a game whose window was closed): the workers are off, as after
    /// `stop`. With nobody looking at the page the program then ends (`bye`); a shown page keeps it, and Start runs
    /// the worker's work again.
    pub fn stop(&self) {
        let mut g = self.lock();
        if g.running {
            g.running = false;
            self.inner.1.notify_all();
            push(&mut g, false, None);
        }
    }

    /// Blocks until the workers are switched on – what a worker does while the program only serves its page.
    pub fn wait_running(&self) {
        let mut g = self.lock();
        if !g.running {
            g.resting = true;
            self.inner.1.notify_all();
        }
        while !g.running {
            g = self.inner.1.wait(g).unwrap_or_else(|e| e.into_inner());
        }
        g.resting = false;
        g.seen_running = true;
    }

    /// What a worker does between two rounds of its work: waits – without using the CPU – until the time is over,
    /// or until something happened it should look at right away: a setting was changed, a button was pressed, the
    /// workers were switched on or off. So a change shows at once, and Stop never waits for a long pause to end.
    pub fn sleep(&self, time: Duration) {
        let until = Instant::now() + time;
        let mut g = self.lock();
        let running = g.running;
        if !running {
            if g.seen_running {
                // Switched off during the round (Quit, a shutdown): back at once, so that the worker sees it and
                // puts its work away before `finish` ends the process – only its next `sleep` is a rest (found
                // 2026-12-12: up to five minutes of the Hardware Monitor's power log were lost).
                g.seen_running = false;
                g.slept = g.nudges;
                return;
            }
            g.resting = true;
            self.inner.1.notify_all();
        }
        // Compared with the end of the last sleep, not with now: news that came during the work (while nobody
        // waited) would else wait a whole round (found 2026-11-24: privacy mode from the window took a second).
        while g.nudges == g.slept && g.running == running {
            let Some(left) = until.checked_duration_since(Instant::now()).filter(|d| !d.is_zero()) else { break };
            g = self.inner.1.wait_timeout(g, left).unwrap_or_else(|e| e.into_inner()).0;
        }
        g.slept = g.nudges;
        g.seen_running = g.running;
        g.resting = false;
    }

    /// For another thread of the program, not the worker: what wakes `sleep` (a changed setting, a button, Start,
    /// Stop, `nudge`), to wait for with [`News::wait`]. Not `sleep` itself: that one also tells `finish` whether the
    /// worker has put its work away – called from a second thread, it would let Quit end the program while the
    /// worker is still busy (found 2026-12-19 in Screen Zones: the mouse could stay held in a window).
    pub fn news(&self) -> News<P> {
        let g = self.lock();
        News { rt: self.clone(), nudges: g.nudges, running: g.running }
    }

    /// Wakes the worker from `sleep` at once – another thread of the program has news for it (e.g. its own window
    /// wants other values).
    pub fn nudge(&self) {
        let mut g = self.lock();
        g.nudges += 1;
        self.inner.1.notify_all();
    }

    /// Access to the program and its settings.
    pub fn with<R>(&self, f: impl FnOnce(&mut P, &P::Settings) -> R) -> R {
        let mut g = self.lock();
        let g = &mut *g;
        f(&mut g.program, &g.settings.value)
    }

    /// The program changes a setting itself (not through the page): saved and shown like every other change – and
    /// the worker wakes at once, as after a change on the page.
    pub fn update(&self, f: impl FnOnce(&mut P::Settings)) {
        let mut g = self.lock();
        f(&mut g.settings.value);
        let g2 = &mut *g;
        g2.program.applied(&g2.settings.value);
        g.save_due = Some(Instant::now() + SAVE_DELAY);
        push(&mut g, false, None);
        g.nudges += 1;
        self.inner.1.notify_all();
    }

    /// Is the program's settings page shown somewhere (in the Toolbox)? If not, a result the page would show has to
    /// be said another way – a message box (`message_box`), e.g. after "Set up" from the tray menu.
    pub fn page_shown(&self) -> bool {
        self.lock().clients.iter().any(|c| c.want.contains(&Want::Page))
    }

    /// The Toolbox's language and look as last heard.
    pub fn look(&self) -> Look {
        self.lock().look.clone()
    }
}

/// Applied at once, written a moment later: a dragged slider writes the file once, not per step (4.3).
const SAVE_DELAY: Duration = Duration::from_millis(700);
/// With the workers off the program ends this long after the last page viewer left.
const IDLE_EXIT: Duration = Duration::from_secs(2);

/// Runs an action of the program. If it changed settings, they are applied and saved like after a `set`.
fn act<P: Program>(g: &mut Inner<P>, name: &str) -> Option<String> {
    let before = serde_json::to_value(&g.settings.value).ok();
    let Inner { program, settings, .. } = g;
    let toast = program.action(name, &mut settings.value);
    if serde_json::to_value(&settings.value).ok() != before {
        program.applied(&settings.value);
        g.save_due = Some(Instant::now() + SAVE_DELAY);
    }
    toast
}

/// The live displays were dragged into another order: the program may change settings, as after an action.
fn arrange<P: Program>(g: &mut Inner<P>, order: &[usize]) {
    let before = serde_json::to_value(&g.settings.value).ok();
    let Inner { program, settings, .. } = g;
    program.arranged(order, &mut settings.value);
    if serde_json::to_value(&settings.value).ok() != before {
        program.applied(&settings.value);
        g.save_due = Some(Instant::now() + SAVE_DELAY);
    }
}

/// Wakes a worker that waits in `Runtime::sleep`: something it should look at has changed.
fn nudge<P: Program>(g: &mut Inner<P>, rt: &Runtime<P>) {
    g.nudges += 1;
    rt.inner.1.notify_all();
}

fn build_page<P: Program>(g: &Inner<P>) -> Page {
    let v = serde_json::to_value(&g.settings.value).unwrap_or_default();
    let mut b = Builder::new(&v);
    g.program.page(&mut b, &g.settings.value);
    b.finish()
}

/// `page_again`: send the page even if it is unchanged (a refused `set`: the control that already moved snaps back).
/// `everything_for`: this connection just said `hello` and gets every state it wants, changed or not.
fn push<P: Program>(g: &mut Inner<P>, page_again: bool, everything_for: Option<&Arc<Conn>>) {
    let wanted = |g: &Inner<P>, w: Want| g.clients.iter().any(|c| c.want.contains(&w));
    // Only what somebody wants is built at all: a program nobody watches does no work for its page.
    let status = wanted(g, Want::Status).then(|| g.program.status(g.running));
    let page = wanted(g, Want::Page).then(|| build_page(g));
    let tray = wanted(g, Want::Tray).then(|| g.program.tray());
    let send_status = status.is_some() && g.last_status != status;
    let send_page = page.is_some() && (page_again || g.last_page != page);
    let send_tray = tray.is_some() && g.last_tray != tray;
    let (s, p, t) = (status.clone().map(State::Status), page.clone().map(State::Page), tray.clone().map(State::Tray));
    g.clients.retain(|c| {
        let mut ok = true;
        let everything = everything_for.is_some_and(|f| Arc::ptr_eq(&c.conn, f));
        for (send, want, state) in [(send_status, Want::Status, &s), (send_page, Want::Page, &p), (send_tray, Want::Tray, &t)] {
            if let (true, true, Some(state)) = (send || everything, c.want.contains(&want), state) {
                ok &= c.send(state);
            }
        }
        if !ok {
            // It has not read for so long that its queue is full: it is gone for us.
            c.conn.close();
        }
        ok
    });
    g.last_status = status;
    g.last_page = page;
    g.last_tray = tray;
    // The program's own icon shows the same line.
    if let (true, Some(waker)) = (g.own_icon, g.waker) {
        waker.wake();
    }
}

/// The fixed identity of the program's symbol (Windows remembers "show this icon" and where it stands per exe path
/// and uid, section 6).
const OWN_ICON: u32 = 1;
/// The live displays: uids 2, 3, 4, at most 3 – the n-th display of `tray().live` always has the same uid.
const OWN_FIRST_LIVE: u32 = 2;
const MAX_LIVE: usize = 3;

/// Internal argument between our own processes: wait until the process with this pid has ended, then start – the
/// new version after an update waits for the old one to give up the pipe.
pub const AFTER: &str = "--after";
/// How long a new version waits for the old one at most.
const AFTER_WAIT: Duration = Duration::from_secs(10);

/// Internal argument between our own processes: this process is the program's settings window (`kit::window`).
pub const PAGE_WINDOW: &str = "--page-window";

/// Tells the agent that the workers run; it then connects for status and tray (no polling, section 6). Without
/// a Toolbox nobody listens, and that is fine.
fn announce(id: &'static str) {
    std::thread::spawn(move || {
        if let Ok(c) = ipc::connect(ipc::TOOLBOX) {
            let _ = c.send(&AgentCommand::Started { id: id.to_string() });
        }
    });
}

/// How long `finish` waits for the worker to put its work away.
const PUT_AWAY: Duration = Duration::from_secs(3);

fn finish<P: Program>(rt: &Runtime<P>, g: MutexGuard<'_, Inner<P>>) -> ! {
    let mut g = put_away(rt, g);
    // Whatever happens below, the process ends: a Toolbox that does not read must not keep it alive.
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(2));
        std::process::exit(0);
    });
    g.program.shutdown();
    for uid in OWN_ICON..OWN_FIRST_LIVE + MAX_LIVE as u32 {
        tray::forget(uid);
    }
    if g.save_due.take().is_some() {
        if let Err(e) = g.settings.save() {
            log(&format!("settings could not be saved: {e}"));
        }
    }
    for c in &g.clients {
        let _ = c.conn.send(&State::Bye);
    }
    std::process::exit(0);
}

/// The workers off, and a moment for the worker to put its work away (the Hardware Monitor saves its logs when its
/// work ends) – without it, Quit and a Windows shutdown cut that off (found 2026-11-24).
fn put_away<'a, P: Program>(rt: &'a Runtime<P>, mut g: MutexGuard<'a, Inner<P>>) -> MutexGuard<'a, Inner<P>> {
    if g.running {
        g.running = false;
        rt.inner.1.notify_all();
    }
    let until = Instant::now() + PUT_AWAY;
    while !g.resting {
        let Some(left) = until.checked_duration_since(Instant::now()).filter(|d| !d.is_zero()) else {
            log("the worker did not end its work in time");
            break;
        };
        g = rt.inner.1.wait_timeout(g, left).unwrap_or_else(|e| e.into_inner()).0;
    }
    g
}

/// Starts the program's background role and never returns. `worker` runs on a thread of its own and gets the
/// runtime; it does the program's actual work while `rt.running()`.
///
/// A double-click starts with the workers on. If the program runs already, the second start only asks the
/// first one to switch its workers on and show itself, and ends (the pipe is the single-instance lock, 4.3).
pub fn run<P: Program>(program: P, worker: impl FnOnce(Runtime<P>) + Send + 'static) {
    let id = P::META.id;
    init(&P::META);
    let args: Vec<String> = std::env::args().collect();
    // The settings window: a second process, started by "Settings" when no Toolbox shows the page.
    if args.iter().any(|a| a == PAGE_WINDOW) {
        #[cfg(feature = "window")]
        {
            let look = remembered_look(&mut Settings::<P::Settings>::load(data_dir().join("settings.json")));
            i18n::set_language(&look.language);
            let manifest = crate::manifest::Manifest::parse(P::META.manifest).ok();
            let name = manifest.map(|m| m.name.get(&look.language).to_string()).unwrap_or_else(|| id.to_string());
            crate::window::run(id, &name, &look);
        }
        return;
    }
    // The new version after an update: the old one is still giving up the pipe.
    if let Some(pid) = args.iter().position(|a| a == AFTER).and_then(|i| args.get(i + 1)?.parse::<u32>().ok()) {
        crate::process::wait_exit(pid, AFTER_WAIT);
    }
    let workers = !args.iter().any(|a| a == WORKERS_OFF);
    let server = match ipc::Server::bind(id) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            if workers {
                // A connection begins with `hello`. It wants no states, so the running program leaves its look alone
                // (`greet`). One built with an older kit takes the look over: so it is the one it has saved.
                let look = remembered_look(&mut Settings::<P::Settings>::load(data_dir().join("settings.json")));
                let hello = ToolboxHello { language: look.language, theme: look.theme, zoom: look.zoom, ..Default::default() };
                // The double-click happened here; what opens for it belongs to another process.
                unsafe { AllowSetForegroundWindow(ASFW_ANY) };
                if let Ok(c) = ipc::connect(id) {
                    let _ = c.send(&Command::Hello(hello));
                    let _ = c.send(&Command::Start);
                    let _ = c.send(&Command::Show);
                }
            }
            return;
        }
        Err(e) => {
            log(&format!("the pipe could not be created: {e}"));
            return;
        }
    };

    let mut settings = Settings::<P::Settings>::load(data_dir().join("settings.json"));
    let look = remembered_look(&mut settings);
    i18n::set_language(&look.language);
    let mut program = program;
    program.applied(&settings.value);
    let inner = Inner { program, settings, look, running: workers, clients: vec![], save_due: None, last_status: None, last_page: None, last_tray: None, own_icon: false, nudges: 0, slept: 0, waker: None, resting: false, seen_running: workers };
    let rt = Runtime { inner: Arc::new((Mutex::new(inner), Condvar::new())) };
    // What Windows remembers by path follows a moved folder (section 2), and what an update put aside is removed.
    std::thread::spawn(move || {
        if let Ok(exe) = std::env::current_exe() {
            crate::autostart::repair(id, &exe);
        }
        crate::update::clean_up(&program_dir());
    });
    {
        let rt = rt.clone();
        std::thread::spawn(move || own_icon(rt));
    }
    if workers {
        announce(id);
    }
    {
        let rt = rt.clone();
        std::thread::spawn(move || {
            worker(rt.clone());
            rt.lock().resting = true;
            rt.inner.1.notify_all();
        });
    }
    // Housekeeping: delayed saving, and ending when idle with the workers off.
    {
        let rt = rt.clone();
        std::thread::spawn(move || {
            let mut idle_since = Instant::now();
            loop {
                std::thread::sleep(Duration::from_millis(200));
                let mut g = rt.lock();
                // While its workers run the program shows its icons – with a Toolbox too, so that they never
                // change hands and Windows keeps them where the user put them (section 6, 2026-12-09).
                let own_icon = g.running;
                if own_icon != g.own_icon {
                    g.own_icon = own_icon;
                    if let Some(waker) = g.waker {
                        waker.wake();
                    }
                }
                if g.save_due.is_some_and(|t| Instant::now() >= t) {
                    g.save_due = None;
                    if let Err(e) = g.settings.save() {
                        log(&format!("settings could not be saved: {e}"));
                    }
                }
                // Only a shown settings page keeps a stopped program alive – the agent is connected to every
                // running program all the time and must not keep a stopped one around (found in M0).
                if g.running || g.clients.iter().any(|c| c.want.contains(&Want::Page)) {
                    idle_since = Instant::now();
                } else if idle_since.elapsed() > IDLE_EXIT {
                    finish(&rt, g);
                }
            }
        });
    }
    loop {
        match server.accept() {
            Ok(conn) => {
                let rt = rt.clone();
                std::thread::spawn(move || serve(rt, conn));
            }
            Err(e) => {
                log(&format!("accepting a connection failed: {e}"));
                std::thread::sleep(Duration::from_millis(500));
            }
        }
    }
}

#[cfg(test)]
mod place_tests {
    use super::*;

    #[test]
    fn a_zip_preview_and_a_folder_without_write_access_are_caught() {
        let ok = std::env::temp_dir().join(format!("kit-place-{}", std::process::id()));
        assert_eq!(wrong_place(&ok, &ok.join("data")), None);
        assert!(ok.join("data").is_dir() && !ok.join("data").join(".write-test").exists(), "the probe leaves nothing behind");
        for zip in [r"C:\Users\a\AppData\Local\Temp\Temp1_Toolbox-2.0.0.zip", r"C:\Users\a\AppData\Local\Temp\7zO8A1B2C3D", r"C:\Users\a\AppData\Local\Temp\Rar$EXa1234.5678\Toolbox"] {
            assert_eq!(wrong_place(Path::new(zip), &ok.join("data")), Some("kit.start.in_zip"), "{zip}");
        }
        // Not a zip: a folder of one's own that only happens to have "temp" or "zip" in its name.
        assert_eq!(wrong_place(Path::new(r"E:\Games\Temperature\Zip Tools"), &ok.join("data")), None);
        // A data folder that cannot be made (a file is in the way) – as in Program Files without admin rights.
        std::fs::write(ok.join("blocked"), b"").unwrap();
        assert_eq!(wrong_place(&ok, &ok.join("blocked").join("data")), Some("kit.start.read_only"));
        std::fs::remove_dir_all(&ok).ok();
    }
}

#[cfg(test)]
mod look_tests {
    use super::*;

    #[derive(Serialize, Deserialize, Default)]
    #[serde(default)]
    struct S {
        level: u32,
    }

    /// The look a program starts with whose `settings.json` holds this (`None`: there is none), and its settings.
    fn start(name: &str, file: Option<&str>) -> (Look, Settings<S>) {
        let path = std::env::temp_dir().join(format!("kit-look-{}-{name}.json", std::process::id()));
        let _ = std::fs::remove_file(&path);
        if let Some(text) = file {
            std::fs::write(&path, text).unwrap();
        }
        let mut settings = Settings::load(&path);
        (remembered_look(&mut settings), settings)
    }

    #[test]
    fn a_new_program_follows_windows_and_goes_on_doing_so() {
        let (look, mut settings) = start("new", None);
        assert_eq!(look, Look { theme: "system".into(), ..Look::default() });
        assert!(!settings.path.exists(), "nothing is written for it alone");
        // The user changes a setting, and the program starts again – twice, for the second file was made from the first.
        for level in 1..=2 {
            settings.value.level = level;
            settings.save().unwrap();
            settings = Settings::load(&settings.path);
            assert_eq!((settings.existed, settings.value.level), (true, level));
            assert_eq!(remembered_look(&mut settings).theme, "system");
            assert_eq!(settings.extra(LOOK_KEY), Some(&serde_json::json!({"theme": "system"})), "the language still follows Windows");
        }
        std::fs::remove_file(&settings.path).unwrap();
    }

    #[test]
    fn a_file_that_is_there_keeps_its_look() {
        assert_eq!(Look::default().theme, "dark");
        let cases = [
            ("without", r#"{"level": 3}"#, "dark"),
            ("broken", "{ not json", "dark"),
            ("no_theme", r#"{"_toolbox": {"language": "de", "zoom": 1.25}}"#, "dark"),
            ("invalid", r#"{"_toolbox": {"language": "de", "theme": "pink", "zoom": 1.25}}"#, "dark"),
            ("no_text", r#"{"_toolbox": {"theme": 5}}"#, "dark"),
            ("light", r#"{"_toolbox": {"language": "de", "theme": "light", "zoom": 1.25}}"#, "light"),
            ("system", r#"{"_toolbox": {"theme": "system"}}"#, "system"),
        ];
        for (name, file, theme) in cases {
            let (look, settings) = start(name, Some(file));
            assert_eq!(look.theme, theme, "{file}");
            if file.contains("1.25") {
                assert_eq!((look.language.as_str(), look.zoom), ("de", 1.25), "the rest stays: {file}");
            }
            std::fs::remove_file(&settings.path).unwrap();
        }
    }
}

#[cfg(test)]
mod put_away_tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    struct Busy;
    impl Program for Busy {
        type Settings = ();
        const META: Meta = Meta { id: "kit_put_away_test", version: "0", dist: "", manifest: "" };
        fn page(&self, _p: &mut Builder, _s: &()) {}
        fn status(&self, running: bool) -> Status {
            Status { running, ..Default::default() }
        }
    }

    fn runtime(workers: bool) -> Runtime<Busy> {
        let settings = Settings::<()>::load(std::env::temp_dir().join(format!("kit-put-away-{}.json", std::process::id())));
        let inner = Inner { program: Busy, settings, look: Look::default(), running: workers, clients: vec![], save_due: None, last_status: None, last_page: None, last_tray: None, own_icon: false, nudges: 0, slept: 0, waker: None, resting: false, seen_running: workers };
        Runtime { inner: Arc::new((Mutex::new(inner), Condvar::new())) }
    }

    /// A worker like the Hardware Monitor's: rounds while running, saves when they end, rests in `sleep`.
    fn start_worker(rt: &Runtime<Busy>, round: Duration, saved: &Arc<AtomicBool>) {
        let (rt, saved) = (rt.clone(), saved.clone());
        std::thread::spawn(move || {
            loop {
                while !rt.running() {
                    rt.sleep(Duration::from_secs(3600));
                }
                while rt.running() {
                    std::thread::sleep(round); // the round's work
                    rt.sleep(Duration::from_secs(5));
                }
                saved.store(true, Ordering::SeqCst);
            }
        });
    }

    /// Quit in the middle of a round: the worker ends the round, sees the stop and saves – before `finish` goes on
    /// (before 2026-12-19 its next `sleep` counted as a rest and the save was cut off).
    #[test]
    fn quit_during_a_round_waits_for_the_save() {
        for _ in 0..3 {
            let rt = runtime(true);
            let saved = Arc::new(AtomicBool::new(false));
            start_worker(&rt, Duration::from_millis(400), &saved);
            std::thread::sleep(Duration::from_millis(100)); // now in the round
            let started = Instant::now();
            let g = put_away(&rt, rt.lock());
            assert!(saved.load(Ordering::SeqCst), "the save was cut off");
            assert!(g.resting && started.elapsed() < PUT_AWAY, "it rests again, without waiting for the time limit");
        }
    }

    /// Another thread that waits for news (like the one in Screen Zones that wakes its message loop) does not tell
    /// `finish` that the work is put away – and it does see Stop and a nudge.
    #[test]
    fn news_of_another_thread_leave_the_worker_alone() {
        let rt = runtime(true);
        let saved = Arc::new(AtomicBool::new(false));
        start_worker(&rt, Duration::from_millis(400), &saved);
        let woken = Arc::new(Mutex::new(0));
        {
            let (rt, woken) = (rt.clone(), woken.clone());
            std::thread::spawn(move || {
                let mut news = rt.news();
                loop {
                    if news.wait(Duration::from_secs(3600)) {
                        *woken.lock().unwrap() += 1;
                    }
                }
            });
        }
        std::thread::sleep(Duration::from_millis(50));
        rt.nudge();
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(*woken.lock().unwrap(), 1, "a nudge wakes it");
        let g = put_away(&rt, rt.lock()); // the worker is in its round
        assert!(saved.load(Ordering::SeqCst), "the other thread let Quit cut the save off");
        drop(g);
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(*woken.lock().unwrap(), 2, "Stop wakes it");
    }

    /// Quit while the worker sleeps between rounds, and while it rests with the workers off: no waiting either.
    #[test]
    fn quit_while_sleeping_or_stopped_is_quick() {
        let rt = runtime(true);
        let saved = Arc::new(AtomicBool::new(false));
        start_worker(&rt, Duration::from_millis(1), &saved);
        std::thread::sleep(Duration::from_millis(100)); // now in the sleep after a round
        let started = Instant::now();
        let g = put_away(&rt, rt.lock());
        assert!(saved.load(Ordering::SeqCst) && g.resting && started.elapsed() < Duration::from_millis(500));
        drop(g);

        let rt = runtime(false);
        let saved = Arc::new(AtomicBool::new(false));
        start_worker(&rt, Duration::from_millis(1), &saved);
        std::thread::sleep(Duration::from_millis(100));
        let started = Instant::now();
        let g = put_away(&rt, rt.lock());
        assert!(g.resting && started.elapsed() < Duration::from_millis(500), "a stopped worker rests at once");
    }
}
