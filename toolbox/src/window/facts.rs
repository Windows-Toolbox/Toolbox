//! Between the list and the kit's frame: what the frame has to know about a program (`Known`), and what a click in
//! it means (`act`).

use std::cell::OnceCell;
use std::path::PathBuf;

use kit::ui::frame::{self, Event, Facts, PageState, Paths};

use super::*;

/// What is known about one program, with the texts the frame's `Facts` only borrow.
pub(super) struct Known<'a> {
    entry: &'a Entry,
    language: String,
    step: Option<String>,
    /// `usual_steps`, put into words only for the program that is shown.
    steps: OnceCell<Vec<String>>,
    start_link: Option<String>,
    exe: Option<PathBuf>,
    missing: Option<PathBuf>,
    log: PathBuf,
    settings_file: PathBuf,
    own_window: bool,
}

impl<'a> Known<'a> {
    /// `older_agent`: it does not know "Open" (`Ask::Open`), so the main button stays "Stop".
    pub fn of(entry: &'a Entry, library: &Library, older_agent: bool) -> Self {
        let target = entry.start_target();
        Self {
            entry,
            language: i18n::language(),
            step: library.updating.get(entry.id()).map(step_text),
            steps: OnceCell::new(),
            start_link: entry.manifest.launch.clone().or_else(|| target.as_ref().map(|t| t.to_string_lossy().into_owned())),
            exe: entry.exe(),
            missing: target.filter(|_| entry.files.start_missing),
            log: entry.log(),
            settings_file: crate::backup::settings_file(entry),
            own_window: entry.own_window() && !older_agent,
        }
    }

    /// Everything but the page. Status and main button are complete – they are all that the side bar and the Overview
    /// need, for every program and in every frame; nothing here looks at a disk.
    pub fn facts(&self) -> Facts<'_> {
        let (entry, m) = (self.entry, &self.entry.manifest);
        let run = &entry.run;
        Facts {
            id: entry.id(),
            name: m.name.get(&self.language),
            description: m.description.get(&self.language),
            version: &m.version,
            exe: self.exe.as_deref(),
            stamp: entry.files.exe,
            kind: match entry.kind {
                Kind::Kit => frame::Kind::Kit,
                Kind::Script => frame::Kind::Script,
                Kind::Exe => frame::Kind::Exe,
            },
            run: match run.running {
                Some(true) => frame::Run::Running,
                _ if run.gave_up => frame::Run::GaveUp,
                _ if run.crashed => frame::Run::Crashed,
                _ => frame::Run::Stopped,
            },
            health: run.state,
            status: &run.text,
            step: self.step.as_deref(),
            start_label: m.button.as_ref().map_or("", |b| b.get(&self.language)),
            start_link: self.start_link.as_deref(),
            own_window: self.own_window,
            background: m.background,
            missing: self.missing.as_deref(),
            folder: true,
            log: entry.files.log,
            settings_file: entry.files.settings,
            readme: entry.files.readme.is_some(),
            paths: Paths { folder: Some(&entry.folder), log: Some(&self.log), settings_file: Some(&self.settings_file), readme: entry.files.readme.as_deref() },
            ..Default::default()
        }
    }

    /// With what only the program's own page shows: updates and the switches.
    pub fn on_page(&self, library: &Library, page: PageState) -> Facts<'_> {
        let updatable = self.entry.updatable();
        // Also before anybody has looked where it lies: the head would else change when that is known.
        let steps = updatable != Updatable::Built && self.entry.target().has_source();
        Facts {
            steps: if steps { self.steps.get_or_init(usual_steps) } else { &[] },
            // One update at a time.
            can_update: updatable == Updatable::Yes && library.updating.is_empty(),
            update_waits: updatable == Updatable::Yes && !library.updating.is_empty(),
            built_here: updatable == Updatable::Built,
            autostart: self.entry.has_autostart().then(|| autostart(self.entry)),
            restart_after_crash: self.entry.restart_after_crash(&library.settings),
            page,
            ..self.facts()
        }
    }
}

/// Whom Windows starts, as far as somebody has looked (`Files::other_copy`): the drawing thread asks no disk.
fn autostart(entry: &Entry) -> frame::Autostart {
    let Some(kit::autostart::Entry { state, target: Some(target) }) = &entry.autostart else { return frame::Autostart::Off };
    match state {
        Autostart::Off => frame::Autostart::Off,
        _ if entry.files.other_copy.as_ref() == Some(target) => frame::Autostart::OtherCopy(target.display().to_string()),
        Autostart::On => frame::Autostart::On,
        Autostart::DisabledByWindows => frame::Autostart::OffByWindows,
    }
}

/// How far an update is, in words.
pub(super) fn step_text(step: &Updating) -> String {
    match step {
        Updating::Checking => t!("update.checking"),
        Updating::Downloading(version) => t!("update.downloading", version = version),
        Updating::Installing(version) => t!("update.installing", version = version),
    }
}

