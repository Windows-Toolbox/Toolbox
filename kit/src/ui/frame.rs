//! The frame around a program's page: name, status, main button, menu, notices and switches – the same in the
//! Toolbox and in a program's own window. Not re-exported by `kit::ui`, its names are too general:
//! `kit::ui::frame::…`.
//!
//! Plain facts in, a description out (`describe`), then the drawing (`show`). The frame does nothing itself: it
//! says what the user wants (`Event`), and whoever drew it does it. It knows neither the Toolbox nor a pipe and
//! reads no file (only the icon tile reads the exe's picture).

use std::path::Path;

use egui::{Align, Color32, Id, Layout, RichText, TextStyle, UiBuilder, Vec2, vec2};

use super::page::health_mark;
use super::{Question, Rank, Shape, Tone, ask, bad, button, heading, hint, link_target, more_menu, muted, notice_with, program_icon_tile, section_folded, status_line, toggle};
use crate::proto::{Command, Health, KIT_ICON_OFF, KIT_ICON_ON};
use crate::t;

/// Whose window the frame is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Host {
    Toolbox,
    /// The program's own window.
    Alone,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    /// Built with the kit: it has a pipe.
    #[default]
    Kit,
    /// Any other exe: it can be started, nothing else.
    Exe,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Run {
    /// Also: not looked at yet.
    #[default]
    Stopped,
    Running,
    Crashed,
    /// Crashed so often that the Toolbox no longer starts it by itself.
    GaveUp,
}

/// What Windows does with the program when it starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Autostart {
    Off,
    On,
    /// There is an entry for this copy, but it was switched off in Windows.
    OffByWindows,
    /// The entry starts this other file.
    OtherCopy(String),
}

/// The program's page, as far as the frame speaks about it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PageState {
    /// Nothing is asked for and nothing follows: a plain exe, a program that does not run.
    #[default]
    NotNeeded,
    /// Asked for: the frame shows that it is waiting.
    Loading,
    /// The caller draws it below the frame.
    Here,
    /// It did not come.
    Failed,
}

/// Everything the frame has to know. `Default`: a stopped kit program about which nothing else is known.
#[derive(Clone, Debug, Default)]
pub struct Facts<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub description: &'a str,
    /// "" = not known.
    pub version: &'a str,
    /// The commit of the kit it was built with, "" = not known.
    pub kit: &'a str,
    /// For the icon; `stamp` is its time and length.
    pub exe: Option<&'a Path>,
    pub stamp: Option<(u64, u64)>,
    pub kind: Kind,
    pub run: Run,
    /// Counts while it runs, as does `status`, the program's own words.
    pub health: Health,
    pub status: &'a str,
    /// An update (or getting it) is under way: how far it is.
    pub step: Option<&'a str>,
    /// What `step` usually says if the program can be updated. The room for it is kept beside the name from the start, so
    /// that nothing moves when an update begins.
    pub steps: &'a [String],
    /// What the manifest calls the start button, "" = Start.
    pub start_label: &'a str,
    /// What the start button opens, shown while the mouse is over it.
    pub start_link: Option<&'a str>,
    /// `show` brings a window of the program's own to the front.
    pub own_window: bool,
    /// It keeps running without a window, so it can start with Windows.
    pub background: bool,
    /// The start file, if it is not there.
    pub missing: Option<&'a Path>,
    /// Its files can be loaded again: the notice about the missing one has a button for it.
    pub can_fetch: bool,
    /// They could be, but an update is under way: no button, but its room is kept, so that nothing moves.
    pub fetch_waits: bool,
    /// It did not end when it was asked to. Counts whatever `run` says: one that hangs may have stopped its work before.
    pub stuck: bool,
    /// When it last crashed, as it is to be shown.
    pub last_crash: Option<&'a str>,
    /// There is a folder, a log, a settings file, a README to open.
    pub folder: bool,
    pub log: bool,
    pub settings_file: bool,
    pub readme: bool,
    /// Where these lie, as far as it is to be shown (`ui::hovered_target`).
    pub paths: Paths<'a>,
    pub can_update: bool,
    /// It could be updated, but another program is just being: "Update" is there, grey.
    pub update_waits: bool,
    pub built_here: bool,
    /// A newer version is known to be there: which one, and what is new in it.
    pub newer: Option<News<'a>>,
    /// It was updated: the version that is here now and what is new in it, until the user has seen it.
    pub news: Option<News<'a>>,
    /// `None` = not known: no switch.
    pub autostart: Option<Autostart>,
    pub restart_after_crash: bool,
    /// It shows its icon in the taskbar while it runs (`page::Page::icon`); `None` = not known: no switch.
    pub icon: Option<bool>,
    pub page: PageState,
    /// Why it did not come (`PageState::Failed`), if Windows gave a reason.
    pub page_error: Option<&'a str>,
}

/// A version, and what is new in it ("" = not said).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct News<'a> {
    pub version: &'a str,
    pub notes: &'a str,
}

/// Where the things lie that the frame can open; its buttons are links to them (`ui::link_target`).
#[derive(Clone, Copy, Debug, Default)]
pub struct Paths<'a> {
    pub folder: Option<&'a Path>,
    pub log: Option<&'a Path>,
    pub settings_file: Option<&'a Path>,
    pub readme: Option<&'a Path>,
}

impl<'a> Paths<'a> {
    fn of(&self, event: Event) -> Option<&'a Path> {
        match event {
            Event::Folder => self.folder,
            Event::Log => self.log,
            Event::SettingsFile => self.settings_file,
            Event::Readme => self.readme,
            _ => None,
        }
    }
}

/// What the user wants.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Start,
    Stop,
    Restart,
    /// Bring the program's own window to the front.
    Open,
    Folder,
    Log,
    SettingsFile,
    Readme,
    Update,
    /// Already confirmed.
    Remove,
    Autostart(bool),
    RestartAfterCrash(bool),
    Icon(bool),
    /// Ask for the page again.
    Retry,
    /// End it without asking it: what it has not saved is lost. The notice says so, there is no further question.
    ForceEnd,
    /// Load its files again.
    Fetch,
    /// What is new was read.
    NewsSeen,
}

/// What the frame shows, in words and events. The Overview uses `status` and `main` for its cards.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub status: Status,
    /// A grey line below the status.
    pub note: Option<String>,
    pub main: Main,
    pub menu: Vec<Item>,
    pub notices: Vec<Notice>,
    pub switches: Vec<Switch>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub shape: Shape,
    pub tone: Tone,
    /// "Running", "Not running", "Crashed".
    pub word: String,
    /// What the program says itself, "" if it says nothing more than `word`.
    pub text: String,
}

impl Status {
    /// Both in one line.
    pub fn line(&self) -> String {
        joined(&[&self.word, &self.text])
    }
}

/// The one button beside the name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Main {
    /// Nothing can be done with one click.
    None,
    /// In its place: what is under way.
    Step(String),
    /// `link`: what it opens, for `ui::link_target`.
    Button { label: String, event: Event, link: Option<String> },
}

/// A line of the ⋯ menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    /// `hint` ("" = none) is shown on hover.
    Entry { label: String, hint: String, event: Event },
    /// An entry that cannot be clicked just now.
    Waiting(String),
    /// Grey, nothing to click.
    Note(String),
    Separator,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub tone: Tone,
    pub text: String,
    /// More under the text, "" = nothing: what is new in a version.
    pub details: String,
    /// What can be done about it: the label and what it means.
    pub button: Option<(String, Event)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Switch {
    pub label: String,
    /// Shown on hover, "" = none.
    pub hint: String,
    pub on: bool,
    /// What a click on it means.
    pub event: Event,
}

/// What to show for `f`: every rule of the frame is here.
pub fn describe(f: &Facts, host: Host) -> Frame {
    let main = main_button(f);
    let note = f.last_crash.map(|at| t!("kit.frame.last_crash", at = at));
    Frame { status: status(f), note, menu: menu(f, host, &main), notices: notices(f, host), switches: switches(f, host), main }
}

fn status(f: &Facts) -> Status {
    let (shape, tone, word) = match f.run {
        Run::Running => {
            let (shape, tone) = health_mark(f.health);
            (shape, tone, t!("kit.frame.running"))
        }
        Run::Crashed | Run::GaveUp => (Shape::Triangle, Tone::Bad, t!("kit.frame.crashed")),
        Run::Stopped if f.missing.is_some() => (Shape::Triangle, Tone::Bad, t!("kit.frame.stopped")),
        Run::Stopped => (Shape::Ring, Tone::Muted, t!("kit.frame.stopped")),
    };
    let text = if f.run == Run::Running { own_words(f.status).to_string() } else { String::new() };
    Status { shape, tone, word, text }
}

/// What the program says itself, without a "Running" at its beginning that only repeats ours: "Running – no game yet" is
/// "no game yet", but "Running late" is not "late". In either language, for it may speak the other one.
fn own_words(status: &str) -> &str {
    let status = status.trim();
    let word = status.find(|c: char| !c.is_alphabetic()).unwrap_or(status.len());
    if !["läuft", "running"].contains(&status[..word].to_lowercase().as_str()) {
        return status;
    }
    let rest = status[word..].trim_start();
    // A dash between two words only: "Running -5 °C" has a sign.
    let divided = |c: char| rest.strip_prefix(c).filter(|r| c != '-' || r.starts_with(' '));
    match ['–', '—', '-', '·', ':', ',', ';', '.', '…', '|'].into_iter().find_map(divided) {
        Some(words) => words.trim_start(),
        None if rest.is_empty() || rest.starts_with('(') => rest,
        None => status,
    }
}

