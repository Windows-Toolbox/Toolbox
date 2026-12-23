//! Updates of the programs and of the Toolbox itself (DESIGN.md 9).

use super::*;

/// What one update came to.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Outcome {
    /// Now at this version.
    Updated(String),
    /// The installed version is the latest.
    UpToDate,
    /// The repository has no release yet.
    NoRelease,
    Failed(String),
}

/// What the files of a program are loaded for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Mode {
    /// Only something newer.
    Update,
    /// "Download again": the files are damaged or gone, so the same version does too.
    Again,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Decision {
    Go,
    UpToDate,
    Older,
}

/// Is the release worth loading, given the version that is installed (for `Again`: that the manifest names)?
pub(super) fn decide(mode: Mode, release: &str, installed: &str) -> Decision {
    use std::cmp::Ordering;
    match (mode, update::compare_versions(release, installed)) {
        (_, Ordering::Greater) | (Mode::Again, Ordering::Equal) => Decision::Go,
        (Mode::Again, Ordering::Less) => Decision::Older,
        (Mode::Update, _) => Decision::UpToDate,
    }
}

/// Is something being loaded already? Then that is the answer to the click.
pub(super) fn busy(a: &mut Agent) -> bool {
    let busy = !a.updating.is_empty();
    if busy {
        a.toast(t!("toast.update.busy"), false);
    }
    busy
}

/// The first step, set under the same lock as the look at `busy`: of two quick clicks only one gets through.
pub(super) fn first_step(a: &mut Agent, id: &str) {
    a.updating.insert(id.to_string(), Updating::Checking);
    a.changed();
}

/// The Toolbox itself, as something to update: its manifest is compiled in, its folder is the agent's.
pub(super) fn own_target(base: &std::path::Path) -> Option<Target> {
    let manifest = kit::manifest::Manifest::parse(crate::META.manifest).ok()?;
    Some(Target::of(&manifest, base))
}

pub(super) fn target_of(a: &Agent, id: &str) -> Option<Target> {
    if id == library::OWN_ID { own_target(&a.base) } else { a.entry(id).map(Entry::target) }
}

/// Before the files are swapped, a kit program ends – the page-only process too, so the window reconnects to the
/// new exe. A plain exe is left alone: the running file is put aside and keeps running, the new one counts from its
/// next start. So is a process of another copy: it uses neither these files nor the `data\` beside them. `true` if its
/// workers ran and it is to be started again.
pub(super) fn make_way(shared: &Shared, id: &str) -> bool {
    let Some(entry) = lock(shared).entry(id).cloned() else { return false };
    if entry.kind != Kind::Kit || !ipc::exists(id) {
        return false;
    }
    let linked = lock(shared).links.get(id).map(|l| (l.conn.clone(), l.pid));
    let pid = match linked {
        Some((conn, pid)) => pid.or_else(|| conn.server_pid()),
        // A short connection, only to ask Windows who is behind the pipe.
        None => ipc::connect(id).ok().and_then(|conn| conn.server_pid()),
    };
    if entry.exe().and_then(|exe| whose_process(pid?, &exe)) == Some(Whose::OtherCopy) {
        app::log(&format!("{id} runs from another folder – it is left alone"));
        return false;
    }
    let ran = entry.run.running == Some(true);
    if !quit_program(shared, id) {
        app::log(&format!("{id} did not end before its update; its files are put aside"));
    }
    ran
}

/// One update, start to end (DESIGN.md 9): ask GitHub, and only if there is a newer release (`Again`: none that is older)
/// load it, check its signature against the installed version's key, make way, swap the files, start again what ran. The
/// page shows each step.
pub(super) fn update_one(shared: &Shared, target: &Target, mode: Mode) -> Outcome {
    let step = |s: Option<Updating>| set_step(shared, &target.id, s);
    step(Some(Updating::Checking));
    let result = (|| -> Result<Outcome, String> {
        let (Some(repository), Some(key)) = (&target.repository, &target.key) else { return Err(t!("update.not_possible")) };
        let Some(release) = update::latest(repository, &target.id)? else { return Ok(Outcome::NoRelease) };
        match decide(mode, &release.version, &target.version) {
            Decision::Go => {}
            Decision::UpToDate => return Ok(Outcome::UpToDate),
            Decision::Older => return Err(t!("update.older", version = release.version, installed = target.version)),
        }
        step(Some(Updating::Downloading(release.version.clone())));
        let zip = update::download(&release, key)?;
        step(Some(Updating::Installing(release.version.clone())));
        let version = swap(shared, target, mode, &zip)?;
        let mut a = lock(shared);
        match mode {
            Mode::Update => a.updates.value.updated(&target.id, crate::versions::Version { version: version.clone(), notes: release.notes }),
            Mode::Again => drop(a.updates.value.newer.remove(&target.id)),
        }
        a.save_updates();
        Ok(Outcome::Updated(version))
    })();
    step(None);
    result.unwrap_or_else(Outcome::Failed)
}

/// The part of an update that needs no network: the checked zip takes the place of the files. The version that is there now.
pub(super) fn swap(shared: &Shared, target: &Target, mode: Mode, zip: &[u8]) -> Result<String, String> {
    let own = target.id == library::OWN_ID;
    let ran = !own && make_way(shared, &target.id);
    let installed = match mode {
        Mode::Update => update::install(zip, &target.home, &target.id, Some(&target.version)),
        Mode::Again => update::reinstall(zip, &target.home, &target.id, &target.version),
    };
    if !own {
        // The new manifest (its version) – or, after a failure, the old files, which are back in place.
        let mut a = lock(shared);
        a.reload();
        a.refresh();
        a.changed();
    }
    if mode == Mode::Again {
        // Seen now, not only with the next round of `watch`: or the page would offer the download once more for a moment.
        let entry = lock(shared).entry(&target.id).cloned();
        if let Some(entry) = entry {
            let files = entry.look();
            lock(shared).saw(vec![(entry, files)]);
        }
    }
    if ran {
        start(shared, &target.id);
    }
    Ok(installed?.version)
}

