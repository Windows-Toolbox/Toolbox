//! What the tray says by itself (DESIGN.md 6): the mark on the icon, and – only what the user has switched on – Windows
//! notifications. Whatever is said here also stands under "Recently".

use kit::notify::{self, Notification};
use kit::proto::Health;

use super::*;
use crate::known;

/// So long a program must report red before that is a trouble. A single peak is none.
const RED_FOR: Duration = Duration::from_secs(5);
/// One alarm of a program in this time; a value that swings around its limit must not ring every minute.
const ALARM_AGAIN: Duration = Duration::from_secs(600);

/// How long an icon that is switched off stays for a notification: Windows shows one for about 5 s, and a click needs it.
const ICON_LENT: Duration = Duration::from_secs(20);

/// What is wrong with a program, as the tray tells it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Trouble {
    Crashed,
    Stuck,
    /// It has been reporting red for a while (only programs whose red is an alarm, `known::alarms`).
    Red,
}

/// Which switch a notification belongs to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum About<'a> {
    /// What came of a click. In an open window it is said there.
    Answer,
    /// This program crashed, or was started again.
    Crash(&'a str),
    /// The same, and nobody starts it any more: an alarm too.
    GaveUp(&'a str),
}

#[derive(Default)]
pub(super) struct Notices {
    /// Not shown yet, each with its program: the tray's thread does it when it wakes.
    waiting: Vec<(Option<String>, Notification)>,
    /// The program the last notification was about; a click on it opens that page.
    shown: Option<String>,
    /// Since when each alarm program reports red.
    red: BTreeMap<String, Instant>,
    alarmed: BTreeMap<String, Instant>,
    /// Troubles that were there while a window was in sight: known, so no mark.
    known: BTreeSet<(String, Trouble)>,
    /// The Toolbox's icon is switched off, but there until then, for a notification (`lend_icon`).
    icon_until: Option<Instant>,
}

impl Agent {
    /// Somebody can see the Toolbox's window. In the taskbar it says nothing.
    pub(super) fn watched(&self) -> bool {
        self.windows.iter().any(|w| !w.away)
    }

    /// Everything that is wrong now, in the order of the list.
    pub(super) fn troubles(&self) -> Vec<(&Entry, Trouble)> {
        let trouble = |e: &Entry| {
            let id = e.id();
            if e.run.crashed || e.run.gave_up {
                Some(Trouble::Crashed)
            } else if self.stuck.contains_key(id) {
                Some(Trouble::Stuck)
            } else {
                self.notices.red.get(id).filter(|since| since.elapsed() >= RED_FOR).map(|_| Trouble::Red)
            }
        };
        self.programs.iter().filter_map(|e| Some((e, trouble(e)?))).collect()
    }

    /// Called with every change: what the user sees in the window needs no mark any more, and what is over is forgotten.
    pub(super) fn note_troubles(&mut self) {
        let now: BTreeSet<(String, Trouble)> = self.troubles().into_iter().map(|(e, trouble)| (e.id().to_string(), trouble)).collect();
        if self.watched() {
            self.notices.known = now;
        } else {
            self.notices.known.retain(|known| now.contains(known));
        }
    }

    /// The mark on the Toolbox's icon: a trouble the user has not seen yet, or else an update that is known.
    pub(super) fn mark(&self) -> Option<Mark> {
        if self.troubles().iter().any(|(e, trouble)| !self.notices.known.contains(&(e.id().to_string(), *trouble))) {
            Some(Mark::Problem)
        } else {
            (!self.newer().is_empty()).then_some(Mark::News)
        }
    }

    /// Notifies, if this is switched on and nobody sees it in the window anyway.
    pub(super) fn notify(&mut self, about: About, text: &str, warning: bool) {
        let s = &self.settings.value;
        let crashes_of = |id: &str| s.notify_programs.iter().any(|i| i == id);
        let (wanted, id) = match about {
            About::Answer => (s.notify_answers, None),
            About::Crash(id) => (crashes_of(id), Some(id)),
            About::GaveUp(id) => (s.notify_alarms || crashes_of(id), Some(id)),
        };
        if wanted && !self.watched() {
            self.show_soon(id, text, warning);
        }
    }

    fn show_soon(&mut self, id: Option<&str>, text: &str, warning: bool) {
        self.notices.waiting.push((id.map(str::to_string), Notification { title: crate::NAME.into(), text: text.into(), warning }));
        if let Some(waker) = self.waker {
            waker.wake();
        }
    }

    /// Is the Toolbox's icon in the taskbar?
    pub(super) fn icon_shown(&self, now: Instant) -> bool {
        self.settings.value.tray_icon || self.notices.icon_until.is_some_and(|until| now < until)
    }

    /// A notification comes: if the icon is switched off, it is there for as long as the notification can be clicked.
    pub(super) fn lend_icon(&mut self, now: Instant) {
        if self.settings.value.tray_icon {
            return;
        }
        self.notices.icon_until = Some(now + ICON_LENT);
        if let Some(waker) = self.waker {
            app::thread("icon", move || {
                std::thread::sleep(ICON_LENT + Duration::from_millis(100));
                waker.wake();
            });
        }
    }

    /// What is to be shown now: one notification, whatever has come together.
    pub(super) fn take_notification(&mut self) -> Option<Notification> {
        let waiting = std::mem::take(&mut self.notices.waiting);
        let (id, first) = waiting.first()?;
        self.notices.shown = id.clone().filter(|_| waiting.len() == 1);
        let texts: Vec<&str> = waiting.iter().map(|(_, n)| n.text.as_str()).collect();
        Some(Notification { title: first.title.clone(), text: texts.join("\n"), warning: waiting.iter().any(|(_, n)| n.warning) })
    }

    /// Where a click on the last notification leads: to its program, or to the Overview.
    pub(super) fn notified(&self) -> String {
        self.notices.shown.clone().filter(|id| self.entry(id).is_some()).unwrap_or_else(|| library::OWN_ID.into())
    }

    /// Off the list, or gone: whatever it reported is over.
    pub(super) fn no_longer_red(&mut self, id: &str) {
        self.notices.red.remove(id);
    }
}

/// After every status of a program: has its red begun, or ended? If it lasts, it is a trouble – and an alarm.
pub(super) fn watch_red(shared: &Shared, id: &str) {
    let since = {
        let mut a = lock(shared);
        let red = known::alarms(id) && a.entry(id).is_some_and(|e| e.run.running == Some(true) && e.run.state == Health::Bad);
        if !red {
            return a.no_longer_red(id);
        }
        if a.notices.red.contains_key(id) {
            return;
        }
        let since = Instant::now();
        a.notices.red.insert(id.to_string(), since);
        since
    };
    let (shared, id) = (shared.clone(), id.to_string());
    // Once, and only while something is red: nothing looks again and again.
    app::thread("alarm", move || {
        std::thread::sleep(RED_FOR);
        still_red(&shared, &id, since, notify::seen_now);
    });
}

/// `since` is over long enough: if that same red still lasts, it is told – above a game too, where no notification shows.
fn still_red(shared: &Shared, id: &str, since: Instant, seen: fn() -> bool) {
    let text = {
        let mut a = lock(shared);
        if a.notices.red.get(id) != Some(&since) {
            return;
        }
        a.changed();
        if a.notices.alarmed.get(id).is_some_and(|last| last.elapsed() < ALARM_AGAIN) {
            return;
        }
        let Some(e) = a.entry(id) else { return };
        let text = t!("alarm.red", name = name_of(e), text = e.run.text);
        a.notices.alarmed.insert(id.to_string(), Instant::now());
        app::log(&text);
        a.remember(text.clone(), true);
        if !a.settings.value.notify_alarms {
            return;
        }
        if seen() {
            return a.show_soon(Some(id), &text, true);
        }
        text
    };
    // Waits until it is closed, on this thread of its own.
    notify::insist(crate::NAME, &text);
}

/// One of the switches of "Notifications".
pub(super) fn set_notify(shared: &Shared, what: Notify, on: bool) {
    let mut a = lock(shared);
    let s = &mut a.settings.value;
    match what {
        Notify::Answers => s.notify_answers = on,
        Notify::Alarms => s.notify_alarms = on,
        Notify::Program(id) => {
            s.notify_programs.retain(|i| i != &id);
            if on {
                s.notify_programs.push(id);
            }
        }
    }
    a.save();
    a.changed();
}

#[cfg(test)]
mod tests {
    use super::super::tests::{agent, entry, forget};
    use super::*;

    const MONITOR: &str = r#"{"id":"hardware_monitor","name":"Hardware Monitor","exe":"H.exe","protocol":1,"background":true}"#;

    fn two() -> Agent {
        agent(vec![entry(MONITOR, Some(true)), entry(r#"{"id":"zones","name":"Zones","exe":"Z.exe","protocol":1,"background":true}"#, Some(true))])
    }

    /// All off is the default, and then nothing is ever shown; each switch brings only its own.
    #[test]
    fn only_what_is_switched_on() {
        let abouts = [About::Answer, About::Crash("zones"), About::Crash("hardware_monitor"), About::GaveUp("zones"), About::GaveUp("hardware_monitor")];
        let shown = |set: fn(&mut library::Settings)| {
            abouts.map(|about| {
                let mut a = two();
                set(&mut a.settings.value);
                a.notify(about, "x", false);
                a.take_notification().is_some()
            })
        };
        assert_eq!(shown(|_| {}), [false; 5]);
        assert_eq!(shown(|s| s.notify_answers = true), [true, false, false, false, false]);
        assert_eq!(shown(|s| s.notify_alarms = true), [false, false, false, true, true]);
        assert_eq!(shown(|s| s.notify_programs = vec!["zones".into()]), [false, true, false, true, false]);
    }

    /// Switched off, the icon comes back for a notification and goes again; switched on, nothing changes.
    #[test]
    fn a_hidden_icon_comes_for_a_notification() {
        let mut a = two();
        let now = Instant::now();
        assert!(a.icon_shown(now), "on until switched off");
        a.lend_icon(now);
        assert_eq!(a.notices.icon_until, None);
        a.settings.value.tray_icon = false;
        assert!(!a.icon_shown(now));
        a.lend_icon(now);
        assert!(a.icon_shown(now) && a.icon_shown(now + ICON_LENT / 2) && !a.icon_shown(now + ICON_LENT));
    }

    #[test]
    fn what_comes_together_is_one_notification() {
        let mut a = two();
        a.settings.value.notify_answers = true;
        a.settings.value.notify_programs = vec!["zones".into()];
        a.notify(About::Crash("zones"), "Zones crashed.", true);
        assert_eq!(a.take_notification().unwrap().text, "Zones crashed.");
        assert_eq!(a.notified(), "zones", "a click opens its page");
        a.notify(About::Answer, "Done.", false);
        a.notify(About::Crash("zones"), "Zones crashed.", true);
        let both = a.take_notification().unwrap();
        assert_eq!((both.text.as_str(), both.warning, a.notified().as_str()), ("Done.\nZones crashed.", true, library::OWN_ID));
        assert_eq!(a.take_notification(), None);
    }

    fn report(shared: &Shared, id: &str, state: Health) {
        lock(shared).entry_mut(id).unwrap().run = Run { running: Some(true), state, text: "CPU 97 °C".into(), ..Default::default() };
        watch_red(shared, id);
    }

    /// Red for a moment is nothing, red for five seconds an alarm – once in ten minutes, and only from a program whose red
    /// is one. Without the switch it is only written down.
    #[test]
    fn lasting_red_is_an_alarm() {
        let shared: Shared = Arc::new(Mutex::new(two()));
        report(&shared, "zones", Health::Bad);
        assert!(lock(&shared).notices.red.is_empty(), "its red is no alarm");
        // As if it had begun a while ago.
        let red = |shared: &Shared| {
            report(shared, "hardware_monitor", Health::Bad);
            let since = Instant::now().checked_sub(RED_FOR).unwrap();
            lock(shared).notices.red.insert("hardware_monitor".into(), since);
            since
        };
        let old = red(&shared);
        report(&shared, "hardware_monitor", Health::Warn);
        still_red(&shared, "hardware_monitor", old, || true);
        assert!(lock(&shared).recent.value.messages.is_empty() && lock(&shared).troubles().is_empty(), "it is over");

        still_red(&shared, "hardware_monitor", red(&shared), || true);
        {
            let mut a = lock(&shared);
            assert_eq!(a.recent.value.messages[0].text, "Hardware Monitor has been reporting a problem for several seconds: CPU 97 °C");
            assert_eq!(a.take_notification(), None, "the switch is off");
            assert_eq!(a.troubles().iter().map(|(e, t)| (e.id(), *t)).collect::<Vec<_>>(), [("hardware_monitor", Trouble::Red)]);
            assert_eq!(a.mark(), Some(Mark::Problem));
            a.settings.value.notify_alarms = true;
        }
        still_red(&shared, "hardware_monitor", red(&shared), || true);
        assert_eq!(lock(&shared).take_notification(), None, "not twice in ten minutes");
        lock(&shared).notices.alarmed.clear();
        still_red(&shared, "hardware_monitor", red(&shared), || true);
        assert!(lock(&shared).take_notification().is_some_and(|n| n.warning && n.text.contains("97")));
        forget(&shared);
    }

    /// The triangle until the user has seen the window, the dot while an update is known.
    #[test]
    fn the_mark_on_the_icon() {
        let mut a = two();
        assert_eq!(a.mark(), None);
        a.updates.value.newer.insert("zones".into(), versions::Version { version: "9".into(), notes: String::new() });
        assert_eq!(a.mark(), Some(Mark::News));
        a.programs[1].run = Run { running: Some(false), crashed: true, ..Default::default() };
        a.note_troubles();
        assert_eq!(a.mark(), Some(Mark::Problem));
        // Seen, as with an open window.
        a.notices.known.insert(("zones".into(), Trouble::Crashed));
        a.note_troubles();
        assert_eq!(a.mark(), Some(Mark::News));
        // It ran again and crashed once more: that is a new one.
        a.programs[1].run = Run { running: Some(true), ..Default::default() };
        a.note_troubles();
        a.programs[1].run = Run { running: Some(false), crashed: true, ..Default::default() };
        a.note_troubles();
        assert_eq!(a.mark(), Some(Mark::Problem));
    }
}