/// The first that applies. What is said about a running program comes before the missing file: it can still be
/// stopped or opened.
fn main_button(f: &Facts) -> Main {
    let press = |label: String, event| Main::Button { label, event, link: None };
    let start = |label: String| Main::Button { label, event: Event::Start, link: f.start_link.map(String::from) };
    if let Some(step) = f.step {
        return Main::Step(step.to_string());
    }
    match f.run {
        Run::Running if f.own_window => press(t!("kit.frame.open"), Event::Open),
        Run::Running if f.kind != Kind::Exe => press(t!("kit.frame.stop"), Event::Stop),
        // Nobody can stop a plain exe but the exe itself.
        Run::Running => Main::None,
        _ if f.missing.is_some() => Main::None,
        Run::Crashed | Run::GaveUp => start(t!("kit.frame.restart")),
        Run::Stopped if f.start_label.is_empty() => start(t!("kit.frame.start")),
        Run::Stopped => start(f.start_label.to_string()),
    }
}

fn menu(f: &Facts, host: Host, main: &Main) -> Vec<Item> {
    let entry = |label: String, event| Item::Entry { label, hint: String::new(), event };
    let is_main = |e: Event| matches!(main, Main::Button { event, .. } if *event == e);
    let running = f.run == Run::Running;
    let mut items = vec![];
    if running && f.own_window && !is_main(Event::Open) {
        items.push(entry(t!("kit.frame.open"), Event::Open));
    }
    if running && f.kind != Kind::Exe {
        if !is_main(Event::Stop) {
            items.push(entry(t!("kit.frame.stop"), Event::Stop));
        }
        if host == Host::Toolbox {
            items.push(entry(t!("kit.frame.restart"), Event::Restart));
        }
    }
    if f.folder {
        items.push(entry(t!("kit.frame.folder"), Event::Folder));
    }
    if f.log {
        items.push(entry(t!("kit.frame.log"), Event::Log));
    }
    if f.settings_file {
        items.push(entry(t!("kit.frame.settings_file"), Event::SettingsFile));
    }
    if f.readme {
        items.push(entry(t!("kit.frame.readme"), Event::Readme));
    }
    if f.built_here {
        items.push(Item::Note(t!("kit.frame.built_here")));
    } else if f.can_update && f.step.is_none() {
        // The Toolbox installs at once, the program alone asks before it does.
        items.push(match host {
            Host::Toolbox => Item::Entry { label: t!("kit.frame.update"), hint: t!("kit.frame.update.hint"), event: Event::Update },
            Host::Alone => entry(t!("kit.tray.update"), Event::Update),
        });
    } else if f.update_waits && f.step.is_none() {
        items.push(Item::Waiting(t!("kit.frame.update")));
    }
    if !f.kit.is_empty() {
        items.push(Item::Note(t!("kit.frame.kit", commit = f.kit)));
    }
    if host == Host::Toolbox {
        if !items.is_empty() {
            items.push(Item::Separator);
        }
        items.push(entry(t!("kit.frame.remove"), Event::Remove));
    }
    items
}

fn notices(f: &Facts, host: Host) -> Vec<Notice> {
    let mut notices = vec![];
    let mut say = |tone, text, button| notices.push(Notice { tone, text, details: String::new(), button });
    // Nobody but the Toolbox can end another process.
    if f.stuck && host == Host::Toolbox {
        say(Tone::Bad, t!("kit.frame.stuck", name = f.name), Some((t!("kit.frame.force"), Event::ForceEnd)));
    }
    if let Some(file) = f.missing {
        // What runs, runs on without it.
        let tone = if f.run == Run::Running { Tone::Warn } else { Tone::Bad };
        let text = format!("{} {}", t!("kit.frame.missing", file = file.display()), t!("kit.frame.missing.why"));
        say(tone, text, (f.can_fetch && f.step.is_none()).then(|| (t!("kit.frame.fetch"), Event::Fetch)));
    }
    match f.run {
        Run::Crashed => say(Tone::Bad, t!("kit.frame.crashed.note"), f.log.then(|| (t!("kit.frame.log"), Event::Log))),
        Run::GaveUp => say(Tone::Bad, t!("kit.frame.gave_up.note"), None),
        Run::Stopped | Run::Running => {}
    }
    if has_switches(f) {
        match &f.autostart {
            Some(Autostart::OffByWindows) => say(Tone::Warn, t!("kit.frame.autostart_off"), None),
            Some(Autostart::OtherCopy(file)) => say(Tone::Accent, t!("kit.frame.autostart_other", file = file), None),
            Some(Autostart::Off | Autostart::On) | None => {}
        }
    }
    if f.page == PageState::Failed {
        let mut text = t!("kit.frame.no_page");
        if let Some(why) = f.page_error {
            text = format!("{text} {}", t!("kit.frame.no_page.why", why = why));
        }
        // Only if ⋯ has that entry: a program that never ran has written none.
        if f.log {
            text = format!("{text} {}", t!("kit.frame.no_page.log"));
        }
        say(Tone::Warn, text, Some((t!("kit.frame.retry"), Event::Retry)));
    }
    // Good news last: what is wrong comes first. Nothing to press while an update is under way.
    if let Some(newer) = f.newer {
        let button = (f.can_update && f.step.is_none()).then(|| (t!("kit.frame.update"), Event::Update));
        notices.push(Notice { tone: Tone::Accent, text: t!("kit.frame.newer", version = newer.version), details: newer.notes.to_string(), button });
    }
    if let Some(news) = f.news {
        notices.push(Notice { tone: Tone::Good, text: t!("kit.frame.news", version = news.version), details: news.notes.to_string(), button: Some((t!("kit.frame.news.seen"), Event::NewsSeen)) });
    }
    notices
}

/// The first two switches belong to programs that keep running without a window.
fn has_switches(f: &Facts) -> bool {
    f.kind == Kind::Kit && f.background
}

fn switches(f: &Facts, host: Host) -> Vec<Switch> {
    let mut switches = vec![];
    if let Some(autostart) = f.autostart.as_ref().filter(|_| has_switches(f)) {
        // On means: Windows starts this copy.
        let on = *autostart == Autostart::On;
        switches.push(Switch { label: t!("kit.frame.autostart"), hint: String::new(), on, event: Event::Autostart(!on) });
    }
    if host == Host::Toolbox && has_switches(f) {
        let on = f.restart_after_crash;
        switches.push(Switch { label: t!("kit.frame.restart_crash"), hint: t!("kit.frame.restart_crash.hint"), on, event: Event::RestartAfterCrash(!on) });
    }
    // Last: it comes with the page, and nothing before it moves then.
    if let Some(on) = f.icon {
        // A double-click on a game's exe leads to the game, not here.
        let hint = if f.background { t!("kit.frame.icon.hint") } else { t!("kit.frame.icon.hint.toolbox") };
        switches.push(Switch { label: t!("kit.frame.icon"), hint, on, event: Event::Icon(!on) });
    }
    switches
}

/// What `Event::Icon` says to the program.
pub fn icon_command(on: bool) -> Command {
    Command::Action { name: if on { KIT_ICON_ON } else { KIT_ICON_OFF }.into(), confirmed: false }
}

/// The side of the icon, and the room to the left and right of the text beside it.
const ICON: f32 = 40.0;
const GAP: f32 = 12.0;
/// The buttons stand beside the text only if this much is left for it.
const TEXT: f32 = 200.0;

/// Draws the frame and says what the user wants. A line closes it when a page follows (`PageState`).
pub fn show(ui: &mut egui::Ui, f: &Facts, host: Host) -> Vec<Event> {
    let frame = describe(f, host);
    let mut events = vec![];
    // Ids of their own for the parts whose widgets can have the focus: it stays where it is when a notice comes or
    // goes above them.
    let id = ui.scope_id().with(("kit.frame", f.id));
    let part = |name: &str| UiBuilder::new().scope_id(id.with(name));

    let asked = head(ui, f, &frame, id, &mut events);
    if host == Host::Toolbox && removed(ui.ctx(), f, asked) {
        events.push(Event::Remove);
    }
    // As without an update, one for one: a button that is gone only for as long as that takes leaves its room.
    let usual = notices(&Facts { step: None, can_fetch: f.can_fetch || f.fetch_waits, can_update: f.can_update || f.update_waits, ..f.clone() }, host);
    for (i, (n, usual)) in frame.notices.iter().zip(&usual).enumerate() {
        ui.add_space(if i == 0 { 6.0 } else { 2.0 });
        // The id says what the button does: when another notice comes above this one, the focus must not find itself on
        // the button of that one – it may be the red one.
        let name = usual.button.as_ref().map_or_else(|| format!("notice {i}"), |(_, event)| format!("{event:?}"));
        ui.scope_builder(part(&name), |ui| {
            let details = |ui: &mut egui::Ui| match n.tone {
                _ if n.details.is_empty() => {}
                // What is here already is to be read; what could come is one click away.
                Tone::Good => drop(hint(ui, n.details.as_str())),
                _ => {
                    section_folded(ui, &t!("kit.frame.whats_new"), "whats_new", false, |ui| hint(ui, n.details.as_str()));
                }
            };
            notice_with(ui, n.tone, &n.text, details, |ui| match (&n.button, &usual.button) {
                (Some((label, event)), _) => {
                    let response = button(ui, label, if *event == Event::ForceEnd { Rank::Danger } else { Rank::Plain });
                    with_path(&response, f, *event);
                    if response.clicked() {
                        events.push(*event);
                    }
                    if *event == Event::Fetch {
                        with_hint(response, &t!("kit.frame.fetch.hint"));
                    }
                }
                (None, Some((label, _))) => {
                    let size = button_size(ui, label);
                    ui.allocate_space(size);
                }
                (None, None) => {}
            });
        });
    }
    if !frame.switches.is_empty() {
        ui.add_space(6.0);
        ui.scope_builder(part("switches"), |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 18.0;
                for s in &frame.switches {
                    let mut on = s.on;
                    let response = toggle(ui, &mut on, &s.label);
                    if response.changed() {
                        events.push(s.event);
                    }
                    with_hint(response, &s.hint);
                }
            });
        });
    }
    if f.page != PageState::NotNeeded {
        ui.add_space(6.0);
        ui.separator();
    }
    if f.page == PageState::Loading {
        ui.add_space(8.0);
        ui.spinner();
    }
    events
}

