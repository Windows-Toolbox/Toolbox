//! Starting and finding processes (DESIGN.md 5): scripts in named job objects, programs without a console
//! window, "open this file or address", waiting for an exit. Direct API calls – no hidden PowerShell.

use std::ffi::OsString;
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::time::Duration;

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
use windows_sys::Win32::System::JobObjects::*;
use windows_sys::Win32::System::SystemServices::{JOB_OBJECT_ASSIGN_PROCESS, JOB_OBJECT_QUERY, JOB_OBJECT_TERMINATE};
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SHUTTINGDOWN};

use crate::ipc::{sandbox, wide};

/// The job a script of the program `id` runs in.
pub fn job_name(id: &str) -> String {
    format!("WindowsToolbox.{id}{}", sandbox())
}

/// A named Windows job object (DESIGN.md 4.2): "running" = the job has processes, Stop = end all of them –
/// the script together with everything it started.
pub struct Job(HANDLE);
unsafe impl Send for Job {}
impl Drop for Job {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

impl Job {
    /// Opens the job if it exists (somebody holds a handle to it), else `None`.
    pub fn open(id: &str) -> Option<Job> {
        let name = wide(&job_name(id));
        let h = unsafe { OpenJobObjectW(JOB_OBJECT_QUERY | JOB_OBJECT_TERMINATE | JOB_OBJECT_ASSIGN_PROCESS, 0, name.as_ptr()) };
        if h.is_null() { None } else { Some(Job(h)) }
    }

    /// Creates the job, or opens it if it exists already.
    pub fn create(id: &str) -> io::Result<Job> {
        let name = wide(&job_name(id));
        let h = unsafe { CreateJobObjectW(null(), name.as_ptr()) };
        if h.is_null() { Err(io::Error::last_os_error()) } else { Ok(Job(h)) }
    }

    pub fn active_processes(&self) -> u32 {
        let mut info: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION = unsafe { std::mem::zeroed() };
        let ok = unsafe {
            QueryInformationJobObject(self.0, JobObjectBasicAccountingInformation, &mut info as *mut _ as *mut _, size_of_val(&info) as u32, null_mut())
        };
        if ok == 0 { 0 } else { info.ActiveProcesses }
    }

    /// Ends every process in the job.
    pub fn terminate(&self) -> bool {
        unsafe { TerminateJobObject(self.0, 1) != 0 }
    }

    /// Starts `cmdline` without a window and suspended, puts it into the job, then lets it run – so even a child
    /// it starts in its first instant belongs to the job. Returns the process id.
    pub fn spawn(&self, cmdline: &str, cwd: Option<&Path>) -> io::Result<u32> {
        let mut cmd = wide(cmdline);
        let cwd = cwd.map(|p| wide(&p.to_string_lossy()));
        // The job's name lives only as long as somebody holds a handle to the job – processes inside it do not
        // count. So the script inherits one handle (and only that one, through the handle list): the job stays
        // findable by name as long as the script's first process runs, even after the agent was restarted.
        let mut inherit: HANDLE = null_mut();
        unsafe {
            let me = GetCurrentProcess();
            if DuplicateHandle(me, self.0, me, &mut inherit, 0, 1, DUPLICATE_SAME_ACCESS) == 0 {
                return Err(io::Error::last_os_error());
            }
        }
        let mut size = 0usize;
        unsafe { InitializeProcThreadAttributeList(null_mut(), 1, 0, &mut size) };
        let mut attr_buf = vec![0u8; size];
        let attrs = attr_buf.as_mut_ptr() as LPPROC_THREAD_ATTRIBUTE_LIST;
        let mut si: STARTUPINFOEXW = unsafe { std::mem::zeroed() };
        si.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        si.StartupInfo.dwFlags = STARTF_USESHOWWINDOW;
        si.StartupInfo.wShowWindow = 0; // SW_HIDE
        si.lpAttributeList = attrs;
        let mut pi: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
        let initialised = unsafe { InitializeProcThreadAttributeList(attrs, 1, 0, &mut size) != 0 };
        let ok = unsafe {
            initialised
                && UpdateProcThreadAttribute(
                    attrs,
                    0,
                    PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
                    &inherit as *const HANDLE as *const _,
                    size_of::<HANDLE>(),
                    null_mut(),
                    null(),
                ) != 0
                && CreateProcessW(
                    null(),
                    cmd.as_mut_ptr(),
                    null(),
                    null(),
                    1,
                    CREATE_SUSPENDED | CREATE_NO_WINDOW | EXTENDED_STARTUPINFO_PRESENT,
                    null(),
                    cwd.as_ref().map_or(null(), |c| c.as_ptr()),
                    &si.StartupInfo,
                    &mut pi,
                ) != 0
        };
        let err = io::Error::last_os_error();
        unsafe {
            if initialised {
                DeleteProcThreadAttributeList(attrs);
            }
            CloseHandle(inherit);
        }
        if !ok {
            return Err(err);
        }
        unsafe {
            if AssignProcessToJobObject(self.0, pi.hProcess) == 0 {
                let e = io::Error::last_os_error();
                TerminateProcess(pi.hProcess, 1);
                CloseHandle(pi.hThread);
                CloseHandle(pi.hProcess);
                return Err(e);
            }
            ResumeThread(pi.hThread);
            CloseHandle(pi.hThread);
            CloseHandle(pi.hProcess);
        }
        Ok(pi.dwProcessId)
    }
}

/// One argument, quoted the way Windows programs take their command line apart.
pub fn quote(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
        return arg.to_string();
    }
    let mut out = String::from('"');
    let mut backslashes = 0;
    for c in arg.chars() {
        if c == '\\' {
            backslashes += 1;
            continue;
        }
        // Backslashes only count as escapes in front of a quote – there they are doubled.
        out.push_str(&"\\".repeat(if c == '"' { backslashes * 2 + 1 } else { backslashes }));
        backslashes = 0;
        out.push(c);
    }
    out.push_str(&"\\".repeat(backslashes * 2));
    out.push('"');
    out
}

