//! Remove after T10. What the Toolbox knows about a few programs whose manifests do not say it yet: that one has a window
//! of its own, and under which group it stands. T10 gives the programs themselves the fields (`window`, the category).
//! Where a program keeps logins, for the export. And what a program needs, until `programs.json` is signed anew with its `needs`.
//! Whatever a manifest or the list says counts first; this table only fills in.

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
    /// What it needs, while the list of "Get programs" does not say: ids of texts, one badge each.
    needs: &'static [&'static str],
    /// Where its logins lie in its `data\`: the export leaves them behind unless the user wants them.
    logins: Logins,
    /// When its status is red for a while, the user must know at once.
    alarm: bool,
    /// The entry of its tray menu that people want most: it stands in the Toolbox's menu itself.
    main: Option<&'static str>,
}

/// Files in a program's `data\`, and keys at the top level of its `settings.json`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Logins {
    pub files: &'static [&'static str],
    pub keys: &'static [&'static str],
}

impl Logins {
    const NONE: Logins = Logins { files: &[], keys: &[] };
}

const TABLE: [Known; 5] = [
    // 1.0.0 to 1.0.3 open their window on `show`.
    Known { id: "hardware_monitor", window: true, instead_of_general: None, offer: None, needs: &["need.admin"], logins: Logins::NONE, alarm: true, main: None },
    // The window is the game; `show` brings it to the front.
    Known { id: "cube_game", window: true, instead_of_general: None, offer: Some(Group::GAMES), needs: &[], logins: Logins::NONE, alarm: false, main: None },
    Known { id: "discord_plus", window: false, instead_of_general: Some(Group::EXTRAS), offer: Some(Group::EXTRAS), needs: &["need.discord", "need.setup"], logins: Logins { files: &["login.json"], keys: &["client_secret"] }, alarm: false, main: Some("toggle") },
    Known { id: "multiclaude", window: false, instead_of_general: Some(Group::EXTRAS), offer: Some(Group::EXTRAS), needs: &["need.claude"], logins: Logins::NONE, alarm: false, main: Some("next") },
    // Only what it needs.
    Known { id: "steam_shortcuts", window: false, instead_of_general: None, offer: None, needs: &["need.steam"], logins: Logins::NONE, alarm: false, main: None },
];

/// Red in this program's status is an alarm: too hot, or the bridge to the sensors has failed.
pub fn alarms(id: &str) -> bool {
    known(id).is_some_and(|k| k.alarm)
}

/// The action of its tray menu that is one click away.
pub fn main_action(id: &str) -> Option<&'static str> {
    known(id).and_then(|k| k.main)
}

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
pub fn offer_group(id: &str, programs: &[Entry]) -> Group {
    match programs.iter().find(|e| e.id() == id) {
        Some(listed) => listed.group(),
        None => Group::of(&known(id).and_then(|k| k.offer).unwrap_or_default().into()),
    }
}

/// What this program needs, as ids of texts – for an offer of a list that does not say it (`Offer::badges`).
pub fn needs(id: &str) -> &'static [&'static str] {
    known(id).map_or(&[], |k| k.needs)
}

/// `None`: it keeps none, as far as the Toolbox knows.
pub fn logins(id: &str) -> Option<Logins> {
    known(id).map(|k| k.logins).filter(|l| *l != Logins::NONE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kit::manifest::Manifest;

    fn entry(json: &str) -> Entry {
        let manifest = Manifest::parse(json).unwrap();
        Entry { stored: String::new(), folder: Default::default(), home: Default::default(), kind: manifest.kind(), manifest, run: Default::default(), autostart: None, files: Default::default() }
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
    fn what_each_program_needs() {
        for (id, expected) in [
            ("hardware_monitor", &["need.admin"][..]),
            ("steam_shortcuts", &["need.steam"]),
            ("discord_plus", &["need.discord", "need.setup"]),
            ("multiclaude", &["need.claude"]),
            ("cube_game", &[]),
            ("screen_zones", &[]),
            ("something_new", &[]),
        ] {
            assert_eq!(needs(id), expected, "{id}");
        }
        // `check_ids` does not see the ids of the table.
        let texts: serde_json::Value = serde_json::from_str(include_str!("../assets/i18n.json")).unwrap();
        for id in TABLE.iter().flat_map(|k| k.needs) {
            assert!(["de", "en"].iter().all(|l| texts[id][l].as_str().is_some_and(|t| !t.is_empty())), "{id}");
        }
        // Steam Shortcuts is in the table for that alone.
        let steam = general("steam_shortcuts");
        assert_eq!((steam.own_window(), steam.group().key, offer_group("steam_shortcuts", &[]).key), (false, "Tools".into(), "Tools".into()));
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
