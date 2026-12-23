//! The Toolbox's own settings and its list of programs (DESIGN.md 4.2): which folders were added, what their
//! manifests say, how a folder is remembered so that moving everything together keeps working.
//! Plain data and files – no pipes, no windows; the agent holds it, the window gets a copy.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

use kit::autostart;
use kit::manifest::{Kind, Manifest, Text};
use kit::proto::Health;
use kit::{i18n, t};
use serde::{Deserialize, Serialize};

use crate::versions::Version;
use crate::{known, recent};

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
    /// "Look for updates": by itself, not only after a click (section 9).
    pub update_check: bool,
    /// Windows notifications (section 6), each switched on by itself: for the answer to a click in the tray menu, …
    pub notify_answers: bool,
    /// … when something needs the user at once, …
    pub notify_alarms: bool,
    /// … and when one of these programs crashed or was started again, by id.
    pub notify_programs: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self { language: i18n::system_language().to_string(), theme: "dark".into(), zoom: 1.0, programs: vec![], restart_after_crash: vec![], update_check: false, notify_answers: false, notify_alarms: false, notify_programs: vec![] }
    }
}

impl Settings {
    /// The settings the Toolbox starts with, from its file. Only a new one, without a file, follows Windows (`system`);
    /// a missing or invalid theme in a file that is there means `dark`, as ever.
    pub fn at_start(self, existed: bool) -> Self {
        let mut settings = self.checked();
        if !existed {
            settings.theme = "system".into();
        }
        settings
    }

    /// Anything invalid gets its default.
    pub fn checked(mut self) -> Self {
        let default = Settings::default();
        if !i18n::is_language(&self.language) {
            self.language = default.language;
        }
        if !kit::ui::THEMES.contains(&self.theme.as_str()) {
            self.theme = default.theme;
        }
        if !(0.5..=3.0).contains(&self.zoom) {
            self.zoom = default.zoom;
        }
        self
    }
}

/// Whether a program runs, as far as the Toolbox can tell.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(default)]
pub struct Run {
    /// `None`: not looked at yet.
    pub running: Option<bool>,
    pub state: Health,
    /// The program's status line.
    pub text: String,
    /// Its pipe closed without `bye` (section 8).
    pub crashed: bool,
    /// "Restart after a crash" started it three times in ten minutes and gave up.
    pub gave_up: bool,
}

/// What the disk says about a program, as far as the window shows it. Looked at only while a window is open, and neither
/// under the agent's lock nor by the window itself: a folder may lie on a drive that takes its time
/// (`agent::look_at_files`).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(default)]
pub struct Files {
    /// `false`: not looked at yet, or the folder cannot be reached. Then nothing below says anything – least of all
    /// that something is missing.
    pub looked: bool,
    /// The exe's time of change (milliseconds since 1970) and length: another build has another icon.
    pub exe: Option<(u64, u64)>,
    /// The folder is there, but what Start would run is not in it.
    pub start_missing: bool,
    pub readme: Option<PathBuf>,
    /// There is a log (`Entry::log`) …
    pub log: bool,
    /// … and a settings file (`backup::settings_file`).
    pub settings: bool,
    /// It is built on this PC (`Updatable::Built`).
    pub built: bool,
    /// What Windows starts instead of this copy (`Entry::autostart_is_mine`) – the one thing that is also said when the
    /// folder cannot be reached.
    pub other_copy: Option<PathBuf>,
}

/// Where a program stands in the window.
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    /// What groups are compared by, the same in every language: `TOOLS`, `GAMES`, `EXTRAS` or a category of its own.
    pub key: String,
    /// What to show if the Toolbox has no text of its own for the key: what the program calls it.
    pub heading: Text,
}

impl Group {
    pub const TOOLS: &str = "Tools";
    pub const GAMES: &str = "Games";
    pub const EXTRAS: &str = "Extras";

    /// General and no category at all are Tools too.
    pub fn of(category: &Text) -> Group {
        match category.key() {
            "" | "General" | Self::TOOLS => Group { key: Self::TOOLS.into(), heading: Self::TOOLS.into() },
            key => Group { key: key.into(), heading: category.clone() },
        }
    }
}

/// One program on the list.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Entry {
    /// The folder as it stands in the settings …
    pub stored: String,
    /// … and where that is.
    pub folder: PathBuf,
    /// Where the manifest lies (`folder` or `folder\dist`); its paths are relative to this.
    pub home: PathBuf,
    pub manifest: Manifest,
    pub kind: Kind,
    pub run: Run,
    /// What Windows has noted for "Start with Windows" – only for background kit programs, `None` for the others.
    #[serde(default)]
    pub autostart: Option<autostart::Entry>,
    #[serde(default)]
    pub files: Files,
}

