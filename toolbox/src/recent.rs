//! What the Toolbox had to say lately, and when each program last crashed: `data\recent.json`. A file of its own – no
//! setting, and not part of an export.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// `data\recent.json`, held by `kit::settings::Settings`: a broken file is put aside, unknown keys are kept.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(default)]
pub struct File {
    /// Newest first.
    pub messages: Vec<Message>,
    /// The last crash of each program, by its id.
    pub crashes: BTreeMap<String, Crash>,
}

/// Something the Toolbox said.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(default)]
pub struct Message {
    /// Seconds since 1970.
    pub time: u64,
    /// The local time as it is shown, `2026-12-22 19:31` – the same in every language, as in the log.
    pub at: String,
    /// In the language of that moment.
    pub text: String,
    /// Something went wrong.
    pub error: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(default)]
pub struct Crash {
    /// As in `Message`.
    pub time: u64,
    pub at: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use kit::settings::Settings;

    /// The file as the agent holds it: a field that does not fit takes only itself away, a file that cannot be read is put
    /// aside before anything is written, and what a newer Toolbox wrote stays.
    #[test]
    fn whatever_the_file_holds_it_is_read() {
        let dir = std::env::temp_dir().join(format!("toolbox-recent-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("recent.json");
        let load = |text: &str| {
            std::fs::write(&path, text).unwrap();
            Settings::<File>::load(&path)
        };
        let message = Message { text: "Hello".into(), ..Default::default() };
        assert_eq!(load(r#"{"messages": [{"text": "Hello", "later": 1}]}"#).value, File { messages: vec![message], ..Default::default() });
        let crash = Crash { time: 5, at: "then".into() };
        assert_eq!(load(r#"{"messages": 7, "crashes": {"a": {"time": 5, "at": "then"}}}"#).value, File { crashes: [("a".to_string(), crash)].into(), ..Default::default() });

        let mut newer = load(r#"{"messages": [], "later": [1, 2]}"#);
        newer.save().unwrap();
        assert!(std::fs::read_to_string(&path).unwrap().contains("later"));

        let mut broken = load("{ not json");
        assert_eq!(broken.value, File::default());
        broken.save().unwrap();
        assert_eq!(serde_json::from_str::<File>(&std::fs::read_to_string(&path).unwrap()).unwrap(), File::default());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2, "the broken one lies beside it");
        std::fs::remove_dir_all(&dir).ok();
    }
}
