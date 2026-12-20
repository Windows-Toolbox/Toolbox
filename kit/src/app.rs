//! What every exe of ours does first (`init`), and the background role of a kit program (`run`, DESIGN.md 5):
//! single instance through the pipe, `hello`, pushing states to every connection that wants them, applying `set`,
//! saving with a short delay, ending when the workers are off and nobody looks at the page any more.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{SyncSender, sync_channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::ipc::{self, Conn};
use crate::page::{self, Builder, Page};
use crate::proto::{AgentCommand, Command, PROTOCOL, State, Status, ToolboxHello, Tray, Want};
use crate::settings::Settings;
use crate::{Meta, i18n, tray};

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
    /// `show`: open the program's own window and bring it to the front.
    fn show(&mut self) {}
    /// The program is about to end on purpose (`quit`, or nobody needs it any more).
    fn shutdown(&mut self) {}
}

// ---------- what every process does first ----------

static DATA_DIR: OnceLock<PathBuf> = OnceLock::new();

/// First thing in `main` of every exe (`run` calls it itself): one application id for all processes of the
/// program, so Windows treats them as one (taskbar, pinning – section 8); where the data lives; a panic goes to
/// `log.txt` instead of nowhere.
pub fn init(meta: &Meta) {
    let aumid = ipc::wide(&format!("WindowsToolbox.{}", meta.id));
    unsafe { windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(aumid.as_ptr()) };
    let _ = DATA_DIR.set(find_data_dir(meta));
    // Started by kit::setup with admin rights: do the job and end – nothing else of the program runs.
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).is_some_and(|a| a == crate::setup::HELPER) {
        crate::setup::helper(Path::new(args.get(2).map_or("", String::as_str)));
    }
    std::panic::set_hook(Box::new(|info| {
        log(&format!("PANIC: {info}"));
        // A program whose thread died would look alive but do nothing. Ending makes the crash visible: the pipe
        // closes without `bye`, and the Toolbox shows "crashed" with a link to this log (section 8).
        std::process::exit(101);
    }));
    // Tests give the program a data folder of their own; that one is always fine.
    if std::env::var_os(data_dir_variable(meta.id)).is_none() {
        if let Some(id) = wrong_place(&program_dir(), &data_dir()) {
            let manifest = crate::manifest::Manifest::parse(meta.manifest).ok();
            crate::i18n::set_language(crate::i18n::system_language());
            let lang = crate::i18n::language();
            let name = manifest.as_ref().map(|m| m.name.get(&lang).to_string()).filter(|n| !n.is_empty()).unwrap_or_else(|| meta.id.to_string());
            let exe = manifest.and_then(|m| m.exe).unwrap_or_default();
            let text = crate::i18n::format(id, &[("name", name.clone()), ("exe", exe), ("folder", program_dir().display().to_string())]);
            message_box(&name, &text, true);
            std::process::exit(1);
        }
    }
}

/// The two classic mistakes (DESIGN.md 9), caught before the program runs half-working and loses its settings:
/// started from inside a zip – Windows then runs it from a temporary folder – or from a folder it cannot write to
/// (Program Files). The id of the text that says what to do instead; `None` if all is well.
pub fn wrong_place(folder: &Path, data: &Path) -> Option<&'static str> {
    if in_zip_preview(folder) {
        return Some("kit.start.in_zip");
    }
    if !writable(data) {
        return Some("kit.start.read_only");
    }
    None
}

/// The temporary folders zip programs run a file from: Explorer `Temp1_<name>.zip`, 7-Zip `7zO…`, WinRAR `Rar$EX…`.
fn in_zip_preview(folder: &Path) -> bool {
    folder.components().any(|c| {
        let part = c.as_os_str().to_string_lossy().to_lowercase();
        (part.starts_with("temp") && part.ends_with(".zip")) || part.starts_with("7zo") || part.starts_with("rar$ex")
    })
}