impl Entry {
    pub fn id(&self) -> &str {
        &self.manifest.id
    }

    pub fn exe(&self) -> Option<PathBuf> {
        self.manifest.exe.as_ref().map(|e| self.home.join(e))
    }

    /// "Restart after a crash" is switched on for it.
    pub fn restart_after_crash(&self, settings: &Settings) -> bool {
        self.has_autostart() && settings.restart_after_crash.iter().any(|id| id == self.id())
    }

    /// "Start with Windows" belongs to programs that keep running without a window (DESIGN.md 4.4) – and so does
    /// "Restart after a crash".
    pub fn has_autostart(&self) -> bool {
        self.kind == Kind::Kit && self.manifest.background
    }

    /// Reads what Windows has noted (direct registry calls, cheap). `true` if it changed.
    pub fn read_autostart(&mut self) -> bool {
        let now = self.has_autostart().then(|| autostart::read(self.id()));
        let changed = now != self.autostart;
        self.autostart = now;
        changed
    }

    /// The entry names this copy's exe – or an exe that is gone (a moved folder, repaired at the next start). Looks at the
    /// disk; the window goes by `Files::other_copy`.
    pub fn autostart_is_mine(&self) -> bool {
        match (self.autostart.as_ref().and_then(|a| a.target.as_ref()), self.exe()) {
            (Some(target), Some(exe)) => !target.exists() || same_file(target, &exe),
            _ => false,
        }
    }

    pub fn readme(&self) -> Option<PathBuf> {
        [&self.home, &self.folder].into_iter().map(|dir| dir.join("README.md")).find(|f| f.exists())
    }

    pub fn log(&self) -> PathBuf {
        self.home.join("data").join("log.txt")
    }

    /// Looks at its files (`Files`). Slow if the drive is: never call it under the agent's lock.
    pub fn look(&self) -> Files {
        let reachable = || self.home.is_dir();
        let noted = self.autostart.as_ref().and_then(|a| a.target.clone());
        let unknown = Files { other_copy: noted.filter(|_| !self.autostart_is_mine()), ..Default::default() };
        if !reachable() {
            return unknown;
        }
        let gone = |file: PathBuf| std::fs::metadata(file).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound);
        let files = Files {
            looked: true,
            exe: self.exe().and_then(|exe| stamp(&exe)),
            start_missing: self.exe().is_some_and(gone),
            readme: self.readme(),
            log: self.log().is_file(),
            settings: crate::backup::settings_file(self).is_file(),
            built: kit::update::developer_copy(&self.home),
            other_copy: unknown.other_copy.clone(),
        };
        // A drive that went away in between makes everything look missing.
        if reachable() { files } else { unknown }
    }

    /// `show` opens or brings forward a window of its own (only a kit program hears `show`).
    pub fn own_window(&self) -> bool {
        self.kind == Kind::Kit && (self.manifest.window || known::has_window(self.id()))
    }

    /// The group it stands in.
    pub fn group(&self) -> Group {
        let category = &self.manifest.category;
        match known::category(self.id(), category.key()) {
            key if key == category.key() => Group::of(category),
            other => Group::of(&other.into()),
        }
    }
}

/// A file's time of change (milliseconds since 1970) and length.
fn stamp(file: &Path) -> Option<(u64, u64)> {
    let m = std::fs::metadata(file).ok().filter(|m| m.is_file())?;
    let time = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    Some((time.as_millis() as u64, m.len()))
}

