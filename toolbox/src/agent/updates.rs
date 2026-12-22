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

/// One update, start to end (DESIGN.md 9): ask GitHub, and only if there is a newer release load it, check its
/// signature against the installed version's key, make way, swap the files, start again what ran. The page shows
/// each step.
pub(super) fn update_one(shared: &Shared, target: &Target) -> Outcome {
    let step = |s: Option<Updating>| set_step(shared, &target.id, s);
    step(Some(Updating::Checking));
    let result = (|| -> Result<Outcome, String> {
        let (Some(repository), Some(key)) = (&target.repository, &target.key) else { return Err(t!("update.not_possible")) };
        let Some(release) = update::latest(repository, &target.id)? else { return Ok(Outcome::NoRelease) };
        if update::compare_versions(&release.version, &target.version) != std::cmp::Ordering::Greater {
            return Ok(Outcome::UpToDate);
        }
        step(Some(Updating::Downloading(release.version.clone())));
        let zip = update::download(&release, key)?;
        step(Some(Updating::Installing(release.version.clone())));
        let own = target.id == library::OWN_ID;
        let ran = !own && make_way(shared, &target.id);
        let installed = update::install(&zip, &target.home, &target.id, Some(&target.version));
        if !own {
            // The new manifest (its version) – or, after a failure, the old files, which are back in place.
            let mut a = lock(shared);
            a.reload();
            a.refresh();
            a.changed();
        }
        if ran {
            start(shared, &target.id);
        }
        Ok(Outcome::Updated(installed?.version))
    })();
    step(None);
    result.unwrap_or_else(Outcome::Failed)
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
        if !a.updating.is_empty() {
            return a.toast(t!("toast.update.busy"), false);
        }
        match target_of(&a, &id) {
            Some(t) => t,
            None => return,
        }
    };
    let shared = shared.clone();
    app::thread("update", move || {
        let outcome = update_one(&shared, &target);
        let (text, error) = outcome_text(&target, &outcome);
        if own_update(&target, &outcome) {
            lock(&shared).report(text, error);
        } else {
            lock(&shared).toast(text, error);
        }
        if target.id == library::OWN_ID && matches!(outcome, Outcome::Updated(_)) {
            restart_updated(&shared);
        }
    });
}

/// "Update all": one program after the other, the Toolbox last (it restarts afterwards). One message at the end.
pub(super) fn update_all(shared: &Shared) {
    let targets: Vec<Target> = {
        let mut a = lock(shared);
        if !a.updating.is_empty() {
            return a.toast(t!("toast.update.busy"), false);
        }
        a.programs.iter().map(Entry::target).chain(own_target(&a.base)).filter(|t| t.updatable() == Updatable::Yes).collect()
    };
    if targets.is_empty() {
        return lock(shared).toast(t!("toast.update.nothing"), false);
    }
    let shared = shared.clone();
    app::thread("update", move || {
        let (mut updated, mut current, mut problems, mut restart, mut own) = (0, 0, vec![], false, false);
        for target in &targets {
            let outcome = update_one(&shared, target);
            own |= own_update(target, &outcome);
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
            lock(&shared).report(text, !problems.is_empty());
        } else {
            lock(&shared).toast(text, !problems.is_empty());
        }
        if restart {
            restart_updated(&shared);
        }
    });
}