/// A process held by a handle: as long as this lives, Windows gives its id to no other process.
pub struct Process {
    handle: OwnedHandle,
    pid: u32,
}

impl Process {
    /// Holds a process that is there. Asks only for the rights to wait and to look, so this works for a process with
    /// admin rights too.
    pub fn open(pid: u32) -> io::Result<Process> {
        let h = unsafe { OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if h.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Process { handle: unsafe { OwnedHandle::from_raw_handle(h) }, pid })
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// Waits until the process has ended – at most `timeout`. `true` = ended.
    pub fn wait(&self, timeout: Duration) -> bool {
        wait_handle(self.handle.as_raw_handle(), timeout)
    }

    /// The code it ended with. `None`: it still runs, or the code cannot be read.
    pub fn exit_code(&self) -> Option<u32> {
        // Windows says 259 for a process that runs, but one can also end with 259: only the wait tells the two apart.
        if !self.wait(Duration::ZERO) {
            return None;
        }
        let mut code = 0;
        (unsafe { GetExitCodeProcess(self.handle.as_raw_handle(), &mut code) } != 0).then_some(code)
    }

    /// The full path of the file it runs, upper and lower case as Windows has it. `None` if it cannot be read, which
    /// can be so once the process has ended.
    pub fn exe(&self) -> Option<PathBuf> {
        image_name(self.handle.as_raw_handle()).map(PathBuf::from)
    }

    /// Ends the process at once, without asking it: what it has not saved is lost. The right to do so is asked for only
    /// here. `Ok` does not mean that it is gone already (`wait`), but also when it had ended before.
    pub fn end(&self) -> io::Result<()> {
        // By its id: the handle held here makes sure that it is still this process.
        let ended = unsafe {
            let h = OpenProcess(PROCESS_TERMINATE, 0, self.pid);
            if h.is_null() {
                Err(io::Error::last_os_error())
            } else {
                let h = OwnedHandle::from_raw_handle(h);
                if TerminateProcess(h.as_raw_handle(), 1) == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
            }
        };
        // Windows refuses to end what has ended.
        if self.wait(Duration::ZERO) { Ok(()) } else { ended }
    }
}

/// Starts a program in its own folder, without a console window, and holds it.
pub fn start(exe: &Path, args: &[&str]) -> io::Result<Process> {
    use std::os::windows::process::CommandExt;
    let mut cmd = std::process::Command::new(exe);
    cmd.args(args).creation_flags(CREATE_NO_WINDOW);
    if let Some(dir) = exe.parent().filter(|d| !d.as_os_str().is_empty()) {
        cmd.current_dir(dir);
    }
    cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    let child = cmd.spawn()?;
    Ok(Process { pid: child.id(), handle: child.into() })
}

/// Starts a program in its own folder, without a console window. Returns the process id.
pub fn spawn(exe: &Path, args: &[&str]) -> io::Result<u32> {
    start(exe, args).map(|p| p.pid())
}

/// Is Windows logging off, shutting down or restarting right now?
pub fn windows_ends() -> bool {
    unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) != 0 }
}

