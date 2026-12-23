//! What a program needs from Windows (DESIGN.md 9): a driver from winget, a download, a file in the protected
//! folder, a scheduled task – declared as steps, checked without admin rights, done with **one** admin prompt and
//! undone again by Uninstall.
//!
//! The protected folder `C:\Program Files\WindowsToolbox\<id>\` is the only place where something lies that later
//! runs with admin rights without asking (DESIGN.md 10): only admins can write there, so no program of the user can
//! swap the file a task starts. The task is `\WindowsToolbox\<id>` – it has no trigger and runs only when the
//! program starts it (`process::run_task`).
//!
//! How it runs: the program names its steps once, at the start of `main` (`plan`). What needs no admin rights (the
//! downloads) happens in the program itself, into a temporary folder. Then it starts its own exe once more with admin
//! rights – Windows asks – with the internal argument `--kit-setup` (`app::init` takes it). That short-lived helper does
//! what is compiled into the exe and nothing else. No file tells it what to do, because any program of the user could
//! change a file on its way: it only hears `install` or `remove <ids>`, whose task it is to be, and where the downloads
//! lie. It checks the checksum of every download and of every file it copies on the very bytes it writes, it starts Windows'
//! own programs by their full path, and it answers over a pipe.

use std::io;
use std::os::windows::process::CommandExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::ipc::{self, sandbox, wide};
use crate::update::zip;

/// Internal argument between our own processes: the helper with admin rights.
pub const HELPER: &str = "--kit-setup";
/// The largest download a step takes.
const DOWNLOAD_LIMIT: usize = 64 << 20;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// Next to a download's folder: the checksum of what was unpacked there.
const STAMP: &str = ".sha256";

/// One thing a program needs from Windows.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    /// A package from winget (a driver), in this version. Done when the Windows service `service` exists, whatever its
    /// version: another program may have brought a newer one.
    Winget { id: String, name: String, version: String, service: String },
    /// A zip from the internet in a pinned version, checked by SHA-256 and unpacked into `into` – a folder in the
    /// protected folder.
    Download { name: String, version: String, url: String, sha256: String, into: String },
    /// A file next to the program's exe, copied into `into` in the protected folder (`""` = the folder itself).
    /// Only bytes with this checksum are copied, for the file lies where every program of the user can change it. "": the
    /// build named none – a debug build copies it all the same, a release build refuses.
    Copy { file: String, into: String, sha256: String },
    /// The task `\WindowsToolbox\<id>` that starts `run` (a path in the protected folder) with admin rights.
    Task { run: String },
}

impl Step {
    /// What the page shows for this step.
    pub fn name(&self) -> String {
        match self {
            Step::Winget { name, .. } => name.clone(),
            Step::Download { name, version, .. } => format!("{name} {version}"),
            Step::Copy { file, .. } => file.clone(),
            Step::Task { .. } => crate::t!("kit.setup.task"),
        }
    }
}

/// How far a step is.
#[derive(Debug, Clone, PartialEq)]
pub enum Done {
    Yes,
    No,
    /// There, but another version or other bytes – "Set up" replaces it.
    Outdated,
}

// ---------- where things lie ----------

/// Internal, for tests: another folder instead of `C:\Program Files\WindowsToolbox`. Only debug builds look at it: in a
/// release it would let any program of the user say where something with admin rights lies.
pub const ROOT_VARIABLE: &str = "TOOLBOX_PROTECTED_ROOT";

/// `C:\Program Files\WindowsToolbox` – the folder all protected folders lie in.
pub fn protected_root() -> PathBuf {
    if cfg!(debug_assertions)
        && let Some(dir) = std::env::var_os(ROOT_VARIABLE)
    {
        return PathBuf::from(dir);
    }
    program_files().join("WindowsToolbox")
}

/// Asked of Windows, not of the environment variables: those the user's programs can change.
fn program_files() -> PathBuf {
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{FOLDERID_ProgramFiles, SHGetKnownFolderPath};
    let mut text = std::ptr::null_mut();
    unsafe {
        let found = SHGetKnownFolderPath(&FOLDERID_ProgramFiles, 0, std::ptr::null_mut(), &mut text) >= 0 && !text.is_null();
        let path = if found { read_wide(text) } else { "C:\\Program Files".into() };
        CoTaskMemFree(text.cast());
        path.into()
    }
}

