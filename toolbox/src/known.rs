//! What the Toolbox knows about a few programs beyond their manifests: which red status is an alarm, which entry of a tray
//! menu people want most, where a program keeps logins (for the export). And, until `programs.json` is signed anew with its
//! `needs`: what an offer of "Get programs" needs. The group it stands in is only here, the list has none.
//! Whatever a manifest or the list says counts first; this table only fills in.

use crate::library::{Entry, Group};

struct Known {
    id: &'static str,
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

const TABLE: [Known; 6] = [
    Known { id: "hardware_monitor", offer: None, needs: &["need.admin"], logins: Logins::NONE, alarm: true, main: None },
    Known { id: "cube_game", offer: Some(Group::GAMES), needs: &[], logins: Logins::NONE, alarm: false, main: None },
    Known { id: "last_bastion", offer: Some(Group::GAMES), needs: &[], logins: Logins::NONE, alarm: false, main: None },
    Known { id: "discord_plus", offer: Some(Group::EXTRAS), needs: &["need.discord", "need.setup"], logins: Logins { files: &["login.json"], keys: &["client_secret"] }, alarm: false, main: Some("toggle") },
    Known { id: "multiclaude", offer: Some(Group::EXTRAS), needs: &["need.claude"], logins: Logins::NONE, alarm: false, main: Some("next") },
    Known { id: "steam_shortcuts", offer: None, needs: &["need.steam"], logins: Logins::NONE, alarm: false, main: None },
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
    }

    #[test]
    fn offers_are_grouped_by_id() {
        let group = |id: &str, listed: &[Entry]| offer_group(id, listed).key;
        for (id, expected) in [("discord_plus", "Extras"), ("multiclaude", "Extras"), ("cube_game", "Games"), ("last_bastion", "Games"), ("hardware_monitor", "Tools"), ("screen_zones", "Tools"), ("something_new", "Tools")] {
            assert_eq!(group(id, &[]), expected, "{id}");
        }
        // On the list: the same group as the program, whatever that says.
        let listed = [entry(r#"{"id":"discord_plus","name":"D","category":"Tools","exe":"D.exe","protocol":1}"#), entry(r#"{"id":"something_new","name":"N","category":"Music","exe":"N.exe"}"#)];
        assert_eq!((group("discord_plus", &listed), group("something_new", &listed), group("multiclaude", &listed)), ("Tools".into(), "Music".into(), "Extras".into()));
    }
}