/// Whether the program can keep its settings: `data\` is there or can be made, and a file can be written into it.
fn writable(data: &Path) -> bool {
    let probe = data.join(".write-test");
    let ok = std::fs::create_dir_all(data).is_ok() && std::fs::write(&probe, b"").is_ok();
    let _ = std::fs::remove_file(&probe);
    ok
}

/// Internal, for tests – they must never touch the settings that are really in use: the environment variable
/// that gives the program `id` another data folder. One per program, because a started program inherits the
/// variables of whoever started it, and the Toolbox's folder must not become the folder of a program it starts.
pub fn data_dir_variable(id: &str) -> String {
    format!("TOOLBOX_DATA_DIR_{}", id.to_uppercase())
}

fn find_data_dir(meta: &Meta) -> PathBuf {
    if let Some(dir) = std::env::var_os(data_dir_variable(meta.id)) {
        return PathBuf::from(dir);
    }
    let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(PathBuf::from)).unwrap_or_default();
    // Started from cargo's build folder (`cargo run`): use the same data as the built program in dist\, so there
    // is one set of settings, not two. Cargo's build folders are recognised by their `.fingerprint` folder.
    let dist = PathBuf::from(meta.dist);
    if exe_dir.join(".fingerprint").is_dir() && dist.parent().is_some_and(|p| p.is_dir()) {
        return dist.join("data");
    }
    exe_dir.join("data")
}

/// Where the program keeps what is yours: `data\` next to the exe – `settings.json`, `log.txt`.
pub fn data_dir() -> PathBuf {
    DATA_DIR.get().cloned().unwrap_or_else(|| std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("data"))).unwrap_or_default())
}

/// The folder the program lies in (the one that holds `data\`).
pub fn program_dir() -> PathBuf {
    data_dir().parent().map(PathBuf::from).unwrap_or_default()
}

/// Appends a line with date and time to `data\log.txt`.
pub fn log(msg: &str) {
    use std::io::Write;
    let dir = data_dir();
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join("log.txt");
    // Keep it small: beyond 1 MB the old log is put aside (and replaces the one put aside before).
    if std::fs::metadata(&file).is_ok_and(|m| m.len() > 1_000_000) {
        let _ = std::fs::rename(&file, dir.join("log.old.txt"));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(file) {
        let t = unsafe {
            let mut t = std::mem::zeroed();
            windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t);
            t
        };
        let _ = writeln!(f, "{:04}-{:02}-{:02} {:02}:{:02}:{:02} {msg}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
    }
}

/// A plain Windows message box – for the few things that must be said when no window can be shown.
pub fn message_box(title: &str, text: &str, error: bool) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_ICONINFORMATION, MB_OK, MessageBoxW};
    if !ipc::sandbox().is_empty() {
        log(&format!("message box: {title}: {text}"));
        return; // tests show nothing
    }
    let (title, text) = (ipc::wide(title), ipc::wide(text));
    unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), MB_OK | if error { MB_ICONERROR } else { MB_ICONINFORMATION }) };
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
/// Menu ids of the own icon; a program's own entries follow from `MENU_PROGRAM` on.
const MENU_SETTINGS: u32 = 1;
const MENU_QUIT: u32 = 2;
const MENU_AUTOSTART: u32 = 3;
const MENU_UPDATE: u32 = 4;
const MENU_PROGRAM: u32 = 10;

/// Internal argument between our own processes: wait until the process with this pid has ended, then start – the
/// new version after an update waits for the old one to give up the pipe.
pub const AFTER: &str = "--after";
/// How long a new version waits for the old one at most.
const AFTER_WAIT: Duration = Duration::from_secs(10);

/// Opens the program's page in the Toolbox, if one runs. `false` if there is none.
pub fn open_in_toolbox(id: &str) -> bool {
    ipc::connect(ipc::TOOLBOX).is_ok_and(|c| c.send(&AgentCommand::Show { id: Some(id.to_string()) }).is_ok())
}