/// A text of Windows up to its end mark.
unsafe fn read_wide(text: *const u16) -> String {
    unsafe {
        let len = (0..).take_while(|&i| *text.add(i) != 0).count();
        String::from_utf16_lossy(std::slice::from_raw_parts(text, len))
    }
}

/// `C:\Program Files\WindowsToolbox\<id>`.
pub fn protected_dir(id: &str) -> PathBuf {
    protected_root().join(format!("{id}{}", sandbox()))
}

/// `\WindowsToolbox\<id>` – the program's task.
pub fn task_name(id: &str) -> String {
    format!("\\WindowsToolbox\\{id}{}", sandbox())
}

fn place(id: &str, into: &str) -> PathBuf {
    let dir = protected_dir(id);
    if into.is_empty() { dir } else { dir.join(into) }
}

/// One of Windows' own programs, without a window – by its full path: a name alone would first be looked for in the folder of
/// this exe, where any program of the user can put a file.
pub(crate) fn system32(program: &str) -> Command {
    let mut buffer = [0u16; 300];
    let len = unsafe { windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    let dir = if len == 0 || len > buffer.len() { "C:\\Windows\\System32".to_string() } else { String::from_utf16_lossy(&buffer[..len]) };
    hidden(&Path::new(&dir).join(program))
}

fn hidden(program: &Path) -> Command {
    let mut cmd = Command::new(program);
    cmd.creation_flags(CREATE_NO_WINDOW).stdin(Stdio::null());
    cmd
}

// ---------- checking (no admin rights) ----------

/// How far `step` of the program `id` is.
pub fn done(id: &str, step: &Step) -> Done {
    match step {
        Step::Winget { service, .. } => yes(service_exists(service)),
        Step::Download { sha256, into, .. } => match std::fs::read_to_string(place(id, into).join(STAMP)) {
            Ok(stamp) if stamp.trim().eq_ignore_ascii_case(sha256) => Done::Yes,
            Ok(_) => Done::Outdated,
            Err(_) => Done::No,
        },
        Step::Copy { file, into, sha256 } => {
            let Ok(there) = std::fs::read(place(id, into).join(file)) else { return Done::No };
            let right = match sha256.as_str() {
                "" => std::fs::read(crate::app::program_dir().join(file)).is_ok_and(|here| here == there),
                sum => has_sum(&there, sum),
            };
            if right { Done::Yes } else { Done::Outdated }
        }
        Step::Task { run } => match task_command(&task_name(id)) {
            Some((command, highest)) if same(&command, &protected_dir(id).join(run)) && highest => Done::Yes,
            Some(_) => Done::Outdated,
            None => Done::No,
        },
    }
}

fn yes(b: bool) -> Done {
    if b { Done::Yes } else { Done::No }
}

fn same(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().trim_matches('"').eq_ignore_ascii_case(&b.to_string_lossy())
}

/// The steps that are not done yet.
pub fn pending<'a>(id: &str, steps: &'a [Step]) -> Vec<&'a Step> {
    steps.iter().filter(|s| done(id, s) != Done::Yes).collect()
}

/// Whether anything of the program's setup is in Windows: its task or its protected folder.
pub fn present(id: &str) -> bool {
    protected_dir(id).exists() || task_command(&task_name(id)).is_some()
}

/// Whether a Windows service of this name exists (asked with the least rights there are).
pub fn service_exists(name: &str) -> bool {
    use windows_sys::Win32::System::Services::*;
    unsafe {
        let manager = OpenSCManagerW(std::ptr::null(), std::ptr::null(), SC_MANAGER_CONNECT);
        if manager.is_null() {
            return false;
        }
        let name = wide(name);
        let service = OpenServiceW(manager, name.as_ptr(), SERVICE_QUERY_STATUS);
        let found = !service.is_null();
        if found {
            CloseServiceHandle(service);
        }
        CloseServiceHandle(manager);
        found
    }
}

