//! Export and import of all settings.

use super::*;

/// "Copy diagnosis": reads the logs, so on a thread of its own and without the lock.
pub(super) fn diagnose(shared: &Shared) {
    let shared = shared.clone();
    app::thread("diagnosis", move || {
        let library = lock(&shared).library();
        let text = diagnosis::text(&library, &system::windows_version(), &diagnosis::Redact::here());
        lock(&shared).tell(&Tell::Diagnosis { text });
    });
}

/// "Export all settings" (DESIGN.md 8): the Toolbox's `settings.json` and every program's `data\` (no logs), in one
/// zip. The files are read and written with the lock free: the zip may go to a drive that takes its time.
pub(super) fn export(shared: &Shared, file: PathBuf, logins: bool) {
    let (settings, programs) = {
        let mut a = lock(shared);
        a.save();
        (a.settings.path.clone(), a.programs.clone())
    };
    let result = backup::export(&settings, &programs, crate::META.version, logins).and_then(|(bytes, count, left)| backup::write_file(&file, &bytes).map(|()| (count, left)));
    match result {
        Ok((count, left)) => {
            let said = t!("toast.exported", count = count, file = file.display());
            lock(shared).toast(if left { format!("{said} {}", t!("toast.exported.without")) } else { said }, false);
        }
        Err(why) => lock(shared).toast(t!("toast.export_failed", why = why), true),
    }
}

/// The Toolbox's settings after an import: look, language and switches from the file, the list as it is here plus
/// the programs of the file's list whose folders are found here.
pub(super) fn imported_settings(a: &Agent, from: &serde_json::Value) -> library::Settings {
    let theirs: library::Settings = serde_json::from_value(from.clone()).unwrap_or_default();
    let mut new = library::Settings { programs: a.settings.value.programs.clone(), ..theirs.clone() };
    let (mut listed, _) = library::load(&new, &a.base, &a.programs);
    for stored in &theirs.programs {
        let folder = library::resolve(&a.base, stored);
        if folder.is_dir() {
            library::add(&mut new, &listed, &a.base, &folder);
            listed = library::load(&new, &a.base, &a.programs).0;
        }
    }
    new.checked()
}

/// What importing `file` would do – the programs it brings settings for must be on the list (after the import).
pub(super) fn import_plan(a: &Agent, file: &std::path::Path) -> Result<(Plan, backup::Contents, Option<library::Settings>), String> {
    let bytes = std::fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let contents = backup::read(&bytes)?;
    let settings = contents.toolbox.as_ref().map(|t| imported_settings(a, t));
    let listed = match &settings {
        Some(s) => library::load(s, &a.base, &a.programs).0,
        None => a.programs.clone(),
    };
    let mut plan = Plan { file: file.to_path_buf(), toolbox: settings.is_some(), programs: vec![], skipped: vec![], without_logins: contents.without_logins };
    for (id, (name, _)) in &contents.programs {
        match listed.iter().find(|e| e.id() == id) {
            Some(e) => plan.programs.push(e.manifest.name.clone()),
            None => plan.skipped.push(name.clone()),
        }
    }
    Ok((plan, contents, settings))
}

/// "Import settings": first the plan, shown in the settings; nothing is changed yet.
pub(super) fn check_import(shared: &Shared, file: PathBuf) {
    let a = lock(shared);
    let plan = import_plan(&a, &file).map(|(plan, ..)| plan);
    a.tell(&Tell::Plan(plan));
}

/// … then the import itself: the Toolbox's settings, then each program's file. A kit program ends first (it keeps
/// its settings in memory and would write the old ones back) and starts again if it ran.
pub(super) fn import(shared: &Shared, file: PathBuf) {
    let shared = shared.clone();
    std::thread::spawn(move || {
        let planned = import_plan(&lock(&shared), &file);
        let (_, contents, settings) = match planned {
            Ok(p) => p,
            Err(why) => return lock(&shared).toast(t!("toast.import_failed", why = why), true),
        };
        if let Some(settings) = settings {
            let mut a = lock(&shared);
            a.settings.value = settings;
            a.save();
            a.reload();
            a.refresh();
            i18n::set_language(&a.settings.value.language);
            let hello = Command::Hello(a.hello());
            for link in a.links.values() {
                let _ = link.conn.send(&hello);
            }
        }
        follow_running(&shared);
        let (mut count, mut failed) = (0, vec![]);
        for (id, (_, files)) in &contents.programs {
            let Some(entry) = lock(&shared).entry(id).cloned() else { continue };
            let ran = make_way(&shared, id);
            match backup::put_back(&entry, files) {
                Ok(()) => count += 1,
                Err(why) => failed.push(why),
            }
            if ran {
                start(&shared, id);
            }
        }
        let mut a = lock(&shared);
        a.reload();
        a.refresh();
        match failed.first() {
            Some(why) => a.toast(t!("toast.import_failed", why = why), true),
            None => a.toast(t!("toast.imported", count = count), false),
        }
        // The new library first: the window takes language, theme and zoom from it once it hears "imported".
        a.last_sent.clear();
        a.changed();
        a.tell(&Tell::Imported);
        drop(a);
        // The switch may be on now, or off.
        keep_checking(&shared);
        window_is_back(&lock(&shared));
    });
}