/// Why a folder on the list shows no program.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "problem", content = "detail", rename_all = "snake_case")]
pub enum Problem {
    /// The folder (or its `program.json`) is not there.
    NotFound,
    /// The manifest cannot be read: the reason.
    Broken(String),
    /// Another folder on the list holds a program with the same id: that program's name.
    SameId(String),
    /// It holds a script (`Manifest::is_script`): its name. Until 2026-12-22 the Toolbox could start those.
    Script(Text),
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Missing {
    pub stored: String,
    pub folder: PathBuf,
    pub problem: Problem,
}

/// Everything the window shows: sent by the agent on every change. A new field gets `serde(default)`: the agent may be of
/// an older build (the head of `talk.rs`).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct Library {
    pub settings: Settings,
    pub programs: Vec<Entry>,
    pub missing: Vec<Missing>,
    /// The Toolbox's folder and its `data\`.
    pub folder: PathBuf,
    pub data: PathBuf,
    /// Updates under way, by program id – the Toolbox's own under `OWN_ID`.
    #[serde(default)]
    pub updating: BTreeMap<String, Updating>,
    /// What the Toolbox itself has in Windows: "Start with Windows", the Start menu shortcut.
    #[serde(default)]
    pub own: crate::system::Own,
    /// The agent's process – 0: an agent from before this field. The window finds out with it whether the agent is of
    /// another build than itself (the head of `talk.rs`).
    #[serde(default)]
    pub pid: u32,
    /// What the Toolbox had to say lately, newest first.
    #[serde(default)]
    pub recent: Vec<recent::Message>,
    /// The last crash of each program, by its id.
    #[serde(default)]
    pub crashes: BTreeMap<String, recent::Crash>,
    /// The programs that did not end when they were asked to, by id.
    #[serde(default)]
    pub stuck: BTreeSet<String>,
    /// The welcome is still to be shown.
    #[serde(default)]
    pub welcome: bool,
    /// The Toolbox lies where things are often cleaned up or copied to the cloud: Downloads, Documents, the desktop,
    /// OneDrive.
    #[serde(default)]
    pub awkward_place: bool,
    /// The newer versions the last look has found, by program id – the Toolbox's own under `OWN_ID`.
    #[serde(default)]
    pub newer: BTreeMap<String, Version>,
    /// What was new in the version that came with an update, until the user has seen it.
    #[serde(default)]
    pub news: BTreeMap<String, Version>,
    /// When the last look for updates was, as it is shown; "" = never.
    #[serde(default)]
    pub looked: String,
    /// One is under way.
    #[serde(default)]
    pub checking: bool,
}

/// The Toolbox's own id: its manifest lies in its `dist\`, but it does not list itself.
pub const OWN_ID: &str = "toolbox";

// ---------- updates ----------

/// How far an update is (DESIGN.md 9). Its text (`window::facts::step_text`) stands on the program's page in place of the
/// main button, in the bar at the left and on the Overview's card instead of the status, and in "Get programs": it has
/// to be short, the bar and the card cut it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "step", content = "version", rename_all = "snake_case")]
pub enum Updating {
    /// Asking GitHub for the latest release.
    Checking,
    /// Loading this version and checking its signature.
    Downloading(String),
    /// Swapping the files.
    Installing(String),
}

/// Whether a program can be updated from here.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Updatable {
    /// Its manifest names no repository or no key: it cannot be updated (Last Bastion).
    No,
    /// It is built on this PC (a `dist\` below its sources): the hint "run build.ps1" instead of the button.
    Built,
    Yes,
}

/// What an update needs to know about a program – for one on the list and for the Toolbox itself.
#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    pub id: String,
    pub name: Text,
    /// Where its manifest lies: the zip is unpacked into this folder.
    pub home: PathBuf,
    pub version: String,
    pub repository: Option<String>,
    pub key: Option<String>,
}

impl Target {
    pub fn of(manifest: &Manifest, home: &Path) -> Target {
        Target { id: manifest.id.clone(), name: manifest.name.clone(), home: home.to_path_buf(), version: manifest.version.clone(), repository: manifest.repository.clone(), key: manifest.update_key.clone() }
    }

    /// The manifest says where its releases are and with which key they are signed.
    pub fn has_source(&self) -> bool {
        self.repository.is_some() && self.key.is_some()
    }

    /// Looks at the disk; the window has `Entry::updatable`.
    pub fn updatable(&self) -> Updatable {
        if !self.has_source() {
            Updatable::No
        } else if kit::update::developer_copy(&self.home) {
            Updatable::Built
        } else {
            Updatable::Yes
        }
    }
}

impl Entry {
    pub fn target(&self) -> Target {
        Target::of(&self.manifest, &self.home)
    }

    /// As far as the agent has seen (`Files`) – not at all before it has looked. The agent itself looks again before it
    /// updates.
    pub fn updatable(&self) -> Updatable {
        match (self.target().has_source() && self.files.looked, self.files.built) {
            (false, _) => Updatable::No,
            (true, true) => Updatable::Built,
            (true, false) => Updatable::Yes,
        }
    }
}

// ---------- remembering folders ----------

fn same(a: &Component, b: &Component) -> bool {
    a.as_os_str().eq_ignore_ascii_case(b.as_os_str())
}

/// How `folder` is written into the settings: relative to the Toolbox's folder if the two share a folder
/// somewhere above them – then moving that shared folder, with everything in it, keeps the list valid.
/// Otherwise (another drive, or nothing in common but the drive) the full path.
pub fn store_path(base: &Path, folder: &Path) -> String {
    let (b, f): (Vec<Component>, Vec<Component>) = (base.components().collect(), folder.components().collect());
    let common = b.iter().zip(&f).take_while(|(x, y)| same(x, y)).count();
    if !b[..common].iter().any(|c| matches!(c, Component::Normal(_))) {
        return folder.to_string_lossy().into_owned();
    }
    let mut out = PathBuf::new();
    for _ in common..b.len() {
        out.push("..");
    }
    for part in &f[common..] {
        out.push(part);
    }
    if out.as_os_str().is_empty() { ".".into() } else { out.to_string_lossy().into_owned() }
}

