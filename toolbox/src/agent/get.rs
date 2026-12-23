//! "Get programs": the signed list, and installing from it.

use super::*;

/// "Get programs": loads the signed list (on a thread: it waits for GitHub) and sends it to the window.
pub(super) fn load_catalog(shared: &Shared) {
    let shared = shared.clone();
    std::thread::spawn(move || {
        let offers = catalog::load();
        if let Err(e) = &offers {
            app::log(&format!("the list of programs could not be loaded: {e}"));
        }
        let mut a = lock(&shared);
        if let Ok(list) = &offers {
            a.catalog = list.clone();
        }
        a.tell(&Tell::Catalog { offers });
    });
}

/// "Get": the program's latest release, checked against the key the signed list names for it, unpacked into
/// `programs\<id>\` next to the Toolbox and put on the list – then its page is shown.
pub(super) fn get_program(shared: &Shared, id: String) {
    let Some((offer, base)) = begin_get(&mut lock(shared), &id) else { return };
    let shared = shared.clone();
    std::thread::spawn(move || {
        let step = |s: Option<Updating>| set_step(&shared, &offer.id, s);
        let folder = catalog::folder(&base, &offer.id);
        let result = (|| -> Result<String, String> {
            let Some(release) = update::latest(&offer.repository, &offer.id)? else { return Err(t!("get.no_release")) };
            step(Some(Updating::Downloading(release.version.clone())));
            let zip = update::download(&release, &offer.update_key)?;
            step(Some(Updating::Installing(release.version.clone())));
            let installed = update::install(&zip, &folder, &offer.id, None)?;
            put_on_list(&shared, &folder)?;
            Ok(installed.version)
        })();
        step(None);
        let name = offer.name.get(&i18n::language()).to_string();
        let mut a = lock(&shared);
        match result {
            Ok(version) => {
                a.toast(t!("toast.get.done", name = name, version = version), false);
                a.tell(&Tell::Show { id: Some(offer.id.clone()) });
            }
            Err(why) => a.toast(t!("toast.get.failed", name = name, why = why), true),
        }
    });
}

/// May this program be got now? If so its first step is set at once, under the same lock: a second click finds it. If not,
/// the answer is given here.
pub(super) fn begin_get(a: &mut Agent, id: &str) -> Option<(Offer, PathBuf)> {
    if busy(a) {
        return None;
    }
    if let Some(name) = a.entry(id).map(name_of) {
        a.toast(t!("toast.get.listed", name = name), false);
        return None;
    }
    // One that is not released yet has no button: nothing to say.
    let offer = a.catalog.iter().find(|o| o.id == id && !o.soon)?.clone();
    first_step(a, id);
    Some((offer, a.base.clone()))
}

/// The program that was just unpacked into `folder` goes on the list. It may run already, from another folder: then it is
/// followed like any other.
pub(super) fn put_on_list(shared: &Shared, folder: &Path) -> Result<(), String> {
    {
        let mut a = lock(shared);
        let a = &mut *a;
        let added = library::add(&mut a.settings.value, &a.programs, &a.base, folder);
        a.save();
        a.reload();
        a.refresh();
        a.changed();
        // Its folder may stand on the list already: deleted by hand, and loaded again now.
        if added.added.is_empty() && added.known == 0 {
            return Err(added.broken.first().cloned().unwrap_or_else(|| t!("get.not_added")));
        }
    }
    follow_running(shared);
    Ok(())
}
