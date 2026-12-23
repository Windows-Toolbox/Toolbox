//! What the two roles of `Toolbox.exe` say to each other over the agent's pipe (`windows-toolbox.toolbox`).
//!
//! The first three messages to the agent are public – any program may send them (DESIGN.md 15.1). Everything else
//! is private to this exe and deliberately not part of the protocol programs rely on. Window and agent are the same
//! exe, but not always the same build: `build.ps1` and an update put the running exe aside, and the agent that still runs
//! opens the next window with the new one. So a new field needs `serde(default)`, and a new message must be one the other
//! side can do without (DESIGN.md 15.1).

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::backup::Plan;
use crate::catalog::Offer;
use crate::library::{Added, Library};
use crate::system::Trace;

/// What Windows notifications can be about, each with a switch of its own.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Notify {
    /// What came of a click in the tray menu.
    Answers,
    Alarms,
    /// Crashes of this program, and that it was started again.
    Program(String),
}

/// To the agent.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Ask {
    // ---- public (DESIGN.md 15.1; the same messages as `kit::proto::AgentCommand`) ----
    /// Open the window – on this program's page if given.
    Show {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
    },
    /// A program announces that its workers run.
    Started { id: String },
    /// End the agent – with `all`, every background program first.
    Quit {
        #[serde(default)]
        all: bool,
    },

    // ---- private: the window ----
    /// This connection is the window: send it the library now and on every change.
    Window,
    /// Language, theme or zoom were changed in the window.
    Look { language: String, theme: String, zoom: f32 },
    /// "Add program…": the chosen folder.
    Add { folder: PathBuf },
    /// The answer to a conflict: this folder replaces the listed one that holds the same program.
    Replace { folder: PathBuf },
    /// Take a folder off the list (as it stands in the settings).
    Remove { stored: String },
    /// "Open" for a program with a window of its own: `show` goes to it – or its page opens if it does not run.
    /// (Added 2026-12-22; an agent of 1.0.1 does not know it, see `Library::pid`.)
    Open { id: String },
    Start { id: String },
    Stop { id: String },
    Restart { id: String },
    /// "Start with Windows" switched on or off.
    Autostart { id: String, on: bool },
    /// "Restart the Toolbox" in the settings: the agent ends and starts anew; the programs keep running.
    RestartToolbox,
    /// "Update" on a program's page – `toolbox` (`library::OWN_ID`) is the Toolbox itself.
    Update { id: String },
    /// "Update all" in "Get programs": every program that can be updated, the Toolbox last.
    UpdateAll,
    /// "Get programs": load the signed list from GitHub.
    Catalog,
    /// "Get" on that list: install this program into `programs\<id>\` and put it on the list.
    Get { id: String },
    /// "Restart after a crash" switched on or off for a program.
    RestartAfterCrash { id: String, on: bool },
    /// The Toolbox's own "Start with Windows".
    OwnAutostart { on: bool },
    /// "Show in the Start menu".
    StartMenu { on: bool },
    /// "Export all settings" into this zip; `logins`: with the programs' logins.
    Export {
        file: PathBuf,
        #[serde(default)]
        logins: bool,
    },
    /// "Import settings": what would this zip do? (The answer is `Tell::Plan`.)
    ImportCheck { file: PathBuf },
    /// … and now do it.
    Import { file: PathBuf },
    /// "Clean up" (`everything: false`) or "Uninstall all": what is there? (The answer is `Tell::Traces`.)
    Traces { everything: bool },
    /// Remove these traces – what Clean up listed.
    CleanUp { traces: Vec<Trace> },
    /// "End by force", for a program that did not end when it was asked to (`Library::stuck`). (This and the next three
    /// were added 2026-12-22; an older agent does not know them.)
    ForceEnd { id: String },
    /// "Clear" on the Overview: what was said lately goes, the last crashes stay.
    ClearRecent,
    /// "Got it": the welcome is not shown again.
    Welcomed,
    /// "Download again": the files of a program whose exe is gone.
    Fetch { id: String },
    /// "Check now": is there something newer? Nothing is installed. (This and what follows was added 2026-12-23; an older
    /// agent does not know it.)
    Check,
    /// "Look for updates" switched on or off.
    CheckByItself { on: bool },
    /// This window went into the taskbar, or came back from it.
    Away { on: bool },
    /// One of the switches of "Notifications".
    Notify { what: Notify, on: bool },
    /// What is new in this program was read.
    NewsSeen { id: String },
    /// The Toolbox's own icon in the taskbar, switched on or off.
    OwnIcon { on: bool },
    /// "Copy diagnosis…": the answer is `Tell::Diagnosis`.
    Diagnosis,
    /// Uninstall all: remove every trace, end every program and the Toolbox, open the Toolbox's folder.
    Uninstall,
    #[serde(other)]
    Unknown,
}