/// The folder a stored path means.
pub fn resolve(base: &Path, stored: &str) -> PathBuf {
    let path = Path::new(stored);
    let full = if path.is_absolute() { path.to_path_buf() } else { base.join(path) };
    // `absolute` also takes the `..` out, without asking whether the folders exist.
    std::path::absolute(&full).unwrap_or(full)
}

/// The same file, however the two paths are written.
pub fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => same_folder(a, b),
    }
}

fn same_folder(a: &Path, b: &Path) -> bool {
    let clean = |p: &Path| p.to_string_lossy().trim_end_matches(['\\', '/']).to_lowercase();
    clean(a) == clean(b)
}

// ---------- the list ----------

/// Reads every folder on the list. `old` hands the run state of the programs that were known before over to
/// the new list – and what was seen of their files, if they still lie in the same folder.
pub fn load(settings: &Settings, base: &Path, old: &[Entry]) -> (Vec<Entry>, Vec<Missing>) {
    let (mut programs, mut missing): (Vec<Entry>, Vec<Missing>) = (vec![], vec![]);
    for stored in &settings.programs {
        let folder = resolve(base, stored);
        let lost = |problem| Missing { stored: stored.clone(), folder: folder.clone(), problem };
        match Manifest::read(&folder) {
            // It takes no id: a program with the same one can be on the list. Nothing is written into its folder.
            Ok(Some(found)) if found.manifest.is_script() => missing.push(lost(Problem::Script(found.manifest.name))),
            Ok(Some(found)) => {
                if let Some(first) = programs.iter().find(|e| e.id() == found.manifest.id) {
                    missing.push(lost(Problem::SameId(first.manifest.name.get(i18n::FALLBACK).to_string())));
                    continue;
                }
                let kind = found.manifest.kind();
                let before = old.iter().find(|e| e.id() == found.manifest.id);
                let run = before.map(|e| e.run.clone()).unwrap_or_default();
                let files = before.filter(|e| e.home == found.home).map(|e| e.files.clone()).unwrap_or_default();
                let mut entry = Entry { stored: stored.clone(), folder: folder.clone(), home: found.home, manifest: found.manifest, kind, run, autostart: None, files };
                entry.read_autostart();
                programs.push(entry);
            }
            Ok(None) => missing.push(lost(Problem::NotFound)),
            Err(e) => missing.push(lost(Problem::Broken(e))),
        }
    }
    (programs, missing)
}

/// Two folders hold a program with the same id; only one can be on the list (4.2).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Conflict {
    pub name: Text,
    pub listed: PathBuf,
    pub new: PathBuf,
}

/// What "Add program…" did.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct Added {
    /// Names of the programs that are new on the list.
    pub added: Vec<Text>,
    /// Folders that were on the list already.
    pub known: usize,
    pub conflicts: Vec<Conflict>,
    /// Manifests that could not be read.
    pub broken: Vec<String>,
    /// Names of the scripts found: they never come onto the list.
    #[serde(default)]
    pub scripts: Vec<Text>,
}

/// Is this folder on the list? Goes by the stored lines, not by the programs: a folder that could not be read when the
/// list was loaded is there all the same.
fn is_stored(settings: &Settings, base: &Path, folder: &Path) -> bool {
    settings.programs.iter().any(|stored| same_folder(&resolve(base, stored), folder))
}

/// Adds the program in `folder` – or, if the folder holds none itself, every program one level below it.
pub fn add(settings: &mut Settings, programs: &[Entry], base: &Path, folder: &Path) -> Added {
    let (found, broken) = Manifest::find(folder);
    let mut result = Added { broken, ..Default::default() };
    // Id and folder of everything on the list – including what this very call adds.
    let mut listed: Vec<(String, PathBuf)> = programs.iter().map(|e| (e.id().to_string(), e.folder.clone())).collect();
    for (folder, found) in found {
        if found.manifest.id == OWN_ID {
            continue;
        }
        if found.manifest.is_script() {
            result.scripts.push(found.manifest.name);
            continue;
        }
        if is_stored(settings, base, &folder) {
            result.known += 1;
            continue;
        }
        match listed.iter().find(|(id, _)| id == &found.manifest.id) {
            Some((_, there)) => result.conflicts.push(Conflict { name: found.manifest.name, listed: there.clone(), new: folder }),
            None => {
                settings.programs.push(store_path(base, &folder));
                listed.push((found.manifest.id, folder));
                result.added.push(found.manifest.name);
            }
        }
    }
    result
}

