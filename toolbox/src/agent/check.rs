//! "Look for updates" (DESIGN.md 9): asks GitHub whether there is something newer, and only that – nothing is loaded or
//! installed. After a click on "Check now", and by itself only while the switch is on.

use std::sync::mpsc::{RecvTimeoutError, Sender, channel};

use super::*;
use crate::versions::Version;

/// The thread that looks by itself; there is one only while the switch is on.
#[derive(Default)]
pub(super) struct Checker {
    /// Tells it that the Toolbox's window came back.
    wake: Option<Sender<()>>,
    /// How many looks in a row have failed, and when the last one did.
    failed: Option<(usize, Instant)>,
}

/// It never sleeps longer than this in one go: a PC that was in standby for a day must not wait for another one.
const LONGEST_SLEEP: Duration = Duration::from_secs(60 * 60);

/// Starts the thread if the switch is on and it does not run yet. Its first look comes at once if the last one is long
/// enough ago: the Toolbox has just started, or the switch was just turned on.
pub(super) fn keep_checking(shared: &Shared) {
    let (wake, woken) = channel::<()>();
    {
        let mut a = lock(shared);
        if !a.settings.value.update_check || a.checker.wake.is_some() {
            return;
        }
        a.checker.wake = Some(wake);
    }
    let shared = shared.clone();
    app::thread("updates", move || {
        let mut wanted = true;
        loop {
            let wait = {
                let mut a = lock(&shared);
                if !a.settings.value.update_check {
                    a.checker = Checker::default();
                    return;
                }
                let failed = a.checker.failed.map(|(times, at)| (times, at.elapsed()));
                a.updates.value.wait(recent::now().0, wanted, failed)
            };
            wanted = false;
            if wait.is_zero() && check(&shared, false, update::latest) {
                continue;
            }
            // Zero here: something is being installed just now.
            let wait = if wait.is_zero() { Duration::from_secs(60) } else { wait.min(LONGEST_SLEEP) };
            match woken.recv_timeout(wait) {
                Ok(()) => wanted = true,
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    });
}

/// The window was opened, or it came back from the taskbar.
pub(super) fn window_is_back(a: &Agent) {
    if let Some(wake) = &a.checker.wake {
        let _ = wake.send(());
    }
}

/// The switch.
pub(super) fn set_checking(shared: &Shared, on: bool) {
    {
        let mut a = lock(shared);
        a.settings.value.update_check = on;
        a.save();
        // Off: the thread sees it as soon as it is woken.
        window_is_back(&a);
        a.changed();
    }
    keep_checking(shared);
}

/// "Check now".
pub(super) fn check_now(shared: &Shared) {
    if busy(&mut lock(shared)) {
        return;
    }
    let shared = shared.clone();
    app::thread("updates", move || {
        check(&shared, true, update::latest);
    });
}

/// How GitHub is asked: `update::latest` – a test answers itself.
type Latest = fn(&str, &str) -> Result<Option<update::Release>, String>;

/// Asks for every program that can be updated and for the Toolbox itself, one after the other, without the lock. `false`:
/// not now, something is being looked for or installed already. `clicked`: somebody waits for the answer.
pub(super) fn check(shared: &Shared, clicked: bool, latest: Latest) -> bool {
    let targets: Vec<Target> = {
        let mut a = lock(shared);
        if a.checking || !a.updating.is_empty() {
            return false;
        }
        a.checking = true;
        a.changed();
        a.programs.iter().map(Entry::target).chain(own_target(&a.base)).collect()
    };
    // Looks at the disk, so not under the lock.
    let targets: Vec<Target> = targets.into_iter().filter(|t| t.updatable() == Updatable::Yes).collect();
    let mut answers: Vec<(&Target, Option<Version>)> = vec![];
    let mut problem = None;
    for target in &targets {
        let Some(repository) = &target.repository else { continue };
        match latest(repository, &target.id) {
            // One that lacks our two files cannot be installed: no word about it.
            Ok(Some(release)) if decide(Mode::Update, &release.version, &target.version) == Decision::Go && release.zip.is_some() && release.signature.is_some() => {
                answers.push((target, Some(Version { version: release.version, notes: release.notes })));
            }
            Ok(_) => answers.push((target, None)),
            Err(why) => {
                app::log(&format!("no answer about updates of {}: {why}", target.id));
                problem.get_or_insert(why);
            }
        }
    }

    let mut a = lock(shared);
    a.checking = false;
    for (target, newer) in answers {
        match newer {
            Some(version) => a.updates.value.newer.insert(target.id.clone(), version),
            None => a.updates.value.newer.remove(&target.id),
        };
    }
    if problem.is_none() {
        a.checker.failed = None;
        (a.updates.value.looked, a.updates.value.at) = recent::now();
    } else {
        a.checker.failed = Some((a.checker.failed.map_or(1, |(times, _)| times + 1), Instant::now()));
    }
    a.save_updates();
    if clicked {
        let found = a.newer().len();
        match problem {
            Some(why) => a.toast(t!("toast.check.failed", why = why), true),
            None if targets.is_empty() => a.toast(t!("toast.update.nothing"), false),
            None if found == 0 => a.toast(t!("toast.check.none"), false),
            None => a.toast(updates_text(found), false),
        }
    }
    a.changed();
    true
}

impl Agent {
    /// Every program and the Toolbox itself: id and installed version.
    fn installed(&self) -> impl Iterator<Item = (&str, &str)> {
        self.programs.iter().map(|e| (e.id(), e.manifest.version.as_str())).chain([(library::OWN_ID, crate::META.version)])
    }

    /// What can be updated, as far as the last look has found out.
    pub(super) fn newer(&self) -> BTreeMap<String, Version> {
        self.updates.value.newer_than(self.installed())
    }

    pub(super) fn news(&self) -> BTreeMap<String, Version> {
        self.updates.value.news_of(self.installed())
    }

    pub(super) fn save_updates(&mut self) {
        if let Err(e) = self.updates.save() {
            app::log(&format!("what is known about updates could not be saved: {e}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{agent, entry, forget, temp};
    use super::*;

    fn release(version: &str, whole: bool) -> update::Release {
        let file = whole.then(|| "https://x".to_string());
        update::Release { version: version.into(), zip: file.clone(), signature: file, notes: "• Faster".into() }
    }

    /// Of six programs: which are asked about, what is found, what is said – and that a failed look says so and keeps what
    /// was known.
    #[test]
    fn a_look_finds_what_is_newer() {
        let home = temp("check");
        let program = |id: &str, more: &str| Entry { home: home.clone(), ..entry(&format!(r#"{{"id":"{id}","name":"{id}","version":"1.2","exe":"P.exe","protocol":1{more}}}"#), Some(false)) };
        let source = format!(r#","repository":"o/r","update_key":"{}""#, update::KEY);
        let programs = vec![program("newer", &source), program("same", &source), program("bare", &source), program("none", &source), program("plain", "")];
        let shared: Shared = Arc::new(Mutex::new(agent(programs)));
        // This test lies in the sources: the Toolbox itself is built here and is not asked about.
        lock(&shared).base = env!("CARGO_MANIFEST_DIR").into();
        let answer: Latest = |_, id| match id {
            "newer" => Ok(Some(release("1.10", true))),
            "same" => Ok(Some(release("1.2", true))),
            "bare" => Ok(Some(release("2.0", false))),
            "none" => Ok(None),
            other => panic!("nobody asked for {other}"),
        };
        assert!(check(&shared, true, answer));
        let known = |a: &Agent| a.newer().into_iter().map(|(id, v)| (id, v.version, v.notes)).collect::<Vec<_>>();
        let found = [("newer".to_string(), "1.10".to_string(), "• Faster".to_string())];
        {
            let a = lock(&shared);
            assert_eq!(known(&a), found);
            assert!(!a.checking && a.updates.value.looked > 0 && a.checker.failed.is_none());
            assert_eq!(a.recent.value.messages[0].text, "1 update available");
        }

        let looked = lock(&shared).updates.value.looked;
        for times in 1..=2 {
            assert!(check(&shared, false, |_, _| Err("no network".into())));
            let a = lock(&shared);
            assert_eq!((known(&a), a.updates.value.looked), (found.to_vec(), looked));
            assert_eq!(a.checker.failed.map(|(times, _)| times), Some(times));
            assert_eq!(a.recent.value.messages.len(), 1, "nobody asked, so nobody is told");
        }
        assert!(check(&shared, true, |_, _| Err("no network".into())));
        assert!(lock(&shared).recent.value.messages[0].text.contains("no network"));

        // Not while something is installed.
        lock(&shared).updating.insert("same".into(), Updating::Checking);
        assert!(!check(&shared, true, |_, _| panic!("not now")));
        lock(&shared).updating.clear();
        // Installed: gone from the list, and what is new is told.
        lock(&shared).updates.value.updated("newer", Version { version: "1.2".into(), notes: "• Faster".into() });
        {
            let a = lock(&shared);
            assert_eq!((a.newer().len(), a.news().len()), (0, 1));
        }
        forget(&shared);
        std::fs::remove_dir_all(&home).ok();
    }

    /// Nobody asks GitHub unless the user wants it: with the switch off there is not even a thread.
    #[test]
    fn nothing_happens_by_itself_while_the_switch_is_off() {
        let shared: Shared = Arc::new(Mutex::new(agent(vec![])));
        assert!(!lock(&shared).settings.value.update_check, "off is the default");
        keep_checking(&shared);
        window_is_back(&lock(&shared));
        assert!(lock(&shared).checker.wake.is_none());
    }
}