/// Every step in words, with a version as long as they usually are: the room that is kept for them.
pub(super) fn usual_steps() -> Vec<String> {
    [Updating::Checking, Updating::Downloading("10.10.10".into()), Updating::Installing("10.10.10".into())].iter().map(step_text).collect()
}

/// What a click in the frame of a program does.
#[derive(Debug, PartialEq)]
pub(super) enum Act {
    Ask(Ask),
    /// Open this file or folder.
    Open(PathBuf),
    /// Look for the program's page again.
    Retry,
}

/// `None`: there is nothing to open.
pub(super) fn act(entry: &Entry, event: Event) -> Option<Act> {
    let id = entry.id().to_string();
    Some(match event {
        Event::Start => Act::Ask(Ask::Start { id }),
        Event::Stop => Act::Ask(Ask::Stop { id }),
        Event::Restart => Act::Ask(Ask::Restart { id }),
        Event::Open => Act::Ask(Ask::Open { id }),
        Event::Update => Act::Ask(Ask::Update { id }),
        Event::Remove => Act::Ask(Ask::Remove { stored: entry.stored.clone() }),
        Event::Autostart(on) => Act::Ask(Ask::Autostart { id, on }),
        Event::RestartAfterCrash(on) => Act::Ask(Ask::RestartAfterCrash { id, on }),
        Event::Folder => Act::Open(entry.folder.clone()),
        Event::Log => Act::Open(entry.log()),
        Event::SettingsFile => Act::Open(crate::backup::settings_file(entry)),
        Event::Readme => Act::Open(entry.files.readme.clone()?),
        Event::Retry => Act::Retry,
    })
}

impl App {
    /// `Known` for this window: an agent of an older build cannot open windows.
    pub(super) fn known<'a>(&self, entry: &'a Entry, library: &Library) -> Known<'a> {
        Known::of(entry, library, self.older_agent == Some(true))
    }

    /// Does what a click in the frame of `entry` means.
    pub(super) fn act(&self, entry: &Entry, event: Event) {
        match act(entry, event) {
            Some(Act::Ask(ask)) => {
                if matches!(ask, Ask::Open { .. }) {
                    // The click happened here. Only who has the right to come to the front can pass it on: this process
                    // to the agent, the agent to the program.
                    unsafe { AllowSetForegroundWindow(ASFW_ANY) };
                }
                self.ask(ask);
            }
            Some(Act::Open(path)) => open(path),
            Some(Act::Retry) => lock(&self.shared).page.retry(),
            None => {}
        }
    }
}

#[cfg(not(test))]
fn open(path: PathBuf) {
    process::open(&path.to_string_lossy());
}

/// A test opens nothing on the PC it runs on; it asks what would have been opened (`OPENED`).
#[cfg(test)]
fn open(path: PathBuf) {
    OPENED.with_borrow_mut(|o| o.push(path));
}

#[cfg(test)]
thread_local! {
    pub(super) static OPENED: std::cell::RefCell<Vec<PathBuf>> = const { std::cell::RefCell::new(vec![]) };
}

#[cfg(test)]
mod tests {
    use super::super::tests::{entry, library};
    use super::*;
    use crate::library::{Files, Run};

    const DEMO: &str = r#"{"id":"demo","name":{"de":"Name","en":"Name"},"version":"1.2","description":"Words","exe":"D.exe","protocol":1,"background":true,"window":true}"#;

    fn demo(run: Run) -> Entry {
        entry("C:\\Nowhere\\Demo", DEMO, run)
    }

    #[test]
    fn the_run_states() {
        let run = |running, crashed, gave_up| {
            let e = demo(Run { running, crashed, gave_up, ..Default::default() });
            Known::of(&e, &library(vec![]), false).facts().run
        };
        assert_eq!(run(None, false, false), frame::Run::Stopped);
        assert_eq!(run(Some(false), false, false), frame::Run::Stopped);
        assert_eq!(run(Some(true), false, false), frame::Run::Running);
        assert_eq!(run(Some(false), true, false), frame::Run::Crashed);
        assert_eq!(run(Some(false), true, true), frame::Run::GaveUp);
    }