/// The task's program and whether it runs with admin rights – `None` if there is no such task.
fn task_command(name: &str) -> Option<(PathBuf, bool)> {
    let out = system32("schtasks.exe").args(["/query", "/tn", name, "/xml", "ONE"]).stderr(Stdio::null()).output().ok()?;
    if !out.status.success() {
        return None;
    }
    // schtasks writes the XML in the console's code page; the parts we read are plain ASCII or a path.
    let xml = String::from_utf8_lossy(&out.stdout);
    let command = between(&xml, "<Command>", "</Command>")?;
    Some((PathBuf::from(unescape(command)), xml.contains("<RunLevel>HighestAvailable</RunLevel>")))
}

fn between<'a>(text: &'a str, start: &str, end: &str) -> Option<&'a str> {
    let from = text.find(start)? + start.len();
    Some(&text[from..from + text[from..].find(end)?])
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn unescape(s: &str) -> String {
    s.replace("&quot;", "\"").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
}

/// The ids whose task or protected folder is in Windows (for Clean up and Uninstall all). Only this sandbox's.
pub fn installed() -> Vec<String> {
    let suffix = sandbox();
    // A sandbox's names end in its suffix; ids themselves have no dot.
    let ours = |name: &str| -> Option<String> {
        let id = if suffix.is_empty() { name } else { name.strip_suffix(suffix)? };
        valid_id(id).then(|| id.to_string())
    };
    let mut ids: Vec<String> = vec![];
    if let Ok(entries) = std::fs::read_dir(protected_root()) {
        for e in entries.flatten().filter(|e| e.path().is_dir()) {
            if let Some(id) = ours(&e.file_name().to_string_lossy()) {
                ids.push(id);
            }
        }
    }
    // Only our folder of tasks: asking for all of Windows' takes most of a second, on a busy PC many (2026-12-22).
    // Without the folder schtasks reports an error and lists nothing.
    if let Ok(out) = system32("schtasks.exe").args(["/query", "/tn", "\\WindowsToolbox\\", "/fo", "csv", "/nh"]).stderr(Stdio::null()).output() {
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            let name = line.split(',').next().unwrap_or_default().trim_matches('"');
            if let Some(id) = name.strip_prefix("\\WindowsToolbox\\").and_then(ours) {
                ids.push(id);
            }
        }
    }
    ids.sort();
    ids.dedup();
    ids
}

// ---------- doing it (one admin prompt) ----------

/// What a program needs, said once at the start of its `main`: `setup::plan(…)`, then `app::init`. The helper with admin
/// rights is the same exe, so it knows the plan without being told.
pub struct Plan {
    pub id: &'static str,
    pub steps: fn() -> Vec<Step>,
    /// What Task Scheduler shows for the task.
    pub description: fn() -> String,
}

static PLAN: OnceLock<Plan> = OnceLock::new();

