//! Remove after T10. What the Toolbox knows about a few programs whose manifests do not say it yet: that one has a window
//! of its own, and under which group it stands. T10 gives the programs themselves the fields (`window`, the category).
//! Whatever a manifest says counts first; this table only fills in.

use crate::library::{Entry, Group};

/// The category of a manifest that says nothing more exact.
const GENERAL: &str = "General";

struct Known {
    id: &'static str,
    /// Its `show` opens or brings forward a window of its own.
    window: bool,
    /// Its group while its manifest says General.
    instead_of_general: Option<&'static str>,
    /// Its group on the list of "Get programs": an offer has no manifest and no category.
    offer: Option<&'static str>,
}

const TABLE: [Known; 4] = [
    // 1.0.0 to 1.0.3 open their window on `show`.
    Known { id: "hardware_monitor", window: true, instead_of_general: None, offer: None },
    // The window is the game; `show` brings it to the front.
    Known { id: "cube_game", window: true, instead_of_general: None, offer: Some(Group::GAMES) },
    Known { id: "discord_plus", window: false, instead_of_general: Some(Group::EXTRAS), offer: Some(Group::EXTRAS) },
    Known { id: "multiclaude", window: false, instead_of_general: Some(Group::EXTRAS), offer: Some(Group::EXTRAS) },
];

fn known(id: &str) -> Option<&'static Known> {
    TABLE.iter().find(|k| k.id == id)
}

/// Its manifest does not say it, but it has a window of its own.
pub fn has_window(id: &str) -> bool {
    known(id).is_some_and(|k| k.window)
}

/// The category that counts for this program: its manifest's (`category.key()`), or the table's while that says General.
pub fn category<'a>(id: &str, category: &'a str) -> &'a str {
    known(id).and_then(|k| k.instead_of_general).filter(|_| category == GENERAL).unwrap_or(category)
}

/// The group an offer of "Get programs" stands in: the one of the program if it is on the list, else the table's, else
/// Tools.
#[allow(dead_code)] // The page "Get programs" of the new window groups by it.
pub fn offer_group(id: &str, programs: &[Entry]) -> Group {
    match programs.iter().find(|e| e.id() == id) {
        Some(listed) => listed.group(),
        None => Group::of(&known(id).and_then(|k| k.offer).unwrap_or_default().into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kit::manifest::Manifest;

    fn entry(json: &str) -> Entry {
        let manifest = Manifest::parse(json).unwrap();
        Entry { stored: String::new(), folder: Default::default(), home: Default::default(), kind: manifest.kind(), manifest, options: Default::default(), run: Default::default(), autostart: None, files: Default::default() }
    }

    fn general(id: &str) -> Entry {
        entry(&format!(r#"{{"id":"{id}","name":"X","category":{{"de":"Allgemein","en":"General"}},"exe":"X.exe","protocol":1,"background":true}}"#))
    }

    // What the released programs say about themselves (2026-12-22), without the texts.
    const HARDWARE_MONITOR: &str = r#"{"id":"hardware_monitor","name":"Hardware Monitor","version":"1.0.3","category":{"de":"Allgemein","en":"General"},"exe":"HardwareMonitor.exe","protocol":1,"background":true}"#;
    const CUBE_GAME: &str = r#"{"id":"cube_game","name":"Cube Game","version":"1.0.0","category":{"de":"Spiele","en":"Games"},"exe":"CubeGame.exe","protocol":1,"background":false,"button":{"de":"Spielen","en":"Play"}}"#;
    const DISCORD_PLUS: &str = r#"{"id":"discord_plus","name":"Discord Plus","version":"1.0.0","category":{"de":"Allgemein","en":"General"},"exe":"DiscordPlus.exe","protocol":1,"background":true}"#;
    const MULTICLAUDE: &str = r#"{"id":"multiclaude","name":{"de":"Multiclaude","en":"Multiclaude"},"version":"1.0.0","category":{"de":"Allgemein","en":"General"},"exe":"Multiclaude.exe","protocol":1,"background":true}"#;

    #[test]
    fn the_programs_as_they_are_released() {
        let facts = |json| {
            let e = entry(json);
            (e.manifest.window, e.own_window(), e.group().key)
        };
        assert_eq!(facts(HARDWARE_MONITOR), (false, true, "Tools".into()));
        assert_eq!(facts(CUBE_GAME), (false, true, "Games".into()));
        assert_eq!(facts(DISCORD_PLUS), (false, false, "Extras".into()));
        assert_eq!(facts(MULTICLAUDE), (false, false, "Extras".into()));
    }

    #[test]
    fn what_the_manifest_says_counts_first() {
        for id in ["discord_plus", "multiclaude"] {
            assert_eq!(general(id).group().key, "Extras");
            for (category, group) in [("Tools", "Tools"), ("Games", "Games"), ("Music", "Music"), ("Extras", "Extras")] {
                let e = entry(&format!(r#"{{"id":"{id}","name":"X","category":"{category}","exe":"X.exe","protocol":1}}"#));
                assert_eq!(e.group().key, group, "{id} says {category}");
            }
        }
        // Nobody else is moved, and only programs of the table have a window their manifest does not name.
        assert_eq!(general("screen_zones").group().key, "Tools");
        assert!(!general("screen_zones").own_window());
    }

    #[test]
    fn offers_are_grouped_by_id() {
        let group = |id: &str, listed: &[Entry]| offer_group(id, listed).key;
        for (id, expected) in [("discord_plus", "Extras"), ("multiclaude", "Extras"), ("cube_game", "Games"), ("hardware_monitor", "Tools"), ("screen_zones", "Tools"), ("something_new", "Tools")] {
            assert_eq!(group(id, &[]), expected, "{id}");
        }
        // On the list: the same group as the program, whatever that says.
        let listed = [entry(r#"{"id":"discord_plus","name":"D","category":"Tools","exe":"D.exe","protocol":1}"#), entry(r#"{"id":"something_new","name":"N","category":"Music","exe":"N.exe"}"#)];
        assert_eq!((group("discord_plus", &listed), group("something_new", &listed), group("multiclaude", &listed)), ("Tools".into(), "Music".into(), "Extras".into()));
    }
}
