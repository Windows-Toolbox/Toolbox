//! Kit Demo – the smallest kit program: one switch, one slider, one live status line, a few buttons. It shows a
//! whole program on one screen, and the kit's tests talk to it (`tests\chain.rs`). Its page also shows the tabs,
//! button looks and error message that no other program uses yet, so they can be seen and tried.
//!
//! What is *not* here is the point: no pipe code, no loading or saving, no single-instance check, no manifest –
//! all of that is the kit's job (DESIGN.md 5).
#![windows_subsystem = "windows"]

use kit::app::{self, Program};
use kit::page::{Builder, Tile};
use kit::proto::{Health, MenuEntry, Status, Tray};
use kit::t;
use serde::{Deserialize, Serialize};

/// The settings. A new setting = one field here + one line in `page`.
#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
struct Settings {
    /// seconds between two readings
    rate: f64,
    /// a switch: off unless switched on (opt-in)
    warn_hot: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self { rate: 1.0, warn_hot: false }
    }
}

struct Demo {
    count: u64,
    running: bool,
    settings: Settings,
}

impl Demo {
    /// The "measured" value: wanders between 45 and 64.
    fn value(&self) -> u64 {
        45 + (self.count * 7) % 20
    }

    fn health(&self) -> Health {
        if self.settings.warn_hot && self.value() >= 60 { Health::Warn } else { Health::Ok }
    }
}

/// Waits as long as this environment variable says, in milliseconds – for the kit's tests of the end (`tests\chain.rs`). Only
/// in their sandbox.
fn slow(variable: &str) {
    if in_test()
        && let Some(ms) = std::env::var(variable).ok().and_then(|v| v.parse().ok())
    {
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }
}

fn in_test() -> bool {
    !kit::ipc::sandbox().is_empty()
}

impl Program for Demo {
    type Settings = Settings;
    const META: kit::Meta = kit::meta!();

    fn page(&self, p: &mut Builder, _s: &Settings) {
        p.tab("content", t!("page.readings"), true, |p| {
            if self.running {
                p.status(t!("page.reading", value = self.value(), count = self.count), self.health());
            } else {
                p.text(t!("page.stopped"));
            }
            p.slider(t!("page.rate"), "rate", 0.5, 5.0, 0.5, "s");
            p.switch(t!("page.warn_hot"), "warn_hot");
            p.buttons(|b| {
                b.button(t!("page.reset"), "reset");
            });
        });
        p.tab("more", t!("page.more"), true, |p| {
            let tile = |caption: String, value: u64| Tile { caption, value: value.to_string(), ..Tile::default() };
            p.tiles(vec![tile(t!("page.value"), self.value()), tile(t!("page.count"), self.count)]);
            p.buttons(|b| {
                b.primary(t!("page.measure"), "measure");
                b.link(t!("page.folder"), "folder");
                b.danger(t!("page.clear"), "clear", t!("page.clear.ask"));
            });
            // Wrong on purpose: `rate` is a number, so the kit refuses this text – the only way to see an error toast,
            // because the toast of an action never is one.
            p.choice(t!("page.error"), "rate", &[("fast", t!("page.error.send"))]);
        });
        p.tab("about", t!("page.about"), false, |p| {
            p.text(t!("page.about.demo"));
            p.text(t!("page.about.error"));
        });
    }

    fn status(&self, running: bool) -> Status {
        Status { running, state: self.health(), text: if running { t!("status.value", value = self.value()) } else { String::new() } }
    }

    fn tray(&self) -> Tray {
        Tray { line: t!("status.value", value = self.value()), menu: vec![MenuEntry { label: t!("page.reset"), action: "reset".into() }], live: vec![] }
    }

    fn applied(&mut self, s: &Settings) {
        self.settings = s.clone();
    }

    fn action(&mut self, name: &str, _s: &mut Settings) -> Option<String> {
        match name {
            // The plain button and the red one: the same, only the red one asks first (the kit does the asking).
            "reset" | "clear" => {
                self.count = 0;
                Some(t!("toast.reset"))
            }
            "measure" => {
                self.count += 1;
                Some(t!("page.reading", value = self.value(), count = self.count))
            }
            "folder" => {
                // It only exists once something was saved.
                let dir = app::data_dir();
                let _ = std::fs::create_dir_all(&dir);
                kit::process::open(&dir.to_string_lossy());
                None
            }
            // What a crash leaves in the log.
            "test_panic" if in_test() => panic!("a test asked for it"),
            _ => None,
        }
    }

    fn shutdown(&mut self) {
        if in_test() {
            use std::io::Write;
            let file = std::fs::OpenOptions::new().create(true).append(true).open(app::data_dir().join("shutdown.txt"));
            let _ = file.and_then(|mut f| f.write_all(b"called\n"));
        }
        slow("KIT_DEMO_SHUTDOWN_MS");
    }
}

