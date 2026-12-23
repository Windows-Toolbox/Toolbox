//! The Toolbox's own files – `programs.json`, its settings – as v1.0.0 and v1.0.1 wrote and read them (DESIGN.md 15),
//! and `recent.json`, which came after them.
//! What programs and Toolbox say to each other is held fast in `kit/tests/formats.rs`.
//!
//! **Never regenerate or edit the files in `toolbox/tests/golden`.** They were recorded once, from the code of v1.0.1 –
//! `recent.json` from the first code that had it (2026-12-22).
//! A failing test here does not mean that a file is out of date: it means that the format broke, and that Toolboxes
//! already installed no longer read the list, or lose settings. Repair the code. There is no switch that writes the
//! files, on purpose.
//!
//! Each file holds one line of JSON. Its line ending does not count: git may change it.

use std::path::{Path, PathBuf};

use ed25519_dalek::{Signer, SigningKey};
use kit::manifest::Text;
use kit::update;
use serde::Serialize;

use crate::catalog::{self, Offer};
use crate::library::Settings;
use crate::recent;

/// Copied word for word from the tag v1.0.0: the types, their serde attributes and what those need. Frozen – this is
/// what is installed out there. Never change it, not even to tidy up.
mod v1_0_0 {
    use std::collections::BTreeMap;

    use kit::i18n;
    use serde::{Deserialize, Serialize};

    // kit/src/manifest.rs

    /// A text of the manifest: one string, or one per language (`{"de": "…", "en": "…"}`).
    #[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
    #[serde(untagged)]
    pub enum Text {
        One(String),
        PerLanguage(BTreeMap<String, String>),
    }

    impl Default for Text {
        fn default() -> Self {
            Text::One(String::new())
        }
    }

    // toolbox/src/catalog.rs

    /// One program on the list.
    #[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
    pub struct Offer {
        pub id: String,
        pub name: Text,
        #[serde(default)]
        pub description: Text,
        /// `owner/name` on GitHub – where its releases are.
        pub repository: String,
        /// The key its releases are signed with (base64, 32 bytes).
        pub update_key: String,
    }

    #[derive(Deserialize)]
    struct List {
        programs: Vec<Offer>,
    }

    // toolbox/src/library.rs

    /// `data\settings.json` of the Toolbox.
    #[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
    #[serde(default)]
    pub struct Settings {
        /// Applies to the Toolbox and – through `hello` – to every kit program.
        pub language: String,
        /// `dark`, `light` or `system`.
        pub theme: String,
        /// 1.0 = 100 %; changed with Ctrl + mouse wheel.
        pub zoom: f32,
        /// The folders added with "Add program…", relative to the Toolbox's folder where possible.
        pub programs: Vec<String>,
        /// The programs that are started again after a crash (section 8) – by id; none by default.
        pub restart_after_crash: Vec<String>,
    }

    impl Default for Settings {
        fn default() -> Self {
            Self { language: i18n::system_language().to_string(), theme: "dark".into(), zoom: 1.0, programs: vec![], restart_after_crash: vec![] }
        }
    }

    /// Not from the tag: what `catalog::parse` did with the list, without its checks.
    pub fn read_programs(json: &str) -> serde_json::Result<Vec<Offer>> {
        serde_json::from_str::<List>(json).map(|list| list.programs)
    }
}

/// Copied word for word from the tag v1.0.1: the types, their serde attributes and what those need. Frozen – this is
/// what is installed out there. Never change it, not even to tidy up.
mod v1_0_1 {
    use std::collections::BTreeMap;

    use kit::i18n;
    use serde::{Deserialize, Serialize};

    // kit/src/manifest.rs

    /// A text of the manifest: one string, or one per language (`{"de": "…", "en": "…"}`).
    #[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
    #[serde(untagged)]
    pub enum Text {
        One(String),
        PerLanguage(BTreeMap<String, String>),
    }

    impl Default for Text {
        fn default() -> Self {
            Text::One(String::new())
        }
    }

    // toolbox/src/catalog.rs