pub fn plan(plan: Plan) {
    let _ = PLAN.set(plan);
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
struct Outcome {
    ok: bool,
    message: String,
}

/// The helper has done its job, well or not, and said so over the pipe. Any other exit code: it did not get that far.
const ANSWERED: u32 = 40;

/// "Set up": does every step of the plan that is not done. Downloads first (no admin rights), then one admin prompt for the
/// rest. An error is a text for the page.
pub fn run() -> Result<(), String> {
    let plan = PLAN.get().ok_or("the program has not said what it needs (setup::plan)")?;
    let steps = (plan.steps)();
    let pending = pending(plan.id, &steps);
    if pending.is_empty() {
        return Ok(());
    }
    let downloads = Downloads::new(plan.id)?;
    for step in pending {
        let Step::Download { name, url, sha256, .. } = step else { continue };
        let data = crate::http::get(url, &[], DOWNLOAD_LIMIT).map_err(|e| crate::t!("kit.setup.download_failed", name = name, why = e))?;
        if !data.ok() {
            return Err(crate::t!("kit.setup.download_failed", name = name, why = format!("HTTP {}", data.status)));
        }
        if !has_sum(&data.body, sha256) {
            return Err(crate::t!("kit.setup.checksum", name = name));
        }
        std::fs::write(downloads.0.join(download_name(sha256)), &data.body).map_err(|e| e.to_string())?;
    }
    let user = user_sid().ok_or("Windows does not say whose account this is")?;
    ask_helper(&["install", &user, &downloads.0.to_string_lossy()])
}

/// "Uninstall": the program's task and its protected folder go. What came from winget stays: other programs may use the
/// driver too. Nothing there → no prompt.
pub fn remove(id: &str) -> Result<(), String> {
    if present(id) { remove_all(&[id.to_string()]) } else { Ok(()) }
}

/// Clean up / Uninstall all: task and protected folder of each of these programs, with one prompt for all.
pub fn remove_all(ids: &[String]) -> Result<(), String> {
    if ids.is_empty() {
        return Ok(());
    }
    let args: Vec<&str> = std::iter::once("remove").chain(ids.iter().map(String::as_str)).collect();
    ask_helper(&args)
}

/// A temporary folder for the downloads; removed when done.
struct Downloads(PathBuf);

impl Drop for Downloads {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Downloads {
    fn new(id: &str) -> Result<Downloads, String> {
        let dir = std::env::temp_dir().join(format!("WindowsToolbox-setup-{id}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        Ok(Downloads(dir))
    }
}

/// Named after its checksum, so the helper finds it without being told more.
fn download_name(sha256: &str) -> String {
    format!("{}.zip", sha256.to_lowercase())
}

fn has_sum(data: &[u8], sha256: &str) -> bool {
    hex(&Sha256::digest(data)).eq_ignore_ascii_case(sha256)
}

fn answer_pipe(pid: u32) -> String {
    format!("setup.{pid}")
}

/// Starts this exe again with admin rights, waits until it has done `what`, and gives its answer. Windows asks first.
fn ask_helper(what: &[&str]) -> Result<(), String> {
    if !sandbox().is_empty() {
        return Err("a test does not touch what needs admin rights".into());
    }
    let pid = std::process::id();
    let server = ipc::Server::bind_with_admins(&answer_pipe(pid)).map_err(|e| e.to_string())?;
    let (pid, language) = (pid.to_string(), crate::i18n::language());
    let args: Vec<&str> = [HELPER, &pid, &language].into_iter().chain(what.iter().copied()).collect();
    if elevate(&args)? != ANSWERED {
        return Err(crate::t!("kit.setup.no_answer"));
    }
    // It has ended, but what it wrote is still in the pipe.
    let answer = server.accept().ok().and_then(|c| c.read_line()).and_then(|line| serde_json::from_str::<Outcome>(&line).ok());
    match answer {
        Some(Outcome { ok: true, .. }) => Ok(()),
        Some(failed) => Err(failed.message),
        None => Err(crate::t!("kit.setup.no_answer")),
    }
}

/// Runs this exe with admin rights to its end; its exit code.
fn elevate(args: &[&str]) -> Result<u32, String> {
    use windows_sys::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, GetLastError};
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
    use windows_sys::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let (verb, file) = (wide("runas"), wide(&exe.to_string_lossy()));
    let params = wide(&args.iter().map(|a| crate::process::quote(a)).collect::<Vec<_>>().join(" "));
    let dir = wide(&exe.parent().unwrap_or(Path::new(".")).to_string_lossy());
    let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
    info.fMask = SEE_MASK_NOCLOSEPROCESS;
    info.lpVerb = verb.as_ptr();
    info.lpFile = file.as_ptr();
    info.lpParameters = params.as_ptr();
    info.lpDirectory = dir.as_ptr();
    info.nShow = 0;
    let mut code = 0;
    unsafe {
        if ShellExecuteExW(&mut info) == 0 {
            return Err(if GetLastError() == ERROR_CANCELLED { crate::t!("kit.setup.cancelled") } else { io::Error::last_os_error().to_string() });
        }
        if !info.hProcess.is_null() {
            WaitForSingleObject(info.hProcess, INFINITE);
            GetExitCodeProcess(info.hProcess, &mut code);
            CloseHandle(info.hProcess);
        }
    }
    Ok(code)
}

/// The SID of the user this process runs as ("S-1-5-21-…").
fn user_sid() -> Option<String> {
    use windows_sys::Win32::Foundation::{CloseHandle, LocalFree};
    use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
    use windows_sys::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    unsafe {
        let mut token = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return None;
        }
        let mut buffer = vec![0u8; 256];
        let mut len = 0;
        let ok = GetTokenInformation(token, TokenUser, buffer.as_mut_ptr() as *mut _, buffer.len() as u32, &mut len) != 0;
        CloseHandle(token);
        if !ok {
            return None;
        }
        let user = &*(buffer.as_ptr() as *const TOKEN_USER);
        let mut text = std::ptr::null_mut();
        if ConvertSidToStringSidW(user.User.Sid, &mut text) == 0 {
            return None;
        }
        let sid = read_wide(text);
        LocalFree(text as *mut _);
        Some(sid)
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

// ---------- the helper with admin rights ----------

/// `app::init` calls this when the exe was started with `--kit-setup <pid> <language> install <user> <downloads>` or
/// `… remove <id>…`: does the job, answers over the pipe of the process `pid`, and ends the process.
pub(crate) fn helper(args: &[String]) -> ! {
    let [pid, language, what @ ..] = args else { std::process::exit(1) };
    let Ok(pid) = pid.parse::<u32>() else { std::process::exit(1) };
    if language.len() <= 8 && language.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        crate::i18n::set_language(language);
    }
    let result = if sandbox().is_empty() { work(what) } else { Err("not in a sandbox".into()) };
    let outcome = Outcome { ok: result.is_ok(), message: result.err().unwrap_or_default() };
    let said = ipc::connect(&answer_pipe(pid)).is_ok_and(|c| c.send(&outcome).is_ok());
    std::process::exit(if said { ANSWERED as i32 } else { 1 });
}

/// The two things the helper can do. Whatever else the arguments say is refused.
fn work(args: &[String]) -> Result<(), String> {
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["install", user, downloads] => {
            let plan = PLAN.get().ok_or("this program needs nothing from Windows")?;
            if !valid_sid(user) {
                return Err(format!("not a user: {user}"));
            }
            install(plan, user, Path::new(downloads))
        }
        ["remove", ref ids @ ..] if !ids.is_empty() => {
            if let Some(wrong) = ids.iter().find(|id| !valid_id(id)) {
                return Err(format!("not one of our programs: {wrong}"));
            }
            ids.iter().try_for_each(|id| uninstall(id))
        }
        _ => Err("the helper does not know what to do".into()),
    }
}

/// An id of a program (DESIGN.md 15.3) – so a folder and a task named after it are always ours.
fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

fn valid_sid(user: &str) -> bool {
    user.strip_prefix("S-1-").is_some_and(|rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit() || c == '-'))
}

/// Does the steps that are not done, in order; stops at the first that fails.
fn install(plan: &Plan, user: &str, downloads: &Path) -> Result<(), String> {
    let (id, steps) = (plan.id, (plan.steps)());
    pending(id, &steps).into_iter().try_for_each(|step| match step {
        Step::Winget { id: package, version, service, .. } => {
            winget(&["install", "--id", package, "--version", version, "--exact", "--silent", "--accept-package-agreements", "--accept-source-agreements", "--disable-interactivity"])?;
            if service_exists(service) { Ok(()) } else { Err(crate::t!("kit.setup.winget_failed", name = package)) }
        }
        Step::Download { name, sha256, into, .. } => unpack(name, &downloads.join(download_name(sha256)), sha256, &place(id, into)),
        Step::Copy { file, into, sha256 } => copy(&crate::app::program_dir().join(file), sha256, &place(id, into).join(file)),
        Step::Task { run } => register(id, &protected_dir(id).join(run), user, &(plan.description)()),
    })
}

fn unpack(name: &str, zip_file: &Path, sha256: &str, into: &Path) -> Result<(), String> {
    let data = std::fs::read(zip_file).map_err(|e| format!("{name}: {e}"))?;
    // Checked again on exactly the bytes that are unpacked – the file lay in a folder the user can write to.
    if !has_sum(&data, sha256) {
        return Err(crate::t!("kit.setup.checksum", name = name));
    }
    let files = zip::read(&data, DOWNLOAD_LIMIT)?;
    if let Some((outside, _)) = files.iter().find(|(n, _)| Path::new(n).components().any(|c| !matches!(c, Component::Normal(_)))) {
        return Err(format!("a file name in the zip points outside: {outside}"));
    }
    stop_under(into);
    if into.exists() {
        std::fs::remove_dir_all(into).map_err(|e| format!("{}: {e}", into.display()))?;
    }
    for (file, content) in files {
        let target = into.join(file);
        if let Some(dir) = target.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        std::fs::write(&target, content).map_err(|e| format!("{}: {e}", target.display()))?;
    }
    std::fs::write(into.join(STAMP), sha256.to_lowercase()).map_err(|e| e.to_string())
}

/// Read once, checked, and those bytes written: nobody can swap the file in between.
fn copy(from: &Path, sha256: &str, to: &Path) -> Result<(), String> {
    let data = std::fs::read(from).map_err(|e| format!("{}: {e}", from.display()))?;
    let right = if sha256.is_empty() { cfg!(debug_assertions) } else { has_sum(&data, sha256) };
    if !right {
        return Err(crate::t!("kit.setup.checksum", name = from.file_name().unwrap_or_default().to_string_lossy()));
    }
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        stop_under(dir);
    }
    std::fs::write(to, data).map_err(|e| format!("{}: {e}", to.display()))
}

