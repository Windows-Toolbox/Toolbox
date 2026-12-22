//! Reading and writing the files that are the user's own – settings, a sign-in, logs – so that neither a power cut
//! nor another program that holds a file for a moment loses them.

use std::ffi::OsString;
use std::io::{Error, ErrorKind, Result, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::SYSTEMTIME;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;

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
/// Makes the folder if it is missing. If another program holds the old file, a few more tries, for up to 2 s; if it
/// fails for good, the old file is as it was and the new one is gone.
pub fn write(path: &Path, content: &[u8]) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut tmp = OsString::from(path);
    tmp.push(".tmp");
    let mut file = std::fs::File::create(&tmp)?;
    let written = file.write_all(content).and_then(|()| file.sync_all());
    drop(file);
    let done = written.and_then(|()| replace(tmp.as_ref(), path));
    if done.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    done
}

fn replace(new: &Path, path: &Path) -> Result<()> {
    let until = Instant::now() + LOCKED_WAIT;
    loop {
        match std::fs::rename(new, path) {
            Err(e) if !matches!(e.kind(), ErrorKind::NotFound | ErrorKind::InvalidInput) && Instant::now() < until => {
                std::thread::sleep(Duration::from_millis(100));
            }
            done => return done,
        }
    }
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

fn now() -> SYSTEMTIME {
    unsafe {
        let mut t = std::mem::zeroed();
        GetLocalTime(&mut t);
        t
    }
}

/// "2026-12-12T16-20-05", local time.
fn stamp() -> String {
    let t = now();
    format!("{:04}-{:02}-{:02}T{:02}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

/// "2026-12-22 19:31": the time as it is shown, the same in every language.
pub fn local_time() -> String {
    let t = now();
    format!("{:04}-{:02}-{:02} {:02}:{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::fs::OpenOptionsExt;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("kit-file-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    /// Held the way a virus scanner or a backup holds a file: others may read it, but not replace it.
    fn hold(path: &Path) -> std::fs::File {
        std::fs::OpenOptions::new().read(true).share_mode(1).open(path).unwrap()
    }

    fn names(dir: &Path) -> Vec<String> {
        std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect()
    }

    #[test]
    fn a_file_held_for_a_moment_is_written() {
        let dir = temp("moment");
        let path = dir.join("sub").join("settings.json");
        write(&path, b"old").unwrap();
        let held = hold(&path);
        assert!(std::fs::rename(&path, path.with_extension("x")).is_err(), "the file is really held");
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            drop(held);
        });
        write(&path, b"new").unwrap();
        release.join().unwrap();
        assert_eq!(read(&path).unwrap(), "new");
        assert_eq!(names(path.parent().unwrap()), ["settings.json"]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_file_held_for_good_stays_as_it_was() {
        let dir = temp("good");
        let path = dir.join("settings.json");
        write(&path, b"old").unwrap();
        let held = hold(&path);
        let t = Instant::now();
        assert!(write(&path, b"new").is_err());
        assert!(t.elapsed() >= LOCKED_WAIT, "it was tried for the whole time");
        drop(held);
        assert_eq!(read(&path).unwrap(), "old");
        assert_eq!(names(&dir), ["settings.json"], "no .tmp is left");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_time_as_it_is_shown() {
        let shape: String = local_time().chars().map(|c| if c.is_ascii_digit() { '0' } else { c }).collect();
        assert_eq!(shape, "0000-00-00 00:00");
    }
}