/// How long a Toolbox started for "Settings" may take until its pipe is there.
const TOOLBOX_START: Duration = Duration::from_secs(10);

/// The left-to-right order of the shown live displays (indices into `tray().live`) – `None` while one of them is
/// not in the taskbar (in the overflow) or two stand on the same place: then nothing can be said.
fn live_order(icon: &tray::Tray, shown: usize) -> Option<Vec<usize>> {
    let lefts: Vec<i32> = (0..shown).map(|i| icon.left(OWN_FIRST_LIVE + i as u32)).collect::<Option<_>>()?;
    let mut order: Vec<usize> = (0..shown).collect();
    order.sort_by_key(|&i| lefts[i]);
    order.windows(2).all(|w| lefts[w[0]] != lefts[w[1]]).then_some(order)
}

/// The thread of the program's tray icons (section 6): its live displays, or its symbol if it names none – each
/// with the program's line and menu, plus Settings and Quit. They exist while the workers run, with and without
/// a Toolbox, so that Windows keeps them where the user put them. It sleeps in the Windows message loop.
fn own_icon<P: Program>(rt: Runtime<P>) {
    let manifest = crate::manifest::Manifest::parse(P::META.manifest).ok();
    let name = manifest.as_ref().map(|m| m.name.clone()).unwrap_or_default();
    // What the Toolbox would offer on the program's page, where the program can do it alone (section 6).
    let background = manifest.as_ref().is_some_and(|m| m.background);
    let updatable = manifest.as_ref().is_some_and(|m| m.repository.is_some() && m.update_key.is_some());
    let waker = tray::create({
        let rt = rt.clone();
        // The actions of the program's entries in the menu as it was last shown.
        let mut actions: Vec<String> = vec![];
        // How many live displays are shown.
        let mut live_shown = 0;
        // Their order in the taskbar as last told to the program.
        let mut told: Option<Vec<usize>> = None;
        move |icon, event| {
            let name = name.get(&i18n::language()).to_string();
            match event {
                tray::Event::Wake => {
                    let g = rt.lock();
                    let (tray, own) = (g.program.tray(), g.own_icon);
                    drop(g);
                    let tip = if tray.line.is_empty() { name } else { format!("{name}: {}", tray.line) };
                    let live: Vec<_> = if own { tray.live.into_iter().take(MAX_LIVE).collect() } else { vec![] };
                    // The program says which symbols it shows: its live displays (the Hardware Monitor: its two
                    // numbers). Only if it names none, the program's own symbol – it must stay reachable.
                    if own && live.is_empty() {
                        icon.set_icon(OWN_ICON, tray::Icon::Program, &tip);
                    } else {
                        icon.remove_icon(OWN_ICON);
                    }
                    // The numbers, as the Toolbox shows them; each carries the whole menu.
                    for (i, display) in live.iter().enumerate() {
                        let text: String = display.text.chars().take(3).collect();
                        let color = tray::health_color(display.state);
                        let shows = if display.logo { tray::Icon::Logo(&text, color) } else { tray::Icon::Text(&text, color, display.stripe) };
                        icon.set_icon(OWN_FIRST_LIVE + i as u32, shows, &tip);
                    }
                    for i in live.len()..live_shown {
                        icon.remove_icon(OWN_FIRST_LIVE + i as u32);
                    }
                    live_shown = live.len();
                    // The user may have dragged them around: the program learns the order (and keeps it). Read at
                    // every update of the icons – no polling of its own; Windows tells nobody about a drag.
                    if live_shown > 1
                        && let Some(order) = live_order(icon, live_shown)
                        && told.as_ref() != Some(&order)
                    {
                        let mut g = rt.lock();
                        arrange(&mut g, &order);
                        push(&mut g, false, None);
                        told = Some(order);
                    }
                }
                // A live display shows its program (the Hardware Monitor's detail window), as in the Toolbox – or
                // does what the program named for its click (Claude Accounts: the next account).
                tray::Event::LeftClick(uid) if uid >= OWN_FIRST_LIVE => {
                    let mut g = rt.lock();
                    let click = g.program.tray().live.into_iter().nth((uid - OWN_FIRST_LIVE) as usize).and_then(|d| d.click);
                    match click {
                        Some(action) => run_action(&rt, g, &action, &name),
                        None => g.program.show(),
                    }
                }
                tray::Event::LeftClick(_) => settings(&rt, &name),
                tray::Event::Menu => {
                    let tray = rt.lock().program.tray();
                    let mut items = vec![];
                    if !tray.line.is_empty() {
                        items.push(tray::Item::info(tray.line));
                        items.push(tray::Item::Separator);
                    }
                    actions = tray.menu.iter().map(|m| m.action.clone()).collect();
                    items.extend(tray.menu.iter().enumerate().map(|(i, m)| tray::Item::entry(MENU_PROGRAM + i as u32, m.label.clone())));
                    items.push(tray::Item::entry(MENU_SETTINGS, crate::t!("kit.tray.settings")));
                    if background {
                        items.push(tray::Item::entry(MENU_AUTOSTART, autostart_label::<P>()));
                    }
                    if updatable {
                        items.push(tray::Item::entry(MENU_UPDATE, crate::t!("kit.tray.update")));
                    }
                    items.push(tray::Item::Separator);
                    items.push(tray::Item::entry(MENU_QUIT, crate::t!("kit.tray.quit")));
                    return items;
                }
                tray::Event::Chosen(MENU_SETTINGS) => settings(&rt, &name),
                tray::Event::Chosen(MENU_AUTOSTART) => toggle_autostart::<P>(&name),
                tray::Event::Chosen(MENU_UPDATE) => update_alone(&rt, &name),
                tray::Event::Chosen(MENU_QUIT) => finish(&rt, rt.lock()),
                // Windows shuts down or logs off: like Quit, so that the worker saves what it holds.
                tray::Event::EndSession => finish(&rt, rt.lock()),
                tray::Event::Chosen(n) => {
                    if let Some(action) = actions.get((n - MENU_PROGRAM) as usize) {
                        run_action(&rt, rt.lock(), action, &name);
                    }
                }
            }
            vec![]
        }
    });
    rt.lock().waker = Some(waker);
    tray::run_loop();
}

