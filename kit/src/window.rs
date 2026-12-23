//! A program's settings page in a small window of its own (DESIGN.md 4.4) – for "Settings" in its tray menu when
//! there is no Toolbox to show it. Written once here, used by every program that switches on the kit's feature
//! `window`; no program writes egui code for it.
//!
//! The window is a second process of the same exe (`--page-window`): the program in the background stays without
//! egui in memory, and the window costs nothing once it is closed. It talks to the background over the program's
//! pipe exactly as the Toolbox's window does – `hello` wanting the page, `set` and `action` back, toasts shown –
//! and draws the page with the same renderer, `ui::PageView`, in the same frame, `ui::frame`.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use egui::{Color32, TextStyle};
use windows_sys::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};

use crate::app::icon::{autostart_now, installed_exe, set_autostart};
use crate::app::{self, Look};
use crate::ipc::{self, Conn};
use crate::manifest::Manifest;
use crate::page::Page;
use crate::proto::{Command, KIT_UPDATE, PROTOCOL, State, Status, ToolboxHello, Want};
use crate::ui::frame::{self, Autostart, Event, Facts, Host, PageState, Run};
use crate::ui::{self, PageView, Toast, WindowPlace};
use crate::{Meta, i18n, process, t, update};

/// How large the window opens (points), at the bottom right over the tray, until it remembers a place of its own
/// (`ui::viewport_remembered`).
const SIZE: [f32; 2] = [560.0, 640.0];

/// The smallest and the largest size of the text, as in the Toolbox.
const ZOOM: [f32; 2] = [0.5, 3.0];

/// What the background has said since the window last looked, collected by the reading thread.
#[derive(Default)]
struct News {
    /// Something came, whatever it was.
    came: bool,
    /// The version that runs, and its process.
    hello: Option<(String, u32)>,
    page: Option<Page>,
    status: Option<Status>,
    /// A Toolbox has changed language, colours or size.
    look: Option<Look>,
    /// Text, and whether it is an error.
    toasts: Vec<(String, bool)>,
    /// The background has ended (`bye`, or the pipe broke): the window closes.
    gone: bool,
}

/// The window's process: connects to the program running in the background and shows its page until the window is
/// closed or the program ends. `look`: language, theme and size the program remembers.
pub fn run(meta: &Meta, look: &Look) {
    let conn = match ipc::connect(meta.id) {
        Ok(c) => c,
        Err(e) => return app::log(&format!("the settings window found no program to talk to: {e}")),
    };
    if conn.send(&hello(look)).is_err() {
        return;
    }
    let news = Arc::new(Mutex::new(News::default()));
    let mut window = PageWindow::new(*meta, look.clone(), conn.clone(), news.clone());
    let title = window.title();
    let (viewport, place) = ui::viewport_remembered(&title, SIZE, &app::data_dir().join("window.json"));
    let viewport = viewport.with_min_inner_size([360.0, 280.0]);
    let options = eframe::NativeOptions { viewport, renderer: eframe::Renderer::Glow, ..Default::default() };
    let result = eframe::run_native(
        &title,
        options,
        Box::new(move |cc| {
            place.settle(&cc.egui_ctx);
            ui::theme(&cc.egui_ctx, &window.look.theme, window.look.zoom);
            follow(conn, news, cc.egui_ctx.clone());
            window.place = place;
            Ok(Box::new(window))
        }),
    );
    if let Err(e) = result {
        ui::no_window(&title, &e);
    }
}

const WANT: [Want; 3] = [Want::Page, Want::Status, Want::Look];

/// What the window asks for, in which look. Sent again, the program remembers the look and sends everything anew.
fn hello(look: &Look) -> Command {
    Command::Hello(ToolboxHello { protocol: PROTOCOL, language: look.language.clone(), theme: look.theme.clone(), zoom: look.zoom, want: WANT.to_vec(), exe: String::new() })
}

/// Reads what the background sends, on a thread of its own; every message repaints the window.
fn follow(conn: Arc<Conn>, news: Arc<Mutex<News>>, ctx: egui::Context) {
    std::thread::spawn(move || {
        while let Some(state) = conn.read::<State>() {
            let mut n = lock(&news);
            match state {
                State::Hello { version, pid, .. } => n.hello = Some((version, pid)),
                State::Page(page) => n.page = Some(page),
                State::Status(status) => n.status = Some(status),
                State::Look { language, theme, zoom } => n.look = Some(Look { language, theme, zoom }),
                State::Toast { text, error } => n.toasts.push((text, error)),
                State::Bye => break,
                State::Tray(_) | State::Unknown => continue,
            }
            n.came = true;
            drop(n);
            ctx.request_repaint();
        }
        lock(&news).gone = true;
        ctx.request_repaint();
    });
}

fn lock(news: &Mutex<News>) -> std::sync::MutexGuard<'_, News> {
    news.lock().unwrap_or_else(|e| e.into_inner())
}