fn shell_execute(verb: &str, target: &str, dir: Option<&Path>) -> bool {
    let (verb, target) = (wide(verb), wide(target));
    let dir = dir.map(|d| wide(&d.to_string_lossy()));
    // More than 32 means success – a leftover of 16-bit Windows.
    let r = unsafe { ShellExecuteW(null_mut(), verb.as_ptr(), target.as_ptr(), null(), dir.as_ref().map_or(null(), |d| d.as_ptr()), 1) };
    r as usize > 32
}

/// Windows 11's efficiency mode for this process (the leaf in Task Manager): on, Windows runs it power-efficiently
/// (EcoQoS – low clock, on hybrid CPUs the efficiency cores) and with the lowest priority – enough for a program
/// that only looks at sensors in the background. Off: normal again. Older Windows versions ignore it.
pub fn efficiency_mode(on: bool) {
    const EXECUTION_SPEED: u32 = 1; // PROCESS_POWER_THROTTLING_EXECUTION_SPEED
    let state = PROCESS_POWER_THROTTLING_STATE { Version: 1, ControlMask: EXECUTION_SPEED, StateMask: if on { EXECUTION_SPEED } else { 0 } };
    unsafe {
        let me = GetCurrentProcess();
        SetProcessInformation(me, ProcessPowerThrottling, &state as *const _ as *const _, size_of_val(&state) as u32);
        SetPriorityClass(me, if on { IDLE_PRIORITY_CLASS } else { NORMAL_PRIORITY_CLASS });
    }
}

/// Starts a scheduled task (`setup::task_name`) – the way a program without admin rights starts something with
/// them, without a prompt (DESIGN.md 10). `true` if Task Scheduler took it.
pub fn run_task(name: &str) -> bool {
    use std::os::windows::process::CommandExt;
    std::process::Command::new("schtasks.exe")
        .args(["/run", "/tn", name])
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Opens a file, a folder or an address (`https://…`, `uplay://…`, `ms-settings:…`) with whatever Windows uses
/// for it – like a double-click.
pub fn open(target: &str) -> bool {
    shell_execute("open", target, None)
}

/// Puts a text into the clipboard – what a "Copy" button of a page does.
pub fn copy_text(text: &str) -> bool {
    use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
    use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
    const CF_UNICODETEXT: u32 = 13;
    let data = wide(text);
    unsafe {
        if OpenClipboard(null_mut()) == 0 {
            return false;
        }
        EmptyClipboard();
        let memory = GlobalAlloc(GMEM_MOVEABLE, data.len() * 2);
        let mut ok = false;
        if !memory.is_null() {
            let target = GlobalLock(memory) as *mut u16;
            if !target.is_null() {
                std::ptr::copy_nonoverlapping(data.as_ptr(), target, data.len());
                GlobalUnlock(memory);
                // From here on the memory belongs to Windows.
                ok = !SetClipboardData(CF_UNICODETEXT, memory as HANDLE).is_null();
            }
            if !ok {
                GlobalFree(memory);
            }
        }
        CloseClipboard();
        ok
    }
}

/// Waits until the process has ended – at most `timeout`. `true` = ended (or never existed). Works for processes
/// with admin rights too: waiting needs no more than the right to wait.
pub fn wait_exit(pid: u32, timeout: Duration) -> bool {
    unsafe {
        let h = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if h.is_null() {
            return GetLastError() == ERROR_INVALID_PARAMETER;
        }
        let ended = wait_handle(h, timeout);
        CloseHandle(h);
        ended
    }
}

fn wait_handle(h: HANDLE, timeout: Duration) -> bool {
    // The largest number would mean "for ever".
    unsafe { WaitForSingleObject(h, timeout.as_millis().min(u32::MAX as u128 - 1) as u32) == WAIT_OBJECT_0 }
}

/// The ids of all processes that run this exe file (compared by full path, upper and lower case ignored).
pub fn running(exe: &Path) -> Vec<u32> {
    let want = normalise(exe);
    let Some(file) = exe.file_name().map(|n| n.to_string_lossy().to_lowercase()) else { return vec![] };
    let mut pids = vec![];
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return pids;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snap, &mut entry) != 0;
        while more {
            let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
            // Cheap first: the file name. Only for a match the full path is asked for.
            if String::from_utf16_lossy(&entry.szExeFile[..len]).to_lowercase() == file && image_path(entry.th32ProcessID).is_some_and(|p| p == want) {
                pids.push(entry.th32ProcessID);
            }
            more = Process32NextW(snap, &mut entry) != 0;
        }
        CloseHandle(snap);
    }
    pids
}

