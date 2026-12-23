//! `program.json` – what a program tells the Toolbox about itself (DESIGN.md 4.1, 15.3). Written by hand only
//! for external exes; a kit program's is generated from its `Cargo.toml` (`kit::build`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::i18n::FALLBACK;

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

impl From<&str> for Text {
    fn from(s: &str) -> Self {
        Text::One(s.to_string())
    }
}

impl Text {
    /// In this language – else in English – else in the first language there is.
    pub fn get(&self, language: &str) -> &str {
        match self {
            Text::One(s) => s,
            Text::PerLanguage(m) => m.get(language).or_else(|| m.get(FALLBACK)).or_else(|| m.values().next()).map_or("", String::as_str),
        }
    }

    /// The same in every language of the program: what groups programs into one tab, whatever the Toolbox's
    /// language is.
    pub fn key(&self) -> &str {
        self.get(FALLBACK)
    }

    pub fn is_empty(&self) -> bool {
        self.get(FALLBACK).is_empty()
    }
}

/// The two kinds of programs (DESIGN.md 4.2).
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// `exe` + `protocol`: serves its pipe – page, status, tray.
    Kit,
    /// `exe` alone: start it, see whether it runs. An agent of 1.0.x may still send `script`, a kind there was until
    /// 2026-12-22: one unknown word, and the new window could not read the whole list.
    #[serde(alias = "script")]
    Exe,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(default)]
pub struct Manifest {
    pub id: String,
    pub name: Text,
    pub version: String,
    pub category: Text,
    pub description: Text,
    /// What Start runs – an `.exe` relative to the manifest.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exe: Option<String>,
    /// Label of the start button; without it "Start".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub button: Option<Text>,
    /// The program serves its pipe; this is the newest protocol it speaks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub protocol: Option<u32>,
    /// Keeps running without a window: its menu sits under the Toolbox's tray icon, "quit all" includes it.
    pub background: bool,
    /// `show` opens or brings forward a window of the program's own while it runs (the Hardware Monitor, a game) – not
    /// the kit's settings window. Added 2026-12-22.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub window: bool,
    /// `owner/name` on GitHub – for updates.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub update_key: Option<String>,
    /// The commit of the kit the program was built with ("3a12c13", with a `+` if the kit had uncommitted changes). Only to
    /// be shown. Added 2026-12-23.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kit: Option<String>,
    /// Fields this kit does not know: those of a newer Toolbox – or of a script (`is_script`).
    #[serde(flatten)]
    pub other: BTreeMap<String, Value>,
}

/// A manifest and the folder it lies in – paths in the manifest are relative to that folder.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub manifest: Manifest,
    pub home: PathBuf,
}

impl Manifest {
    /// Of a program; for a script (`is_script`) it says nothing – ask that first.
    pub fn kind(&self) -> Kind {
        if self.protocol.is_some() { Kind::Kit } else { Kind::Exe }
    }

    /// Until 2026-12-22 the Toolbox could also start scripts (`run`, with `launch`, `options` and `hint`). It no longer
    /// can, but a list may still hold one: it is told apart from a program – also if it names an exe too – and what
    /// stands in its manifest is kept (`other`).
    pub fn is_script(&self) -> bool {
        self.other.get("run").is_some_and(|run| !run.is_null())
    }

    pub fn parse(json: &str) -> Result<Manifest, String> {
        let m: Manifest = serde_json::from_str(json.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
        if m.id.is_empty() || !m.id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') {
            return Err(format!("the id \"{}\" may only hold a–z, 0–9 and _", m.id));
        }
        if m.name.is_empty() {
            return Err("the name is missing".into());
        }
        if m.exe.is_none() && !m.is_script() {
            return Err("\"exe\" does not say what to start".into());
        }
        Ok(m)
    }

    /// The program in this folder: `dist\program.json` if there is one (a built program), otherwise
    /// `program.json` in the folder itself (a program unpacked from its release zip).
    /// `Ok(None)` if the folder holds no manifest.
    pub fn read(folder: &Path) -> Result<Option<Found>, String> {
        for home in [folder.join("dist"), folder.to_path_buf()] {
            let file = home.join("program.json");
            match std::fs::read_to_string(&file) {
                Ok(json) => return Manifest::parse(&json).map(|manifest| Some(Found { manifest, home })).map_err(|e| format!("{}: {e}", file.display())),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(format!("{}: {e}", file.display())),
            }
        }
        Ok(None)
    }