/// What the window finds out for itself. It looks when the program has said something and when it gets the focus –
/// what changes around it was mostly done in another window – and never on a timer.
#[derive(Default)]
struct Around {
    /// A Toolbox runs: its language, colours and size count, and are changed there.
    toolbox: bool,
    /// `None`: the program does not run in the background.
    autostart: Option<Autostart>,
    log: bool,
    settings_file: bool,
    readme: Option<PathBuf>,
}

/// What an event of the frame means in this window.
#[derive(Debug, PartialEq)]
enum Does {
    Tell(Command),
    /// Open it with whatever Windows uses for it.
    Open(PathBuf),
    Autostart(bool),
    /// Only the Toolbox's frame offers it.
    Nothing,
}

struct PageWindow {
    meta: Meta,
    manifest: Manifest,
    /// The program's folder, and its file `data\log.txt`, `data\settings.json`.
    folder: PathBuf,
    log: PathBuf,
    settings_file: PathBuf,
    exe: PathBuf,
    /// Built on this PC: it lies in `dist\`, below its sources.
    built_here: bool,
    /// What the program has: changed here, or by a Toolbox.
    look: Look,
    /// It came from a Toolbox since the last frame, whose size does not count before the next one.
    look_is_new: bool,
    conn: Arc<Conn>,
    news: Arc<Mutex<News>>,
    /// What the program has said so far. The version is that of the running process, not of the file.
    version: String,
    status: Option<Status>,
    page: Option<Page>,
    gone: bool,
    /// The background runs the very file this window runs. An older one, whose exe a build or an update has replaced
    /// meanwhile, may not know `KIT_UPDATE`.
    same_build: bool,
    around: Around,
    focused: bool,
    view: PageView,
    toast: Toast,
    place: WindowPlace,
    first_frame: bool,
}

impl PageWindow {
    fn new(meta: Meta, look: Look, conn: Arc<Conn>, news: Arc<Mutex<News>>) -> Self {
        let manifest = Manifest::parse(meta.manifest).unwrap_or_else(|_| Manifest { id: meta.id.into(), name: meta.id.into(), ..Manifest::default() });
        Self {
            meta,
            manifest,
            folder: app::program_dir(),
            log: app::data_dir().join("log.txt"),
            settings_file: app::data_dir().join("settings.json"),
            exe: installed_exe(&meta),
            built_here: update::developer_copy(&app::program_dir()),
            look,
            look_is_new: false,
            conn,
            news,
            version: String::new(),
            status: None,
            page: None,
            gone: false,
            same_build: false,
            around: Around::default(),
            focused: false,
            view: PageView::default(),
            toast: Toast::default(),
            place: WindowPlace::default(),
            first_frame: true,
        }
    }

    fn title(&self) -> String {
        t!("kit.window.title", name = self.manifest.name.get(&i18n::language()))
    }