/// Icon, name, status and description, the buttons at the right – or below, where it is too narrow. `true`: "Remove
/// from the list …" was clicked.
fn head(ui: &mut egui::Ui, f: &Facts, frame: &Frame, id: Id, events: &mut Vec<Event>) -> bool {
    // As without an update: when one begins, neither the text nor what stands below may move.
    let usual = if f.step.is_some() { main_button(&Facts { step: None, ..f.clone() }) } else { frame.main.clone() };
    let (own, usual_width) = (buttons_width(ui, &frame.main, &frame.menu), buttons_width(ui, &usual, &frame.menu));
    let steps = f.steps.iter().map(|step| buttons_width(ui, &Main::Step(step.clone()), &frame.menu));
    let buttons_width = steps.fold(own.max(usual_width), f32::max).ceil();
    let right = if buttons_width > 0.0 { buttons_width + GAP } else { 0.0 };
    let left = ICON + GAP;
    let beside = ui.available_width() - left - right >= TEXT;
    let column = (ui.available_width() - left - if beside { right } else { 0.0 }).max(1.0);

    let mut asked = false;
    ui.horizontal_top(|ui| {
        let spacing = ui.spacing().item_spacing;
        ui.spacing_mut().item_spacing.x = GAP;
        program_icon_tile(ui, f.id, f.name, f.exe, f.stamp, ICON);
        ui.allocate_ui_with_layout(vec2(column, 0.0), Layout::top_down(Align::Min), |ui| {
            ui.spacing_mut().item_spacing = vec2(spacing.x, 2.0);
            ui.set_width(column);
            heading(ui, f.name);
            let version = if f.version.is_empty() { String::new() } else { format!("v{}", f.version) };
            let status = status_line(ui, frame.status.shape, frame.status.tone, &joined(&[&frame.status.word, &frame.status.text, &version]));
            keep_height(ui, id.with("status"), column, status.rect.height());
            if let Some(note) = &frame.note {
                hint(ui, note);
            }
            if !f.description.is_empty() {
                hint(ui, f.description);
            }
        });
        if beside {
            // The room that is kept stands before the buttons: ⋯ is at the edge, whatever there is beside it.
            ui.add_space((buttons_width - usual_width.ceil() + usual_width - own).max(0.0));
            ui.spacing_mut().item_spacing = spacing;
            asked = buttons(ui, f, frame, id, None, events);
        }
    });
    if !beside && buttons_width > 0.0 {
        ui.add_space(2.0);
        asked = buttons(ui, f, frame, id, Some(&usual), events);
    }
    asked
}

/// In a narrow window the program's words may need a second line now and then, and they can change every second: the room
/// for it stays for a while, so that what stands below does not jump up and down.
fn keep_height(ui: &mut egui::Ui, slot: Id, width: f32, height: f32) {
    const WHILE: f64 = 10.0;
    let now = ui.input(|i| i.time);
    // For which width, how high, when it was last needed.
    let kept: Option<(f32, f32, f64)> = ui.data(|d| d.get_temp(slot));
    match kept {
        Some((w, high, at)) if w == width && high > height && now - at < WHILE => {
            // egui puts its spacing after this as well.
            ui.add_space((high - height - ui.spacing().item_spacing.y).max(0.0));
        }
        _ => {
            ui.data_mut(|d| d.insert_temp(slot, (width, height, now)));
        }
    }
}

/// The main button and ⋯, beside the text or – `usual`: what the main button is without an update – in a row of their own.
/// There an update turns its circle in the place of the button, if there was one, and says how far it is behind ⋯, which so
/// stays where it is.
fn buttons(ui: &mut egui::Ui, f: &Facts, frame: &Frame, id: Id, usual: Option<&Main>, events: &mut Vec<Event>) -> bool {
    let wrapped = usual.is_some();
    let mut row = |ui: &mut egui::Ui| {
        // Behind ⋯: the step, and whether its circle turns there as well.
        let mut behind = None;
        match (&frame.main, usual) {
            (Main::None, _) => {}
            // There was no button whose place it could take.
            (Main::Step(step), Some(Main::None)) if !frame.menu.is_empty() => behind = Some((step, true)),
            (Main::Step(step), Some(usual @ Main::Button { .. })) => {
                let around = (main_width(ui, usual) - ui.spacing().interact_size.y).max(0.0) / 2.0;
                ui.add_space(around);
                ui.spinner();
                ui.add_space(around);
                behind = Some((step, false));
            }
            (Main::Step(step), _) => {
                ui.spinner();
                ui.label(RichText::new(step).color(muted(ui)));
            }
            (Main::Button { label, event, link }, _) => {
                let response = button(ui, label, Rank::Primary);
                if let Some(link) = link {
                    link_target(&response, link.as_str());
                }
                if response.clicked() {
                    events.push(*event);
                }
            }
        }
        let mut asked = false;
        if !frame.menu.is_empty() {
            more_menu(ui, |ui| asked = menu_items(ui, f, &frame.menu, events));
        }
        if let Some((step, circle)) = behind {
            if circle {
                ui.spinner();
            }
            ui.label(RichText::new(step).color(muted(ui)));
        }
        asked
    };
    ui.scope_builder(UiBuilder::new().scope_id(id.with("buttons")), |ui| if wrapped { ui.horizontal_wrapped(&mut row).inner } else { ui.horizontal(&mut row).inner }).inner
}

/// The content of the ⋯ menu. In a low window it scrolls; `page_scroll` around the page takes it along with the focus.
fn menu_items(ui: &mut egui::Ui, f: &Facts, items: &[Item], events: &mut Vec<Event>) -> bool {
    let mut asked = false;
    ui.spacing_mut().button_padding = vec2(8.0, 3.0);
    // As wide as its longest line: a scroll area would take all the width there is.
    let longest = items.iter().map(|item| match item {
        Item::Entry { label, .. } | Item::Waiting(label) => text_width(ui, label, TextStyle::Button) + 2.0 * ui.spacing().button_padding.x,
        Item::Note(text) => text_width(ui, text, TextStyle::Small),
        Item::Separator => 0.0,
    });
    let room = ui.ctx().content_rect().size() - vec2(32.0, 32.0);
    ui.set_width(longest.fold(0.0, f32::max).ceil().min(room.x).max(1.0));
    egui::ScrollArea::vertical().max_height(room.y.max(1.0)).show(ui, |ui| {
        for item in items {
            match item {
                Item::Separator => {
                    ui.separator();
                }
                Item::Note(text) => {
                    hint(ui, text);
                }
                Item::Waiting(label) => {
                    ui.add_enabled(false, egui::Button::new(label));
                }
                Item::Entry { label, hint, event } => {
                    let response = if *event == Event::Remove {
                        // Red words: a red ground among the entries would look like the one to press.
                        ui.button(RichText::new(label).color(bad(ui)))
                    } else {
                        button(ui, label, Rank::Plain)
                    };
                    if response.clicked() {
                        if *event == Event::Remove { asked = true } else { events.push(*event) }
                    }
                    with_path(&response, f, *event);
                    with_hint(response, hint);
                }
            }
        }
    });
    asked
}

/// Asks before a program is taken off the list; `true` once the user said yes. `asked`: the question comes up now.
/// Whether it is open stands in egui's memory with the pass it was last drawn in: if another program or place was
/// shown in between it is closed.
fn removed(ctx: &egui::Context, f: &Facts, asked: bool) -> bool {
    let slot = Id::unique(("kit.frame.remove", f.id));
    let pass = ctx.cumulative_pass_nr();
    let open = ctx.data(|d| d.get_temp::<Option<u64>>(slot)).flatten().is_some_and(|last| last + 1 >= pass);
    if !open && !asked {
        return false;
    }
    let question = Question { title: t!("kit.frame.remove.title", name = f.name), text: t!("kit.frame.remove.text"), yes: t!("kit.frame.remove.yes"), danger: true };
    let answer = ask(ctx, &question);
    ctx.data_mut(|d| d.insert_temp(slot, answer.is_none().then_some(pass)));
    answer == Some(true)
}

fn main_width(ui: &egui::Ui, main: &Main) -> f32 {
    let spacing = ui.spacing();
    match main {
        Main::None => 0.0,
        Main::Step(step) => spacing.interact_size.y + spacing.item_spacing.x + text_width(ui, step, TextStyle::Body),
        Main::Button { label, .. } => text_width(ui, label, TextStyle::Button) + 2.0 * spacing.button_padding.x,
    }
}