    /// For **Add program…**: the program in the folder – or, if it holds none itself, every program one level
    /// below it (a folder of programs). The second list names what could not be read.
    pub fn find(folder: &Path) -> (Vec<(PathBuf, Found)>, Vec<String>) {
        let (mut found, mut problems) = (vec![], vec![]);
        match Manifest::read(folder) {
            Ok(Some(f)) => found.push((folder.to_path_buf(), f)),
            Err(e) => problems.push(e),
            Ok(None) => {
                let mut below: Vec<PathBuf> = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
                below.sort();
                for sub in below {
                    match Manifest::read(&sub) {
                        Ok(Some(f)) => found.push((sub, f)),
                        Ok(None) => {}
                        Err(e) => problems.push(e),
                    }
                }
            }
        }
        (found, problems)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RAYMAN: &str = r#"{
      "id": "rayman_legends",
      "name": "Rayman Legends",
      "version": "1.1",
      "category": { "de": "Spiele", "en": "Games" },
      "description": { "de": "Startet Rayman Legends rahmenlos …", "en": "Starts Rayman Legends borderless …" },
      "run": "rayman_borderless.ps1",
      "launch": "uplay://launch/410/0",
      "button": { "de": "Spielen", "en": "Play" },
      "options": {
        "Pos": {
          "values": ["Left", "Center", "Right"],
          "default": "Center",
          "label": { "de": "Position", "en": "Position" },
          "value_labels": { "Left": { "de": "Links", "en": "Left" }, "Center": { "de": "Mitte", "en": "Center" } }
        }
      }
    }"#;

    #[test]
    fn a_script_is_still_read() {
        let m = Manifest::parse(RAYMAN).unwrap();
        assert!(m.is_script());
        assert_eq!((m.name.get("de"), m.category.get("de"), m.category.key()), ("Rayman Legends", "Spiele", "Games"));
        assert_eq!(m.category.get("fr"), "Games", "a missing language falls back to English");
        assert_eq!(m.button.as_ref().map(|b| b.get("en")), Some("Play"));
        // What only a script had is kept as it stands.
        assert_eq!(m.other.keys().collect::<Vec<_>>(), ["launch", "options", "run"]);
        assert_eq!(m.other["options"]["Pos"]["value_labels"]["Left"]["de"], "Links");

        let is_script = |json: &str| Manifest::parse(json).unwrap().is_script();
        assert!(is_script(r#"{"id":"x","name":"X","run":"x.ps1","exe":"X.exe"}"#), "`run` wins, as ever");
        assert!(!is_script(r#"{"id":"x","name":"X","run":null,"exe":"X.exe"}"#));
        assert!(!is_script(r#"{"id":"x","name":"X","exe":"X.exe"}"#));
    }

    #[test]
    fn kinds() {
        let kit = Manifest::parse(r#"{"id":"hardware_monitor","name":"Hardware Monitor","exe":"HardwareMonitor.exe","protocol":1,"background":true,"later":{"x":1}}"#).unwrap();
        assert_eq!(kit.kind(), Kind::Kit);
        assert!(kit.background);
        assert_eq!(kit.other["later"]["x"], 1, "unknown fields are kept");
        assert!(!kit.window && !serde_json::to_string(&kit).unwrap().contains("window"), "no window, no field");
        let window = Manifest::parse(r#"{"id":"cube_game","name":"Cube Game","exe":"CubeGame.exe","protocol":1,"window":true}"#).unwrap();
        assert!(window.window && window.other.is_empty() && serde_json::to_string(&window).unwrap().contains(r#""window":true"#));
        assert_eq!(Manifest::parse(r#"{"id":"last_bastion","name":"Last Bastion","exe":"LastBastion.exe"}"#).unwrap().kind(), Kind::Exe);
        // The word an agent of 1.0.x sends for a script; it is never written again.
        assert_eq!(serde_json::from_str::<Kind>(r#""script""#).unwrap(), Kind::Exe);
        assert_eq!([Kind::Kit, Kind::Exe].map(|k| serde_json::to_string(&k).unwrap()), [r#""kit""#, r#""exe""#]);
    }

    #[test]
    fn what_is_wrong_is_refused() {
        assert!(Manifest::parse(r#"{"id":"Has Space","name":"X","exe":"X.exe"}"#).is_err());
        assert!(Manifest::parse(r#"{"id":"x","exe":"X.exe"}"#).is_err());
        assert!(Manifest::parse(r#"{"id":"x","name":"X"}"#).is_err(), "nothing to start");
        assert!(Manifest::parse(r#"{"id":"x","name":"X","run":null}"#).is_err(), "nor here");
        assert!(Manifest::parse("not json").is_err());
    }

    #[test]
    fn found_in_a_folder_and_one_level_below() {
        let root = std::env::temp_dir().join(format!("kit-manifest-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let write = |path: &str, text: &str| {
            let file = root.join(path);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        };
        write("Script/program.json", r#"{"id":"script","name":"Script","run":"a.ps1"}"#);
        write("Built/dist/program.json", r#"{"id":"built","name":"Built","exe":"Built.exe","protocol":1}"#);
        write("Built/program.json", r#"{"id":"wrong","name":"the one in dist wins","exe":"Built.exe"}"#);
        write("Broken/program.json", "{");
        write("Nothing/readme.txt", "");

        let built = Manifest::read(&root.join("Built")).unwrap().unwrap();
        assert_eq!((built.manifest.id.as_str(), built.home), ("built", root.join("Built").join("dist")));
        assert_eq!(Manifest::read(&root.join("Nothing")), Ok(None));

        let (found, problems) = Manifest::find(&root);
        let ids: Vec<_> = found.iter().map(|(_, f)| f.manifest.id.as_str()).collect();
        assert_eq!(ids, ["built", "script"]);
        assert_eq!(problems.len(), 1);
        let (single, _) = Manifest::find(&root.join("Script"));
        assert_eq!(single.len(), 1);
        std::fs::remove_dir_all(&root).ok();
    }
}
