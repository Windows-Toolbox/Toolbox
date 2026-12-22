//! What the Toolbox had to say lately, and when each program last crashed: `data\recent.json`. A file of its own – no
//! setting, and not part of an export.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// So many messages are kept at most …
pub const MOST: usize = 10;
/// … and for so long, the crashes too: 14 days, in seconds.
pub const KEPT: u64 = 14 * 24 * 60 * 60;
/// The most characters of one message.
pub const LONGEST: usize = 300;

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

/// Now, as `Message` and `Crash` write it down.
pub fn now() -> (u64, String) {
    let time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs();
    (time, kit::file::local_time())
}

impl File {
    /// Puts a message at the top. The same text again moves up with its new time instead of standing there twice.
    pub fn say(&mut self, message: Message) {
        let message = Message { text: cut(&message.text), ..message };
        let now = message.time;
        self.messages.retain(|m| m.text != message.text);
        self.messages.insert(0, message);
        self.prune(now);
    }

    /// Takes away what is too old or too much. Called at the start and with every change, never by a timer.
    pub fn prune(&mut self, now: u64) {
        let kept = |time: u64| now.saturating_sub(time) <= KEPT;
        self.messages.retain(|m| kept(m.time));
        self.messages.truncate(MOST);
        self.crashes.retain(|_, c| kept(c.time));
    }
}

/// At most `LONGEST` characters, the "…" at a cut included.
fn cut(text: &str) -> String {
    if text.chars().count() <= LONGEST {
        return text.to_string();
    }
    text.chars().take(LONGEST - 1).chain(['…']).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use kit::settings::Settings;

    fn message(time: u64, text: &str) -> Message {
        Message { time, at: format!("at {time}"), text: text.into(), error: false }
    }

    fn texts(file: &File) -> Vec<&str> {
        file.messages.iter().map(|m| m.text.as_str()).collect()
    }

    #[test]
    fn ten_messages_the_newest_first() {
        let mut file = File::default();
        for n in 1..=12 {
            file.say(message(n, &n.to_string()));
        }
        assert_eq!(texts(&file), ["12", "11", "10", "9", "8", "7", "6", "5", "4", "3"]);
    }

    #[test]
    fn the_same_text_again_moves_up() {
        let mut file = File::default();
        for (time, text) in [(1, "a"), (2, "b"), (3, "a")] {
            file.say(message(time, text));
        }
        assert_eq!(texts(&file), ["a", "b"]);
        assert_eq!((file.messages[0].time, file.messages[0].at.as_str()), (3, "at 3"));
        // Also one that is cut.
        let long = "x".repeat(LONGEST + 1);
        file.say(message(4, &long));
        file.say(message(5, &long));
        assert_eq!(file.messages.len(), 3);
    }

    #[test]
    fn after_fourteen_days_it_is_gone() {
        let start = 1_000_000;
        let crash = |time| Crash { time, at: String::new() };
        let mut file = File { crashes: [("old".to_string(), crash(start)), ("new".to_string(), crash(start + 1))].into(), ..Default::default() };
        file.say(message(start, "old"));
        file.say(message(start + 1, "new"));
        file.prune(start + KEPT);
        assert_eq!((texts(&file).len(), file.crashes.len()), (2, 2), "to the second");
        file.prune(start + KEPT + 1);
        assert_eq!((texts(&file), file.crashes.keys().map(String::as_str).collect::<Vec<_>>()), (vec!["new"], vec!["new"]));
        // A new message takes the old ones along.
        file.say(message(start + 2 * KEPT, "later"));
        assert_eq!((texts(&file), file.crashes.len()), (vec!["later"], 0));
        // The clock was set back: nothing is lost by it.
        file.prune(5);
        assert_eq!(texts(&file), ["later"]);
    }

    #[test]
    fn three_hundred_characters() {
        let mut file = File::default();
        let fits = "ü".repeat(300);
        file.say(message(1, &fits));
        assert_eq!(file.messages[0].text, fits);
        file.say(message(2, &format!("{fits}!")));
        assert_eq!(file.messages[0].text, format!("{}…", "ü".repeat(299)));
    }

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