    /// Everything that does not need the window to be seen: eframe calls this for a minimised window too.
    fn tick(&mut self, ctx: &egui::Context) {
        self.place.note(ctx);
        let news = std::mem::take(&mut *lock(&self.news));
        if let Some((version, pid)) = news.hello {
            self.version = version;
            self.same_build = std::env::current_exe().is_ok_and(|exe| process::runs_from(pid, &exe) == Some(true));
        }
        self.status = news.status.or(self.status.take());
        self.page = news.page.or(self.page.take());
        if let Some(look) = news.look {
            self.apply(ctx, look);
            self.look_is_new = true;
        }
        for (text, error) in news.toasts {
            self.toast.show(text, error);
        }
        self.gone |= news.gone;
        if self.gone {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        let focused = ctx.input(|i| i.raw.focused);
        if news.came || focused && !self.focused {
            self.look_around();
        }
        self.focused = focused;
    }

    fn look_around(&mut self) {
        // The README of a copy built here lies among its sources.
        let above = self.folder.parent().filter(|_| self.built_here);
        self.around = Around {
            toolbox: ipc::exists(ipc::TOOLBOX),
            autostart: self.manifest.background.then(|| autostart_now(&self.meta)),
            log: self.log.is_file(),
            settings_file: self.settings_file.is_file(),
            readme: [Some(self.folder.as_path()), above].into_iter().flatten().map(|dir| dir.join("README.md")).find(|f| f.is_file()),
        };
    }

    /// What the frame has to know. `status`: the program's last one.
    fn facts<'a>(&'a self, status: &'a Status, language: &str) -> Facts<'a> {
        let m = &self.manifest;
        let updatable = m.repository.is_some() && m.update_key.is_some();
        Facts {
            id: self.meta.id,
            name: m.name.get(language),
            description: m.description.get(language),
            version: &self.version,
            kit: m.kit.as_deref().unwrap_or_default(),
            exe: Some(&self.exe),
            run: if status.running { Run::Running } else { Run::Stopped },
            health: status.state,
            status: &status.text,
            start_label: m.button.as_ref().map_or("", |b| b.get(language)),
            own_window: m.window,
            background: m.background,
            folder: true,
            log: self.around.log,
            settings_file: self.around.settings_file,
            readme: self.around.readme.is_some(),
            can_update: updatable && self.same_build,
            built_here: updatable && self.built_here,
            autostart: self.around.autostart.clone(),
            icon: self.page.as_ref().and_then(|p| p.icon),
            page: if self.page.is_some() { PageState::Here } else { PageState::Loading },
            ..Facts::default()
        }
    }

    fn does(&self, event: Event) -> Does {
        match event {
            Event::Start => Does::Tell(Command::Start),
            Event::Stop => Does::Tell(Command::Stop),
            Event::Open => Does::Tell(Command::Show),
            Event::Update => Does::Tell(Command::Action { name: KIT_UPDATE.into(), confirmed: false }),
            Event::Retry => Does::Tell(hello(&self.look)),
            Event::Folder => Does::Open(self.folder.clone()),
            Event::Log => Does::Open(self.log.clone()),
            Event::SettingsFile => Does::Open(self.settings_file.clone()),
            Event::Readme => self.around.readme.clone().map_or(Does::Nothing, Does::Open),
            Event::Autostart(on) => Does::Autostart(on),
            Event::Icon(on) => Does::Tell(frame::icon_command(on)),
            Event::Restart | Event::Remove | Event::RestartAfterCrash(_) | Event::ForceEnd | Event::Fetch | Event::NewsSeen => Does::Nothing,
        }
    }

    fn act(&mut self, event: Event) {
        match self.does(event) {
            Does::Tell(command) => {
                // The click happened here; the window or the question that opens for it belongs to another process.
                unsafe { AllowSetForegroundWindow(ASFW_ANY) };
                self.send(vec![command]);
            }
            Does::Open(path) => {
                process::open(&path.to_string_lossy());
            }
            Does::Autostart(on) => {
                if let Err(e) = set_autostart(&self.meta, on) {
                    self.toast.show(t!("kit.tray.autostart_failed", why = e), true);
                }
                self.look_around();
            }
            Does::Nothing => {}
        }
    }

    /// One frame. Needs no window – a test draws it into memory.
    fn frame(&mut self, ui: &mut egui::Ui) {
        if self.first_frame {
            self.first_frame = false;
            ui::use_program_icon();
        }
        ui::focus_frame(ui.ctx());
        let look_is_new = std::mem::take(&mut self.look_is_new);
        // It comes with the first answer, before the page. Until then nobody knows whether the program works or not.
        let Some(status) = self.status.clone() else {
            egui::CentralPanel::default().show(ui, |ui| ui.spinner());
            return;
        };
        if !self.around.toolbox {
            egui::Panel::bottom("look").show(ui, |ui| self.look_row(ui, look_is_new));
        }
        egui::CentralPanel::default().show(ui, |ui| {
            ui::page_scroll(ui, |ui| {
                for event in frame::show(ui, &self.facts(&status, &i18n::language()), Host::Alone) {
                    self.act(event);
                }
                self.toast.ui(ui);
                ui.add_space(6.0);
                if let Some(page) = &self.page {
                    let commands = ui.push_id(self.meta.id, |ui| self.view.show(ui, page)).inner;
                    self.send(commands);
                }
            });
        });
    }

    /// Language, colours and size of the program, as long as no Toolbox says them.
    fn look_row(&mut self, ui: &mut egui::Ui, look_is_new: bool) {
        let mut look = self.look.clone();
        // Ctrl with plus, minus and 0 is egui's own.
        let now = ui.ctx().zoom_factor();
        if !look_is_new && (now - look.zoom).abs() > 0.001 {
            look.zoom = now;
        }
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            let languages = i18n::LANGUAGES.iter().map(|(code, name)| (*code, name.to_string()));
            choice(ui, "language", t!("kit.look.language"), &languages.collect::<Vec<_>>(), &mut look.language);
            let themes = [("system", t!("kit.look.system")), ("dark", t!("kit.look.dark")), ("light", t!("kit.look.light"))];
            choice(ui, "theme", t!("kit.look.theme"), &themes, &mut look.theme);
            let size = t!("kit.look.size", percent = (look.zoom * 100.0).round());
            name_before(ui, &size, 2.0 * button_height(ui) + ui.spacing().item_spacing.x);
            for (sign, step) in [("−", -0.1), ("+", 0.1)] {
                if ui.button(sign).accessible_name(format!("{size} {sign}")).clicked() {
                    look.zoom = ((look.zoom + step) * 100.0).round() / 100.0;
                }
            }
        });
        ui.add_space(4.0);
        look.zoom = look.zoom.clamp(ZOOM[0], ZOOM[1]);
        if look != self.look {
            self.change_look(ui.ctx(), look);
        }
    }

    /// Applied here at once; the program saves it and sends its page in it.
    fn change_look(&mut self, ctx: &egui::Context, look: Look) {
        // One that came since we last looked has its own look, and the program has it by now.
        if ipc::exists(ipc::TOOLBOX) {
            self.around.toolbox = true;
            return;
        }
        self.send(vec![hello(&look)]);
        self.apply(ctx, look);
    }

    fn apply(&mut self, ctx: &egui::Context, look: Look) {
        ui::theme(ctx, &look.theme, look.zoom);
        if i18n::set_language(&look.language) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(self.title()));
        }
        self.look = look;
    }

    fn send(&self, commands: Vec<Command>) {
        for command in commands {
            let _ = self.conn.send(&command);
        }
    }
}

