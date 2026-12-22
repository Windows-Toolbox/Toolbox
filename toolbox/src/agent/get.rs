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
    let (offer, base) = {
        let mut a = lock(shared);
        if !a.updating.is_empty() {
            return a.toast(t!("toast.update.busy"), false);
        }
        if let Some(name) = a.entry(&id).map(name_of) {
            return a.toast(t!("toast.get.listed", name = name), false);
        }
        match a.catalog.iter().find(|o| o.id == id) {
            Some(offer) => (offer.clone(), a.base.clone()),
            None => return,
        }
    };
    let shared = shared.clone();
    std::thread::spawn(move || {
        let step = |s: Option<Updating>| set_step(&shared, &offer.id, s);
        step(Some(Updating::Checking));
        let folder = catalog::folder(&base, &offer.id);
        let result = (|| -> Result<String, String> {
            let Some(release) = update::latest(&offer.repository, &offer.id)? else { return Err(t!("get.no_release")) };
            step(Some(Updating::Downloading(release.version.clone())));
            let zip = update::download(&release, &offer.update_key)?;
            step(Some(Updating::Installing(release.version.clone())));
            let installed = update::install(&zip, &folder, &offer.id, None)?;
            let mut a = lock(&shared);
            let a = &mut *a;
            let added = library::add(&mut a.settings.value, &a.programs, &a.base, &folder);
            a.save();
            a.reload();
            a.refresh();
            a.changed();
            // Its folder may stand on the list already: deleted by hand, and loaded again now.
            if added.added.is_empty() && added.known == 0 {
                return Err(added.broken.first().cloned().unwrap_or_else(|| t!("get.not_added")));
            }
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
