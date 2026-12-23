//! What every process does first: where its data lies, the log, the two wrong places to start from.

use super::*;
use windows_sys::Win32::Foundation::SYSTEMTIME;

pub(super) static DATA_DIR: OnceLock<PathBuf> = OnceLock::new();

/// The commit of the kit this program was built with, as its manifest says.
static KIT: OnceLock<String> = OnceLock::new();

/// ", kit 3a12c13" for the start line of the log; "" if it is not known.
pub fn kit_note() -> String {
    KIT.get().map_or_else(String::new, |kit| format!(", kit {kit}"))
}

/// First thing in `main` of every exe (`run` calls it itself): one application id for all processes of the
/// program, so Windows treats them as one (taskbar, pinning – section 8); where the data lives; a panic goes to
/// `log.txt` instead of nowhere.
pub fn init(meta: &Meta) {
    let aumid = ipc::wide(&format!("WindowsToolbox.{}", meta.id));
    unsafe { windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(aumid.as_ptr()) };
    let _ = DATA_DIR.set(find_data_dir(meta));
    if let Some(kit) = crate::manifest::Manifest::parse(meta.manifest).ok().and_then(|m| m.kit) {
        let _ = KIT.set(kit);
    }
    // Started by kit::setup with admin rights: do the job and end – nothing else of the program runs.
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).is_some_and(|a| a == crate::setup::HELPER) {
        crate::setup::helper(&args[2..]);
    }
    let version = meta.version;
    std::panic::set_hook(Box::new(move |info| {
        log_panic(version, info);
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
pub(super) fn in_zip_preview(folder: &Path) -> bool {
    folder.components().any(|c| {
        let part = c.as_os_str().to_string_lossy().to_lowercase();
        (part.starts_with("temp") && part.ends_with(".zip")) || part.starts_with("7zo") || part.starts_with("rar$ex")
    })
}

/// Whether the program can keep its settings: `data\` is there or can be made, and a file can be written into it.
pub(super) fn writable(data: &Path) -> bool {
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

pub(super) fn find_data_dir(meta: &Meta) -> PathBuf {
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

/// Appends a line with date and time to `data\log.txt`. A message that comes again and again is counted, not repeated
/// (`Fold`). May be called from any thread, also with the runtime locked.
pub fn log(msg: &str) {
    let now = local_time();
    // The lock is held only to decide, never while the file is written: a drive that does not answer stops one thread, not all.
    let lines = FOLD.lock().unwrap_or_else(|e| e.into_inner()).next(msg, Instant::now(), &clock(&now));
    for line in lines {
        append(&now, &line);
    }
}

/// How long a message may stay away and still count as the same one coming again.
const AGAIN: Duration = Duration::from_secs(120);

static FOLD: Mutex<Fold> = Mutex::new(Fold { last: String::new(), at: None, more: 0, said: 0, clock: String::new() });

/// Keeps a message that comes every second from filling the log: what is word for word the message before is only counted,
/// and the number is written at 10, 100, 1000 … and before the next other message. Nothing runs by itself for it.
struct Fold {
    /// The message written last …
    last: String,
    /// … and when it came last; `None`: there is none to compare with.
    at: Option<Instant>,
    /// How often it came again since it was written, and the number the log already names.
    more: u64,
    said: u64,
    /// The time of day it came last.
    clock: String,
}

impl Fold {
    /// The lines to write now that `msg` has come – none if it is only counted.
    fn next(&mut self, msg: &str, now: Instant, clock: &str) -> Vec<String> {
        if self.last == msg && self.at.is_some_and(|at| now.saturating_duration_since(at) <= AGAIN) {
            self.more += 1;
            self.at = Some(now);
            self.clock = clock.to_string();
            let round = self.more >= 10 && 10u64.pow(self.more.ilog10()) == self.more;
            return if round { self.count().into_iter().collect() } else { vec![] };
        }
        let mut lines: Vec<String> = self.count().into_iter().collect();
        lines.push(msg.to_string());
        *self = Fold { last: msg.to_string(), at: Some(now), more: 0, said: 0, clock: clock.to_string() };
        lines
    }

    /// The line about what was only counted, if the log does not name that number yet.
    fn count(&mut self) -> Option<String> {
        (self.more > self.said).then(|| {
            self.said = self.more;
            format!("(the same {} more times, last at {})", self.more, self.clock)
        })
    }

    /// Something is written past the folding: what was counted until then, and the next message is a new one.
    fn interrupt(&mut self) -> Option<String> {
        self.at = None;
        self.count()
    }
}

/// A panic in the log: thread, version, process, what happened and where, then the way there. It never waits for the lock of
/// the folding, which the thread that panics may hold itself.
fn log_panic(version: &str, info: &std::panic::PanicHookInfo) {
    let now = local_time();
    let counted = FOLD.try_lock().ok().and_then(|mut fold| fold.interrupt());
    if let Some(line) = counted {
        append(&now, &line);
    }
    let thread = std::thread::current();
    // `info` breaks its text into lines; here the first line says it all.
    let info = info.to_string().lines().map(str::trim).collect::<Vec<_>>().join(" ");
    let mut block = format!("PANIC in thread \"{}\" (v{version}, pid {}): {info}", thread.name().unwrap_or("unnamed"), std::process::id());
    for frame in frames() {
        block.push_str("\n  ");
        block.push_str(&frame);
    }
    append(&now, &block);
}

/// The calls that led here, the innermost first, as `<file>+0x<offset>`. No names: the exes are stripped, the linker's `.map`
/// file of the same build translates the offsets.
fn frames() -> Vec<String> {
    use windows_sys::Win32::System::Diagnostics::Debug::RtlCaptureStackBackTrace;
    use windows_sys::Win32::System::LibraryLoader::*;
    let mut calls = [std::ptr::null_mut::<std::ffi::c_void>(); 32];
    let n = unsafe { RtlCaptureStackBackTrace(0, calls.len() as u32, calls.as_mut_ptr(), std::ptr::null_mut()) };
    let line = |&call: &*mut std::ffi::c_void| {
        let mut module = std::ptr::null_mut();
        let mut path = [0u16; 1024];
        let len = unsafe {
            if GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, call as *const u16, &mut module) == 0 {
                return None;
            }
            GetModuleFileNameW(module, path.as_mut_ptr(), path.len() as u32)
        };
        let path = PathBuf::from(String::from_utf16_lossy(&path[..len as usize]));
        Some(format!("{}+0x{:x}", path.file_name()?.to_string_lossy(), call as usize - module as usize))
    };
    calls[..n as usize].iter().filter_map(line).collect()
}

fn local_time() -> SYSTEMTIME {
    unsafe {
        let mut t = std::mem::zeroed();
        windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t);
        t
    }
}

fn clock(t: &SYSTEMTIME) -> String {
    format!("{:02}:{:02}:{:02}", t.wHour, t.wMinute, t.wSecond)
}

/// Writes `text` with its time to the end of the log – in one piece: the program and its window, and the agent and the
/// Toolbox's window, share a file.
fn append(t: &SYSTEMTIME, text: &str) {
    use std::io::Write;
    let dir = data_dir();
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join("log.txt");
    // Keep it small: beyond 1 MB the old log is put aside (and replaces the one put aside before).
    if std::fs::metadata(&file).is_ok_and(|m| m.len() > 1_000_000) {
        let _ = std::fs::rename(&file, dir.join("log.old.txt"));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(file) {
        let line = format!("{:04}-{:02}-{:02} {} {text}\n", t.wYear, t.wMonth, t.wDay, clock(t));
        let _ = f.write_all(line.as_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const META: Meta = Meta { id: "kit_log_test", version: "1.2.3", dist: "", manifest: "" };

    #[test]
    fn a_repeated_message_is_counted() {
        let start = Instant::now();
        let at = |s: u64| start + Duration::from_secs(s);
        let mut fold = Fold { last: String::new(), at: None, more: 0, said: 0, clock: String::new() };
        assert_eq!(fold.next("a", at(0), "00:00"), ["a"]);
        // 1000 more, one per second: only the round numbers are written.
        for n in 1..=1000 {
            let lines = fold.next("a", at(n), &format!("t{n}"));
            match n {
                10 | 100 | 1000 => assert_eq!(lines, [format!("(the same {n} more times, last at t{n})")]),
                _ => assert_eq!(lines, [""; 0], "{n}"),
            }
        }
        // Another one right after a number: nothing is left to say. After two more there is.
        assert_eq!(fold.next("b", at(1001), "x"), ["b"]);
        assert_eq!(fold.next("a", at(1002), "x"), ["a"], "not the one before any more");
        assert!(fold.next("a", at(1003), "x").is_empty() && fold.next("a", at(1004), "y").is_empty());
        assert_eq!(fold.next("a ", at(1005), "z"), ["(the same 2 more times, last at y)", "a "], "word for word");
    }

    #[test]
    fn after_two_minutes_of_silence_it_is_written_again() {
        let start = Instant::now();
        let at = |s: u64| start + Duration::from_secs(s);
        let mut fold = Fold { last: String::new(), at: None, more: 0, said: 0, clock: String::new() };
        assert_eq!(fold.next("a", at(0), "0"), ["a"]);
        assert!(fold.next("a", at(120), "120").is_empty(), "just in time");
        assert!(fold.next("a", at(240), "240").is_empty(), "counted from the last time, not from the first");
        assert_eq!(fold.next("a", at(361), "361"), ["(the same 2 more times, last at 240)", "a"]);
        assert_eq!(fold.next("a", at(482), "482"), ["a"], "nothing was counted");
        // Something written past the folding ends the count.
        assert!(fold.next("a", at(483), "483").is_empty());
        assert_eq!(fold.interrupt().as_deref(), Some("(the same 1 more times, last at 483)"));
        assert_eq!(fold.next("a", at(484), "484"), ["a"]);
        assert_eq!(fold.interrupt(), None);
    }

    /// What the test processes below do. Started as an ordinary test it does nothing.
    #[test]
    fn child() {
        let Ok(job) = std::env::var("KIT_LOG_TEST") else { return };
        init(&META);
        match job.as_str() {
            "fold" => {
                for _ in 0..13 {
                    log("again");
                }
                log("another");
                std::process::exit(0);
            }
            "panic" => {
                log("again");
                log("again");
                let _ = thread("busy bee", || panic!("on purpose\nin two lines")).join();
            }
            "panic_locked" => {
                let _held = FOLD.lock().unwrap();
                let _ = thread("busy bee", || panic!("on purpose")).join();
            }
            "unnamed" => {
                let _ = std::thread::spawn(|| panic!("on purpose")).join();
            }
            other => unreachable!("{other}"),
        }
        unreachable!("the panic ends the process");
    }

    /// This test exe once more, as a process that does `job`: its exit code, its id and the lines of its log without date and time.
    fn run_child(job: &str) -> (Option<i32>, u32, Vec<String>) {
        let data = std::env::temp_dir().join(format!("kit-log-{}-{job}", std::process::id()));
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "app::place::tests::child"])
            .env("KIT_LOG_TEST", job)
            .env(data_dir_variable(META.id), &data)
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let (code, log) = (child.wait().unwrap().code(), std::fs::read_to_string(data.join("log.txt")).unwrap());
        std::fs::remove_dir_all(&data).unwrap();
        assert!(log.ends_with('\n'));
        (code, child.id(), log.lines().map(|l| if l.starts_with("  ") { l.to_string() } else { l[20..].to_string() }).collect())
    }

    #[test]
    fn repeats_are_folded_in_the_file() {
        let (code, _, log) = run_child("fold");
        assert_eq!((code, log.len()), (Some(0), 4), "{log:?}");
        assert_eq!((log[0].as_str(), log[3].as_str()), ("again", "another"));
        assert!(log[1].starts_with("(the same 10 more times, last at ") && log[2].starts_with("(the same 12 more times, last at "), "{log:?}");
    }

    #[test]
    fn a_panic_names_its_thread_and_the_way_there() {
        let exe = std::env::current_exe().unwrap().file_name().unwrap().to_string_lossy().into_owned();
        for (job, thread, before) in [("panic", "busy bee", 2), ("panic_locked", "busy bee", 0), ("unnamed", "unnamed", 0)] {
            let (code, pid, log) = run_child(job);
            assert_eq!(code, Some(101), "{job}: {log:?}");
            let first = &log[before];
            assert!(first.starts_with(&format!("PANIC in thread \"{thread}\" (v1.2.3, pid {pid}): panicked at ")) && first.contains("on purpose"), "{job}: {log:?}");
            let frames = &log[before + 1..];
            assert!((1..=32).contains(&frames.len()) && frames.iter().all(|f| f.starts_with("  ") && f.contains("+0x")), "{job}: {log:?}");
            assert!(frames.iter().any(|f| f.starts_with(&format!("  {exe}+0x"))), "{job}: {log:?}");
            if before > 0 {
                assert!(log[1].starts_with("(the same 1 more times"), "what was counted is not lost: {log:?}");
                assert!(first.ends_with("on purpose in two lines"), "{first}");
            }
        }
    }
}