fn main() {
    kit::texts!();
    let demo = Demo { count: 0, running: false, settings: Settings::default() };
    app::run(demo, |rt| {
        loop {
            // While the program only serves its page, the worker sleeps here.
            rt.wait_running();
            rt.with(|d, _| d.running = true);
            rt.changed();
            while rt.running() {
                let rate = rt.with(|d, _| d.settings.rate);
                // Not `thread::sleep`: a changed rate, a pressed button or Stop end the pause at once.
                let started = std::time::Instant::now();
                rt.sleep(std::time::Duration::from_secs_f64(rate.clamp(0.1, 10.0)));
                if started.elapsed().as_secs_f64() < rate.clamp(0.1, 10.0) {
                    continue;
                }
                rt.with(|d, _| d.count += 1);
                rt.changed();
            }
            slow("KIT_DEMO_WORK_END_MS");
            rt.with(|d, _| d.running = false);
            rt.changed();
            // What a program saves when its work ends – Quit waits for it (tests/chain.rs).
            let count = rt.with(|d, _| d.count);
            let _ = std::fs::write(app::data_dir().join("work_ended.txt"), count.to_string());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use kit::page::{ActionButton, Block, ButtonLook, Page};

    fn demo() -> Demo {
        Demo { count: 3, running: true, settings: Settings::default() }
    }

    fn page() -> Page {
        let settings = serde_json::to_value(Settings::default()).unwrap();
        let mut b = Builder::new(&settings);
        demo().page(&mut b, &Settings::default());
        b.finish()
    }

    /// The tabs in their order: id, open, blocks.
    fn tabs(page: &Page) -> Vec<(&str, bool, &[Block])> {
        page.blocks
            .iter()
            .map(|b| match b {
                Block::Section { tab, open, blocks, .. } => (tab.as_str(), *open, blocks.as_slice()),
                other => panic!("outside the tabs: {other:?}"),
            })
            .collect()
    }

    fn buttons(page: &Page) -> Vec<&ActionButton> {
        let blocks = tabs(page).into_iter().flat_map(|(_, _, blocks)| blocks);
        blocks.filter_map(|b| if let Block::Buttons { buttons } = b { Some(buttons) } else { None }).flatten().collect()
    }

    /// Every key the page names is a field of the settings (DESIGN.md 13) – one line per program.
    #[test]
    fn page_keys_are_settings() {
        kit::page::check_keys::<Settings>(|p| demo().page(p, &Settings::default())).unwrap();
    }

    /// Every text id used in the code exists, in every language.
    #[test]
    fn texts_are_complete() {
        kit::i18n::check_ids(env!("CARGO_MANIFEST_DIR")).unwrap();
    }

    /// The page as data, without a window: which blocks, which values.
    #[test]
    fn the_page() {
        kit::texts!();
        kit::i18n::set_language("en");
        let settings = serde_json::json!({"rate": 2.5, "warn_hot": true});
        let mut b = Builder::new(&settings);
        demo().page(&mut b, &Settings::default());
        let page = serde_json::to_value(b.finish()).unwrap();
        let blocks = &page["blocks"][0]["blocks"];
        assert_eq!(page["blocks"][0]["title"], "Readings");
        assert_eq!(blocks[0]["type"], "status");
        assert_eq!((&blocks[1]["type"], &blocks[1]["value"]), (&"slider".into(), &2.5.into()));
        assert_eq!(blocks[2]["value"], true);
        assert_eq!(blocks[3]["buttons"][0]["action"], "reset");
    }

    #[test]
    fn the_page_has_tabs() {
        let page = page();
        let order: Vec<_> = tabs(&page).iter().map(|(id, open, _)| (*id, *open)).collect();
        assert_eq!(order, [("content", true), ("more", true), ("about", false)]);
    }

    /// One button of each look. Only the red one asks: the plain `reset` runs at once, as it always did.
    #[test]
    fn a_button_of_each_look() {
        let page = page();
        let buttons = buttons(&page);
        let with = |look: ButtonLook| buttons.iter().filter(|b| b.look == look).map(|b| (b.action.as_str(), !b.confirm.is_empty())).collect::<Vec<_>>();
        assert_eq!(with(ButtonLook::Plain), [("reset", false)]);
        assert_eq!(with(ButtonLook::Primary), [("measure", false)]);
        assert_eq!(with(ButtonLook::Link), [("folder", false)]);
        assert_eq!(with(ButtonLook::Danger), [("clear", true)]);
    }

    #[test]
    fn the_red_button_resets_only_the_counter() {
        let mut d = demo();
        let mut s = Settings { rate: 2.5, warn_hot: true };
        d.applied(&s);
        assert!(d.action("clear", &mut s).is_some());
        assert_eq!((d.count, d.running), (0, true));
        assert_eq!((s.rate, s.warn_hot), (2.5, true));
        assert_eq!((d.settings.rate, d.settings.warn_hot), (2.5, true));
    }

    /// The choice that shows an error toast does so because the kit refuses its value.
    #[test]
    fn the_error_choice_is_refused() {
        let page = page();
        let choices: Vec<_> = tabs(&page)[1].2.iter().filter_map(|b| if let Block::Choice { key, options, .. } = b { Some((key, options)) } else { None }).collect();
        let [(key, options)] = choices[..] else { panic!("one choice, not {choices:?}") };
        assert_eq!((key.as_str(), options.len(), &options[0].value), ("rate", 1, &"fast".into()));
        assert!(kit::page::apply_set(&Settings::default(), key, options[0].value.clone()).is_err());
        assert!(kit::page::apply_set(&Settings::default(), key, 2.0.into()).is_ok(), "the key itself is fine");
    }
}