fn register(id: &str, run: &Path, user: &str, description: &str) -> Result<(), String> {
    // In the protected folder, not in %TEMP%: there another program could change it before schtasks reads it.
    let dir = protected_dir(id);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = dir.join("task.xml");
    // schtasks wants the XML as UTF-16 with a byte order mark.
    let mut bytes = vec![0xFF, 0xFE];
    bytes.extend(task_xml(run, user, description).encode_utf16().flat_map(|u| u.to_le_bytes()));
    std::fs::write(&file, bytes).map_err(|e| e.to_string())?;
    let out = system32("schtasks.exe").args(["/create", "/tn", &task_name(id), "/xml"]).arg(&file).arg("/f").output();
    let _ = std::fs::remove_file(&file);
    let out = out.map_err(|e| e.to_string())?;
    if out.status.success() { Ok(()) } else { Err(format!("schtasks: {}", String::from_utf8_lossy(&out.stderr).trim())) }
}

/// The program's task and its protected folder. Not there is as good as removed.
fn uninstall(id: &str) -> Result<(), String> {
    let (name, dir) = (task_name(id), protected_dir(id));
    if task_command(&name).is_some() {
        let _ = system32("schtasks.exe").args(["/end", "/tn", &name]).stdout(Stdio::null()).stderr(Stdio::null()).status();
        let out = system32("schtasks.exe").args(["/delete", "/tn", &name, "/f"]).stdout(Stdio::null()).output().map_err(|e| e.to_string())?;
        if !out.status.success() && task_command(&name).is_some() {
            return Err(format!("schtasks: {}", String::from_utf8_lossy(&out.stderr).trim()));
        }
    }
    stop_under(&dir);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    // The common folder goes with the last program in it.
    let root = protected_root();
    if std::fs::read_dir(&root).is_ok_and(|mut d| d.next().is_none()) {
        let _ = std::fs::remove_dir(&root);
    }
    Ok(())
}

