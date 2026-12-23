//! What every exe of ours does first (`init`), and the background role of a kit program (`run`, DESIGN.md 5):
//! single instance through the pipe, `hello`, pushing states to every connection that wants them, applying `set`,
//! saving with a short delay, ending when the workers are off and nobody looks at the page any more.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{Sender, SyncSender, channel, sync_channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
use windows_sys::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};

use crate::ipc::{self, Conn};
use crate::page::{self, Builder, Page};
use crate::proto::{AgentCommand, Command, PROTOCOL, State, Status, ToolboxHello, Tray, Want};
use crate::settings::Settings;
use crate::{Meta, i18n, tray};

pub(crate) mod icon;
mod message;
mod place;
mod serve;

use icon::{own_icon, page_window};
pub use icon::open_in_toolbox;
pub use message::{confirm, message_box, tell};
pub use place::{data_dir, data_dir_variable, init, kit_note, log, program_dir, wrong_place};
use serve::serve;

/// Internal argument between our own processes (never typed by a user): start with the workers off, only to
/// serve the settings page (DESIGN.md 4.4).
pub const WORKERS_OFF: &str = "--workers-off";

/// A kit program: its settings struct, its page, its status – everything else is the kit's job.
pub trait Program: Send + 'static {
    type Settings: Serialize + DeserializeOwned + Default + Send;
    /// `const META: kit::Meta = kit::meta!();`
    const META: Meta;

    /// Text fields of the settings that nobody else may read: they stand encrypted in `settings.json` (`kit::secret`), and
    /// open everywhere else.
    const SECRETS: &'static [&'static str] = &[];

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
/// The frame's switch "Icon in the taskbar" (section 6). Missing = on.
const ICON_KEY: &str = "_tray_icon";

/// May the program show icons in the taskbar? The user says so, for all of its icons at once.
fn icon_wanted<P: Program>(g: &Inner<P>) -> bool {
    g.settings.extra(ICON_KEY).and_then(|v| v.as_bool()).unwrap_or(true)
}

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
    tx: SyncSender<Line>,
    want: Vec<Want>,
}

/// A line that waits for its connection's thread. `_out` is dropped once it is written – or never will be: so `finish` learns
/// that the last word is out.
struct Line {
    text: String,
    _out: Option<Sender<()>>,
}

impl Client {
    fn send(&self, state: &State) -> bool {
        self.queue(state, None)
    }