/// A program's action from its own tray icons (a menu entry, a click on a live display), as the Toolbox would run it.
fn run_action<P: Program>(rt: &Runtime<P>, mut g: MutexGuard<'_, Inner<P>>, action: &str, name: &str) {
    let toast = act(&mut g, action);
    nudge(&mut g, rt);
    push(&mut g, false, None);
    drop(g);
    // What would be a toast in the Toolbox: here a message, so the click is answered.
    if let Some(text) = toast {
        tell(name, &text, false);
    }
}

/// "Settings" in the program's own tray menu: its page in the running Toolbox. If none runs, the page opens in a
/// window of the program's own (feature `window`, `kit::window`) – no Toolbox is started for it (the user's choice,
/// 2026-12-11). Only a program without that feature starts the Toolbox that last said `hello` (without its window,
/// then on this page), and without one it names its settings file in a message.
fn settings<P: Program>(rt: &Runtime<P>, name: &str) {
    let id = P::META.id;
    if open_in_toolbox(id) || page_window() {
        return;
    }
    let exe = rt.lock().settings.extra(TOOLBOX_EXE_KEY).and_then(|v| v.as_str()).map(PathBuf::from).filter(|p| p.is_file());
    let name = name.to_string();
    // Waiting for the Toolbox takes a moment – not on the tray's thread.
    std::thread::spawn(move || {
        if let Some(exe) = exe {
            let started = crate::process::spawn(&exe, &[crate::autostart::ARGUMENT]);
            if started.is_ok() && ipc::connect_wait(ipc::TOOLBOX, TOOLBOX_START).is_ok() && open_in_toolbox(id) {
                return;
            }
            log(&format!("the Toolbox could not be started for the settings ({}): {started:?}", exe.display()));
        }
        let text = crate::t!("kit.tray.no_toolbox", file = data_dir().join("settings.json").display());
        message_box(&name, &text, false);
    });
}