fn winget(args: &[&str]) -> Result<(), String> {
    let missing = |why: String| crate::t!("kit.setup.no_winget", why = why);
    let exe = winget_exe().ok_or_else(|| missing("App Installer".into()))?;
    // winget's own result codes say more than we could; whether it worked is checked by the service afterwards.
    hidden(&exe).args(args).stdout(Stdio::null()).stderr(Stdio::null()).status().map(|_| ()).map_err(|e| missing(e.to_string()))
}

/// winget where Windows keeps it, `C:\Program Files\WindowsApps\Microsoft.DesktopAppInstaller_…\winget.exe`. The name
/// alone would lead over a folder of the user's, where any program can put another one.
fn winget_exe() -> Option<PathBuf> {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::Storage::Packaging::Appx::{GetPackagePathByFullName, GetPackagesByPackageFamily};
    let family = wide("Microsoft.DesktopAppInstaller_8wekyb3d8bbwe");
    let (mut count, mut length) = (0u32, 0u32);
    let mut found = vec![];
    unsafe {
        GetPackagesByPackageFamily(family.as_ptr(), &mut count, std::ptr::null_mut(), &mut length, std::ptr::null_mut());
        let (mut names, mut buffer) = (vec![std::ptr::null_mut(); count as usize], vec![0u16; length as usize]);
        if count == 0 || GetPackagesByPackageFamily(family.as_ptr(), &mut count, names.as_mut_ptr(), &mut length, buffer.as_mut_ptr()) != ERROR_SUCCESS {
            return None;
        }
        for name in names.into_iter().filter(|n| !n.is_null()) {
            let mut path = [0u16; 1024];
            let mut len = path.len() as u32;
            if GetPackagePathByFullName(name, &mut len, path.as_mut_ptr()) == ERROR_SUCCESS {
                found.push(PathBuf::from(read_wide(path.as_ptr())).join("winget.exe"));
            }
        }
    }
    let apps = program_files().join("WindowsApps");
    found.into_iter().find(|exe| exe.starts_with(&apps) && exe.exists())
}