    fn queue(&self, state: &State, out: Option<Sender<()>>) -> bool {
        match serde_json::to_string(state) {
            Ok(text) => self.tx.try_send(Line { text, _out: out }).is_ok(),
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
    /// The program shows its tray icons: while its workers run, with and without a Toolbox (section 6) – unless the user has
    /// switched them off (`icon_wanted`).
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
    Page { icon: Some(icon_wanted(g)), ..b.finish() }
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

/// Internal argument between our own processes: who starts this one – `toolbox`, `crash` (the Toolbox, after a crash) or
/// `program` (a program that needs the Toolbox for its settings). Only for the log (`how_started`).
pub const BY: &str = "--by";

/// Why this process was started, for the first line of its life in the log.
pub fn how_started(args: &[String]) -> &'static str {
    let has = |argument: &str| args.iter().any(|a| a == argument);
    let by = args.iter().position(|a| a == BY).and_then(|i| args.get(i + 1)).map(String::as_str);
    match by {
        _ if has(AFTER) => "new version or restart",
        Some("crash") => "Toolbox, after a crash",
        Some("toolbox") => "Toolbox",
        Some("program") => "a program, for its settings",
        _ if has(crate::autostart::ARGUMENT) => "autostart",
        // Only the Toolbox's window starts a program for its page alone.
        _ if has(WORKERS_OFF) => "Toolbox",
        _ => "by hand",
    }
}

/// Starts a thread with a name; a panic names it in the log. Panics if Windows cannot start one, like `std::thread::spawn`.
pub fn thread(name: &str, f: impl FnOnce() + Send + 'static) -> std::thread::JoinHandle<()> {
    std::thread::Builder::new().name(name.to_string()).spawn(f).expect("failed to spawn thread")
}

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

/// How far this process is: its workers have never run (it only serves its page), they have – the log has its start line –,
/// or it ends.
static LIFE: AtomicU8 = AtomicU8::new(SERVES);
const SERVES: u8 = 0;
const STARTED: u8 = 1;
const ENDS: u8 = 2;

/// The start line, once per process: when its workers run for the first time.
fn note_start(version: &str) {
    if LIFE.compare_exchange(SERVES, STARTED, Ordering::SeqCst, Ordering::SeqCst).is_ok() {
        let args: Vec<String> = std::env::args().collect();
        log(&format!("start v{version}{}, pid {} ({})", kit_note(), std::process::id(), how_started(&args)));
    }
}

fn ending() -> bool {
    LIFE.load(Ordering::SeqCst) == ENDS
}

/// How long the last word to every connection may take.
const BYE: Duration = Duration::from_millis(500);

/// Ends the program on purpose; `reason` is for the log. `held`: the runtime, if the caller has it locked. Only the first call
/// does it – a later one (the housekeeping, a second Quit) lets go of the runtime and waits for the end.
fn finish<'a, P: Program>(rt: &'a Runtime<P>, held: Option<MutexGuard<'a, Inner<P>>>, reason: &str) -> ! {
    let before = LIFE.swap(ENDS, Ordering::SeqCst);
    if before == ENDS {
        drop(held);
        loop {
            std::thread::park();
        }
    }
    // Whatever hangs below – even the lock of the runtime or the log's drive –, the process ends.
    let saved = guard();
    // Before anything that waits: when Windows shuts down, there may be no time left later.
    if before == STARTED {
        log(&format!("end: {reason}"));
    }
    let mut g = put_away(rt, held.unwrap_or_else(|| rt.lock()));
    // Before `shutdown`, which may hang and cannot change them. From here on the runtime stays locked. The housekeeping may
    // be writing an older state right now: this one comes after it.
    if g.save_due.take().is_some() {
        let _writing = writing();
        if let Err(e) = g.settings.save() {
            log(&format!("settings could not be saved: {e}"));
        }
    }
    *saved.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
    // Behind what still waits for the connection, so that nothing comes after it (until 2026-12-22 a last status could). Each
    // connection has a thread of its own that writes: a client that does not read must not keep it from the agent, which would
    // take the end for a crash.
    let (out, byes) = channel::<()>();
    for c in &g.clients {
        c.queue(&State::Bye, Some(out.clone()));
    }
    drop(out);
    let until = Instant::now() + BYE;
    g.program.shutdown();
    for uid in OWN_ICON..OWN_FIRST_LIVE + MAX_LIVE as u32 {
        tray::forget(uid);
    }
    // Ends with an error when the last one is out, or when the time is over.
    let _ = byes.recv_timeout(until.saturating_duration_since(Instant::now()));
    std::process::exit(0);
}

/// When the process is ended from outside of `finish`. A Toolbox of 1.0.1 waits 5 s after Quit, then it says that the program
/// did not stop – so a little less. The settings come first: something is left for what follows them, and as long as
/// they are not through, it waits for them. But not for ever.
fn guard_ends(start: Instant, saved: Option<Instant>) -> Instant {
    let latest = start + Duration::from_secs(8);
    saved.map_or(latest, |saved| (saved + Duration::from_millis(1500)).max(start + Duration::from_millis(4500)).min(latest))
}

/// Watches over `finish`, which notes in the result when the settings are through.
fn guard() -> Arc<Mutex<Option<Instant>>> {
    let (start, saved) = (Instant::now(), Arc::new(Mutex::new(None)));
    let noted = saved.clone();
    // Without this thread the program still ends the usual way, so a failed start is no reason to stop here.
    let _ = std::thread::Builder::new().name("guard".into()).spawn(move || {
        loop {
            let left = guard_ends(start, *noted.lock().unwrap_or_else(|e| e.into_inner())).saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            std::thread::sleep(left.min(Duration::from_millis(100)));
        }
        // Another thread writes: a log on a drive that does not answer must not hold this one up.
        let (tx, written) = channel();
        let _ = std::thread::Builder::new().spawn(move || {
            log("the program did not end in time");
            let _ = tx.send(());
        });
        let _ = written.recv_timeout(Duration::from_millis(200));
        // Not `exit`: that one waits for what a hanging thread may hold (Windows' lock around loading DLLs).
        unsafe { TerminateProcess(GetCurrentProcess(), 0) };
    });
    saved
}

/// A save that failed – another program holds the file – is tried again this much later.
const SAVE_AGAIN: Duration = Duration::from_secs(60);

/// Whoever writes the settings holds this: two writers of one file would get in each other's way. Taken with the runtime
/// locked, never the other way round.
fn writing() -> MutexGuard<'static, ()> {
    static WRITING: Mutex<()> = Mutex::new(());
    WRITING.lock().unwrap_or_else(|e| e.into_inner())
}