    /// One program on the list.
    #[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
    pub struct Offer {
        pub id: String,
        pub name: Text,
        #[serde(default)]
        pub description: Text,
        /// `owner/name` on GitHub – where its releases are.
        pub repository: String,
        /// The key its releases are signed with (base64, 32 bytes).
        pub update_key: String,
    }

    #[derive(Deserialize)]
    struct List {
        programs: Vec<Offer>,
    }

    // toolbox/src/library.rs

    /// `data\settings.json` of the Toolbox.
    #[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
    #[serde(default)]
    pub struct Settings {
        /// Applies to the Toolbox and – through `hello` – to every kit program.
        pub language: String,
        /// `dark`, `light` or `system`.
        pub theme: String,
        /// 1.0 = 100 %; changed with Ctrl + mouse wheel.
        pub zoom: f32,
        /// The folders added with "Add program…", relative to the Toolbox's folder where possible.
        pub programs: Vec<String>,
        /// The programs that are started again after a crash (section 8) – by id; none by default.
        pub restart_after_crash: Vec<String>,
    }

    impl Default for Settings {
        fn default() -> Self {
            Self { language: i18n::system_language().to_string(), theme: "dark".into(), zoom: 1.0, programs: vec![], restart_after_crash: vec![] }
        }
    }

    /// Not from the tag: what `catalog::parse` did with the list, without its checks.
    pub fn read_programs(json: &str) -> serde_json::Result<Vec<Offer>> {
        serde_json::from_str::<List>(json).map(|list| list.programs)
    }
}

/// The list as the file holds it; the Toolbox itself only ever reads it.
#[derive(Serialize)]
struct Programs<'a, T> {
    programs: &'a [T],
}

fn line_of<T: Serialize>(programs: &[T]) -> String {
    serde_json::to_string(&Programs { programs }).unwrap()
}

fn golden_file(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("golden").join(name)
}

fn golden(name: &str) -> String {
    std::fs::read_to_string(golden_file(name)).unwrap().trim_end_matches(['\r', '\n']).to_string()
}

fn offers() -> Vec<Offer> {
    let two = |de: &str, en: &str| Text::PerLanguage([("de".to_string(), de.to_string()), ("en".to_string(), en.to_string())].into());
    vec![
        Offer {
            id: "screen_zones".into(),
            name: "Screen Zones".into(),
            description: two("Setzt Spiele rahmenlos in einen festen Bereich des Bildschirms.", "Puts games borderless into a fixed area of the screen."),
            repository: "Windows-Toolbox/Screen-Zones".into(),
            update_key: "03P/g6dXQTOEWT4LCAhPitblYen9X+e3RW/UTLgHheM=".into(),
            needs: None,
            soon: false,
        },
        Offer { id: "plain".into(), name: two("Schlicht", "Plain"), description: Text::default(), repository: "owner/name".into(), update_key: "abc".into(), needs: None, soon: false },
    ]
}

fn settings() -> Settings {
    Settings {
        language: "de".into(),
        theme: "light".into(),
        zoom: 1.25,
        programs: vec!["..\\..\\Hardware Monitor".into(), "D:\\Spiele\\Last Bastion".into()],
        restart_after_crash: vec!["hardware_monitor".into()],
        // What came later is off.
        ..Default::default()
    }
}

fn said() -> recent::File {
    let message = |time, at: &str, text: &str, error| recent::Message { time, at: at.into(), text: text.into(), error };
    recent::File {
        messages: vec![
            message(1798054260, "2026-12-22 19:31", "Screen Zones ist abgestürzt und wurde neu gestartet (1 von 3).", false),
            message(1797966000, "2026-12-21 18:20", "“Discord Plus” did not stop.\nC:\\Tools", true),
        ],
        crashes: [("screen_zones".to_string(), recent::Crash { time: 1798054258, at: "2026-12-22 19:30".into() })].into(),
    }
}

/// Today's reader checks a signature first, so the test signs with a key of its own.
fn today_reads(json: &str) -> Vec<Offer> {
    let secret = SigningKey::from_bytes(&[3u8; 32]);
    let key = update::base64_encode(&secret.verifying_key().to_bytes());
    catalog::parse(json.as_bytes(), &update::base64_encode(&secret.sign(json.as_bytes()).to_bytes()), &key).unwrap()
}