/// Does process `pid` run the file `exe` is now? `Some(false)`: it runs another file – an older build that was
/// renamed to make way (`build.ps1`, an update: `X.<time>.old.exe`) while the new one took its name. Windows
/// reports a running exe under its new name after a rename. Which way the path takes does not count: Windows says where
/// the file really lies, while `current_exe` keeps the junction a program was started through (found 2026-12-22).
/// `None`: the process is not there, or one of the two cannot be read.
pub fn runs_from(pid: u32, exe: &Path) -> Option<bool> {
    let runs = image_path(pid)?;
    if runs.trim_start_matches(r"\\?\") == normalise(exe) {
        return Some(true);
    }
    // Only now the disk is asked.
    match std::fs::canonicalize(exe) {
        Ok(exe) => std::fs::canonicalize(runs).ok().map(|runs| runs == exe),
        // It runs, so its own file is there: this one is another.
        Err(e) if e.kind() == io::ErrorKind::NotFound => Some(false),
        Err(_) => None,
    }
}

fn normalise(path: &Path) -> String {
    let full = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    full.to_string_lossy().trim_start_matches(r"\\?\").replace('/', "\\").to_lowercase()
}

fn image_path(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let name = image_name(h);
        CloseHandle(h);
        name.map(|n| n.to_string_lossy().to_lowercase())
    }
}