/// The name of what follows, on one line with it: `width` is how wide that is.
fn name_before(ui: &mut egui::Ui, name: &str, width: f32) {
    let own = ui.painter().layout_no_wrap(name.to_string(), TextStyle::Body.resolve(ui.style()), Color32::PLACEHOLDER).size().x;
    if ui.available_size_before_wrap().x < own + ui.spacing().item_spacing.x + width {
        ui.end_row();
    }
    // Said before the first word of a row, or that word would stand higher than the rest.
    ui.set_row_height(button_height(ui));
    ui.label(name);
}

fn button_height(ui: &egui::Ui) -> f32 {
    ui.text_style_height(&TextStyle::Button) + 2.0 * ui.spacing().button_padding.y
}

/// A name and a drop-down with these values and their labels.
fn choice(ui: &mut egui::Ui, id: &str, name: String, values: &[(&str, String)], chosen: &mut String) {
    name_before(ui, &name, ui.spacing().combo_width);
    let current = values.iter().find(|(value, _)| value == chosen).map_or("", |(_, label)| label);
    let combo = egui::ComboBox::from_id_salt(id).selected_text(current).show_ui(ui, |ui| {
        for (value, label) in values {
            ui.selectable_value(chosen, value.to_string(), label);
        }
    });
    combo.response.accessible_name(name);
}

impl eframe::App for PageWindow {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.tick(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.frame(ui);
    }

    /// The window closes, also because the program has ended: what is still being typed goes to the program, and the
    /// place is remembered.
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        let typed = self.view.leave();
        self.send(typed);
        self.place.write();
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use egui::{Key, Role, vec2};

    use super::*;
    use crate::autostart;
    use crate::page::Block;
    use crate::proto::Health;
    use crate::ui::testing::{Screen, click, key};

