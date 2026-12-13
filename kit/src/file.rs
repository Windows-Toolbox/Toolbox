//! Reading and writing the files that are the user's own – settings, a sign-in, logs – so that neither a power cut
//! nor another program that holds a file for a moment loses them.

use std::ffi::OsString;
use std::io::{Error, ErrorKind, Result, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The longest wait for a file another program has locked.
const LOCKED_WAIT: Duration = Duration::from_secs(2);

/// Reads a text file. A virus scanner or a backup may hold it for a moment: then a few more tries, for up to 2 s.
/// A missing file is an error at once (`NotFound`).
pub fn read(path: &Path) -> Result<String> {
    let until = Instant::now() + LOCKED_WAIT;
    loop {
        match std::fs::read_to_string(path) {
            Err(e) if !matches!(e.kind(), ErrorKind::NotFound | ErrorKind::InvalidData) && Instant::now() < until => {
                std::thread::sleep(Duration::from_millis(100));
            }
            read => return read,
        }
    }
}

/// Writes a new file next to the old one (`<name>.tmp`), waits until it is really on the disk, and only then puts it
/// in its place: after a crash or a power cut there is the old file or the new one, complete – never half of one.
/// Makes the folder if it is missing.
pub fn write(path: &Path, content: &[u8]) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut tmp = OsString::from(path);
    tmp.push(".tmp");
    let mut file = std::fs::File::create(&tmp)?;
    file.write_all(content)?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(&tmp, path)
}

/// Puts a file that could not be read (`why`) aside as `<name>.broken-<time>.<extension>`, so that a new one does not
/// overwrite it and something is left to rescue. `Ok` also when it is gone by now; an error (still locked) means: do
/// not write. The log tells either way.
pub fn put_aside(path: &Path, why: &str) -> Result<()> {
    let part = |p: Option<&std::ffi::OsStr>| p.unwrap_or_default().to_string_lossy().into_owned();
    let aside: PathBuf = path.with_file_name(format!("{}.broken-{}.{}", part(path.file_stem()), stamp(), part(path.extension())));
    match std::fs::rename(path, &aside) {
        Ok(()) => crate::app::log(&format!("{} could not be read ({why}) – put aside as {}", path.display(), aside.display())),
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(Error::new(e.kind(), format!("{} could not be read ({why}) and not be put aside ({e}) – it is left as it is", path.display()))),
    }
    Ok(())
}

/// "2026-12-12T16-20-05", local time.
fn stamp() -> String {
    let t = unsafe {
        let mut t = std::mem::zeroed();
        windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t);
        t
    };
    format!("{:04}-{:02}-{:02}T{:02}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}