/// A task without a trigger: it runs only when the program starts it, as the user, with their admin rights, for as
/// long as it likes, also on battery, never twice at a time.
fn task_xml(run: &Path, user: &str, description: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>{description}</Description>
  </RegistrationInfo>
  <Principals>
    <Principal id="Author">
      <UserId>{user}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>true</AllowHardTerminate>
    <StartWhenAvailable>false</StartWhenAvailable>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <Hidden>false</Hidden>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>7</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{command}</Command>
    </Exec>
  </Actions>
</Task>
"#,
        description = escape(description),
        user = escape(user),
        command = escape(&run.to_string_lossy()),
    )
}

/// Ends every process whose exe lies in `dir` – a running bridge locks its files.
fn stop_under(dir: &Path) {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
    use windows_sys::Win32::System::Threading::*;
    let prefix = dir.to_string_lossy().to_lowercase();
    let prefix = format!("{}\\", prefix.trim_end_matches('\\'));
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snap, &mut entry) != 0;
        while more {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, 0, entry.th32ProcessID);
            if !h.is_null() {
                let mut buffer = [0u16; 1024];
                let mut len = buffer.len() as u32;
                if QueryFullProcessImageNameW(h, 0, buffer.as_mut_ptr(), &mut len) != 0 {
                    let path = String::from_utf16_lossy(&buffer[..len as usize]).to_lowercase();
                    if path.starts_with(&prefix) {
                        TerminateProcess(h, 1);
                        WaitForSingleObject(h, 3000);
                    }
                }
                CloseHandle(h);
            }
            more = Process32NextW(snap, &mut entry) != 0;
        }
        CloseHandle(snap);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tests that move the protected folder must not run beside those that read where it is.
    static ROOT: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("kit-setup-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// The helper does two things, and only for names that are ours – whatever the arguments say.
    #[test]
    fn the_helper_stays_in_its_place() {
        let refused = |args: &[&str]| work(&args.iter().map(|a| a.to_string()).collect::<Vec<_>>()).unwrap_err();
        for id in ["", "..", "a\\b", "../x", "Has Space", "x.y", "C:"] {
            assert!(refused(&["remove", id]).contains("not one of our programs"), "{id}");
        }
        assert!(refused(&["remove"]).contains("does not know") && refused(&["run", "calc.exe"]).contains("does not know") && refused(&[]).contains("does not know"));
        // The kit's tests have no plan, like a program that needs nothing.
        assert!(refused(&["install", "S-1-5-21-1", "C:\\x"]).contains("needs nothing"));
        assert!(valid_sid("S-1-5-21-1-2-3") && !valid_sid("S-1-") && !valid_sid("me") && !valid_sid("S-1-5</UserId>"));
        assert!(run().is_err() && remove_all(&["x".into()]).is_err(), "no prompt in a test");
    }

    /// Windows' own programs come from Windows' folders, never from where a user can write.
    #[test]
    fn programs_with_a_full_path() {
        assert!(program_files().is_absolute() && program_files().is_dir());
        let schtasks = system32("schtasks.exe");
        assert!(Path::new(schtasks.get_program()).is_absolute() && Path::new(schtasks.get_program()).exists());
        if let Some(winget) = winget_exe() {
            assert!(winget.starts_with(program_files().join("WindowsApps")), "{}", winget.display());
            assert!(hidden(&winget).arg("--version").stdout(Stdio::null()).status().unwrap().success(), "it cannot be started from there");
        }
        // Whoever can call it by its name has it, so it has to be found.
        let alias = std::env::var_os("LOCALAPPDATA").map(|local| Path::new(&local).join(r"Microsoft\WindowsApps\winget.exe"));
        assert!(winget_exe().is_some() || !alias.is_some_and(|a| std::fs::symlink_metadata(a).is_ok()), "winget is there and was not found");
    }

    /// Unpack, copy and remove as the helper does them – in a folder of the test's own instead of Program Files.
    #[test]
    fn unpack_copy_and_remove() {
        let _lock = ROOT.lock().unwrap_or_else(|e| e.into_inner());
        let base = temp("do");
        let root = base.join("WindowsToolbox");
        unsafe { std::env::set_var(ROOT_VARIABLE, &root) };
        let id = "kit_setup_test";
        let zip_bytes = zip::write(&[("lib.dll".into(), b"library".to_vec()), ("sub/x.txt".into(), b"x".to_vec())]);
        let sha = hex(&Sha256::digest(&zip_bytes));
        let zip_file = base.join(download_name(&sha.to_uppercase()));
        std::fs::write(&zip_file, &zip_bytes).unwrap();
        let into = place(id, "lhm");
        unpack("LHM", &zip_file, &sha, &into).unwrap();
        assert_eq!(std::fs::read(into.join("sub").join("x.txt")).unwrap(), b"x");
        let step = |version: &str, sha256: String| Step::Download { name: "LHM".into(), version: version.into(), url: String::new(), sha256, into: "lhm".into() };
        assert_eq!(done(id, &step("1", sha.to_uppercase())), Done::Yes);
        assert_eq!(done(id, &step("2", "00".into())), Done::Outdated);

        // The bridge: only the bytes the program was built with.
        let (source, target) = (base.join("Bridge.exe"), protected_dir(id).join("Bridge.exe"));
        let step = Step::Copy { file: "Bridge.exe".into(), into: String::new(), sha256: hex(&Sha256::digest(b"bridge")) };
        assert_eq!(done(id, &step), Done::No);
        std::fs::write(&source, b"something else").unwrap();
        assert!(copy(&source, &hex(&Sha256::digest(b"bridge")), &target).is_err() && !target.exists());
        std::fs::write(&source, b"bridge").unwrap();
        copy(&source, &hex(&Sha256::digest(b"bridge")), &target).unwrap();
        assert_eq!(done(id, &step), Done::Yes);
        std::fs::write(&target, b"old").unwrap();
        assert_eq!(done(id, &step), Done::Outdated);

        // A changed download is refused before anything is unpacked.
        std::fs::write(&zip_file, b"something else").unwrap();
        assert!(unpack("LHM", &zip_file, &sha, &into).is_err() && into.join("lib.dll").exists());

        // Removing the last program takes the common folder along.
        uninstall(id).unwrap();
        assert!(!root.exists());
        unsafe { std::env::remove_var(ROOT_VARIABLE) };
        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn the_task_file() {
        let xml = task_xml(Path::new("C:\\Program Files\\WindowsToolbox\\a & b\\x.exe"), "S-1-5-21-1", "Hardware <Monitor>");
        assert!(xml.contains("<Command>C:\\Program Files\\WindowsToolbox\\a &amp; b\\x.exe</Command>"));
        assert!(xml.contains("<Description>Hardware &lt;Monitor&gt;</Description>"));
        assert!(!xml.contains("<Triggers>"), "no trigger: it runs only when started");
        assert_eq!(unescape(between(&xml, "<Command>", "</Command>").unwrap()), "C:\\Program Files\\WindowsToolbox\\a & b\\x.exe");
    }

    #[test]
    fn the_user_and_a_service() {
        assert!(user_sid().is_some_and(|s| s.starts_with("S-1-5-")));
        assert!(service_exists("EventLog"), "every Windows has it");
        assert!(!service_exists("NoSuchServiceAtAll123"));
    }
}