/// The answer to a conflict: this folder takes the place of the one that holds the same program. A script is refused.
pub fn replace(settings: &mut Settings, programs: &[Entry], base: &Path, folder: &Path) -> Result<(), String> {
    let found = Manifest::read(folder)?.ok_or("no program.json")?;
    if found.manifest.is_script() {
        return Err(t!("toast.script", names = found.manifest.name.get(&i18n::language())));
    }
    if let Some(listed) = programs.iter().find(|e| e.id() == found.manifest.id && !same_folder(&e.folder, folder)) {
        settings.programs.retain(|s| s != &listed.stored);
    }
    if !is_stored(settings, base, folder) {
        settings.programs.push(store_path(base, folder));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use kit::autostart::State as Autostart;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("toolbox-library-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(file: PathBuf, text: &str) {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }

    #[test]
    fn only_a_new_toolbox_follows_windows() {
        assert_eq!(Settings::default().theme, "dark");
        let dir = temp("theme");
        let start = |file: Option<&str>| {
            let path = dir.join("settings.json");
            let _ = std::fs::remove_file(&path);
            if let Some(text) = file {
                write(path.clone(), text);
            }
            let loaded = kit::settings::Settings::<Settings>::load(&path);
            loaded.value.at_start(loaded.existed)
        };
        assert_eq!(start(None), Settings { theme: "system".into(), ..Settings::default() });
        for (file, theme) in [
            (r#"{"theme": "dark"}"#, "dark"),
            (r#"{"theme": "light"}"#, "light"),
            (r#"{"theme": "system"}"#, "system"),
            (r#"{"language": "en"}"#, "dark"),
            (r#"{"theme": "pink"}"#, "dark"),
            (r#"{"theme": 5}"#, "dark"),
            ("{ not json", "dark"),
        ] {
            assert_eq!(start(Some(file)).theme, theme, "{file}");
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    /// "Start with Windows" belongs to this copy only if the entry starts it – or an exe that is gone (a moved folder,
    /// repaired at the program's next start).
    #[test]
    fn whose_autostart_entry_it_is() {
        let dir = temp("autostart");
        write(dir.join("P.exe"), "");
        let manifest = Manifest::parse(r#"{"id":"plus","name":"Plus","exe":"P.exe","protocol":1,"background":true}"#).unwrap();
        let mut e = Entry { stored: String::new(), folder: dir.clone(), home: dir.clone(), kind: manifest.kind(), manifest, run: Run::default(), autostart: None, files: Files::default() };
        assert!(e.has_autostart());
        let noted = |state, target: PathBuf| Some(autostart::Entry { state, target: Some(target) });
        assert!(!e.autostart_is_mine(), "nothing noted");
        // Written another way: the same file.
        e.autostart = noted(Autostart::On, dir.join(".").join("P.exe"));
        assert!(e.autostart_is_mine());
        e.autostart = noted(Autostart::DisabledByWindows, dir.join("P.exe"));
        assert!(e.autostart_is_mine(), "switched off by Windows");
        e.autostart = noted(Autostart::On, PathBuf::from(r"C:\No Such Folder\P.exe"));
        assert!(e.autostart_is_mine(), "an exe that is gone counts as this one");
        e.autostart = noted(Autostart::On, std::env::current_exe().unwrap());
        assert!(!e.autostart_is_mine(), "another copy's entry");
        // Only background kit programs have the switch.
        let plain = Manifest::parse(r#"{"id":"s","name":"S","exe":"S.exe","background":true}"#).unwrap();
        let mut plain = Entry { kind: plain.kind(), manifest: plain, autostart: None, ..e.clone() };
        assert!(!plain.has_autostart());
        plain.read_autostart();
        assert_eq!(plain.autostart, None);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn groups_go_by_the_key() {
        let group = |category: &str| {
            let g = Group::of(&serde_json::from_str(category).unwrap());
            (g.key, g.heading.get("de").to_string())
        };
        let is = |key: &str, heading: &str| (key.to_string(), heading.to_string());
        for tools in [r#""""#, r#""General""#, r#""Tools""#, r#"{"de":"Allgemein","en":"General"}"#, r#"{"de":"Werkzeuge","en":"Tools"}"#] {
            assert_eq!(group(tools), is("Tools", "Tools"), "{tools}");
        }
        assert_eq!(group(r#"{"de":"Spiele","en":"Games"}"#).0, Group::GAMES);
        assert_eq!(group(r#""Extras""#).0, Group::EXTRAS);
        assert_eq!(group(r#"{"de":"Musik","en":"Music"}"#), is("Music", "Musik"));
        // The shown text never counts: this one only looks like Tools in German.
        assert_eq!(group(r#"{"de":"Tools","en":"Music"}"#).0, "Music");
        // A window of its own is something only a kit program can be asked for.
        let dir = temp("window");
        for (json, window) in [
            (r#"{"id":"a","name":"A","exe":"A.exe","protocol":1,"window":true}"#, true),
            (r#"{"id":"a","name":"A","exe":"A.exe","protocol":1}"#, false),
            (r#"{"id":"a","name":"A","exe":"A.exe","window":true}"#, false),
        ] {
            write(dir.join("program.json"), json);
            let settings = Settings { programs: vec![dir.to_string_lossy().into_owned()], ..Default::default() };
            assert_eq!(load(&settings, &dir, &[]).0[0].own_window(), window, "{json}");
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    /// What `look` says about a program's files – and that "missing" is only said about a folder that is there.
    #[test]
    fn a_look_at_the_files() {
        let root = temp("files");
        write(root.join("P/program.json"), r#"{"id":"p","name":"P","exe":"P.exe","protocol":1}"#);
        write(root.join("S/program.json"), r#"{"id":"s","name":"S","exe":"bin/S.exe"}"#);
        write(root.join("P/P.exe"), "12345");
        write(root.join("S/bin/S.exe"), "");
        let settings = Settings { programs: vec!["P".into(), "S".into()], ..Default::default() };
        let (mut programs, _) = load(&settings, &root, &[]);
        assert!(programs.iter().all(|e| e.files == Files::default()), "loading looks at nothing");

        let seen = programs[0].look();
        let (time, length) = seen.exe.unwrap();
        assert!(time > 1_700_000_000_000 && length == 5, "{time} {length}");
        assert_eq!(seen, Files { looked: true, exe: seen.exe, ..Default::default() });
        // A plain exe, one folder further down.
        let plain = programs[1].look();
        assert!(plain.exe.is_some_and(|(_, length)| length == 0));
        assert_eq!(plain, Files { looked: true, exe: plain.exe, ..Default::default() });

        write(root.join("P/README.md"), "");
        write(root.join("P/data/log.txt"), "");
        write(root.join("P/data/settings.json"), "{}");
        std::fs::remove_file(root.join("S/bin/S.exe")).unwrap();
        assert_eq!(programs[0].look(), Files { looked: true, exe: seen.exe, start_missing: false, readme: Some(root.join("P/README.md")), log: true, settings: true, ..Default::default() });
        assert!(programs[1].look().start_missing);
        std::fs::remove_file(root.join("P/P.exe")).unwrap();
        let deleted = programs[0].look();
        assert!(deleted.looked && deleted.start_missing && deleted.exe.is_none());

        // Built here, and whose exe Windows starts: the window asks nobody else.
        write(root.join("S/Cargo.toml"), "");
        assert!(programs[1].look().built && !programs[0].look().built);
        let source = |e: &mut Entry| (e.manifest.repository, e.manifest.update_key) = (Some("o/r".into()), Some("k".into()));
        programs.iter_mut().for_each(source);
        assert_eq!(programs[1].updatable(), Updatable::No, "nobody has looked");
        programs[1].files = programs[1].look();
        assert_eq!(programs[1].updatable(), Updatable::Built);
        assert_eq!(Entry { files: programs[0].look(), ..programs[0].clone() }.updatable(), Updatable::Yes);
        let me = std::env::current_exe().unwrap();
        let noted = |target: &Path| Entry { autostart: Some(autostart::Entry { state: Autostart::On, target: Some(target.into()) }), ..programs[0].clone() };
        assert_eq!(noted(&me).look().other_copy, Some(me.clone()));
        assert_eq!(noted(&root.join("P/P.exe")).look().other_copy, None, "its own");
        let away = Entry { home: root.join("Gone"), ..noted(&me) };
        assert_eq!(away.look(), Files { other_copy: Some(me), ..Default::default() }, "also when its folder is gone");

        // Read again, what was seen stays – but not for the same program in another folder.
        programs[0].files = deleted.clone();
        assert_eq!(load(&settings, &root, &programs).0[0].files, deleted);
        write(root.join("Copy/program.json"), r#"{"id":"p","name":"P","exe":"P.exe","protocol":1}"#);
        let moved = Settings { programs: vec!["Copy".into()], ..Default::default() };
        assert_eq!(load(&moved, &root, &programs).0[0].files, Files::default());

        // A folder that cannot be reached: nothing is known, so nothing is missing.
        std::fs::remove_dir_all(root.join("P")).unwrap();
        assert_eq!(programs[0].look(), Files::default());
        programs[0].home = r"\\.\No Such Drive\P".into();
        assert_eq!(programs[0].look(), Files::default());
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn folders_are_remembered_relative_where_it_helps() {
        let base = Path::new(r"E:\Software\Windows Toolbox\Toolbox\dist");
        let cases = [
            (r"E:\Software\Windows Toolbox\Toolbox\programs\hardware_monitor", r"..\programs\hardware_monitor"),
            (r"E:\Software\Windows Toolbox\Last Bastion", r"..\..\Last Bastion"),
            (r"e:\software\Windows Toolbox\Toolbox\dist\programs\x", r"programs\x"),
            (r"E:\Software\Elsewhere\Program", r"..\..\..\Elsewhere\Program"),
            (r"E:\Games\Somewhere", r"E:\Games\Somewhere"),
            (r"D:\Other Drive\Program", r"D:\Other Drive\Program"),
        ];
        for (folder, stored) in cases {
            assert_eq!(store_path(base, Path::new(folder)), stored);
            assert!(same_folder(&resolve(base, stored), Path::new(folder)), "{stored} must lead back to {folder}");
        }
        // Nothing shared but the drive: moving the Toolbox must not make this point somewhere else.
        assert_eq!(store_path(Path::new(r"E:\Toolbox"), Path::new(r"E:\Games\X")), r"E:\Games\X");
    }

    #[test]
    fn invalid_settings_get_their_defaults() {
        let s = Settings { language: "xx".into(), theme: "pink".into(), zoom: 9.0, programs: vec!["a".into()], ..Default::default() }.checked();
        assert_eq!((s.theme.as_str(), s.zoom, s.programs.len()), ("dark", 1.0, 1));
        assert!(i18n::is_language(&s.language));
    }

    #[test]
    fn add_remove_and_the_same_program_twice() {
        let root = temp("add");
        let base = root.join("Toolbox").join("dist");
        write(root.join("Tool/program.json"), r#"{"id":"tool","name":"Tool","exe":"T.exe"}"#);
        write(root.join("Script/program.json"), r#"{"id":"script","name":"Script","run":"a.ps1"}"#);
        write(root.join("Game/dist/program.json"), r#"{"id":"game","name":{"de":"Spiel","en":"Game"},"exe":"Game.exe"}"#);
        write(root.join("Toolbox/dist/program.json"), r#"{"id":"toolbox","name":"Windows Toolbox","exe":"Toolbox.exe"}"#);
        write(root.join("Copy/program.json"), r#"{"id":"game","name":"Game (copy)","exe":"Game.exe"}"#);
        write(root.join("Broken/program.json"), "{");

        // One click on the folder of programs: everything below it, except the Toolbox itself.
        let mut settings = Settings::default();
        let added = add(&mut settings, &[], &base, &root);
        // "Copy" and "Game" hold the same id: the first one found is added, the other one is a conflict to ask about.
        assert_eq!(settings.programs, [r"..\..\Copy", r"..\..\Tool"]);
        assert_eq!((added.added.len(), added.conflicts.len(), added.broken.len()), (2, 1, 1));
        assert_eq!(added.scripts, ["Script".into()], "said, but not on the list");
        assert!(same_folder(&added.conflicts[0].listed, &root.join("Copy")));
        let (programs, missing) = load(&settings, &base, &[]);
        assert_eq!(programs.iter().map(Entry::id).collect::<Vec<_>>(), ["game", "tool"]);
        assert!(missing.is_empty());

        // Should both ever stand in the file, the second one shows as a problem instead of a second entry.
        let mut both = settings.clone();
        both.programs.push(r"..\..\Game".into());
        assert_eq!(load(&both, &base, &[]).1[0].problem, Problem::SameId("Game (copy)".into()));

        // Adding the other copy by itself is the same conflict; the answer replaces the listed one.
        let added = add(&mut settings, &programs, &base, &root.join("Game"));
        assert_eq!((added.added.len(), added.conflicts.len()), (0, 1));
        replace(&mut settings, &programs, &base, &added.conflicts[0].new).unwrap();
        let (programs, missing) = load(&settings, &base, &programs);
        assert!(missing.is_empty());
        let game = programs.iter().find(|e| e.id() == "game").unwrap();
        assert_eq!((game.manifest.name.get("de"), game.kind), ("Spiel", Kind::Exe));
        assert_eq!(game.exe().unwrap(), root.join("Game").join("dist").join("Game.exe"));
        // Adding what is there already changes nothing.
        assert_eq!(add(&mut settings, &programs, &base, &root.join("Game")).known, 1);

        // A folder that disappears stays on the list, as a problem that can be removed.
        std::fs::remove_dir_all(root.join("Game")).unwrap();
        let (programs, missing) = load(&settings, &base, &programs);
        assert_eq!((programs.len(), &missing[0].problem), (1, &Problem::NotFound));
        std::fs::remove_dir_all(&root).ok();
    }

    /// A script on an old list: a folder with a reason, which takes no id. It never comes onto the list again.
    #[test]
    fn a_script_is_no_program() {
        i18n::load(include_str!("../assets/i18n.json"));
        let root = temp("script");
        const RAYMAN: &str = r#"{"id":"rayman","name":{"de":"Rayman (Skript)","en":"Rayman (script)"},"exe":"R.exe","run":"r.ps1","options":{"Pos":{"values":["Left"]}}}"#;
        write(root.join("Script/program.json"), RAYMAN);
        write(root.join("Rayman/program.json"), r#"{"id":"rayman","name":"Rayman","exe":"R.exe"}"#);
        let mut settings = Settings { programs: vec!["Script".into()], ..Default::default() };
        let before = settings.clone();
        let (programs, missing) = load(&settings, &root, &[]);
        assert!(programs.is_empty());
        let [Missing { stored, folder, problem: Problem::Script(name) }] = &missing[..] else { panic!("{missing:?}") };
        assert_eq!((stored.as_str(), folder, name.get("de"), name.get("en")), ("Script", &root.join("Script"), "Rayman (Skript)", "Rayman (script)"));
        let sent = serde_json::to_value(&missing[0]).unwrap();
        assert_eq!(sent["problem"]["problem"], "script");
        assert_eq!(serde_json::from_value::<Missing>(sent).unwrap(), missing[0]);

        // Added again, on the list or not: its name is noted, nothing else.
        for mut list in [settings.clone(), Settings::default()] {
            let as_it_was = list.clone();
            let added = add(&mut list, &programs, &root, &root.join("Script"));
            assert_eq!(added, Added { scripts: vec![name.clone()], ..Default::default() });
            assert_eq!(list, as_it_was);
            let refused = replace(&mut list, &programs, &root, &root.join("Script")).unwrap_err();
            assert!(refused.contains("Rayman (") && refused != "toast.script", "{refused}");
            assert_eq!(list, as_it_was);
        }

        // The program with the same id: no conflict with the script.
        let added = add(&mut settings, &programs, &root, &root);
        assert_eq!((added.added.len(), added.conflicts.len(), added.known, added.scripts.len()), (1, 0, 0, 1));
        assert_eq!(settings.programs, [&before.programs[..], &["Rayman".into()]].concat());
        let (programs, missing) = load(&settings, &root, &[]);
        assert_eq!((programs.len(), missing.len()), (1, 1));
        std::fs::remove_dir_all(&root).ok();
    }

    /// A folder that could not be read when the list was loaded stands on it all the same: it is not stored twice.
    #[test]
    fn an_unreadable_folder_is_stored_only_once() {
        let root = temp("twice");
        const GAME: &str = r#"{"id":"game","name":"Game","exe":"G.exe"}"#;
        write(root.join("Game/program.json"), "{");
        let settings = Settings { programs: vec!["Game".into()], ..Default::default() };
        let (programs, missing) = load(&settings, &root, &[]);
        assert!(programs.is_empty() && matches!(missing[0].problem, Problem::Broken(_)));

        let mut now = settings.clone();
        let added = add(&mut now, &programs, &root, &root.join("Game"));
        assert_eq!((added.broken.len(), added.known, &now), (1, 0, &settings), "still broken");
        // Repaired meanwhile, and nobody has read the list again.
        write(root.join("Game/program.json"), GAME);
        // Written another way it is still the same folder.
        for folder in [root.join("Game"), root.join("GAME"), root.clone()] {
            let added = add(&mut now, &programs, &root, &folder);
            assert_eq!((added.added.len(), added.known, &now), (0, 1, &settings), "{folder:?}");
        }
        replace(&mut now, &programs, &root, &root.join("Game")).unwrap();
        assert_eq!(now, settings);

        // Two folders with the same program on the list, the second one a problem: its folder takes the place of the first
        // without being stored again.
        write(root.join("Copy/program.json"), GAME);
        let mut both = Settings { programs: vec!["Game".into(), "Copy".into()], ..Default::default() };
        let (programs, missing) = load(&both, &root, &[]);
        assert!(matches!(missing[0].problem, Problem::SameId(_)));
        assert_eq!(add(&mut both, &programs, &root, &root.join("Copy")).known, 1);
        replace(&mut both, &programs, &root, &root.join("Copy")).unwrap();
        assert_eq!(both.programs, ["Copy"]);
        // The one that is listed takes its own place.
        let (programs, _) = load(&both, &root, &[]);
        replace(&mut both, &programs, &root, &root.join("Copy")).unwrap();
        assert_eq!(both.programs, ["Copy"]);
        std::fs::remove_dir_all(&root).ok();
    }
}