/// How much room `buttons` takes on one line; 0 = there are none.
fn buttons_width(ui: &egui::Ui, main: &Main, menu: &[Item]) -> f32 {
    let spacing = ui.spacing();
    let main = main_width(ui, main);
    // As wide as `more_menu` makes it.
    let more = if menu.is_empty() { 0.0 } else { 16.0 + 2.0 * spacing.button_padding.x };
    let between = if main > 0.0 && more > 0.0 { spacing.item_spacing.x } else { 0.0 };
    main + between + more
}

/// How much room `button` takes. In a narrow place its words need several lines.
fn button_size(ui: &egui::Ui, label: &str) -> Vec2 {
    let padding = ui.spacing().button_padding;
    let room = (ui.max_rect().width() - 2.0 * padding.x).max(1.0);
    let text = ui.painter().layout(label.to_string(), TextStyle::Button.resolve(ui.style()), Color32::WHITE, room).size();
    vec2(text.x + 2.0 * padding.x, (text.y + 2.0 * padding.y).max(ui.spacing().interact_size.y))
}

/// How wide `text` is on one line.
fn text_width(ui: &egui::Ui, text: &str, style: TextStyle) -> f32 {
    ui.painter().layout_no_wrap(text.to_string(), style.resolve(ui.style()), Color32::WHITE).size().x
}

/// A button that opens a file or a folder says which.
fn with_path(response: &egui::Response, f: &Facts, event: Event) {
    if let Some(path) = f.paths.of(event) {
        link_target(response, path.to_string_lossy());
    }
}

fn with_hint(response: egui::Response, hint: &str) {
    if !hint.is_empty() {
        response.on_hover_text(hint);
    }
}

/// The parts that say something, with a dot between them.
fn joined(parts: &[&str]) -> String {
    parts.iter().copied().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" · ")
}

#[cfg(test)]
mod tests {
    use egui::{Key, Pos2, Rect, Role, pos2};

    use super::super::widgets::testing::{Screen, click, key};
    use super::*;

    const HOSTS: [Host; 2] = [Host::Toolbox, Host::Alone];
    const KINDS: [Kind; 2] = [Kind::Kit, Kind::Exe];
    const RUNS: [Run; 4] = [Run::Stopped, Run::Running, Run::Crashed, Run::GaveUp];