#[test]
fn the_golden_list_of_programs() {
    let line = golden("programs.json");
    assert_eq!(line_of(&offers()), line, "the format broke – repair the code, never the golden file");
    assert_eq!(today_reads(&line), offers());
    assert_eq!(line_of(&v1_0_0::read_programs(&line).unwrap()), line, "v1.0.0");
    assert_eq!(line_of(&v1_0_1::read_programs(&line).unwrap()), line, "v1.0.1");
}

/// The list without what the old versions pass over.
fn as_before(offers: Vec<Offer>) -> Vec<Offer> {
    offers.into_iter().map(|offer| Offer { needs: None, soon: false, ..offer }).collect()
}

/// `needs` and `soon` came after v1.0.1 (2026-12-22 and 23): today's code reads it from a signed list, the old versions pass over it and lose
/// no program – neither the ones that have it nor the ones that do not.
#[test]
fn the_old_versions_read_a_list_with_what_is_new() {
    let mut with = offers();
    with[0].needs = Some(vec!["Steam".into(), Text::PerLanguage([("de".to_string(), "braucht Discord".to_string()), ("en".to_string(), "needs Discord".to_string())].into())]);
    with.push(Offer { id: "nothing".into(), needs: Some(vec![]), soon: true, ..with[1].clone() });
    let line = line_of(&with);
    assert!(line.contains(r#""needs":["Steam",{"de":"braucht Discord","en":"needs Discord"}]"#) && line.contains(r#""needs":[],"soon":true"#), "{line}");
    assert_eq!(today_reads(&line), with);
    let without = as_before(with);
    assert_eq!(line_of(&v1_0_0::read_programs(&line).unwrap()), line_of(&without), "v1.0.0");
    assert_eq!(line_of(&v1_0_1::read_programs(&line).unwrap()), line_of(&without), "v1.0.1");
}

/// The list in this repo is loaded by every Toolbox out there: one entry an old one cannot read, and its whole list
/// is gone.
#[test]
fn the_old_versions_read_the_list_in_this_repo() {
    let json = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join("programs.json")).unwrap();
    let today = line_of(&as_before(today_reads(&json)));
    assert_eq!(line_of(&v1_0_0::read_programs(&json).unwrap()), today, "v1.0.0");
    assert_eq!(line_of(&v1_0_1::read_programs(&json).unwrap()), today, "v1.0.1");
}

#[test]
fn the_golden_settings() {
    let line = golden("settings.json");
    let today = serde_json::to_string(&settings()).unwrap();
    // What came later stands behind what 1.0.1 wrote.
    assert!(today.starts_with(&line[..line.len() - 1]), "the format broke – repair the code, never the golden file: {today}");
    assert_eq!(serde_json::to_string(&serde_json::from_str::<v1_0_0::Settings>(&today).unwrap()).unwrap(), line, "v1.0.0 reads today's");
    assert_eq!(serde_json::to_string(&serde_json::from_str::<v1_0_1::Settings>(&today).unwrap()).unwrap(), line, "v1.0.1 reads today's");
    assert_eq!(serde_json::from_str::<Settings>(&line).unwrap(), settings());
    // The way the agent loads them: field by field, a value that does not fit becomes its default.
    let loaded = kit::settings::Settings::<Settings>::load(golden_file("settings.json"));
    assert_eq!((loaded.existed, loaded.value), (true, settings()));
    assert_eq!(serde_json::to_string(&serde_json::from_str::<v1_0_0::Settings>(&line).unwrap()).unwrap(), line, "v1.0.0");
    assert_eq!(serde_json::to_string(&serde_json::from_str::<v1_0_1::Settings>(&line).unwrap()).unwrap(), line, "v1.0.1");
}

#[test]
fn the_golden_recent_messages() {
    let line = golden("recent.json");
    assert_eq!(serde_json::to_string(&said()).unwrap(), line, "the format broke – repair the code, never the golden file");
    assert_eq!(serde_json::from_str::<recent::File>(&line).unwrap(), said());
    let loaded = kit::settings::Settings::<recent::File>::load(golden_file("recent.json"));
    assert_eq!((loaded.existed, loaded.value), (true, said()));
}