/// Writes the settings if a change waits for it long enough; `again`: how long after a failure. The runtime is free while
/// it writes: that takes 2 s if another program holds the file, and the worker, the page and the tray would wait along.
fn save_if_due<'a, P: Program>(rt: &'a Runtime<P>, mut g: MutexGuard<'a, Inner<P>>, again: Duration) -> MutexGuard<'a, Inner<P>> {
    let Some(due) = g.save_due.filter(|t| Instant::now() >= *t) else { return g };
    // It stays due until it is written: a Quit meanwhile saves by itself (`finish`).
    let written = match g.settings.content() {
        Ok(content) => {
            let (path, only_me) = (g.settings.path.clone(), writing());
            drop(g);
            let written = crate::file::write(&path, content.as_bytes());
            // Before the runtime: `finish` takes the two the other way round.
            drop(only_me);
            g = rt.lock();
            written
        }
        Err(e) => Err(e),
    };
    if let Err(e) = &written {
        log(&format!("settings could not be saved: {e}"));
    }
    // Something changed meanwhile has a time of its own, and is not in the file yet.
    if g.save_due == Some(due) {
        g.save_due = written.is_err().then(|| Instant::now() + again);
    }
    g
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
            crate::window::run(&P::META, &look);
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

    if workers {
        note_start(P::META.version);
    }
    let mut settings = Settings::<P::Settings>::load(data_dir().join("settings.json"));
    let look = remembered_look(&mut settings);
    i18n::set_language(&look.language);
    let save_due = settings.reveal(P::SECRETS).then(Instant::now);
    let mut program = program;
    program.applied(&settings.value);
    let inner = Inner { program, settings, look, running: workers, clients: vec![], save_due, last_status: None, last_page: None, last_tray: None, own_icon: false, nudges: 0, slept: 0, waker: None, resting: false, seen_running: workers };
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
        thread("icon", move || own_icon(rt));
    }
    if workers {
        announce(id);
    }
    {
        let rt = rt.clone();
        thread("worker", move || {
            worker(rt.clone());
            rt.lock().resting = true;
            rt.inner.1.notify_all();
        });
    }
    // Housekeeping: delayed saving, and ending when idle with the workers off.
    {
        let rt = rt.clone();
        thread("housekeeping", move || {
            let mut idle_since = Instant::now();
            loop {
                std::thread::sleep(Duration::from_millis(200));
                let mut g = rt.lock();
                // While its workers run the program shows its icons – with a Toolbox too, so that they never
                // change hands and Windows keeps them where the user put them (section 6, 2026-12-09).
                let own_icon = g.running && icon_wanted(&g);
                if own_icon != g.own_icon {
                    g.own_icon = own_icon;
                    if let Some(waker) = g.waker {
                        waker.wake();
                    }
                }
                g = save_if_due(&rt, g, SAVE_AGAIN);
                // Only a shown settings page keeps a stopped program alive – the agent is connected to every
                // running program all the time and must not keep a stopped one around (found in M0).
                if g.running || g.clients.iter().any(|c| c.want.contains(&Want::Page)) {
                    idle_since = Instant::now();
                } else if idle_since.elapsed() > IDLE_EXIT {
                    finish(&rt, Some(g), "nobody needs it any more");
                }
            }
        });
    }
    // Without an icon a start by hand would show nothing at all: then it leads where a second one does.
    if workers && how_started(&args) == "by hand" {
        let mut g = rt.lock();
        if !icon_wanted(&g) {
            g.program.show();
        }
    }
    loop {
        match server.accept() {
            Ok(conn) => {
                let rt = rt.clone();
                thread("pipe", move || serve(rt, conn));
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
mod life_tests {
    use super::*;

    #[test]
    fn how_a_process_was_started() {
        let rows: [(&[&str], &str); 14] = [
            (&[AFTER, "123"], "new version or restart"),
            (&[AFTER, "123", BY, "toolbox"], "new version or restart"),
            (&[BY, "crash"], "Toolbox, after a crash"),
            (&[BY, "toolbox"], "Toolbox"),
            (&[BY, "program"], "a program, for its settings"),
            (&icon::FOR_SETTINGS, "a program, for its settings"),
            (&[crate::autostart::ARGUMENT, BY, "crash"], "Toolbox, after a crash"),
            (&[crate::autostart::ARGUMENT], "autostart"),
            (&[WORKERS_OFF], "Toolbox"),
            (&[], "by hand"),
            // A word it does not know, or none: as if `--by` were not there.
            (&[BY, "moon"], "by hand"),
            (&[BY], "by hand"),
            (&[crate::autostart::ARGUMENT, BY, "moon"], "autostart"),
            (&[BY, "moon", WORKERS_OFF], "Toolbox"),
        ];
        for (args, words) in rows {
            let args: Vec<String> = [r"C:\Tools\Demo.exe"].iter().chain(args).map(|a| a.to_string()).collect();
            assert_eq!(how_started(&args), words, "{args:?}");
        }
    }

    #[test]
    fn a_thread_has_its_name() {
        let (tx, name) = channel();
        thread("follow kit_demo", move || tx.send(std::thread::current().name().map(String::from)).unwrap()).join().unwrap();
        assert_eq!(name.recv().unwrap().as_deref(), Some("follow kit_demo"));
    }

    #[test]
    fn when_the_guard_ends_the_process() {
        let start = Instant::now();
        let ends = |saved: Option<u64>| guard_ends(start, saved.map(|ms| start + Duration::from_millis(ms))).duration_since(start).as_millis();
        for (saved, end) in [(Some(0), 4500), (Some(3000), 4500), (Some(3100), 4600), (Some(5000), 6500), (Some(6500), 8000), (Some(7900), 8000), (None, 8000)] {
            assert_eq!(ends(saved), end, "{saved:?}");
        }
    }
}

#[cfg(test)]
mod put_away_tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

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

    /// The folder cannot be made while a file is in its place: the first save fails, the second one writes the change.
    #[test]
    fn a_failed_save_is_tried_again() {
        let rt = runtime(true);
        let dir = std::env::temp_dir().join(format!("kit-save-again-{}", std::process::id()));
        std::fs::write(&dir, b"").unwrap();
        let again = Duration::from_millis(300);
        let mut g = rt.lock();
        g.settings.path = dir.join("settings.json");
        g.settings.set_extra("note", 5.into());
        g = save_if_due(&rt, g, again);
        assert!(g.save_due.is_none(), "nothing has changed");
        g.save_due = Some(Instant::now());
        g = save_if_due(&rt, g, again);
        assert!(g.save_due.is_some_and(|t| t > Instant::now()), "it failed and is due again");
        std::fs::remove_file(&dir).unwrap();
        g = save_if_due(&rt, g, again);
        assert!(!g.settings.path.exists(), "not before its time");
        std::thread::sleep(again);
        g = save_if_due(&rt, g, again);
        assert!(g.save_due.is_none());
        assert_eq!(std::fs::read_to_string(&g.settings.path).unwrap().replace(char::is_whitespace, ""), r#"{"note":5}"#);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Another program holds the settings file. Whoever needs the runtime meanwhile gets it at once, and what is changed in that
    /// time is saved as well.
    #[test]
    fn a_held_file_holds_up_nobody() {
        use std::os::windows::fs::OpenOptionsExt;
        let rt = runtime(true);
        let dir = std::env::temp_dir().join(format!("kit-save-held-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        std::fs::write(&path, "{}").unwrap();
        let note = |n: u32| {
            let mut g = rt.lock();
            g.settings.set_extra("note", n.into());
            g.save_due = Some(Instant::now());
        };
        let saved = || std::fs::read_to_string(&path).unwrap().replace(char::is_whitespace, "");
        rt.lock().settings.path = path.clone();
        // Others may read it, but not replace it.
        let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(&path).unwrap();
        note(1);
        let saving = {
            let rt = rt.clone();
            std::thread::spawn(move || drop(save_if_due(&rt, rt.lock(), Duration::from_secs(60))))
        };
        let begun = Instant::now();
        while !dir.join("settings.json.tmp").exists() {
            assert!(begun.elapsed() < Duration::from_secs(10), "it does not write");
            std::thread::sleep(Duration::from_millis(1));
        }
        let asked = Instant::now();
        note(2);
        assert!(asked.elapsed() < Duration::from_millis(500), "the runtime was locked for {:?}", asked.elapsed());
        assert!(!saving.is_finished(), "it still waits for the file");
        drop(held);
        saving.join().unwrap();
        assert_eq!(saved(), r#"{"note":1}"#);
        // The later change is due, although a save has just come through.
        let g = save_if_due(&rt, rt.lock(), Duration::from_secs(60));
        assert!(g.save_due.is_none());
        assert_eq!(saved(), r#"{"note":2}"#);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A worker like the Hardware Monitor's: rounds while running, saves when they end, rests in `sleep`. Comes back when the
    /// first round has begun, or the workers are off: on a busy PC its thread may start late.
    fn start_worker(rt: &Runtime<Busy>, round: Duration, saved: &Arc<AtomicBool>) {
        let works = rt.running();
        let (rt, saved) = (rt.clone(), saved.clone());
        let (begins, begun) = channel();
        std::thread::spawn(move || {
            loop {
                while !rt.running() {
                    rt.sleep(Duration::from_secs(3600));
                }
                while rt.running() {
                    let _ = begins.send(());
                    std::thread::sleep(round); // the round's work
                    rt.sleep(Duration::from_secs(5));
                }
                saved.store(true, Ordering::SeqCst);
            }
        });
        if works {
            begun.recv().unwrap();
        }
    }

    /// Quit in the middle of a round: the worker ends the round, sees the stop and saves – before `finish` goes on
    /// (before 2026-12-19 its next `sleep` counted as a rest and the save was cut off).
    #[test]
    fn quit_during_a_round_waits_for_the_save() {
        for _ in 0..3 {
            let rt = runtime(true);
            let saved = Arc::new(AtomicBool::new(false));
            start_worker(&rt, Duration::from_millis(400), &saved);
            std::thread::sleep(Duration::from_millis(100)); // in the middle of the round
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
        let (wakes, woken) = channel();
        {
            // Made here: what happens before its thread has started is news, too.
            let mut news = rt.news();
            std::thread::spawn(move || {
                loop {
                    if news.wait(Duration::from_secs(3600)) {
                        let _ = wakes.send(());
                    }
                }
            });
        }
        let woken = || woken.recv_timeout(Duration::from_secs(10)).is_ok();
        rt.nudge();
        assert!(woken(), "a nudge wakes it");
        let g = put_away(&rt, rt.lock()); // the worker is in its round
        assert!(saved.load(Ordering::SeqCst), "the other thread let Quit cut the save off");
        drop(g);
        assert!(woken(), "Stop wakes it");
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
