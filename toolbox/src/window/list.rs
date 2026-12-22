//! Which programs stand under which tab.

use super::*;

/// The tab of programs that name no category.
pub(super) const NO_CATEGORY: &str = "General";

pub(super) fn category(entry: &Entry) -> &str {
    let key = entry.manifest.category.key();
    if key.is_empty() { NO_CATEGORY } else { key }
}

/// The tabs: "General" always first, the other categories in the order their first program stands on the list.
pub(super) fn tabs(library: &Library) -> Vec<&str> {
    let mut tabs: Vec<&str> = vec![];
    for entry in &library.programs {
        if !tabs.contains(&category(entry)) {
            tabs.push(category(entry));
        }
    }
    tabs.sort_by_key(|key| *key != NO_CATEGORY);
    tabs
}

/// The tab's label: our own text for the categories we know, otherwise what the programs say.
pub(super) fn category_label(key: &str, library: &Library, language: &str) -> String {
    let id = format!("category.{key}");
    if i18n::has(&id) {
        return i18n::text(&id);
    }
    library.programs.iter().find(|e| category(e) == key).map(|e| e.manifest.category.get(language)).filter(|l| !l.is_empty()).unwrap_or(key).to_string()
}
