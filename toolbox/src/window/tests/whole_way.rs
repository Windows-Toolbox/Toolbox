//! Once through everything the window got on 2026-12-22, as somebody goes who starts the Toolbox for the first time and meets
//! every kind of trouble: the welcome, "Get programs" with what a program needs, one that does not end, one without its exe,
//! a script on an old list, the last messages. Every button is pressed – with the mouse, and again with nothing but Tab and
//! Enter – and the test answers as the agent does. `german.rs` goes the same way by the German names.

use kit::manifest::Text;

use super::*;
use crate::library::Files;

#[derive(Clone, Copy, Debug, PartialEq)]
enum By {
    Mouse,
    Keyboard,
}

/// The way in one language, at the size the window opens with, in the smallest window, and there with the text twice as
/// large.
pub(super) fn at_every_size(language: &str) {
    for by in [By::Mouse, By::Keyboard] {
        for (size, zoom) in [(SIZE, 1.0), (SMALLEST, 1.0), (SMALLEST, 2.0)] {
            Walk::start(language, by, size, zoom).go();
        }
    }
}

#[test]
fn in_english() {
    at_every_size("en");
}

struct Walk {
    h: Window,
    agent: Arc<Conn>,
    by: By,
    at: String,
}

impl Walk {
    fn start(language: &str, by: By, size: [f32; 2], zoom: f32) -> Walk {
        let at = format!("{language}, {by:?}, {size:?} at {zoom}");
        let mut library = Library { welcome: true, awkward_place: true, ..library(vec![]) };
        (library.settings.language, library.settings.zoom) = (language.into(), zoom);
        let (h, agent) = open(&format!("way-{language}-{by:?}-{}-{zoom}", size[0]), size, library, None);
        facts::OPENED.take();
        Walk { h, agent, by, at }
    }

    /// Presses this – the first one, if it stands on the page twice. Whatever is there must be named and in its place.
    fn press(&mut self, role: Role, name: &str) {
        let (h, at) = (&mut self.h, format!("{}: {name:?}", self.at));
        look_over(h, &at);
        let node = |h: &Window| h.query_all_by_role_and_label(role, name).next().unwrap_or_else(|| panic!("{at} is not there")).accesskit_node().locate().0;
        match self.by {
            By::Mouse => {
                h.query_all_by_role_and_label(role, name).next().unwrap_or_else(|| panic!("{at} is not there")).scroll_to_me();
                h.run_steps(8);
                h.query_all_by_role_and_label(role, name).next().unwrap().click();
            }
            By::Keyboard => {
                let target = node(h);
                let mut presses = 0;
                while tab(h) != Some(target) {
                    presses += 1;
                    assert!(presses < 200, "{at}: Tab never comes to it");
                }
                h.key_press(egui::Key::Enter);
            }
        }
        h.run_steps(8);
    }

    fn button(&mut self, name: &str) {
        self.press(Role::Button, name);
    }

    /// A row of the bar at the left.
    fn go_to(&mut self, name: &str) {
        self.press(Role::Tab, name);
    }

    /// What the window has sent – this next, and nothing before it.
    fn sent(&self, ask: Ask) {
        assert_eq!(self.agent.read::<Ask>(), Some(ask), "{}", self.at);
    }

    fn says(&self, text: &str) -> bool {
        says(&self.h, text)
    }

    #[track_caller]
    fn check(&self, is: bool, what: &str) {
        assert!(is, "{}: {what}", self.at);
    }

    fn has(&self, name: &str) -> bool {
        self.h.query_all_by_role_and_label(Role::Button, name).next().is_some()
    }

    /// "Page ›" of the line that says `text`: it stands above the program's card.
    fn follow_line(&mut self, text: &str, name: &str) {
        self.check(self.says(text), text);
        self.press(Role::Link, &format!("{name}: {}", t!("home.page")));
    }

    fn go(mut self) {
        self.welcome();
        self.get_programs();
        self.change_to_trouble();
        self.stuck();
        self.missing_exe();
        self.script();
        self.recently();
        // Nothing was sent that is not named above.
        self.h.state().ask(Ask::Window);
        self.sent(Ask::Window);
    }

    fn welcome(&mut self) {
        for id in ["welcome.first.title", "welcome.clock.title", "welcome.close.title", "welcome.place.title"] {
            self.check(self.says(&i18n::text(id)), id);
        }
        self.button(&t!("gear.tray.open"));
        assert_eq!(facts::OPENED.take(), [Path::new("ms-settings:taskbar")], "{}", self.at);
        self.button(&t!("welcome.done"));
        self.sent(Ask::Welcomed);
        change(&mut self.h, |l| l.welcome = false);
        self.check(!self.has(&t!("welcome.done")) && !self.says(&t!("welcome.clock.title")) && self.says(&t!("welcome.title")), "the welcome is over");
    }

    fn get_programs(&mut self) {
        self.button(&t!("get.open"));
        self.sent(Ask::Catalog);
        assert_eq!(self.h.state().place, Place::Get, "{}", self.at);
        // The list as it is in this repo, read from the file.
        let list = crate::catalog::parse(include_bytes!("../../../../programs.json"), include_str!("../../../../programs.json.sig"), kit::update::KEY).unwrap();
        lock(&self.h.state().shared).catalog = Some(Ok(list));
        self.h.run_steps(4);
        for id in ["need.admin", "need.steam", "need.discord", "need.setup", "need.claude"] {
            self.check(self.says(&i18n::text(id)), id);
        }
        self.button(&format!("Discord Plus: {}", t!("get.button")));
        self.sent(Ask::Get { id: "discord_plus".into() });
        change(&mut self.h, |l| drop(l.updating.insert("discord_plus".into(), Updating::Checking)));
        self.check(!self.has(&format!("Discord Plus: {}", t!("get.button"))) && self.says(&t!("update.checking")), "its step stands there");
        change(&mut self.h, |l| l.updating.clear());
    }