    /// A program with everything there is to open.
    fn demo() -> Facts<'static> {
        Facts {
            id: "demo",
            name: "Kit demo",
            description: "Shows every block.",
            version: "1.2.0",
            background: true,
            folder: true,
            log: true,
            settings_file: true,
            readme: true,
            can_update: true,
            autostart: Some(Autostart::Off),
            ..Facts::default()
        }
    }

    /// Its exe is not there and can be loaded again.
    fn gone() -> Facts<'static> {
        Facts { missing: Some(Path::new("C:\\Demo\\demo.exe")), can_fetch: true, ..demo() }
    }

    fn button_of(label: &str, event: Event) -> Main {
        Main::Button { label: t!(label), event, link: None }
    }

    fn entries(frame: &Frame) -> Vec<Event> {
        frame.menu.iter().filter_map(|i| if let Item::Entry { event, .. } = i { Some(*event) } else { None }).collect()
    }

    /// How often the frame offers this, with the main button or in the menu.
    fn offers(frame: &Frame, wanted: Event) -> usize {
        let main = matches!(&frame.main, Main::Button { event, .. } if *event == wanted);
        main as usize + entries(frame).iter().filter(|e| **e == wanted).count()
    }

    /// Every kind × run × own window × host: the main button, and what the menu has before "Open folder".
    #[test]
    fn main_button_and_menu() {
        use Event::{Open, Restart, Start, Stop};
        let stop = Some(("kit.frame.stop", Stop));
        let open = Some(("kit.frame.open", Open));
        // Kind, own window; the button while it runs; the menu then: in the Toolbox, alone.
        let while_running: [(Kind, bool, Option<(&str, Event)>, &[Event], &[Event]); 4] = [
            (Kind::Kit, false, stop, &[Restart], &[]),
            (Kind::Kit, true, open, &[Stop, Restart], &[Stop]),
            (Kind::Exe, false, None, &[], &[]),
            (Kind::Exe, true, open, &[], &[]),
        ];
        let rest = [Event::Folder, Event::Log, Event::SettingsFile, Event::Readme, Event::Update];
        for (kind, own_window, main, in_toolbox, alone) in while_running {
            for (host, first) in [(Host::Toolbox, in_toolbox), (Host::Alone, alone)] {
                for run in RUNS {
                    let (main, first) = match run {
                        Run::Running => (main, first),
                        Run::Stopped => (Some(("kit.frame.start", Start)), &[][..]),
                        Run::Crashed | Run::GaveUp => (Some(("kit.frame.restart", Start)), &[][..]),
                    };
                    let frame = describe(&Facts { kind, own_window, run, ..demo() }, host);
                    let case = format!("{kind:?}, own window: {own_window}, {run:?}, {host:?}");
                    assert_eq!(frame.main, main.map_or(Main::None, |(label, event)| button_of(label, event)), "{case}");
                    let last: &[Event] = if host == Host::Toolbox { &[Event::Remove] } else { &[] };
                    assert_eq!(entries(&frame), [first, &rest, last].concat(), "{case}");
                    assert_eq!(frame.menu.contains(&Item::Separator), host == Host::Toolbox, "{case}");
                }
            }
        }
    }

    /// The start file is gone, a step is under way, nobody knows how it is doing: whatever runs can be stopped and
    /// opened all the same, each in one place.
    #[test]
    fn what_runs_can_always_be_stopped_and_opened() {
        let file = Path::new("C:\\Demo\\demo.exe");
        for (missing, step) in [(None, None), (Some(file), None), (None, Some("Installing 1.3.0 …")), (Some(file), Some("Installing 1.3.0 …"))] {
            for (kind, own_window, host) in KINDS.into_iter().flat_map(|k| [true, false].into_iter().flat_map(move |o| HOSTS.map(|h| (k, o, h)))) {
                for health in [Health::Ok, Health::Warn, Health::Bad, Health::Unknown] {
                    let frame = describe(&Facts { kind, own_window, missing, step, health, run: Run::Running, ..demo() }, host);
                    let case = format!("{kind:?}, own window: {own_window}, {host:?}, missing: {missing:?}, step: {step:?}");
                    assert_eq!(offers(&frame, Event::Stop), (kind != Kind::Exe) as usize, "{case}");
                    assert_eq!(offers(&frame, Event::Restart), (kind != Kind::Exe && host == Host::Toolbox) as usize, "{case}");
                    assert_eq!(offers(&frame, Event::Open), own_window as usize, "{case}");
                    assert_eq!(offers(&frame, Event::Start), 0, "{case}");
                    let main = match (step, own_window, kind) {
                        (Some(step), ..) => Main::Step(step.into()),
                        (None, true, _) => button_of("kit.frame.open", Event::Open),
                        (None, false, Kind::Exe) => Main::None,
                        (None, false, _) => button_of("kit.frame.stop", Event::Stop),
                    };
                    assert_eq!(frame.main, main, "{case}");
                    assert_eq!(frame.notices.len(), missing.is_some() as usize, "{case}");
                }
            }
        }
    }

    /// What does not run: the step first, then the missing file, then the button.
    #[test]
    fn what_does_not_run() {
        let file = Path::new("C:\\Demo\\demo.exe");
        for (kind, host) in KINDS.into_iter().flat_map(|k| HOSTS.map(|h| (k, h))) {
            for run in [Run::Stopped, Run::Crashed, Run::GaveUp] {
                let f = Facts { kind, run, own_window: true, ..demo() };
                let frame = describe(&Facts { step: Some("Checking …"), missing: Some(file), ..f.clone() }, host);
                assert_eq!(frame.main, Main::Step("Checking …".into()));
                let frame = describe(&Facts { missing: Some(file), start_label: "Play", ..f.clone() }, host);
                assert_eq!(frame.main, Main::None);
                assert_eq!([Event::Stop, Event::Open, Event::Restart, Event::Start].map(|e| offers(&frame, e)), [0; 4]);
            }
            let named = Facts { kind, start_label: "Play", start_link: Some("steam://run/1"), ..demo() };
            assert_eq!(describe(&named, host).main, Main::Button { label: "Play".into(), event: Event::Start, link: Some("steam://run/1".into()) });
            // After a crash it is the same start, with its own word.
            let again = Facts { run: Run::Crashed, ..named };
            assert_eq!(describe(&again, host).main, Main::Button { label: t!("kit.frame.restart"), event: Event::Start, link: Some("steam://run/1".into()) });
        }
    }

    #[test]
    fn the_menu_has_only_what_there_is() {
        let bare = Facts { id: "demo", name: "Kit demo", ..Facts::default() };
        assert_eq!(describe(&bare, Host::Alone).menu, []);
        assert_eq!(entries(&describe(&bare, Host::Toolbox)), [Event::Remove]);
        assert!(!describe(&bare, Host::Toolbox).menu.contains(&Item::Separator), "nothing to divide");

        let update = |f: &Facts, host| describe(f, host).menu.into_iter().find(|i| matches!(i, Item::Entry { event: Event::Update, .. }));
        assert_eq!(update(&demo(), Host::Toolbox), Some(Item::Entry { label: t!("kit.frame.update"), hint: t!("kit.frame.update.hint"), event: Event::Update }));
        assert_eq!(update(&demo(), Host::Alone), Some(Item::Entry { label: t!("kit.tray.update"), hint: String::new(), event: Event::Update }));
        for host in HOSTS {
            assert_eq!(update(&Facts { can_update: false, ..demo() }, host), None);
            let waits = Facts { can_update: false, update_waits: true, ..demo() };
            assert!(update(&waits, host).is_none() && describe(&waits, host).menu.contains(&Item::Waiting(t!("kit.frame.update"))));
            assert!(!describe(&Facts { step: Some("Checking …"), ..waits }, host).menu.iter().any(|i| matches!(i, Item::Waiting(_))), "it is itself being updated");
            assert_eq!(update(&Facts { step: Some("Checking …"), ..demo() }, host), None, "one is under way");
            let built = Facts { built_here: true, ..demo() };
            assert_eq!(update(&built, host), None);
            assert!(describe(&built, host).menu.contains(&Item::Note(t!("kit.frame.built_here"))));
        }
    }

    #[test]
    fn the_status() {
        let status = |f: Facts| {
            let s = describe(&f, Host::Toolbox).status;
            (s.shape, s.tone, s.word)
        };
        let (running, stopped, crashed) = (t!("kit.frame.running"), t!("kit.frame.stopped"), t!("kit.frame.crashed"));
        for (health, shape, tone) in [
            (Health::Ok, Shape::Dot, Tone::Good),
            (Health::Warn, Shape::Diamond, Tone::Warn),
            (Health::Bad, Shape::Triangle, Tone::Bad),
            (Health::Unknown, Shape::Dot, Tone::Muted),
        ] {
            let missing = Some(Path::new("demo.exe"));
            assert_eq!(status(Facts { run: Run::Running, health, ..demo() }), (shape, tone, running.clone()));
            assert_eq!(status(Facts { run: Run::Running, health, missing, ..demo() }), (shape, tone, running.clone()), "it runs on without its file");
            assert_eq!(status(Facts { health, ..demo() }), (Shape::Ring, Tone::Muted, stopped.clone()));
            assert_eq!(status(Facts { health, missing, ..demo() }), (Shape::Triangle, Tone::Bad, stopped.clone()));
            for run in [Run::Crashed, Run::GaveUp] {
                assert_eq!(status(Facts { run, health, ..demo() }), (Shape::Triangle, Tone::Bad, crashed.clone()));
            }
        }
    }

    #[test]
    fn the_programs_own_words() {
        let words = |run, status| describe(&Facts { run, status, ..demo() }, Host::Toolbox).status;
        for same in ["läuft", "Läuft", "LÄUFT", "running", "Running", " running ", ""] {
            let s = words(Run::Running, same);
            assert_eq!((s.text.as_str(), s.line()), ("", s.word.clone()), "{same:?}");
        }
        // As Screen Zones 1.0.x says it: only what comes after the word is new.
        for (says, new) in [
            ("Läuft – noch kein Spiel eingetragen (oben „+ Spiel hinzufügen“)", "noch kein Spiel eingetragen (oben „+ Spiel hinzufügen“)"),
            ("Running – No game entered yet", "No game entered yet"),
            ("running: 3 games", "3 games"),
            ("Läuft · 3 Spiele", "3 Spiele"),
            ("Running - 3 games", "3 games"),
            ("Running (3 games)", "(3 games)"),
            ("Läuft …", ""),
        ] {
            assert_eq!(words(Run::Running, says).text, new, "{says:?}");
        }
        for other in ["52 °C", "läuft seit 3 Stunden", "Running late", "Running -5 °C", "Läufts – ja", "– nothing –"] {
            let s = words(Run::Running, other);
            assert_eq!((s.text.as_str(), s.line()), (other, format!("{} · {other}", s.word)));
        }
        assert_eq!(words(Run::Crashed, "52 °C").text, "", "that was before");
    }

    #[test]
    fn the_notices() {
        let notices = |f: Facts, host| describe(&f, host).notices;
        let one = |tone, text: String, button: Option<(String, Event)>| vec![Notice { tone, text, details: String::new(), button }];
        let log = Some((t!("kit.frame.log"), Event::Log));
        for host in HOSTS {
            assert_eq!(notices(demo(), host), []);
            for (kind, file) in [(Kind::Kit, "C:\\Demo\\demo.exe"), (Kind::Exe, "C:\\Game\\Game.exe")] {
                let f = Facts { kind, missing: Some(Path::new(file)), ..demo() };
                let text = t!("kit.frame.missing", file = file);
                assert!(text.contains(file));
                let text = format!("{text} {}", t!("kit.frame.missing.why"));
                assert_eq!(notices(f.clone(), host), one(Tone::Bad, text.clone(), None));
                assert_eq!(notices(Facts { run: Run::Running, ..f }, host), one(Tone::Warn, text, None));
            }
            assert_eq!(notices(Facts { run: Run::Crashed, ..demo() }, host), one(Tone::Bad, t!("kit.frame.crashed.note"), log.clone()));
            assert_eq!(notices(Facts { run: Run::Crashed, log: false, ..demo() }, host), one(Tone::Bad, t!("kit.frame.crashed.note"), None));
            assert_eq!(notices(Facts { run: Run::GaveUp, ..demo() }, host), one(Tone::Bad, t!("kit.frame.gave_up.note"), None));
            assert_eq!(notices(Facts { autostart: Some(Autostart::OffByWindows), ..demo() }, host), one(Tone::Warn, t!("kit.frame.autostart_off"), None));
            let other = "D:\\Old\\demo.exe";
            let copy = Facts { autostart: Some(Autostart::OtherCopy(other.into())), ..demo() };
            assert_eq!(notices(copy.clone(), host), one(Tone::Accent, t!("kit.frame.autostart_other", file = other), None));
            assert_eq!(notices(Facts { background: false, ..copy }, host), [], "without the switch no word about it");
            // The log is named only if the menu can open it, and the reason only if there is one.
            for (log, page_error) in [(true, None), (false, None), (true, Some("Access is denied.")), (false, Some("Access is denied."))] {
                let f = Facts { page: PageState::Failed, log, page_error, ..demo() };
                let parts = [Some(t!("kit.frame.no_page")), page_error.map(|why| t!("kit.frame.no_page.why", why = why)), log.then(|| t!("kit.frame.no_page.log"))];
                let text = parts.into_iter().flatten().collect::<Vec<_>>().join(" ");
                assert_eq!((text.contains(&t!("kit.frame.log")), text.contains("denied")), (log, page_error.is_some()), "{text}");
                assert_eq!(entries(&describe(&f, host)).contains(&Event::Log), log);
                assert_eq!(notices(f, host), one(Tone::Warn, text, Some((t!("kit.frame.retry"), Event::Retry))));
            }
            for page in [PageState::NotNeeded, PageState::Loading, PageState::Here] {
                assert_eq!(notices(Facts { page, ..demo() }, host), []);
            }
        }
    }

    /// A newer version, and what was new in the one that came: the last notices, under whatever is wrong.
    #[test]
    fn versions() {
        let (newer, news) = (News { version: "1.3", notes: "• Faster\n• Smaller" }, News { version: "1.2", notes: "" });
        let shown = |f: Facts| describe(&f, Host::Toolbox).notices.into_iter().map(|n| (n.tone, n.text, n.details, n.button.map(|(_, e)| e))).collect::<Vec<_>>();
        let there = |button| (Tone::Accent, t!("kit.frame.newer", version = "1.3"), newer.notes.to_string(), button);
        assert_eq!(shown(Facts { newer: Some(newer), can_update: true, ..demo() }), [there(Some(Event::Update))]);
        assert_eq!(shown(Facts { newer: Some(newer), can_update: false, update_waits: true, ..demo() }), [there(None)], "another one is being updated");
        assert_eq!(shown(Facts { newer: Some(newer), can_update: true, step: Some("Loading"), ..demo() }), [there(None)]);
        let seen = (Tone::Good, t!("kit.frame.news", version = "1.2"), String::new(), Some(Event::NewsSeen));
        assert_eq!(shown(Facts { news: Some(news), ..demo() }), [seen]);
        let all = shown(Facts { newer: Some(newer), news: Some(news), run: Run::Crashed, ..demo() });
        assert_eq!(all.iter().map(|n| n.0).collect::<Vec<_>>(), [Tone::Bad, Tone::Accent, Tone::Good]);

        let mut app = App::new(Host::Toolbox, vec2(700.0, 500.0));
        let f = Facts { newer: Some(newer), news: Some(News { notes: "Many colours", ..news }), can_update: true, ..demo() };
        assert_eq!(app.click(&f, &t!("kit.frame.update")), [Event::Update]);
        assert!(app.sees("Many colours") && !app.sees(newer.notes), "what could come is folded");
        assert_eq!(app.click(&f, &t!("kit.frame.news.seen")), [Event::NewsSeen]);
    }

    /// It did not end, its files can be loaded again, it crashed before – over every kind × run × host, with and without its
    /// file and a step. All of it only adds to the frame; what is there otherwise stays as it was.
    #[test]
    fn what_went_wrong() {
        let file = Path::new("C:\\Demo\\demo.exe");
        let (step, at) = ("Installing 1.3.0 …", "2026-12-22 19:31");
        let missing = format!("{} {}", t!("kit.frame.missing", file = file.display()), t!("kit.frame.missing.why"));
        let stuck_notice = Notice { tone: Tone::Bad, text: t!("kit.frame.stuck", name = "Kit demo"), details: String::new(), button: Some((t!("kit.frame.force"), Event::ForceEnd)) };
        assert!(stuck_notice.text.contains("Kit demo") && !stuck_notice.text.contains('{'));
        let mut rows = 0;
        for (kind, run, host) in KINDS.into_iter().flat_map(|k| RUNS.into_iter().flat_map(move |r| HOSTS.map(|h| (k, r, h)))) {
            for bits in 0..32 {
                let on = |bit: u32| bits & (1 << bit) != 0;
                let (stuck, can_fetch, crashed, gone, updating) = (on(0), on(1), on(2), on(3), on(4));
                let plain = Facts { kind, run, missing: gone.then_some(file), step: updating.then_some(step), ..demo() };
                let f = Facts { stuck, can_fetch, last_crash: crashed.then_some(at), ..plain.clone() };
                let (before, frame) = (describe(&plain, host), describe(&f, host));
                let case = format!("{kind:?}, {run:?}, {host:?}, stuck: {stuck}, can_fetch: {can_fetch}, last_crash: {crashed}, missing: {gone}, step: {updating}");

                // Whatever `run` says – also "Not running" – but nobody else can end it.
                let expected = stuck && host == Host::Toolbox;
                assert_eq!(frame.notices.first() == Some(&stuck_notice), expected, "{case}");
                let mut rest = frame.notices[expected as usize..].to_vec();
                assert!(!rest.contains(&stuck_notice), "{case}");

                // The button belongs to the notice about the file and to no other one.
                assert_eq!(rest.iter().filter(|n| n.text == missing).count(), gone as usize, "{case}");
                let fetch = (can_fetch && gone && !updating).then(|| (t!("kit.frame.fetch"), Event::Fetch));
                for n in rest.iter_mut().filter(|n| n.text == missing) {
                    assert_eq!(n.button.take(), fetch, "{case}");
                }

                assert_eq!(frame.note, crashed.then(|| t!("kit.frame.last_crash", at = at)), "{case}");
                assert!(frame.note.as_ref().is_none_or(|n| n.contains(at)));
                assert_eq!(Frame { notices: rest, note: None, ..frame }, before, "{case}");
                rows += 1;
            }
        }
        assert_eq!(rows, 2 * 4 * 2 * 32);
    }

    #[test]
    fn the_switches() {
        let switches = |f: &Facts, host| describe(f, host).switches;
        let autostart = |on| Switch { label: t!("kit.frame.autostart"), hint: String::new(), on, event: Event::Autostart(!on) };
        let crash = |on| Switch { label: t!("kit.frame.restart_crash"), hint: t!("kit.frame.restart_crash.hint"), on, event: Event::RestartAfterCrash(!on) };
        for (state, on) in [(Autostart::Off, false), (Autostart::On, true), (Autostart::OffByWindows, false), (Autostart::OtherCopy("x.exe".into()), false)] {
            let f = Facts { autostart: Some(state), ..demo() };
            assert_eq!(switches(&f, Host::Alone), [autostart(on)]);
            assert_eq!(switches(&f, Host::Toolbox), [autostart(on), crash(false)]);
            assert_eq!(switches(&Facts { restart_after_crash: true, ..f.clone() }, Host::Toolbox), [autostart(on), crash(true)]);
            for (kind, background) in [(Kind::Kit, false), (Kind::Exe, true)] {
                assert_eq!(HOSTS.map(|h| switches(&Facts { kind, background, ..f.clone() }, h).len()), [0, 0], "{kind:?}");
            }
        }
        assert_eq!(switches(&Facts { autostart: None, ..demo() }, Host::Alone), []);
        // The icon: every program that says it can do without, also a game – and always last.
        let icon = |on| Switch { label: t!("kit.frame.icon"), hint: t!("kit.frame.icon.hint"), on, event: Event::Icon(!on) };
        for on in [true, false] {
            let f = Facts { icon: Some(on), ..demo() };
            assert_eq!(switches(&f, Host::Alone), [autostart(false), icon(on)]);
            assert_eq!(switches(&f, Host::Toolbox), [autostart(false), crash(false), icon(on)]);
            let game = Switch { hint: t!("kit.frame.icon.hint.toolbox"), ..icon(on) };
            assert_eq!(HOSTS.map(|h| switches(&Facts { background: false, ..f.clone() }, h)), [[game.clone()], [game]]);
        }
    }

    /// The frame in memory, and what it wanted since the last look.
    struct App {
        screen: Screen,
        host: Host,
        events: Vec<Event>,
    }

    impl App {
        fn new(host: Host, size: egui::Vec2) -> Self {
            let mut screen = Screen::default();
            screen.size = size;
            // The first pictures are the final ones.
            super::super::load_icons_directly(&screen.ctx);
            Self { screen, host, events: vec![] }
        }

        fn draw(&mut self, f: &Facts, events: Vec<egui::Event>) {
            let Self { screen, host, events: out } = self;
            screen.draw(events, |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    super::super::page_scroll(ui, |ui| out.extend(show(ui, f, *host)));
                });
            });
        }

        fn click_at(&mut self, f: &Facts, at: Pos2) {
            for events in click(at) {
                self.draw(f, events);
            }
        }

        /// A click on what a screen reader calls `name`; what the frame wanted then.
        fn click(&mut self, f: &Facts, name: &str) -> Vec<Event> {
            self.draw(f, vec![]);
            self.click_at(f, self.screen.place(name).center());
            std::mem::take(&mut self.events)
        }

        fn choose(&mut self, f: &Facts, name: &str) -> Vec<Event> {
            assert_eq!(self.click(f, &t!("kit.more")), []);
            self.click(f, name)
        }

        fn sees(&self, name: &str) -> bool {
            self.screen.spoken().iter().any(|s| s == name)
        }
    }

    const WIDE: egui::Vec2 = vec2(800.0, 600.0);

    #[test]
    fn a_click_says_what_the_user_wants() {
        let running = Facts { run: Run::Running, own_window: true, ..demo() };
        let mut app = App::new(Host::Toolbox, WIDE);
        assert_eq!(app.click(&demo(), &t!("kit.frame.start")), [Event::Start]);
        assert_eq!(app.click(&running, &t!("kit.frame.open")), [Event::Open]);
        assert_eq!(app.click(&demo(), &t!("kit.frame.autostart")), [Event::Autostart(true)]);
        let on = Facts { autostart: Some(Autostart::On), restart_after_crash: true, ..demo() };
        assert_eq!(app.click(&on, &t!("kit.frame.autostart")), [Event::Autostart(false)]);
        assert_eq!(app.click(&on, &t!("kit.frame.restart_crash")), [Event::RestartAfterCrash(false)]);
        assert_eq!(app.click(&Facts { run: Run::Crashed, ..demo() }, &t!("kit.frame.log")), [Event::Log]);
        assert_eq!(app.click(&Facts { page: PageState::Failed, ..demo() }, &t!("kit.frame.retry")), [Event::Retry]);
        // Without a further question: the notice has said what is lost.
        for run in RUNS {
            assert_eq!(app.click(&Facts { stuck: true, run, ..demo() }, &t!("kit.frame.force")), [Event::ForceEnd], "{run:?}");
            app.draw(&demo(), vec![]);
        }
        assert_eq!(app.click(&gone(), &t!("kit.frame.fetch")), [Event::Fetch]);

        for (id, event) in [
            ("kit.frame.stop", Event::Stop),
            ("kit.frame.restart", Event::Restart),
            ("kit.frame.folder", Event::Folder),
            ("kit.frame.log", Event::Log),
            ("kit.frame.settings_file", Event::SettingsFile),
            ("kit.frame.readme", Event::Readme),
            ("kit.frame.update", Event::Update),
        ] {
            assert_eq!(app.choose(&running, &t!(id)), [event], "{id}");
        }
        let mut alone = App::new(Host::Alone, WIDE);
        assert_eq!(alone.choose(&running, &t!("kit.tray.update")), [Event::Update]);
    }

    /// By keyboard: Tab reaches the main button, then the menu; Space turns a switch, and the focus stays there when
    /// a notice above it goes away.
    #[test]
    fn by_keyboard() {
        let mut app = App::new(Host::Toolbox, WIDE);
        let off = Facts { autostart: Some(Autostart::OffByWindows), ..demo() };
        app.draw(&off, vec![]);
        for id in ["kit.frame.start", "kit.more", "kit.frame.autostart"] {
            app.draw(&off, key(Key::Tab));
            app.draw(&off, vec![]);
            assert_eq!(app.screen.focused_name(), t!(id));
        }
        app.draw(&off, key(Key::Space));
        assert_eq!(app.events, [Event::Autostart(true)]);
        let on = Facts { autostart: Some(Autostart::On), ..demo() };
        app.draw(&on, vec![]);
        app.draw(&on, vec![]);
        assert_eq!(app.screen.focused_name(), t!("kit.frame.autostart"));
    }

    /// Only the button that ends it by force is red.
    #[test]
    fn the_red_button() {
        let mut app = App::new(Host::Toolbox, WIDE);
        let f = Facts { stuck: true, page: PageState::Failed, ..gone() };
        app.draw(&f, vec![]);
        app.draw(&f, vec![]);
        let mut red = None;
        app.screen.draw(vec![], |ui| red = Some(super::super::danger_fill(ui)));
        app.draw(&f, vec![]);
        let grounds: Vec<(Rect, Color32)> = app.screen.shapes().iter().filter_map(|s| if let egui::Shape::Rect(r) = s { Some((r.rect, r.fill)) } else { None }).collect();
        for (id, is_red) in [("kit.frame.force", true), ("kit.frame.fetch", false), ("kit.frame.retry", false)] {
            let place = app.screen.place(&t!(id));
            let ground = grounds.iter().find(|(r, _)| r.center().distance(place.center()) < 1.0 && (r.width() - place.width()).abs() < 3.0);
            assert_eq!(ground.map(|(_, fill)| Some(*fill) == red), Some(is_red), "{id}: {ground:?}");
        }
    }

    /// The focus is on a button in a notice when it turns out that the program does not end. The red button comes above it:
    /// the Enter that was meant for the other one must not press it.
    #[test]
    fn the_focus_never_jumps_to_the_red_button() {
        let crashed = Facts { run: Run::Crashed, ..demo() };
        for (f, id, event) in [(gone(), "kit.frame.fetch", Event::Fetch), (crashed, "kit.frame.log", Event::Log), (Facts { page: PageState::Failed, ..demo() }, "kit.frame.retry", Event::Retry)] {
            let mut app = App::new(Host::Toolbox, WIDE);
            app.draw(&f, vec![]);
            for _ in 0..3 {
                app.draw(&f, key(Key::Tab));
                app.draw(&f, vec![]);
                if app.screen.focused_name() == t!(id) {
                    break;
                }
            }
            assert_eq!(app.screen.focused_name(), t!(id));
            let stuck = Facts { stuck: true, ..f.clone() };
            app.draw(&stuck, vec![]);
            app.draw(&stuck, vec![]);
            assert!(app.sees(&t!("kit.frame.force")));
            assert_eq!(app.screen.focused_name(), t!(id));
            app.draw(&stuck, key(Key::Enter));
            assert_eq!(std::mem::take(&mut app.events), [event]);
            // And back: it ended.
            app.draw(&f, vec![]);
            app.draw(&f, vec![]);
            assert_eq!(app.screen.focused_name(), t!(id));
        }
    }

    /// Between the status and the description, grey and small, with nothing to click.
    #[test]
    fn the_last_crash_stands_below_the_status() {
        for run in RUNS {
            let mut app = App::new(Host::Toolbox, WIDE);
            let f = Facts { run, last_crash: Some("2026-12-22 19:31"), ..demo() };
            let buttons = |app: &App| app.screen.nodes().filter(|(_, n)| n.role() == Role::Button).count();
            app.draw(&demo(), vec![]);
            let without = buttons(&app);
            app.draw(&f, vec![]);
            assert_eq!(buttons(&app), without + (run == Run::Crashed) as usize, "only \"Open log\" after a crash");
            let note = app.screen.place(&t!("kit.frame.last_crash", at = "2026-12-22 19:31"));
            let status = app.screen.place(&format!("{} · v1.2.0", describe(&f, Host::Toolbox).status.line()));
            let words = app.screen.place("Shows every block.");
            assert!(status.max.y <= note.min.y && note.max.y <= words.min.y, "{status:?} {note:?} {words:?}");
            assert!(note.height() < status.height() + 1.0, "one line: {note:?}");
        }
    }

    #[test]
    fn removing_asks_first() {
        let f = demo();
        let (item, title, yes) = (t!("kit.frame.remove"), t!("kit.frame.remove.title", name = "Kit demo"), t!("kit.frame.remove.yes"));
        let asked = || {
            let mut app = App::new(Host::Toolbox, WIDE);
            assert_eq!(app.choose(&f, &item), []);
            assert!(app.sees(&title) && app.sees(&t!("kit.frame.remove.text")));
            app
        };
        let mut app = asked();
        assert_eq!(app.click(&f, &t!("kit.cancel")), []);
        app.draw(&f, vec![]);
        assert!(!app.sees(&title));
        // And again, this time in earnest – once.
        assert_eq!(app.choose(&f, &item), []);
        assert_eq!(app.click(&f, &yes), [Event::Remove]);
        app.draw(&f, vec![]);
        assert_eq!((app.sees(&title), app.events.len()), (false, 0));

        let mut app = asked();
        app.draw(&f, key(Key::Escape));
        app.draw(&f, vec![]);
        assert_eq!((app.sees(&title), app.events.len()), (false, 0));

        // Another program was shown meanwhile: the question is gone, and never belonged to that one.
        let mut app = asked();
        let other = Facts { id: "other", name: "Other", ..demo() };
        for f in [&other, &other, &f, &f] {
            app.draw(f, vec![]);
            assert!(!app.sees(&title) && !app.sees(&t!("kit.frame.remove.title", name = "Other")));
        }
        assert_eq!(app.events, []);

        let mut alone = App::new(Host::Alone, WIDE);
        alone.click(&f, &t!("kit.more"));
        assert!(alone.sees(&t!("kit.frame.folder")) && !alone.sees(&item));
    }

    /// By keyboard, in a window so low that the menu scrolls: the entry comes into view, the Enter that chose it does
    /// not answer the question, and after Esc the focus is on ⋯ again.
    #[test]
    fn removing_by_keyboard() {
        let mut app = App::new(Host::Toolbox, vec2(320.0, 200.0));
        let (f, item) = (demo(), t!("kit.frame.remove"));
        let press = |app: &mut App, k: Key| {
            app.draw(&f, key(k));
            (0..8).for_each(|_| app.draw(&f, vec![]));
        };
        press(&mut app, Key::Tab);
        press(&mut app, Key::Tab);
        assert_eq!(app.screen.focused_name(), t!("kit.more"));
        press(&mut app, Key::Enter);
        for _ in 0..entries(&describe(&f, Host::Toolbox)).len() {
            press(&mut app, Key::Tab);
        }
        assert_eq!(app.screen.focused_name(), item);
        let window = Rect::from_min_size(Pos2::ZERO, app.screen.size);
        assert!(window.contains_rect(app.screen.place(&item)), "{:?}", app.screen.place(&item));
        press(&mut app, Key::Enter);
        assert_eq!((app.sees(&item), app.screen.focused_name()), (false, t!("kit.cancel")));
        press(&mut app, Key::Escape);
        assert_eq!((app.screen.focused_name(), app.events.len()), (t!("kit.more"), 0));
    }

    #[test]
    fn hints_and_the_link_target() {
        let over = |app: &mut App, f: &Facts, name: &str| {
            app.draw(f, vec![]);
            let at = app.screen.place(name).center();
            app.draw(f, vec![egui::Event::PointerMoved(at)]);
            // egui waits a moment before it shows a hint.
            for _ in 0..12 {
                app.draw(f, vec![]);
            }
        };
        let mut app = App::new(Host::Toolbox, WIDE);
        over(&mut app, &demo(), &t!("kit.frame.restart_crash"));
        assert!(app.sees(&t!("kit.frame.restart_crash.hint")));
        app.click(&demo(), &t!("kit.more"));
        over(&mut app, &demo(), &t!("kit.frame.update"));
        assert!(app.sees(&t!("kit.frame.update.hint")));
        let mut app = App::new(Host::Toolbox, WIDE);
        over(&mut app, &gone(), &t!("kit.frame.fetch"));
        assert!(app.sees(&t!("kit.frame.fetch.hint")));

        let named = Facts { kind: Kind::Exe, start_label: "Play", start_link: Some("steam://run/1"), ..demo() };
        let mut app = App::new(Host::Toolbox, WIDE);
        app.draw(&named, vec![]);
        assert_eq!(super::super::hovered_target(&app.screen.ctx), None);
        over(&mut app, &named, "Play");
        assert_eq!(super::super::hovered_target(&app.screen.ctx).as_deref(), Some("steam://run/1"));
    }

    #[test]
    fn the_buttons_stand_beside_the_name_or_below_it() {
        for (width, beside) in [(800.0, true), (560.0, true), (320.0, false)] {
            let mut app = App::new(Host::Toolbox, vec2(width, 600.0));
            app.draw(&demo(), vec![]);
            let (name, start, more) = (app.screen.place("Kit demo"), app.screen.place(&t!("kit.frame.start")), app.screen.place(&t!("kit.more")));
            assert!(start.max.x < more.min.x && (start.center().y - more.center().y).abs() < 1.0, "{width}: {start:?} {more:?}");
            assert_eq!(start.min.x > name.max.x && start.min.y < name.max.y, beside, "{width}: {name:?} {start:?}");
            assert_eq!(start.min.y > app.screen.place("Shows every block.").max.y, !beside, "{width}");
            if beside {
                assert!((width - 8.0 - more.max.x).abs() <= 2.0, "at the right edge: {more:?}");
            }
        }
    }

    /// An update begins, goes on and ends: the text, ⋯, the switches and the page below stay where they are, at every width.
    /// Without the room that is kept the buttons went below the text at some of them, and came back up afterwards.
    #[test]
    fn nothing_moves_when_an_update_begins() {
        let steps = ["Suche nach Updates …", "Lade Version 10.10.10 …", "Installiere Version 10.10.10 …"].map(String::from);
        let still = Facts { description: "Temperatures, fans and power, in the taskbar and in a window of its own.", autostart: Some(Autostart::On), steps: &steps, ..demo() };
        let (mut above, mut below) = (0, 0);
        for width in (300..=900).step_by(20) {
            for run in [Run::Running, Run::Stopped] {
                let f = Facts { run, own_window: true, ..still.clone() };
                let mut app = App::new(Host::Toolbox, vec2(width as f32, 600.0));
                let mut places = |f: &Facts| {
                    app.draw(f, vec![]);
                    app.draw(f, vec![]);
                    [f.name, f.description, &t!("kit.more"), &t!("kit.frame.autostart"), &t!("kit.frame.restart_crash")].map(|name| app.screen.place(name))
                };
                let before = places(&f);
                if before[2].min.y < before[1].min.y { above += 1 } else { below += 1 }
                for step in ["Suche nach Updates …", "Lade Version 1.0.4 …", "Installiere Version 1.0.4 …"] {
                    // Less than half a point: egui rounds what it adds up from the left.
                    let during = places(&Facts { step: Some(step), ..f.clone() });
                    let still = during.iter().zip(&before).all(|(a, b)| (a.min - b.min).length() < 0.5 && (a.max - b.max).length() < 0.5);
                    assert!(still, "{width}, {run:?}, {step}: {during:?}, before {before:?}");
                }
                assert_eq!(places(&f), before, "{width}: afterwards");
            }
        }
        assert!(above > 5 && below > 5, "both layouts were looked at: {above}, {below}");
    }

    /// The same without its exe: "Download again" goes while the files are loaded, and what stood around it stays – also while
    /// it is another program that is being updated.
    #[test]
    fn nothing_moves_when_the_files_are_loaded_again() {
        let steps = ["Suche nach Updates …", "Lade Version 10.10.10 …", "Installiere Version 10.10.10 …"].map(String::from);
        let still = Facts { description: "Temperatures, fans and power, in the taskbar and in a window of its own.", steps: &steps, last_crash: Some("2026-12-22 19:31"), stuck: true, ..gone() };
        let (mut above, mut below) = (0, 0);
        for width in (200..=900).step_by(20) {
            for (run, kind) in [(Run::Running, Kind::Kit), (Run::Stopped, Kind::Kit), (Run::Crashed, Kind::Kit), (Run::Stopped, Kind::Exe)] {
                let f = Facts { run, kind, page: PageState::Failed, ..still.clone() };
                let mut app = App::new(Host::Toolbox, vec2(width as f32, 900.0));
                let mut places = |f: &Facts| {
                    app.draw(f, vec![]);
                    app.draw(f, vec![]);
                    let fetch = app.sees(&t!("kit.frame.fetch"));
                    assert_eq!(fetch, f.can_fetch && f.step.is_none(), "{width}, {run:?}, {:?}", f.step);
                    ([f.name, f.description, &t!("kit.more"), &t!("kit.frame.force"), &t!("kit.frame.retry")].map(|name| app.screen.place(name)), fetch)
                };
                let (before, _) = places(&f);
                if before[2].min.y < before[1].min.y { above += 1 } else { below += 1 }
                let waits = Facts { can_fetch: false, fetch_waits: true, ..f.clone() };
                for step in [None, Some("Suche nach Updates …"), Some("Lade Version 1.0.4 …"), Some("Installiere Version 1.0.4 …")] {
                    let (during, _) = places(&Facts { step, ..waits.clone() });
                    // In an even narrower one the step itself needs another line; the room in the notice stays all the same.
                    let down = if width < 300 { during[3].min.y - before[3].min.y } else { 0.0 };
                    let moved = |a: &Rect, b: &Rect| (a.min - b.min - vec2(0.0, down)).length().max((a.max - b.max - vec2(0.0, down)).length());
                    let still = during.iter().zip(&before).skip(if width < 300 { 3 } else { 0 }).all(|(a, b)| moved(a, b) < 0.5);
                    assert!(still, "{width}, {run:?}, {kind:?}, {step:?}: {during:?}, before {before:?}");
                }
                assert_eq!(places(&f).0, before, "{width}: afterwards");
            }
        }
        assert!(above > 5 && below > 5, "both layouts were looked at: {above}, {below}");
    }

    /// 640×400 at 200 % is 320×200 points. Everything to click and to read is inside the width, whatever the state;
    /// the menu and the question are inside the window altogether.
    #[test]
    fn nothing_is_cut_off_in_a_narrow_window() {
        let size = vec2(320.0, 200.0);
        let window = Rect::from_min_size(Pos2::ZERO, size);
        let file = Path::new("C:\\Users\\Somebody\\Documents\\Windows Toolbox\\programs\\kit_demo\\a_rather_long_name_for_a_program.exe");
        let long = Facts {
            name: "A program with a rather long name that needs two lines",
            description: "And a description that is longer than one line of a narrow window as well.",
            status: "CPU 48 °C · GPU 41 °C · 3 fans · everything is as it should be",
            own_window: true,
            autostart: Some(Autostart::OtherCopy(file.display().to_string())),
            page: PageState::Failed,
            ..demo()
        };
        let mut cases = vec![demo(), Facts { built_here: true, ..demo() }];
        for run in RUNS {
            cases.push(Facts { run, ..long.clone() });
            cases.push(Facts { run, missing: Some(file), ..long.clone() });
            // Everything at once.
            cases.push(Facts { run, missing: Some(file), can_fetch: true, stuck: true, last_crash: Some("2026-12-22 19:31"), ..long.clone() });
            cases.push(Facts { run, step: Some("Version 1.3.0 wird heruntergeladen – 48 von 112 MB, noch etwa eine Minute"), ..long.clone() });
            cases.push(Facts { run, start_label: "Mit den gewählten Einstellungen im Fenster spielen, bitte", own_window: false, ..long.clone() });
        }
        for (f, host) in cases.iter().flat_map(|f| HOSTS.map(|h| (f, h))) {
            let mut app = App::new(host, size);
            app.draw(f, vec![]);
            app.draw(f, vec![]);
            let case = format!("{:?} {host:?} {:?}", f.run, f.step);
            let check = |app: &App, inside: &dyn Fn(Rect) -> bool, roles: &[Role]| {
                let mut seen = 0;
                for (_, n) in app.screen.nodes().filter(|(_, n)| roles.contains(&n.role())) {
                    let b = n.bounds().expect("a place");
                    let rect = Rect::from_min_max(pos2(b.x0 as f32, b.y0 as f32), pos2(b.x1 as f32, b.y1 as f32));
                    assert!(inside(rect), "{case}: {:?} {:?} is at {rect:?}", n.label(), n.value());
                    seen += 1;
                }
                seen
            };
            let in_width = |r: Rect| r.min.x >= 0.0 && r.max.x <= size.x;
            assert!(check(&app, &in_width, &[Role::Button, Role::Switch, Role::Label]) >= 4);

            app.draw(f, vec![]);
            app.click(f, &t!("kit.more"));
            app.draw(f, vec![]);
            let popups: Vec<Rect> = app.screen.ctx.memory(|m| {
                let ids: Vec<_> = m.areas().visible_layer_ids().into_iter().filter(|l| l.order == egui::Order::Foreground).collect();
                ids.into_iter().filter_map(|l| m.area_rect(l.id)).collect()
            });
            assert_eq!(popups.len(), 1, "{case}");
            assert!(window.contains_rect(popups[0]), "{case}: the menu is at {:?}", popups[0]);
            check(&app, &in_width, &[Role::Button, Role::Label]);
        }

        // The question, for a name of an ordinary length.
        let f = Facts { name: "Hardware Monitor", folder: false, log: false, settings_file: false, readme: false, ..demo() };
        let mut app = App::new(Host::Toolbox, size);
        app.choose(&f, &t!("kit.frame.remove"));
        app.draw(&f, vec![]);
        for name in [t!("kit.cancel"), t!("kit.frame.remove.yes"), t!("kit.frame.remove.title", name = f.name)] {
            assert!(window.contains_rect(app.screen.place(&name)), "{name}: {:?}", app.screen.place(&name));
        }
    }

    /// The menu is as wide as its words, not as the window, and hides nothing where there is room for all of it.
    #[test]
    fn the_menu_is_no_larger_than_it_must_be() {
        let mut app = App::new(Host::Toolbox, WIDE);
        let f = Facts { built_here: true, run: Run::Running, own_window: true, ..demo() };
        app.click(&f, &t!("kit.more"));
        app.draw(&f, vec![]);
        let places = [t!("kit.frame.stop"), t!("kit.frame.built_here"), t!("kit.frame.remove")].map(|name| app.screen.place(&name));
        assert!(places[0].width() < 320.0, "{places:?}");
        assert!(places[1].height() < 20.0, "the longest line is one line: {places:?}");
        assert!(places[0].min.y < places[1].min.y && places[1].max.y < places[2].min.y && places[2].max.y < WIDE.y, "{places:?}");
    }

    /// Even much narrower nothing breaks.
    #[test]
    fn it_can_be_drawn_at_any_width() {
        for width in [1.0, 40.0, 92.0, 180.0] {
            let mut app = App::new(Host::Toolbox, vec2(width, 200.0));
            for run in RUNS {
                app.draw(&Facts { run, missing: Some(Path::new("demo.exe")), ..demo() }, vec![]);
                app.draw(&Facts { run, stuck: true, last_crash: Some("2026-12-22 19:31"), ..gone() }, vec![]);
                app.draw(&Facts { run, stuck: true, can_fetch: false, fetch_waits: true, ..gone() }, vec![]);
            }
        }
    }
}