/// How far the update (or "Get") of `id` is – `None`: done.
pub(super) fn set_step(shared: &Shared, id: &str, step: Option<Updating>) {
    let mut a = lock(shared);
    match step {
        Some(s) => a.updating.insert(id.to_string(), s),
        None => a.updating.remove(id),
    };
    a.changed();
}

/// The message for one outcome.
pub(super) fn outcome_text(target: &Target, outcome: &Outcome) -> (String, bool) {
    let name = target.name.get(&i18n::language()).to_string();
    match outcome {
        Outcome::Updated(version) => (t!("toast.update.updated", name = name, version = version), false),
        Outcome::UpToDate => (t!("toast.update.up_to_date", name = name, version = target.version), false),
        Outcome::NoRelease => (t!("toast.update.no_release", name = name), false),
        Outcome::Failed(why) => (t!("toast.update.failed", name = name, why = why), true),
    }
}

/// The message for "Download again".
pub(super) fn fetched_text(target: &Target, outcome: &Outcome) -> (String, bool) {
    let name = target.name.get(&i18n::language()).to_string();
    let failed = |why: String| (t!("toast.get.failed", name = name, why = why), true);
    match outcome {
        Outcome::Updated(version) => (t!("toast.fetched", name = name, version = version), false),
        // `decide` never says so for `Again`.
        Outcome::UpToDate => (t!("toast.fetched", name = name, version = target.version), false),
        Outcome::NoRelease => failed(t!("get.no_release")),
        Outcome::Failed(why) => failed(why.clone()),
    }
}

/// The Toolbox was updated: it ends and the new version starts (the window too, if one is open).
pub(super) fn restart_updated(shared: &Shared) {
    lock(shared).ask_to_quit(Quit { all: false, relaunch: true, reason: "update" });
}

/// Is this the outcome of an update of the Toolbox itself? Then its message is kept (`Agent::report`): the window closes
/// right after it. A look that found nothing new is no update.
pub(super) fn own_update(target: &Target, outcome: &Outcome) -> bool {
    target.id == library::OWN_ID && matches!(outcome, Outcome::Updated(_) | Outcome::Failed(_))
}

/// "Update" on a page, on a thread of its own: it waits for GitHub.
pub(super) fn update_program(shared: &Shared, id: String) {
    let target = {
        let mut a = lock(shared);
        if busy(&mut a) {
            return;
        }
        let Some(target) = target_of(&a, &id) else { return };
        first_step(&mut a, &id);
        target
    };
    let shared = shared.clone();
    app::thread("update", move || {
        let outcome = update_one(&shared, &target, Mode::Update);
        let (text, error) = outcome_text(&target, &outcome);
        if own_update(&target, &outcome) {
            lock(&shared).report(About::Answer, text, error);
        } else {
            lock(&shared).toast(text, error);
        }
        if target.id == library::OWN_ID && matches!(outcome, Outcome::Updated(_)) {
            restart_updated(&shared);
        }
    });
}

/// "Download again", for a program whose exe is gone. Not for the Toolbox itself: without its files it would not run.
pub(super) fn fetch_program(shared: &Shared, id: String) {
    if id == library::OWN_ID {
        return;
    }
    let target = {
        let mut a = lock(shared);
        if busy(&mut a) {
            return;
        }
        let Some(target) = target_of(&a, &id) else { return };
        first_step(&mut a, &id);
        target
    };
    let shared = shared.clone();
    app::thread("update", move || {
        let (text, error) = fetched_text(&target, &update_one(&shared, &target, Mode::Again));
        lock(&shared).toast(text, error);
    });
}

/// "Update all": one program after the other, the Toolbox last (it restarts afterwards). One message at the end.
pub(super) fn update_all(shared: &Shared) {
    let targets: Vec<Target> = {
        let mut a = lock(shared);
        if busy(&mut a) {
            return;
        }
        let targets: Vec<Target> = a.programs.iter().map(Entry::target).chain(own_target(&a.base)).filter(|t| t.updatable() == Updatable::Yes).collect();
        if let Some(first) = targets.first() {
            first_step(&mut a, &first.id);
        }
        targets
    };
    if targets.is_empty() {
        return lock(shared).toast(t!("toast.update.nothing"), false);
    }
    let shared = shared.clone();
    app::thread("update", move || {
        let (mut updated, mut current, mut problems, mut failed, mut restart, mut own) = (0, 0, vec![], false, false, false);
        for target in &targets {
            let outcome = update_one(&shared, target, Mode::Update);
            own |= own_update(target, &outcome);
            // Without a release there is only nothing to load, as after a click on "Update".
            failed |= matches!(outcome, Outcome::Failed(_));
            match &outcome {
                Outcome::Updated(_) => {
                    updated += 1;
                    restart |= target.id == library::OWN_ID;
                }
                Outcome::UpToDate => current += 1,
                Outcome::NoRelease | Outcome::Failed(_) => problems.push(outcome_text(target, &outcome).0),
            }
        }
        let mut text = t!("toast.update.all", updated = updated, current = current);
        if !problems.is_empty() {
            text = format!("{text} {}", problems.join(" · "));
        }
        if own {
            lock(&shared).report(About::Answer, text, failed);
        } else {
            lock(&shared).toast(text, failed);
        }
        if restart {
            restart_updated(&shared);
        }
    });
}
