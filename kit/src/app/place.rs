//! What every process does first: where its data lies, the log, the two wrong places to start from.

use super::*;

pub(super) static DATA_DIR: OnceLock<PathBuf> = OnceLock::new();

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