/// Internal argument between our own processes: this process is the program's settings window (`kit::window`).
pub const PAGE_WINDOW: &str = "--page-window";

/// The settings window's process while it may be open.
static PAGE_WINDOW_PID: Mutex<Option<u32>> = Mutex::new(None);

/// Opens the program's page in a window of its own – or brings the one already open to the front. `false` if the
/// program has no such window (built without the feature `window`) or it could not be started.
fn page_window() -> bool {
    if !cfg!(feature = "window") {
        return false;
    }
    let mut pid = PAGE_WINDOW_PID.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(open) = *pid
        && !crate::process::wait_exit(open, Duration::ZERO)
    {
        to_front(open);
        return true;
    }
    match std::env::current_exe().and_then(|exe| crate::process::spawn(&exe, &[PAGE_WINDOW])) {
        Ok(started) => {
            *pid = Some(started);
            true
        }
        Err(e) => {
            log(&format!("the settings window could not be started: {e}"));
            false
        }
    }
}

/// Brings the visible window of process `pid` to the front (restored if it was minimised).
fn to_front(pid: u32) {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    unsafe extern "system" fn each(hwnd: HWND, wanted: LPARAM) -> windows_sys::core::BOOL {
        let mut of = 0u32;
        unsafe {
            GetWindowThreadProcessId(hwnd, &mut of);
            if of == wanted as u32 && IsWindowVisible(hwnd) != 0 && GetWindow(hwnd, GW_OWNER).is_null() {
                if IsIconic(hwnd) != 0 {
                    ShowWindow(hwnd, SW_RESTORE);
                }
                SetForegroundWindow(hwnd);
                return 0;
            }
        }
        1
    }
    unsafe { EnumWindows(Some(each), pid as LPARAM) };
}

/// A message box on a thread of its own – the caller (the tray's message loop, a worker) goes on meanwhile.
pub fn tell(title: &str, text: &str, error: bool) {
    let (title, text) = (title.to_string(), text.to_string());
    std::thread::spawn(move || message_box(&title, &text, error));
}

/// A question with Yes and No; `true` for Yes. Tests show nothing and answer No.
pub fn confirm(title: &str, text: &str) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{IDYES, MB_ICONQUESTION, MB_YESNO, MessageBoxW};
    if !ipc::sandbox().is_empty() {
        log(&format!("question: {title}: {text}"));
        return false;
    }
    let (title, text) = (ipc::wide(title), ipc::wide(text));
    unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), MB_YESNO | MB_ICONQUESTION) == IDYES }
}

/// The program's exe by the name in its manifest – not necessarily the running file: `build.ps1` and an update
/// rename a running exe aside and put the new one under the name. What autostart and a restart are meant to start.
fn installed_exe<P: Program>() -> PathBuf {
    let running = std::env::current_exe().unwrap_or_default();
    let named = crate::manifest::Manifest::parse(P::META.manifest).ok().and_then(|m| m.exe).map(|exe| program_dir().join(exe));
    named.filter(|p| p.is_file()).unwrap_or(running)
}