/// From the agent to the window.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Tell {
    /// Everything the window shows; sent again on every change.
    Library(Library),
    Toast {
        text: String,
        #[serde(default)]
        error: bool,
    },
    /// What "Add program…" did.
    Added(Added),
    /// The list of "Get programs" – or why it could not be loaded.
    Catalog { offers: Result<Vec<Offer>, String> },
    /// Come to the front – on this program's page if given.
    Show {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
    },
    /// What an import would do – or why the file cannot be imported.
    Plan(Result<Plan, String>),
    /// The settings were imported: the window takes language, theme and zoom from the next library again.
    Imported,
    /// What Clean up or Uninstall all found.
    Traces { everything: bool, traces: Vec<Trace> },
    /// The text to look at and to copy.
    Diagnosis { text: String },
    /// The agent ends; so does the window.
    Bye,
    #[serde(other)]
    Unknown,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::{Entry, Files};
    use crate::recent;
    use crate::versions::Version;
    use kit::proto::AgentCommand;

    /// What programs send (the kit's `AgentCommand`) is what the agent reads.
    #[test]
    fn the_public_messages_are_the_kit_s() {
        let read = |c: AgentCommand| serde_json::from_str::<Ask>(&serde_json::to_string(&c).unwrap()).unwrap();
        assert_eq!(read(AgentCommand::Show { id: None }), Ask::Show { id: None });
        assert_eq!(read(AgentCommand::Show { id: Some("x".into()) }), Ask::Show { id: Some("x".into()) });
        assert_eq!(read(AgentCommand::Started { id: "x".into() }), Ask::Started { id: "x".into() });
        assert_eq!(read(AgentCommand::Quit { all: true }), Ask::Quit { all: true });
        assert_eq!(serde_json::from_str::<Ask>(r#"{"type":"quit"}"#).unwrap(), Ask::Quit { all: false });
        assert_eq!(serde_json::from_str::<Ask>(r#"{"type":"something_newer","x":1}"#).unwrap(), Ask::Unknown);
    }

    #[test]
    fn the_library_travels_as_one_line() {
        let library = Library {
            folder: "C:\\T".into(),
            data: "C:\\T\\data".into(),
            pid: std::process::id(),
            recent: vec![recent::Message { time: 1, at: "2026-12-22 19:31".into(), text: "Two\nlines".into(), error: true }],
            crashes: [("p".to_string(), recent::Crash { time: 1, at: "2026-12-22 19:31".into() })].into(),
            stuck: ["p".to_string()].into(),
            welcome: true,
            awkward_place: true,
            newer: [("p".to_string(), Version { version: "1.2".into(), notes: "Two\nlines".into() })].into(),
            news: [("p".to_string(), Version::default())].into(),
            looked: "2026-12-22 19:31".into(),
            checking: true,
            ..Default::default()
        };
        let line = serde_json::to_string(&Tell::Library(library.clone())).unwrap();
        assert!(!line.contains('\n'));
        assert_eq!(serde_json::from_str::<Tell>(&line).unwrap(), Tell::Library(library));
    }

    /// An option of a script, set by a window from before 2026-12-22: nothing any more, and no reason to hang up.
    #[test]
    fn what_a_window_no_longer_asks_is_unknown() {
        assert_eq!(serde_json::from_str::<Ask>(r#"{"type":"set_option","id":"x","name":"Pos","value":"Left"}"#).unwrap(), Ask::Unknown);
    }

    /// An agent of 1.0.x sends scripts as programs, with a kind of their own and their options. One line that cannot be
    /// read, and the window would be empty.
    #[test]
    fn a_script_of_an_older_agent_is_read() {
        let line = r#"{"type":"library","settings":{"language":"de","theme":"dark","zoom":1.0,"programs":["S","P"],"restart_after_crash":[]},"programs":[
            {"stored":"S","folder":"C:\\S","home":"C:\\S","manifest":{"id":"s","name":"S","version":"","category":"","description":"","run":"s.ps1","launch":"uplay://x","options":{"Pos":{"values":["Left"],"default":"Left","label":null,"value_labels":{}}},"hint":"Words","background":false},
             "kind":"script","options":{"Pos":"Left"},"run":{"running":true,"state":"unknown","text":"","crashed":false,"gave_up":false},"autostart":null},
            {"stored":"P","folder":"C:\\P","home":"C:\\P","manifest":{"id":"p","name":"P","version":"","category":"","description":"","exe":"P.exe","protocol":1,"background":true},
             "kind":"kit","options":{},"run":{"running":false,"state":"unknown","text":"","crashed":false,"gave_up":false},"autostart":null}
        ],"missing":[],"folder":"C:\\T","data":"C:\\T\\data"}"#;
        let Tell::Library(library) = serde_json::from_str(line).unwrap() else { panic!() };
        let [script, program] = &library.programs[..] else { panic!() };
        assert!(script.manifest.is_script() && script.kind == kit::manifest::Kind::Exe && script.exe().is_none());
        assert_eq!((script.run.running, program.id(), program.kind), (Some(true), "p", kit::manifest::Kind::Kit));
        assert_eq!((library.pid, library.updating.len(), library.recent.len(), library.crashes.len(), library.stuck.len()), (0, 0, 0, 0, 0));
        assert!(!library.welcome && !library.awkward_place);
    }

    /// The agent may be of the build before (the head of this file): what it does not send yet has its default.
    #[test]
    fn a_library_of_an_older_agent_is_read() {
        let manifest = kit::manifest::Manifest::parse(r#"{"id":"p","name":"P","exe":"P.exe","protocol":1}"#).unwrap();
        let files = Files { looked: true, start_missing: true, ..Default::default() };
        let entry = Entry { stored: "P".into(), folder: "C:\\P".into(), home: "C:\\P".into(), kind: manifest.kind(), manifest, run: Default::default(), autostart: None, files };
        let mut library = Library { programs: vec![entry], folder: "C:\\T".into(), data: "C:\\T\\data".into(), pid: std::process::id(), ..Default::default() };
        let mut line = serde_json::to_value(Tell::Library(library.clone())).unwrap();
        for field in ["pid", "recent", "crashes", "stuck", "welcome", "awkward_place", "newer", "news", "looked", "checking"] {
            assert!(line.as_object_mut().unwrap().remove(field).is_some(), "{field}");
        }
        assert!(line["programs"][0].as_object_mut().unwrap().remove("files").is_some());
        library.pid = 0;
        library.programs[0].files = Files::default();
        assert_eq!(serde_json::from_value::<Tell>(line.clone()).unwrap(), Tell::Library(library.clone()));
        // `files` of a build that knew fewer of them.
        line["programs"][0]["files"] = serde_json::json!({"looked": true});
        library.programs[0].files.looked = true;
        assert_eq!(serde_json::from_value::<Tell>(line).unwrap(), Tell::Library(library));
    }
}