fn image_name(h: HANDLE) -> Option<OsString> {
    let mut buf = vec![0u16; 1024];
    let mut len = buf.len() as u32;
    let ok = unsafe { QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len) };
    (ok != 0).then(|| OsString::from_wide(&buf[..len as usize]))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// This test's own process runs from its own exe – and not from another file.
    #[test]
    fn a_process_and_its_exe() {
        let me = std::env::current_exe().unwrap();
        assert_eq!(runs_from(std::process::id(), &me), Some(true));
        assert_eq!(runs_from(std::process::id(), &me.with_file_name("other.exe")), Some(false));
        assert_eq!(runs_from(u32::MAX - 3, &me), None);
    }

    /// A folder can be reached through a junction: the same file, another path.
    #[test]
    fn a_process_and_its_exe_through_a_junction() {
        let _turn = my_turn();
        let me = std::env::current_exe().unwrap();
        let link = std::env::temp_dir().join(format!("kit-junction-{}", std::process::id()));
        // `mklink` belongs to cmd, and a junction needs no admin rights.
        let made = std::process::Command::new("cmd.exe").args(["/d", "/c", "mklink", "/J"]).arg(&link).arg(me.parent().unwrap()).output().unwrap();
        assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
        let same = runs_from(std::process::id(), &link.join(me.file_name().unwrap()));
        let other = std::fs::read_dir(&link).unwrap().map(|f| f.unwrap().path()).find(|f| f.is_file() && f.file_name() != me.file_name());
        let other = other.map(|f| runs_from(std::process::id(), &f));
        let gone = runs_from(std::process::id(), &link.join("other.exe"));
        // Takes the junction away, not what lies behind it.
        std::fs::remove_dir(&link).unwrap();
        assert!(me.is_file());
        assert_eq!((same, gone), (Some(true), Some(false)));
        assert!(other.is_none_or(|o| o == Some(false)), "{other:?}");
    }

    /// A program of Windows that does nothing: `ping.exe` waits half a minute, `cmd.exe` ends with a code.
    fn system(name: &str) -> PathBuf {
        PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32").join(name)
    }

    const LONG: Duration = Duration::from_secs(20);

    /// Tests that start processes take turns. The handle a script inherits (`Job::spawn`) can for a moment be inherited
    /// by any process this one starts; a slow one then keeps the job's name for longer than the job's test waits.
    fn my_turn() -> std::sync::MutexGuard<'static, ()> {
        static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
        TURN.lock().unwrap_or_else(|e| e.into_inner())
    }

    #[test]
    fn a_started_process_and_its_exit_code() {
        let _turn = my_turn();
        // 259 is what Windows says for "still running": here it is a real code.
        for code in [0, 7, 259] {
            let p = start(&system("cmd.exe"), &["/d", "/c", "exit", &code.to_string()]).unwrap();
            assert!(p.wait(LONG));
            assert_eq!(p.exit_code(), Some(code));
            assert!(p.wait(Duration::ZERO), "waiting after the end returns at once");
        }
        assert!(start(Path::new(r"C:\nowhere\nothing.exe"), &[]).is_err());
        let pid = spawn(&system("cmd.exe"), &["/d", "/c", "exit"]).unwrap();
        assert!(wait_exit(pid, LONG));
    }

    #[test]
    fn a_process_is_ended() {
        let _turn = my_turn();
        let started = start(&system("ping.exe"), &["-n", "30", "127.0.0.1"]).unwrap();
        // The same process, held a second time by its id: this is how the agent gets it.
        let opened = Process::open(started.pid()).unwrap();
        assert_eq!(opened.pid(), started.pid());
        assert!(opened.exe().unwrap().to_string_lossy().eq_ignore_ascii_case(&system("ping.exe").to_string_lossy()));
        assert!(!opened.wait(Duration::from_millis(50)));
        assert_eq!(opened.exit_code(), None, "it still runs");
        opened.end().unwrap();
        assert!(opened.wait(LONG) && started.wait(LONG));
        assert_eq!((opened.exit_code(), started.exit_code()), (Some(1), Some(1)));
        opened.end().expect("ending what has ended is no error");
    }

    #[test]
    fn a_process_by_its_id() {
        let me = Process::open(std::process::id()).unwrap();
        // As a text: comparing paths would be fine with it too, but the case is what counts here.
        assert_eq!(me.exe().unwrap().as_os_str(), std::env::current_exe().unwrap().as_os_str());
        assert_eq!((me.pid(), me.wait(Duration::ZERO), me.exit_code()), (std::process::id(), false, None));
        assert!(Process::open(u32::MAX - 3).is_err());
    }

    #[test]
    fn windows_does_not_end_while_this_test_runs() {
        assert!(!windows_ends());
    }

    #[test]
    fn quoting() {
        assert_eq!(quote("plain"), "plain");
        assert_eq!(quote(r"C:\My Folder\a.ps1"), r#""C:\My Folder\a.ps1""#);
        assert_eq!(quote(r"C:\My Folder\"), r#""C:\My Folder\\""#);
        assert_eq!(quote(r#"say "hi""#), r#""say \"hi\"""#);
        assert_eq!(quote(""), r#""""#);
    }

    #[test]
    fn this_test_runs() {
        let me = std::env::current_exe().unwrap();
        assert!(running(&me).contains(&std::process::id()));
        assert!(running(Path::new(r"C:\nowhere\nothing.exe")).is_empty());
        assert!(wait_exit(0xffff_fff0, Duration::from_millis(10)), "a process that does not exist has ended");
        assert!(!wait_exit(std::process::id(), Duration::from_millis(10)));
    }

    /// DESIGN.md 4.2: a script in its job is found by name – also by somebody who did not start it – and is
    /// stopped as a whole.
    #[test]
    fn a_script_in_its_job() {
        let _turn = my_turn();
        let id = format!("kit-test-{}", std::process::id());
        assert!(Job::open(&id).is_none());
        let job = Job::create(&id).unwrap();
        // The script starts a child of its own; both must end with the job.
        let script = "Start-Process powershell -WindowStyle Hidden -ArgumentList '-NoProfile','-Command','Start-Sleep 60'; Start-Sleep 60";
        let cmd = format!("powershell.exe -NoProfile -NonInteractive -WindowStyle Hidden -Command {}", quote(script));
        job.spawn(&cmd, None).unwrap();
        // Our own handle is closed: now only the script itself keeps the name alive.
        drop(job);
        let t = std::time::Instant::now();
        let found = loop {
            let job = Job::open(&id).expect("the job is still found by its name");
            if job.active_processes() >= 2 {
                break job;
            }
            assert!(t.elapsed() < Duration::from_secs(20), "the script's child never appeared");
            std::thread::sleep(Duration::from_millis(100));
        };
        assert!(found.terminate());
        let t = std::time::Instant::now();
        while found.active_processes() > 0 {
            assert!(t.elapsed() < Duration::from_secs(5), "the job did not end");
            std::thread::sleep(Duration::from_millis(20));
        }
        drop(found);
        // Windows needs a moment to take an ended process apart – with it goes the handle that kept the name.
        let t = std::time::Instant::now();
        while Job::open(&id).is_some() {
            assert!(t.elapsed() < Duration::from_secs(5), "with its last process the job's name must be gone");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}