    /// One program hangs and only serves its page, so it is shown as not running; one has lost its exe; a folder holds a
    /// script.
    fn change_to_trouble(&mut self) {
        let json = |id: &str, name: &str| format!(r#"{{"id":"{id}","name":"{name}","version":"1.0","exe":"{name}.exe","protocol":1,"background":true,"repository":"o/r","update_key":"k"}}"#);
        let stopped = || Run { running: Some(false), ..Default::default() };
        let files = |start_missing| Files { looked: true, log: true, settings: true, start_missing, ..Default::default() };
        let hung = Entry { files: files(false), ..entry("C:\\Nowhere\\Hung", &json("way_hung", "Hung"), stopped()) };
        let lost = Entry { files: files(true), ..entry("C:\\Nowhere\\Lost", &json("way_lost", "Lost"), stopped()) };
        let script = Text::PerLanguage([("de".to_string(), "Altes Skript".to_string()), ("en".to_string(), "Old script".to_string())].into());
        change(&mut self.h, |l| {
            l.programs = vec![lost, hung];
            l.missing = vec![Missing { stored: "..\\Old".into(), folder: "C:\\Old".into(), problem: Problem::Script(script) }];
            l.stuck = ["way_hung".to_string()].into();
            l.crashes = [("way_lost".to_string(), Crash { time: 1, at: "2026-12-22 19:31".into() })].into();
            // The same words as the line under "Needs attention".
            l.recent = vec![message(&t!("toast.did_not_stop", name = "Hung"))];
        });
    }

    fn stuck(&mut self) {
        let force = t!("kit.frame.force");
        self.go_to(&t!("place.overview"));
        self.check(!self.has(&clear()), "its only message stands above already");
        // The most urgent of the two programs, although it is the second on the list.
        self.follow_line(&t!("toast.did_not_stop", name = "Hung"), "Hung");
        assert_eq!(self.h.state().place, program_page("way_hung"), "{}", self.at);
        self.check(self.says(&t!("kit.frame.stopped")) && self.says(&t!("kit.frame.stuck", name = "Hung")), "the page says the same");
        self.button(&force);
        self.sent(Ask::ForceEnd { id: "way_hung".into() });
        change(&mut self.h, |l| {
            l.stuck.clear();
            l.recent.insert(0, message(&t!("toast.forced", name = "Hung")));
        });
        self.check(!self.has(&force), "it has ended");
        self.go_to(&t!("place.overview"));
        self.check(self.says(&t!("toast.forced", name = "Hung")) && self.says(&t!("toast.did_not_stop", name = "Hung")), "now both are among the last messages");
    }

    fn missing_exe(&mut self) {
        let fetch = t!("kit.frame.fetch");
        self.follow_line(&t!("kit.frame.missing", file = "C:\\Nowhere\\Lost\\Lost.exe"), "Lost");
        assert_eq!(self.h.state().place, program_page("way_lost"), "{}", self.at);
        self.check(self.says(&t!("kit.frame.missing.why")) && self.says(&t!("kit.frame.last_crash", at = "2026-12-22 19:31")), "why, and when it crashed last");
        self.button(&fetch);
        self.sent(Ask::Fetch { id: "way_lost".into() });
        change(&mut self.h, |l| drop(l.updating.insert("way_lost".into(), Updating::Downloading("1.0".into()))));
        self.check(!self.has(&fetch) && self.says(&t!("update.downloading", version = "1.0")), "its step stands there");
        change(&mut self.h, |l| {
            l.updating.clear();
            l.programs[0].files.start_missing = false;
        });
        self.check(!self.has(&fetch) && self.has(&t!("kit.frame.start")), "it is back");
    }

    /// The folder and its ✕, in both places that name it.
    fn script(&mut self) {
        let sentence = t!("gear.problem.script", name = if i18n::language() == "de" { "Altes Skript" } else { "Old script" });
        let remove = format!("C:\\Old: {}", t!("page.remove"));
        self.go_to(&t!("place.settings"));
        let folded = t!("settings.developer");
        let role = things(&self.h).into_iter().find(|t| t.name == folded).unwrap_or_else(|| panic!("{}: no {folded:?}", self.at)).role;
        self.press(role, &folded);
        self.h.run_steps(30);
        for place in ["place.settings", "place.overview"] {
            if place == "place.overview" {
                self.go_to(&i18n::text(place));
            }
            self.check(self.says(&sentence), place);
            self.button(&remove);
            self.sent(Ask::Remove { stored: "..\\Old".into() });
        }
        change(&mut self.h, |l| l.missing.clear());
        self.check(!self.says(&sentence) && !self.says(&t!("home.attention").to_uppercase()), "nothing needs attention any more");
    }

    fn recently(&mut self) {
        self.button(&clear());
        self.sent(Ask::ClearRecent);
        change(&mut self.h, |l| l.recent.clear());
        self.check(!self.has(&clear()) && !self.says(&t!("toast.forced", name = "Hung")), "the section is gone");
    }
}

/// What a screen reader calls the button.
fn clear() -> String {
    format!("{}: {}", t!("home.recent"), t!("home.recent.clear"))
}

fn message(text: &str) -> Message {
    Message { time: 1, at: "2026-12-22 19:31".into(), text: text.into(), error: true }
}