    /// Runs in the background, can be updated, has no window of its own.
    const DEMO: Meta = Meta {
        id: "kit_window_test",
        version: "9.9.9",
        dist: "",
        manifest: r#"{"id":"kit_window_test","name":"Window Test","description":"Shows itself.","exe":"X.exe","protocol":1,"background":true,"repository":"a/b","update_key":"k"}"#,
    };
    /// A game: its own window, its own word for Start – and nothing to update it from.
    const GAME: Meta = Meta { id: "kit_window_test", version: "9.9.9", dist: "", manifest: r#"{"id":"kit_window_test","name":"Game","exe":"X.exe","protocol":1,"window":true,"button":"Play"}"# };

    /// The window drawn into memory, and the program's end of its pipe.
    struct Stage {
        window: PageWindow,
        program: Arc<Conn>,
        screen: Screen,
        /// One Toolbox pipe and one autostart entry: these tests take turns, also with those of `autostart`.
        _turn: std::sync::MutexGuard<'static, ()>,
    }

    impl Stage {
        fn new(meta: Meta) -> Stage {
            let turn = autostart::tests::sandboxed();
            let server = ipc::Server::bind(meta.id).unwrap();
            let accept = std::thread::spawn(move || server.accept().unwrap());
            let conn = ipc::connect(meta.id).unwrap();
            let news = Arc::new(Mutex::new(News::default()));
            let mut screen = Screen::default();
            screen.size = vec2(560.0, 640.0);
            follow(conn.clone(), news.clone(), screen.ctx.clone());
            // A language nobody knows leaves the one of the test process alone.
            let look = Look { language: "xx".into(), theme: "dark".into(), zoom: 1.0 };
            Stage { window: PageWindow::new(meta, look, conn, news), program: accept.join().unwrap(), screen, _turn: turn }
        }

        /// The program says this, and the window has heard it.
        fn say(&self, state: State) {
            lock(&self.window.news).came = false;
            self.program.send(&state).unwrap();
            let start = Instant::now();
            loop {
                let n = lock(&self.window.news);
                if n.came || n.gone {
                    return;
                }
                drop(n);
                assert!(start.elapsed() < Duration::from_secs(10), "{state:?} does not arrive");
                std::thread::sleep(Duration::from_millis(2));
            }
        }

        fn say_hello(&self, pid: u32) {
            self.say(State::Hello { protocol: 1, id: self.window.meta.id.into(), version: "1.2.3".into(), pid, own_icons: true });
        }

        fn say_status(&self, running: bool) {
            self.say(State::Status(Status { running, state: Health::Ok, text: "all fine".into() }));
        }

        /// What a program says first.
        fn greet(&self) {
            self.say_hello(std::process::id());
            self.say_status(true);
            self.say(State::Page(Page { blocks: vec![Block::Entry { label: "Name".into(), key: "name".into(), value: String::new(), secret: false }], ..Page::default() }));
        }

        /// A frame as eframe runs it.
        fn draw(&mut self, events: Vec<egui::Event>) {
            let (window, mut frame) = (&mut self.window, eframe::Frame::_new_kittest());
            self.screen.draw(events, |ui| {
                eframe::App::logic(window, ui.ctx(), &mut frame);
                eframe::App::ui(window, ui, &mut frame);
            });
        }

        fn click(&mut self, at: egui::Rect) {
            for events in click(at.center()) {
                self.draw(events);
            }
        }

        fn press(&mut self, name: &str) {
            self.click(self.screen.place(name));
        }

        /// Opens the drop-down with this name; its label beside it is called the same.
        fn unfold(&mut self, name: &str) {
            let combo = |n: &egui::accesskit::Node| n.role() == Role::ComboBox && n.label() == Some(name);
            let b = self.screen.nodes().find(|(_, n)| combo(n)).and_then(|(_, n)| n.bounds()).unwrap_or_else(|| panic!("no {name}"));
            self.click(egui::Rect::from_min_max(egui::pos2(b.x0 as f32, b.y0 as f32), egui::pos2(b.x1 as f32, b.y1 as f32)));
        }

        fn shows(&self, name: &str) -> bool {
            self.screen.spoken().iter().any(|n| n == name)
        }

        /// The words painted, one after the other.
        fn painted(&self) -> String {
            self.screen.texts().into_iter().map(|(text, _)| text + "\n").collect()
        }

        fn heard(&self) -> Command {
            self.program.read().expect("the window's end of the pipe is closed")
        }

        /// What the program has heard and not read yet. An action of its own marks the end.
        fn heard_all(&self) -> Vec<Command> {
            let end = Command::Action { name: "end".into(), confirmed: false };
            self.window.send(vec![end.clone()]);
            std::iter::repeat_with(|| self.heard()).take_while(|c| *c != end).collect()
        }
    }

    /// The status comes before the page; until then nothing claims that the program does not run.
    #[test]
    fn the_window_waits_then_shows_frame_and_page() {
        let mut s = Stage::new(DEMO);
        s.draw(vec![]);
        assert_eq!(s.painted(), "");
        s.say_hello(std::process::id());
        s.draw(vec![]);
        assert_eq!(s.painted(), "");
        s.say_status(true);
        s.draw(vec![]);
        for text in ["Window Test", "Shows itself.", &t!("kit.frame.stop"), &format!("{} · all fine · v1.2.3", t!("kit.frame.running"))] {
            assert!(s.painted().contains(text), "{text}: {}", s.painted());
        }
        s.say(State::Page(Page { blocks: vec![Block::Switch { label: "On".into(), key: "on".into(), value: false }], ..Page::default() }));
        s.draw(vec![]);
        s.press("On");
        assert_eq!(s.heard_all(), [Command::Set { key: "on".into(), value: true.into() }]);
    }

    /// eframe calls only `logic` while the window is minimised.
    #[test]
    fn the_end_of_the_program_closes_the_window_without_a_frame() {
        let s = Stage::new(DEMO);
        s.greet();
        let Stage { mut window, program, screen, _turn } = s;
        let closes = |window: &mut PageWindow| {
            let out = screen.ctx.run_logic(&egui::RawInput::default(), |ctx| eframe::App::logic(window, ctx, &mut eframe::Frame::_new_kittest()));
            out.viewport_commands.get(&egui::ViewportId::ROOT).is_some_and(|c| c.contains(&egui::ViewportCommand::Close))
        };
        assert!(!closes(&mut window));
        // Its work stopped: the program is still there.
        program.send(&State::Status(Status::default())).unwrap();
        let wait = |until: &dyn Fn(&News) -> bool| {
            let start = Instant::now();
            while !until(&lock(&window.news)) {
                assert!(start.elapsed() < Duration::from_secs(10));
                std::thread::sleep(Duration::from_millis(2));
            }
        };
        wait(&|n| n.status.is_some());
        assert!(!closes(&mut window));
        // It is gone without a word, as after a crash.
        drop(program);
        let news = window.news.clone();
        let start = Instant::now();
        while !lock(&news).gone {
            assert!(start.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(closes(&mut window));
        assert!(closes(&mut window), "and stays so");
    }

    #[test]
    fn bye_closes_the_window_too() {
        let mut s = Stage::new(DEMO);
        s.greet();
        s.draw(vec![]);
        assert!(!s.window.gone);
        s.say(State::Bye);
        s.draw(vec![]);
        assert!(s.window.gone);
    }

    /// Every event of the frame, and what it means here.
    #[test]
    fn events() {
        let mut s = Stage::new(DEMO);
        s.window.around.readme = Some("R".into());
        let (folder, data) = (app::program_dir(), app::data_dir());
        let hello = Command::Hello(ToolboxHello { language: "xx".into(), want: WANT.to_vec(), ..ToolboxHello::default() });
        let cases = [
            (Event::Start, Does::Tell(Command::Start)),
            (Event::Stop, Does::Tell(Command::Stop)),
            (Event::Open, Does::Tell(Command::Show)),
            (Event::Update, Does::Tell(Command::Action { name: "kit.update".into(), confirmed: false })),
            (Event::Retry, Does::Tell(hello)),
            (Event::Folder, Does::Open(folder)),
            (Event::Log, Does::Open(data.join("log.txt"))),
            (Event::SettingsFile, Does::Open(data.join("settings.json"))),
            (Event::Readme, Does::Open("R".into())),
            (Event::Autostart(true), Does::Autostart(true)),
            (Event::Autostart(false), Does::Autostart(false)),
            (Event::Icon(true), Does::Tell(Command::Action { name: "kit.icon.on".into(), confirmed: false })),
            (Event::Icon(false), Does::Tell(Command::Action { name: "kit.icon.off".into(), confirmed: false })),
            (Event::Restart, Does::Nothing),
            (Event::Remove, Does::Nothing),
            (Event::RestartAfterCrash(true), Does::Nothing),
            (Event::ForceEnd, Does::Nothing),
            (Event::Fetch, Does::Nothing),
            (Event::NewsSeen, Does::Nothing),
        ];
        for (event, does) in cases {
            assert_eq!(s.window.does(event), does, "{event:?}");
            // What is told goes over the pipe as it is, and nothing is told where nothing is done.
            if let Does::Tell(_) | Does::Nothing = does {
                s.window.act(event);
                assert_eq!(s.heard_all(), if let Does::Tell(command) = does { vec![command] } else { vec![] }, "{event:?}");
            }
        }
    }

    /// Stopping the work does not end the program: the window stays and offers Start.
    #[test]
    fn stopped_and_started_again() {
        let mut s = Stage::new(DEMO);
        s.greet();
        s.draw(vec![]);
        s.press(&t!("kit.frame.stop"));
        assert_eq!(s.heard_all(), [Command::Stop]);
        s.say_status(false);
        s.draw(vec![]);
        let status = s.window.status.clone().unwrap();
        let facts = s.window.facts(&status, "en");
        assert_eq!((facts.version, facts.run, facts.page), ("1.2.3", Run::Stopped, PageState::Here));
        assert_eq!(frame::describe(&facts, Host::Alone).status.line(), t!("kit.frame.stopped"));
        assert!(!s.window.gone && s.shows("Name"), "the page is still there");
        s.press(&t!("kit.frame.start"));
        assert_eq!(s.heard_all(), [Command::Start]);
    }

    #[test]
    fn open_only_if_the_manifest_says_window() {
        for (meta, label, command) in [(DEMO, t!("kit.frame.stop"), Command::Stop), (GAME, t!("kit.frame.open"), Command::Show)] {
            let mut s = Stage::new(meta);
            s.greet();
            s.draw(vec![]);
            assert_eq!(s.shows(&t!("kit.frame.open")), meta.manifest == GAME.manifest);
            s.press(&label);
            assert_eq!(s.heard_all(), [command]);
        }
        let mut s = Stage::new(GAME);
        s.say_hello(std::process::id());
        s.say_status(false);
        s.draw(vec![]);
        assert!(s.shows("Play") && !s.shows(&t!("kit.frame.autostart")), "a game does not start with Windows");
    }

    /// A background process whose exe was replaced meanwhile may not know the action: no entry that does nothing.
    #[test]
    fn update_only_for_the_same_build() {
        let offered = |meta: Meta, pid: u32| {
            let mut s = Stage::new(meta);
            s.say_hello(pid);
            s.say_status(true);
            s.draw(vec![]);
            let status = s.window.status.clone().unwrap();
            let menu = frame::describe(&s.window.facts(&status, "en"), Host::Alone).menu;
            // In the menu itself too, as the user sees it.
            s.press(&t!("kit.more"));
            let entry = menu.iter().any(|i| matches!(i, frame::Item::Entry { event: Event::Update, .. }));
            assert_eq!(s.shows(&t!("kit.tray.update")), entry);
            if entry {
                s.press(&t!("kit.tray.update"));
                assert_eq!(s.heard_all(), [Command::Action { name: KIT_UPDATE.into(), confirmed: false }]);
            }
            entry
        };
        let me = std::process::id();
        assert!(offered(DEMO, me));
        assert!(!offered(GAME, me), "no repository, no key");
        let windows = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
        let mut other = std::process::Command::new(windows.join("ping.exe")).args(["-n", "60", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
        let another_file = offered(DEMO, other.id());
        other.kill().unwrap();
        other.wait().unwrap();
        assert!(!another_file);
        assert!(!offered(DEMO, u32::MAX - 3), "a process that is not there");
    }

    /// The hello with this look – all three values always go together.
    fn look(theme: &str, zoom: f32, language: &str) -> Command {
        hello(&Look { language: language.into(), theme: theme.into(), zoom })
    }

    #[test]
    fn a_change_in_the_look_row_is_told_and_applied() {
        let mut s = Stage::new(DEMO);
        s.greet();
        s.draw(vec![]);
        s.unfold(&t!("kit.look.theme"));
        s.press(&t!("kit.look.light"));
        assert_eq!(s.heard_all(), [look("light", 1.0, "xx")]);
        assert_eq!(s.screen.ctx.theme(), egui::Theme::Light);

        let size = |percent: u32, sign: &str| format!("{} {sign}", t!("kit.look.size", percent = percent));
        s.press(&size(100, "+"));
        assert_eq!(s.heard_all(), [look("light", 1.1, "xx")]);
        s.draw(vec![]);
        assert_eq!(s.screen.ctx.zoom_factor(), 1.1);
        // The keys do the same: the row says how large it is, and the program remembers it.
        let modifiers = egui::Modifiers::COMMAND;
        s.draw(vec![egui::Event::Key { key: Key::Num0, physical_key: None, pressed: true, repeat: false, modifiers }]);
        s.draw(vec![]);
        s.draw(vec![]);
        assert_eq!(s.heard_all(), [look("light", 1.0, "xx")]);
        assert!(s.shows(&size(100, "−")));
        // It ends where the Toolbox ends.
        s.window.look.zoom = 0.5;
        s.screen.ctx.set_zoom_factor(0.5);
        s.draw(vec![]);
        s.press(&size(50, "−"));
        assert_eq!(s.heard_all(), []);

        // To the language the tests speak anyway: another one would change it for all of them.
        let (code, name) = i18n::LANGUAGES.iter().find(|(code, _)| *code == i18n::language()).unwrap();
        s.unfold(&t!("kit.look.language"));
        s.press(name);
        assert_eq!(s.heard_all(), [look("light", 0.5, code)]);
    }

    /// With a Toolbox, its look counts. One that comes while the window is open is noticed with the next message or
    /// when the window gets the focus – and at the latest when somebody wants to change something.
    #[test]
    fn no_look_row_while_a_toolbox_runs() {
        let row = |s: &Stage| {
            let names = ["kit.look.language", "kit.look.theme"].map(|id| s.shows(&t!(id)));
            assert_eq!(names[0], names[1]);
            names[0]
        };
        let toolbox = || ipc::Server::bind(ipc::TOOLBOX).unwrap();
        let mut s = Stage::new(DEMO);
        let running = toolbox();
        s.greet();
        s.draw(vec![]);
        assert!(s.shows("Name") && !row(&s));
        drop(running);
        s.draw(vec![]);
        assert!(!row(&s), "nobody asks in between");
        s.say_status(true);
        s.draw(vec![]);
        assert!(row(&s), "a message");

        let running = toolbox();
        s.draw(vec![]);
        assert!(row(&s));
        let focus = |s: &mut Stage, focused: bool| {
            let (window, mut frame) = (&mut s.window, eframe::Frame::_new_kittest());
            let input = egui::RawInput { focused, ..Default::default() };
            let _ = s.screen.ctx.run_logic(&input, |ctx| eframe::App::logic(window, ctx, &mut frame));
        };
        focus(&mut s, false);
        assert!(!s.window.around.toolbox);
        focus(&mut s, true);
        assert!(s.window.around.toolbox, "the focus");
        s.draw(vec![]);
        assert!(!row(&s));
        drop(running);

        s.say_status(true);
        s.draw(vec![]);
        let running = toolbox();
        s.unfold(&t!("kit.look.theme"));
        s.press(&t!("kit.look.light"));
        assert_eq!(s.heard_all(), [], "the Toolbox has told the program its look by now");
        assert_eq!((s.window.look.theme.as_str(), s.screen.ctx.theme()), ("dark", egui::Theme::Dark));
        s.draw(vec![]);
        assert!(!row(&s));
        drop(running);
    }

    /// What a Toolbox says while the window is open holds here too. Once it is gone, a change in the last row changes this one
    /// thing and does not bring the old look back.
    #[test]
    fn the_look_of_a_toolbox_stays() {
        for toolbox_still_runs in [true, false] {
            let mut s = Stage::new(DEMO);
            let mut running = Some(ipc::Server::bind(ipc::TOOLBOX).unwrap());
            s.greet();
            s.draw(vec![]);
            if !toolbox_still_runs {
                running = None;
            }
            s.say(State::Look { language: "xx".into(), theme: "light".into(), zoom: 1.5 });
            // Also in the very frame that brings it nobody takes the size from before for a change of the user's.
            for _ in 0..3 {
                s.draw(vec![]);
            }
            assert_eq!((s.screen.ctx.theme(), s.screen.ctx.zoom_factor()), (egui::Theme::Light, 1.5));
            assert_eq!(s.heard_all(), [], "the program knows");
            drop(running);
            s.say_status(true);
            s.draw(vec![]);
            s.press(&format!("{} +", t!("kit.look.size", percent = 150)));
            assert_eq!(s.heard_all(), [look("light", 1.6, "xx")]);
        }
    }

    /// The switch writes this copy's entry, and shows what somebody else changed once the window gets the focus.
    #[test]
    fn the_autostart_switch() {
        let mut s = Stage::new(DEMO);
        autostart::tests::forget();
        s.greet();
        s.draw(vec![]);
        let switch = t!("kit.frame.autostart");
        for (state, now) in [(autostart::State::On, Autostart::On), (autostart::State::Off, Autostart::Off)] {
            s.press(&switch);
            assert_eq!((autostart::state(DEMO.id), s.window.around.autostart.as_ref()), (state, Some(&now)));
        }
        s.press(&switch);
        autostart::tests::note(DEMO.id, 3);
        s.say_status(true);
        s.draw(vec![]);
        assert!(s.painted().contains(&t!("kit.frame.autostart_off")), "{}", s.painted());
        assert_eq!(s.heard_all(), [], "nothing of it concerns the program");
        autostart::tests::forget();
    }

    /// The frame with a page in both themes and down to the smallest window: everything has a name, and nothing stands
    /// over the edge.
    #[test]
    fn dark_and_light_wide_and_narrow() {
        for theme in ["dark", "light"] {
            for (width, height) in [(560.0, 640.0), (360.0, 280.0), (280.0, 320.0)] {
                let mut s = Stage::new(DEMO);
                ui::theme(&s.screen.ctx, theme, 1.0);
                s.window.look.theme = theme.into();
                s.screen.size = vec2(width, height);
                s.greet();
                s.draw(vec![]);
                s.draw(vec![]);
                let case = format!("{theme}, {width}");
                let all = egui::Rect::from_min_size(egui::Pos2::ZERO, s.screen.size);
                let row = [t!("kit.look.language"), t!("kit.look.theme"), t!("kit.look.size", percent = 100), format!("{} −", t!("kit.look.size", percent = 100)), format!("{} +", t!("kit.look.size", percent = 100))];
                for name in row.iter().chain(&[t!("kit.frame.stop"), t!("kit.more")]) {
                    assert!(all.contains_rect(s.screen.place(name)), "{case}: {name} at {:?}", s.screen.place(name));
                }
                let row_top = s.screen.place(&row[0]).min.y;
                assert!(s.screen.place("Window Test").max.y < row_top && all.max.y - row_top < 100.0, "{case}: the last row, at {row_top}");
                for name in &row[..2] {
                    let places: Vec<_> = s.screen.nodes().filter(|(_, n)| [n.label(), n.value()].contains(&Some(name.as_str()))).filter_map(|(_, n)| n.bounds()).map(|b| (b.y0 + b.y1) / 2.0).collect();
                    assert!(places.len() >= 2 && places.iter().all(|y| (y - places[0]).abs() < 2.0), "{case}: {name} beside its drop-down: {places:?}");
                }
                for role in [Role::Button, Role::ComboBox, Role::Switch] {
                    for (_, node) in s.screen.nodes().filter(|(_, n)| n.role() == role) {
                        assert!(node.label().is_some_and(|l| !l.is_empty()), "{case}: {role:?} without a name");
                    }
                }
                let visuals = s.screen.ctx.global_style().visuals.clone();
                assert_eq!(visuals.dark_mode, theme == "dark");
                let grounds = s.screen.shapes().iter().filter(|s| matches!(s, egui::Shape::Rect(r) if r.fill == visuals.panel_fill)).count();
                assert!(grounds >= 2, "{case}: the page and the last row stand on the theme's ground");
                let name = s.screen.texts().into_iter().find(|(text, _)| text == "Window Test");
                assert_eq!(name.map(|(_, color)| color), Some(visuals.hyperlink_color), "{case}");
            }
        }
    }

    /// Reached with Tab, the text field has the focus frame; what was typed reaches the program when the window
    /// closes.
    #[test]
    fn typed_text_is_sent_when_the_window_closes() {
        let mut s = Stage::new(DEMO);
        s.greet();
        let framed = |s: &Stage| s.screen.shapes().iter().any(|s| matches!(s, egui::Shape::Rect(r) if r.stroke.width == 2.0 && r.stroke_kind == egui::StrokeKind::Outside));
        s.draw(vec![]);
        assert!(!framed(&s));
        let in_the_field = |s: &Stage| {
            let focus = s.screen.ctx.memory(|m| m.focused()).map(|id| id.accesskit_id());
            s.screen.nodes().any(|(id, n)| Some(*id) == focus && n.role() == Role::TextInput)
        };
        for _ in 0..20 {
            s.draw(key(Key::Tab));
            s.draw(vec![]);
            if in_the_field(&s) {
                break;
            }
        }
        assert!(in_the_field(&s));
        assert!(framed(&s), "the focus frame");
        s.draw(vec![egui::Event::Text("Anna".into())]);
        eframe::App::on_exit(&mut s.window, None);
        assert_eq!(s.heard_all(), [Command::Set { key: "name".into(), value: "Anna".into() }], "once, and nothing else");
    }

    #[test]
    fn a_refused_setting_is_shown_as_an_error() {
        let mut s = Stage::new(DEMO);
        s.greet();
        for error in [false, true] {
            s.say(State::Toast { text: "Text".into(), error });
            s.draw(vec![]);
            let red = s.screen.texts().iter().any(|(text, color)| text == "Text" && *color == ui::BAD);
            assert_eq!(red, error);
        }
    }
}