    /// A file is missing only if somebody looked and did not find it.
    #[test]
    fn the_missing_file() {
        let mut e = demo(Run::default());
        let exe = PathBuf::from("C:\\Nowhere\\Demo\\D.exe");
        assert_eq!(Known::of(&e, &library(vec![]), false).facts().missing, None);
        e.files = Files { looked: true, start_missing: true, ..Default::default() };
        assert_eq!(Known::of(&e, &library(vec![]), false).facts().missing, Some(exe.as_path()));
        let mut script = entry("C:\\Nowhere\\S", r#"{"id":"s","name":"S","run":"s.ps1"}"#, Run::default());
        script.files = e.files.clone();
        assert_eq!(Known::of(&script, &library(vec![]), false).facts().missing, Some(Path::new("C:\\Nowhere\\S\\s.ps1")));
    }

    #[test]
    fn an_older_agent_cannot_open_a_window() {
        let e = demo(Run::default());
        assert!(Known::of(&e, &library(vec![]), false).facts().own_window);
        assert!(!Known::of(&e, &library(vec![]), true).facts().own_window);
    }

    #[test]
    fn whom_windows_starts() {
        use kit::autostart::Entry as Noted;
        // This exe is there and is not the program's – but only what the agent has seen counts, nobody looks here.
        let me = std::env::current_exe().unwrap();
        let old = PathBuf::from("C:\\Nowhere\\Old\\D.exe");
        let says = |state, target: Option<&PathBuf>, other: Option<&PathBuf>| {
            let files = Files { other_copy: other.cloned(), ..Default::default() };
            let e = Entry { autostart: Some(Noted { state, target: target.cloned() }), files, ..demo(Run::default()) };
            Known::of(&e, &library(vec![]), false).on_page(&library(vec![]), PageState::Loading).autostart
        };
        assert_eq!(says(Autostart::Off, None, None), Some(frame::Autostart::Off));
        // Seen for another entry: that says nothing about this one.
        for other in [None, Some(&old)] {
            assert_eq!(says(Autostart::On, Some(&me), other), Some(frame::Autostart::On));
            assert_eq!(says(Autostart::DisabledByWindows, Some(&me), other), Some(frame::Autostart::OffByWindows));
        }
        for state in [Autostart::On, Autostart::DisabledByWindows] {
            assert_eq!(says(state, Some(&me), Some(&me)), Some(frame::Autostart::OtherCopy(me.display().to_string())));
        }
        let plain = entry("C:\\Nowhere\\G", r#"{"id":"g","name":"G","exe":"G.exe"}"#, Run::default());
        assert_eq!(Known::of(&plain, &library(vec![]), false).on_page(&library(vec![]), PageState::NotNeeded).autostart, None);
    }

    /// Only one update at a time; while another one is under way the entry waits.
    #[test]
    fn what_can_be_updated() {
        let mut e = demo(Run::default());
        let mut library = library(vec![]);
        let can = |e: &Entry, library: &Library| {
            let known = Known::of(e, library, false);
            let facts = known.on_page(library, PageState::Here);
            assert_eq!(facts.steps.len(), if e.manifest.repository.is_some() { 3 } else { 0 }, "the room for them is kept all the time");
            (facts.can_update, facts.update_waits, facts.step.is_some())
        };
        assert_eq!(can(&e, &library), (false, false, false), "it names no source");
        e.manifest.repository = Some("o/r".into());
        e.manifest.update_key = Some(kit::update::KEY.into());
        assert_eq!(can(&e, &library), (false, false, false), "nobody has looked where it lies");
        // This repo's own `toolbox` folder holds a Cargo.toml – but nobody looks here, the agent has.
        e.home = env!("CARGO_MANIFEST_DIR").into();
        e.files.looked = true;
        assert_eq!(can(&e, &library), (true, false, false));
        library.updating.insert("other".into(), Updating::Checking);
        assert_eq!(can(&e, &library), (false, true, false));
        library.updating.insert("demo".into(), Updating::Checking);
        assert_eq!(can(&e, &library), (false, true, true));
        e.files.built = true;
        let known = Known::of(&e, &library, false);
        let facts = known.on_page(&library, PageState::Here);
        assert!(facts.built_here && !facts.can_update && !facts.update_waits && facts.steps.is_empty());
    }

    #[test]
    fn what_every_click_means() {
        let mut e = demo(Run::default());
        e.home = "C:\\Nowhere\\Demo\\dist".into();
        let id = || "demo".to_string();
        let expected = [
            (Event::Start, Act::Ask(Ask::Start { id: id() })),
            (Event::Stop, Act::Ask(Ask::Stop { id: id() })),
            (Event::Restart, Act::Ask(Ask::Restart { id: id() })),
            (Event::Open, Act::Ask(Ask::Open { id: id() })),
            (Event::Update, Act::Ask(Ask::Update { id: id() })),
            (Event::Remove, Act::Ask(Ask::Remove { stored: "C:\\Nowhere\\Demo".into() })),
            (Event::Autostart(true), Act::Ask(Ask::Autostart { id: id(), on: true })),
            (Event::RestartAfterCrash(false), Act::Ask(Ask::RestartAfterCrash { id: id(), on: false })),
            (Event::Folder, Act::Open("C:\\Nowhere\\Demo".into())),
            (Event::Log, Act::Open("C:\\Nowhere\\Demo\\dist\\data\\log.txt".into())),
            (Event::SettingsFile, Act::Open("C:\\Nowhere\\Demo\\dist\\data\\settings.json".into())),
            (Event::Retry, Act::Retry),
        ];
        for (event, what) in expected {
            assert_eq!(act(&e, event), Some(what));
        }
        assert_eq!(act(&e, Event::Readme), None, "there is none");
        e.files.readme = Some("C:\\Nowhere\\Demo\\README.md".into());
        assert_eq!(act(&e, Event::Readme), Some(Act::Open("C:\\Nowhere\\Demo\\README.md".into())));
    }
}
