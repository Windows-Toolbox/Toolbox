//! `Settings<T>`: a settings struct in a JSON file (DESIGN.md 5). Missing fields get their default, invalid ones
//! fall back one by one, unknown ones are kept on saving (a newer version of the program may have written them). A
//! file that cannot be read at all gives the defaults, but they never overwrite it: saving puts it aside first.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use crate::{file, secret};

pub struct Settings<T> {
    pub path: PathBuf,
    pub value: T,
    /// Did the file exist when it was loaded?
    pub existed: bool,
    /// Why the file that is there could not be read – it is put aside before anything is written.
    unread: Option<String>,
    unknown: Map<String, Value>,
    /// Fields that are encrypted in the file (`reveal`).
    secrets: &'static [&'static str],
}

impl<T: Serialize + DeserializeOwned + Default> Settings<T> {
    pub fn load(path: impl AsRef<Path>) -> Self {
        let path = path.as_ref().to_path_buf();
        let (mut existed, mut unread) = (true, None);
        let map: Map<String, Value> = match file::read(&path) {
            Err(e) if e.kind() == ErrorKind::NotFound => {
                existed = false;
                Map::new()
            }
            // A file written by an editor may start with a byte order mark.
            read => match read.map_err(|e| e.to_string()).and_then(|s| serde_json::from_str(s.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())) {
                Ok(map) => map,
                Err(why) => {
                    crate::app::log(&format!("{} cannot be read ({why}) – the defaults are used", path.display()));
                    unread = Some(why);
                    Map::new()
                }
            },
        };
        let (value, unknown) = Self::from_map(map);
        Self { path, value, existed, unread, unknown, secrets: &[] }
    }