fn same_file(a: &Path, b: &Path) -> bool {
    matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

/// Whether the autostart entry is this copy's: it names this exe, or an exe that is gone (a moved folder, which
/// the next start repairs). Another copy's entry is left alone (DESIGN.md 2).
fn autostart_mine(entry: &crate::autostart::Entry, exe: &Path) -> bool {
    entry.target.as_ref().is_some_and(|t| !t.exists() || same_file(t, exe))
}

/// "Start with Windows" in the own menu – with a check mark when on, as the Toolbox's switch would show it.
fn autostart_label<P: Program>() -> String {
    use crate::autostart::State;
    let entry = crate::autostart::read(P::META.id);
    match entry.state {
        State::On if autostart_mine(&entry, &installed_exe::<P>()) => format!("✓ {}", crate::t!("kit.tray.autostart")),
        State::DisabledByWindows if autostart_mine(&entry, &installed_exe::<P>()) => crate::t!("kit.tray.autostart_disabled"),
        _ => crate::t!("kit.tray.autostart"),
    }
}

/// The same as the switch on the program's page in the Toolbox: on writes the entry for this exe (and switches on
/// one Windows had switched off), off removes it – only if it is this copy's.
fn toggle_autostart<P: Program>(name: &str) {
    use crate::autostart::{self, State};
    let (id, exe) = (P::META.id, installed_exe::<P>());
    let entry = autostart::read(id);
    let on = entry.state == State::On && autostart_mine(&entry, &exe);
    if let Err(e) = autostart::set(id, if on { None } else { Some(&exe) }) {
        tell(name, &crate::t!("kit.tray.autostart_failed", why = e), true);
    }
}

/// "Check for updates" in the own menu (DESIGN.md 9): the same steps as "Update" in the Toolbox – ask GitHub, load
/// a newer release, check its signature against the key of the installed version, swap the files – and then the
/// new version starts and this one ends. Asks before it installs. On a thread of its own: it waits for GitHub.
fn update_alone<P: Program>(rt: &Runtime<P>, name: &str) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    let (rt, name) = (rt.clone(), name.to_string());
    std::thread::spawn(move || {
        let result = (|| -> Result<Option<String>, String> {
            let manifest = crate::manifest::Manifest::parse(P::META.manifest)?;
            let (Some(repository), Some(key)) = (&manifest.repository, &manifest.update_key) else { return Err(crate::t!("kit.update.not_possible")) };
            let home = program_dir();
            // A copy the developer builds himself gets its new version from build.ps1.
            if crate::update::developer_copy(&home) {
                return Ok(Some(crate::t!("kit.update.built")));
            }
            let Some(release) = crate::update::latest(repository, P::META.id)? else { return Ok(Some(crate::t!("kit.update.no_release"))) };
            if crate::update::compare_versions(&release.version, P::META.version) != std::cmp::Ordering::Greater {
                return Ok(Some(crate::t!("kit.update.up_to_date", version = P::META.version)));
            }
            if !confirm(&name, &crate::t!("kit.update.ask", version = release.version, installed = P::META.version, name = name)) {
                return Ok(None);
            }
            let zip = crate::update::download(&release, key)?;
            crate::update::install(&zip, &home, P::META.id, Some(P::META.version))?;
            log(&format!("updated to {} – the new version starts", release.version));
            let pid = std::process::id().to_string();
            crate::process::spawn(&installed_exe::<P>(), &[AFTER, &pid]).map_err(|e| e.to_string())?;
            finish(&rt, rt.lock())
        })();
        BUSY.store(false, Ordering::SeqCst);
        match result {
            Ok(Some(text)) => message_box(&name, &text, false),
            Ok(None) => {}
            Err(why) => message_box(&name, &crate::t!("kit.update.failed", why = why), true),
        }
    });
}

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
            let settings = Settings::<P::Settings>::load(data_dir().join("settings.json"));
            let look: Look = settings.extra(LOOK_KEY).and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or_default();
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
                if let Ok(c) = ipc::connect(id) {
                    let _ = c.send(&Command::Hello(ToolboxHello::default()));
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

    let settings = Settings::<P::Settings>::load(data_dir().join("settings.json"));
    let look: Look = settings.extra(LOOK_KEY).and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or_default();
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

fn serve<P: Program>(rt: Runtime<P>, conn: Arc<Conn>) {
    // The first line must be the caller's hello; anything else closes the connection (15.1).
    let Some(first) = conn.read_line() else { return };
    let Ok(Command::Hello(hello)) = serde_json::from_str::<Command>(&first) else { return };
    let (tx, rx) = sync_channel::<String>(256);
    {
        let conn = conn.clone();
        std::thread::spawn(move || {
            for line in rx {
                if conn.send_line(&line).is_err() {
                    conn.close();
                    break;
                }
            }
        });
    }
    let me = Client { conn: conn.clone(), tx: tx.clone(), want: vec![] };
    me.send(&State::Hello { protocol: PROTOCOL.min(hello.protocol), id: P::META.id.into(), version: P::META.version.into(), pid: std::process::id(), own_icons: true });
    {
        let mut g = rt.lock();
        g.clients.push(me);
        greet(&mut g, &conn, hello);
    }
    let toast = |text: String| {
        if let Ok(line) = serde_json::to_string(&State::Toast { text }) {
            let _ = tx.try_send(line);
        }
    };
    while let Some(line) = conn.read_line() {
        let Ok(cmd) = serde_json::from_str::<Command>(&line) else { continue };
        let mut g = rt.lock();
        match cmd {
            Command::Set { key, value } => match page::apply_set(&g.settings.value, &key, value) {
                Ok(new) => {
                    g.settings.value = new;
                    let g2 = &mut *g;
                    g2.program.applied(&g2.settings.value);
                    g.save_due = Some(Instant::now() + SAVE_DELAY);
                    nudge(&mut g, &rt);
                    push(&mut g, false, None);
                }
                Err(why) => {
                    // Refused: the reason as a toast, and the unchanged page, so a control that already moved
                    // snaps back (15.1).
                    toast(why);
                    push(&mut g, true, None);
                }
            },
            Command::Action { name } => {
                if let Some(text) = act(&mut g, &name) {
                    toast(text);
                }
                nudge(&mut g, &rt);
                push(&mut g, false, None);
            }
            Command::Start => {
                if !g.running {
                    g.running = true;
                    rt.inner.1.notify_all();
                    announce(P::META.id);
                }
                push(&mut g, false, None);
            }
            Command::Stop => {
                g.running = false;
                rt.inner.1.notify_all();
                push(&mut g, false, None);
            }
            Command::Show => g.program.show(),
            Command::Quit => finish(&rt, g),
            Command::Hello(h) => greet(&mut g, &conn, h),
            Command::Unknown => {}
        }
    }
    rt.lock().clients.retain(|c| !Arc::ptr_eq(&c.conn, &conn));
}

/// A `hello` – the first one of a connection or a later one: remember language and look, note what the
/// connection wants, and send it the states it asked for.
fn greet<P: Program>(g: &mut Inner<P>, conn: &Arc<Conn>, hello: ToolboxHello) {
    let look = Look { language: if i18n::is_language(&hello.language) { hello.language } else { g.look.language.clone() }, theme: hello.theme, zoom: hello.zoom };
    if look != g.look {
        i18n::set_language(&look.language);
        g.settings.set_extra(LOOK_KEY, serde_json::to_value(&look).unwrap_or_default());
        g.look = look;
        g.save_due = Some(Instant::now() + SAVE_DELAY);
    }
    // Where this Toolbox lies – "Settings" starts it from there when none runs.
    if !hello.exe.is_empty() && g.settings.extra(TOOLBOX_EXE_KEY).and_then(|v| v.as_str()) != Some(hello.exe.as_str()) {
        g.settings.set_extra(TOOLBOX_EXE_KEY, serde_json::Value::String(hello.exe));
        g.save_due = Some(Instant::now() + SAVE_DELAY);
    }
    if let Some(c) = g.clients.iter_mut().find(|c| Arc::ptr_eq(&c.conn, conn)) {
        c.want = hello.want;
    }
    // Everybody gets what changed (a new language changes every text); this connection gets everything it wants.
    push(g, false, Some(conn));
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
