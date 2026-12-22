//! The groups programs stand in, in their order – the same in the side bar, on the Overview and in "Get programs".

use super::*;
use crate::library::Group;

/// One group with what stands in it, in the order it came in.
pub(super) struct Grouped<T> {
    pub group: Group,
    pub items: Vec<T>,
}

impl<T> Grouped<T> {
    /// Our own text for the three groups we know, else what the programs call it.
    pub fn heading(&self, language: &str) -> String {
        match self.group.key.as_str() {
            Group::TOOLS => t!("group.tools"),
            Group::GAMES => t!("group.games"),
            Group::EXTRAS => t!("group.extras"),
            key => Some(self.group.heading.get(language)).filter(|h| !h.is_empty()).unwrap_or(key).to_string(),
        }
    }
}

/// Tools, Games, Extras, then the others in the order their first item came in; a group without items is not there.
/// What belongs together is told by the group's key, never by what is shown: the same in every language.
pub(super) fn grouped<T>(items: impl IntoIterator<Item = (Group, T)>) -> Vec<Grouped<T>> {
    const FIRST: [&str; 3] = [Group::TOOLS, Group::GAMES, Group::EXTRAS];
    let mut groups: Vec<Grouped<T>> = vec![];
    for (group, item) in items {
        match groups.iter_mut().find(|g| g.group.key == group.key) {
            Some(known) => known.items.push(item),
            None => groups.push(Grouped { group, items: vec![item] }),
        }
    }
    groups.sort_by_key(|g| FIRST.iter().position(|key| *key == g.group.key).unwrap_or(FIRST.len()));
    groups
}

/// The programs on the list in their groups.
pub(super) fn programs(library: &Library) -> Vec<Grouped<&Entry>> {
    grouped(library.programs.iter().map(|e| (e.group(), e)))
}

#[cfg(test)]
mod tests {
    use super::super::tests::{entry, library};
    use super::*;
    use crate::library::Run;

    fn program(id: &str, category: &str) -> Entry {
        entry("C:\\Nowhere", &format!(r#"{{"id":"{id}","name":"X","category":{category},"exe":"X.exe"}}"#), Run::default())
    }

    fn keys(programs: Vec<Entry>) -> Vec<(String, Vec<String>)> {
        let library = library(programs);
        super::programs(&library).into_iter().map(|g| (g.group.key, g.items.iter().map(|e| e.id().to_string()).collect())).collect()
    }

    fn expected(groups: &[(&str, &[&str])]) -> Vec<(String, Vec<String>)> {
        groups.iter().map(|(key, ids)| (key.to_string(), ids.iter().map(|id| id.to_string()).collect())).collect()
    }

    #[test]
    fn general_and_no_category_are_tools_and_others_stand_alone() {
        let programs = vec![
            program("song", r#"{"de":"Musik","en":"Music"}"#),
            program("extra", r#""Extras""#),
            program("game", r#"{"de":"Spiele","en":"Games"}"#),
            program("general", r#"{"de":"Allgemein","en":"General"}"#),
            program("none", r#""""#),
            program("tool", r#""Tools""#),
            program("film", r#""Film""#),
            program("tune", r#""Music""#),
        ];
        assert_eq!(keys(programs), expected(&[("Tools", &["general", "none", "tool"]), ("Games", &["game"]), ("Extras", &["extra"]), ("Music", &["song", "tune"]), ("Film", &["film"])]));
        assert!(keys(vec![]).is_empty());
    }

    /// A category in two languages, or in English only, is the same group; its heading follows the language.
    #[test]
    fn the_language_changes_the_heading_not_the_grouping() {
        i18n::load(include_str!("../../assets/i18n.json"));
        let library = library(vec![program("a", r#"{"de":"Musik","en":"Music"}"#), program("b", r#""Music""#), program("c", r#"{"de":"Allgemein","en":"General"}"#), program("d", r#""General""#)]);
        let groups = super::programs(&library);
        let headings = |language: &str| groups.iter().map(|g| (g.heading(language), g.items.len())).collect::<Vec<_>>();
        assert_eq!(headings("de"), [("Tools".to_string(), 2), ("Musik".to_string(), 2)]);
        assert_eq!(headings("en"), [("Tools".to_string(), 2), ("Music".to_string(), 2)]);
    }
}