    /// The text fields `secrets` stand encrypted in the file (`kit::secret`): opens them after `load`, and from now on every
    /// save protects them. `true`: one of them stood there readable – save soon. One that cannot be opened (the file comes
    /// from another PC or Windows account) becomes empty.
    pub(crate) fn reveal(&mut self, secrets: &'static [&'static str]) -> bool {
        self.secrets = secrets;
        if secrets.is_empty() {
            return false;
        }
        let Ok(Value::Object(mut fields)) = serde_json::to_value(&self.value) else { return false };
        let mut readable = false;
        for key in secrets {
            let Some(Value::String(text)) = fields.get_mut(*key) else { continue };
            readable |= !text.is_empty() && !secret::is_protected(text);
            *text = secret::unprotect(text).unwrap_or_else(|e| {
                crate::app::log(&format!("the setting {key} is protected for another Windows account or PC, or it is damaged ({e}) – it has to be entered again"));
                String::new()
            });
        }
        if let Ok(value) = serde_json::from_value(Value::Object(fields)) {
            self.value = value;
        }
        readable
    }

    fn from_map(file: Map<String, Value>) -> (T, Map<String, Value>) {
        let mut good = match serde_json::to_value(T::default()) {
            Ok(Value::Object(m)) => m,
            _ => return (T::default(), file),
        };
        let mut unknown = Map::new();
        for (k, v) in file {
            if !good.contains_key(&k) {
                unknown.insert(k, v);
                continue;
            }
            let old = good.insert(k.clone(), v);
            if serde_json::from_value::<T>(Value::Object(good.clone())).is_err() {
                // This field's value does not fit: keep the default for it.
                if let Some(old) = old {
                    good.insert(k, old);
                }
            }
        }
        (serde_json::from_value(Value::Object(good)).unwrap_or_default(), unknown)
    }

    /// After a crash or a power cut there is the old file or the new one, complete (`file::write`). If another program holds
    /// the file, this waits for up to 2 s.
    pub fn save(&mut self) -> std::io::Result<()> {
        let content = self.content()?;
        file::write(&self.path, content.as_bytes())
    }

    /// What `save` writes, for whoever cannot wait here (`app::save_if_due`): the file may be written by `file::write` from now
    /// on – one that could not be read has been put aside.
    pub(crate) fn content(&mut self) -> std::io::Result<String> {
        if let Some(why) = &self.unread {
            file::put_aside(&self.path, why)?;
            self.unread = None;
        }
        let mut m = match serde_json::to_value(&self.value) {
            Ok(Value::Object(m)) => m,
            _ => Map::new(),
        };
        for key in self.secrets {
            if let Some(Value::String(text)) = m.get_mut(*key) {
                *text = secret::protect(text)?;
            }
        }
        for (k, v) in &self.unknown {
            m.entry(k.clone()).or_insert(v.clone());
        }
        Ok(serde_json::to_string_pretty(&Value::Object(m))?)
    }

    /// A value next to the struct's fields, kept in the same file – the kit remembers the Toolbox's language and
    /// look there (`_toolbox`).
    pub fn extra(&self, key: &str) -> Option<&Value> {
        self.unknown.get(key)
    }

    pub fn set_extra(&mut self, key: &str, value: Value) {
        self.unknown.insert(key.to_string(), value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Serialize, Deserialize, Debug, PartialEq)]
    #[serde(default)]
    struct S {
        a: u32,
        b: bool,
        c: String,
    }
    impl Default for S {
        fn default() -> Self {
            Self { a: 7, b: false, c: "x".into() }
        }
    }

    #[test]
    fn secrets_are_protected_in_the_file() {
        let file = temp("secret").join("s.json");
        std::fs::write(&file, r#"{"a":1,"c":"s3cret"}"#).unwrap();
        // From before: readable, so it wants to be saved.
        let mut s = Settings::<S>::load(&file);
        assert!(s.reveal(&["c"]) && s.value.c == "s3cret");
        s.save().unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(!text.contains("s3cret") && text.contains("dpapi:"), "{text}");
        let mut s = Settings::<S>::load(&file);
        assert!(!s.reveal(&["c"]) && s.value == S { a: 1, b: false, c: "s3cret".into() });
        // From another PC: empty, and everything else stays.
        std::fs::write(&file, r#"{"a":3,"c":"dpapi:AAAA"}"#).unwrap();
        let mut s = Settings::<S>::load(&file);
        assert!(!s.reveal(&["c"]) && s.value == S { a: 3, b: false, c: String::new() });
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("kit-settings-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn missing_unknown_invalid() {
        let dir = temp("a");
        let path = dir.join("settings.json");
        std::fs::write(&path, r#"{"a": "nope", "b": true, "future": [1, 2]}"#).unwrap();
        let mut s = Settings::<S>::load(&path);
        assert!(s.existed);
        assert_eq!(s.value, S { a: 7, b: true, c: "x".into() });
        assert_eq!(s.extra("future"), Some(&serde_json::json!([1, 2])));
        s.set_extra("_toolbox", serde_json::json!({"language": "de"}));
        s.save().unwrap();
        let back: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(back["future"], serde_json::json!([1, 2]));
        assert_eq!(back["_toolbox"]["language"], "de");
        assert_eq!(back["a"], 7);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "nothing left beside the file");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Opened so that nobody else can read or rename it – what a virus scanner or a backup does for a moment.
    fn lock(file: &Path) -> std::fs::File {
        use std::os::windows::fs::OpenOptionsExt;
        std::fs::OpenOptions::new().read(true).share_mode(0).open(file).unwrap()
    }

    fn aside(dir: &Path) -> Vec<PathBuf> {
        std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).filter(|p| p.to_string_lossy().contains(".broken-")).collect()
    }

    #[test]
    fn a_file_locked_for_a_moment_is_read_all_the_same() {
        let dir = temp("locked");
        let path = dir.join("settings.json");
        std::fs::write(&path, r#"{"a": 9}"#).unwrap();
        let held = lock(&path);
        let release = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(400));
            drop(held);
        });
        let s = Settings::<S>::load(&path);
        release.join().unwrap();
        assert!(s.existed);
        assert_eq!(s.value.a, 9);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// The settings the user had are never overwritten by the defaults: what could not be read goes aside first.
    #[test]
    fn a_file_that_could_not_be_read_is_not_overwritten() {
        let dir = temp("unread");
        let path = dir.join("settings.json");
        // Broken: loading leaves it alone, saving puts it aside.
        std::fs::write(&path, r#"{"a": 9, "#).unwrap();
        let mut s = Settings::<S>::load(&path);
        assert!(s.existed, "there is one – this is no first start");
        assert_eq!((s.value.a, aside(&dir).len()), (7, 0));
        s.value.a = 8;
        s.save().unwrap();
        let kept = aside(&dir);
        assert_eq!((kept.len(), std::fs::read_to_string(&kept[0]).unwrap().as_str()), (1, r#"{"a": 9, "#));
        assert_eq!(Settings::<S>::load(&path).value.a, 8);
        s.save().unwrap();
        assert_eq!(aside(&dir).len(), 1, "only the unread one");
        std::fs::remove_file(&kept[0]).unwrap();
        // Locked all the time: not even saving touches it, until it is free.
        let held = lock(&path);
        let mut s = Settings::<S>::load(&path);
        assert!(s.existed);
        s.value.a = 5;
        assert!(s.save().is_err());
        drop(held);
        assert_eq!(Settings::<S>::load(&path).value.a, 8);
        s.save().unwrap();
        assert_eq!((aside(&dir).len(), Settings::<S>::load(&path).value.a), (1, 5));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn no_file_and_a_broken_file_give_the_defaults() {
        let dir = temp("b");
        let s = Settings::<S>::load(dir.join("none.json"));
        assert!(!s.existed);
        assert_eq!(s.value, S::default());
        std::fs::write(dir.join("broken.json"), "{ not json").unwrap();
        assert_eq!(Settings::<S>::load(dir.join("broken.json")).value, S::default());
        std::fs::write(dir.join("bom.json"), "\u{feff}{\"a\": 9}").unwrap();
        assert_eq!(Settings::<S>::load(dir.join("bom.json")).value.a, 9);
        std::fs::remove_dir_all(&dir).ok();
    }
}
