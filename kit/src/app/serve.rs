//! One connection: its `hello`, then its commands.

use super::*;
use crate::page::Block;
use crate::proto::{KIT_ICON_OFF, KIT_ICON_ON, KIT_UPDATE};

/// How long the second press of a button that asks may take (15.2, `confirm`).
const PRESS_AGAIN: Duration = Duration::from_secs(8);

/// The action of this connection that waits to be pressed again – at most one.
#[derive(Default)]
struct Asked(Option<(String, Instant)>);

impl Asked {
    /// Does this action run now? `question`: does the page ask before it? If it does not run, it is remembered – and
    /// any other action, or the same one after `PRESS_AGAIN`, makes the memory void.
    fn runs(&mut self, name: &str, confirmed: bool, question: bool, now: Instant) -> bool {
        let again = self.0.take().is_some_and(|(asked, at)| asked == name && now.duration_since(at) <= PRESS_AGAIN);
        let runs = confirmed || again || !question;
        if !runs {
            self.0 = Some((name.to_string(), now));
        }
        runs
    }
}

/// Is there a button with this action and a question among these blocks – in a section, in a list's entry or under its
/// add button, however deep?
fn asks(blocks: &[Block], action: &str) -> bool {
    blocks.iter().any(|b| match b {
        Block::Buttons { buttons } => buttons.iter().any(|b| b.action == action && !b.confirm.is_empty()),
        Block::Section { blocks, .. } => asks(blocks, action),
        Block::List(list) => list.items.iter().any(|i| asks(&i.blocks, action)) || list.add.as_ref().is_some_and(|a| asks(&a.blocks, action)),
        _ => false,
    })
}

/// The program's name in the language it speaks now, for a message box.
fn program_name<P: Program>() -> String {
    let manifest = crate::manifest::Manifest::parse(P::META.manifest).ok();
    manifest.map(|m| m.name.get(&i18n::language()).to_string()).unwrap_or_else(|| P::META.id.to_string())
}

pub(super) fn serve<P: Program>(rt: Runtime<P>, conn: Arc<Conn>) {
    // The first line must be the caller's hello; anything else closes the connection (15.1).
    let Some(first) = conn.read_line() else { return };
    let Ok(Command::Hello(hello)) = serde_json::from_str::<Command>(&first) else { return };
    let (tx, rx) = sync_channel::<Line>(256);
    {
        let conn = conn.clone();
        thread("pipe", move || {
            for line in rx {
                if conn.send_line(&line.text).is_err() {
                    conn.close();
                    break;
                }
            }
        });
    }
    let me = Client { conn: conn.clone(), tx: tx.clone(), want: vec![] };
    me.send(&State::Hello { protocol: PROTOCOL.min(hello.protocol), id: P::META.id.into(), version: P::META.version.into(), pid: std::process::id(), own_icons: true });
    {
        let mut g = rt.lock();
        g.clients.push(me);
        greet(&mut g, &conn, hello);
    }
    let toast = |text: String, error: bool| {
        if let Ok(text) = serde_json::to_string(&State::Toast { text, error }) {
            let _ = tx.try_send(Line { text, _out: None });
        }
    };
    let mut asked = Asked::default();
    while let Some(cmd) = conn.read::<Command>() {
        let mut g = rt.lock();
        match cmd {
            Command::Set { key, value } => match page::apply_set(&g.settings.value, &key, value) {
                Ok(new) => {
                    g.settings.value = new;
                    let g2 = &mut *g;
                    g2.program.applied(&g2.settings.value);
                    g.save_due = Some(Instant::now() + SAVE_DELAY);
                    nudge(&mut g, &rt);
                    push(&mut g, false, None);
                }
                Err(_) => {
                    // Refused: a toast, and the unchanged page, so a control that already moved snaps back (15.1).
                    // The reason is for programmers and may hold what was typed, so the log names only the key.
                    log(&format!("the value for '{key}' was refused"));
                    toast(crate::t!("kit.set.refused"), true);
                    push(&mut g, true, None);
                }
            },
            // The housekeeping shows or removes the icons a moment later.
            Command::Action { name, .. } if name == KIT_ICON_ON || name == KIT_ICON_OFF => {
                g.settings.set_extra(ICON_KEY, serde_json::Value::Bool(name == KIT_ICON_ON));
                g.save_due = Some(Instant::now() + SAVE_DELAY);
                push(&mut g, false, None);
            }
            Command::Action { name, confirmed } => {
                // Judged by the page as it is now, and only for a connection that shows one: a tray menu asks nothing.
                let shows_page = |g: &Inner<P>| g.clients.iter().any(|c| Arc::ptr_eq(&c.conn, &conn) && c.want.contains(&Want::Page));
                let question = name != KIT_UPDATE && !confirmed && shows_page(&g) && asks(&build_page(&g).blocks, &name);
                if !asked.runs(&name, confirmed, question, Instant::now()) {
                    toast(crate::t!("kit.press_again"), false);
                    continue;
                }
                if name == KIT_UPDATE {
                    drop(g);
                    super::icon::update_alone(&rt, &program_name::<P>());
                    continue;
                }
                if let Some(text) = act(&mut g, &name) {
                    toast(text, false);
                }
                nudge(&mut g, &rt);
                push(&mut g, false, None);
            }
            Command::Start => {
                // Not while it ends: the worker is putting its work away.
                if !g.running && !ending() {
                    note_start(P::META.version);
                    g.running = true;
                    rt.inner.1.notify_all();
                    announce(P::META.id);
                }
                push(&mut g, false, None);
            }
            Command::Stop => {
                g.running = false;
                rt.inner.1.notify_all();
                push(&mut g, false, None);
            }
            Command::Show => g.program.show(),
            Command::Quit => finish(&rt, Some(g), "asked to quit"),
            Command::Hello(h) => greet(&mut g, &conn, h),
            Command::Unknown => {}
        }
    }
    rt.lock().clients.retain(|c| !Arc::ptr_eq(&c.conn, &conn));
}

/// A `hello` – the first one of a connection or a later one: remember language and look, note what the
/// connection wants, and send it the states it asked for.
pub(super) fn greet<P: Program>(g: &mut Inner<P>, conn: &Arc<Conn>, hello: ToolboxHello) {
    // Who wants no states shows nothing: a second start of this program (`run`). Its look is the one in the settings file,
    // which may be older than ours – what a Toolbox said last is saved a moment later.
    let shows = !hello.want.is_empty();
    let look = Look { language: if i18n::is_language(&hello.language) { hello.language } else { g.look.language.clone() }, theme: hello.theme, zoom: hello.zoom };
    if shows && look != g.look {
        i18n::set_language(&look.language);
        g.settings.set_extra(LOOK_KEY, serde_json::to_value(&look).unwrap_or_default());
        // The program's own window, if one is open: it would else go on with the old look, and with its next change make it
        // everybody's again. Not to whoever says it: he may have changed it once more by then.
        let news = State::Look { language: look.language.clone(), theme: look.theme.clone(), zoom: look.zoom };
        for c in g.clients.iter().filter(|c| c.want.contains(&Want::Look) && !Arc::ptr_eq(&c.conn, conn)) {
            c.send(&news);
        }
        g.look = look;
        g.save_due = Some(Instant::now() + SAVE_DELAY);
    }
    // Where this Toolbox lies – "Settings" starts it from there when none runs.
    if !hello.exe.is_empty() && g.settings.extra(TOOLBOX_EXE_KEY).and_then(|v| v.as_str()) != Some(hello.exe.as_str()) {
        g.settings.set_extra(TOOLBOX_EXE_KEY, serde_json::Value::String(hello.exe));
        g.save_due = Some(Instant::now() + SAVE_DELAY);
    }
    if let Some(c) = g.clients.iter_mut().find(|c| Arc::ptr_eq(&c.conn, conn)) {
        c.want = hello.want;
    }
    // Everybody gets what changed (a new language changes every text); this connection gets everything it wants.
    push(g, false, Some(conn));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::page::Item;

    #[test]
    fn a_second_press_in_time_runs() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut asked = Asked::default();
        assert!(!asked.runs("delete", false, true, at(0)), "refused");
        assert!(asked.runs("delete", false, true, at(8000)), "the second press, just in time");
        assert!(!asked.runs("delete", false, true, at(8001)), "that used it up: a third one is a first one");
        assert!(!asked.runs("delete", false, true, at(16002)), "after 8 s it is too late …");
        assert!(asked.runs("delete", false, true, at(16003)), "… and counts as a new first one");

        assert!(!asked.runs("delete", false, true, at(20000)));
        assert!(asked.runs("log", false, false, at(20001)), "another action runs …");
        assert!(!asked.runs("delete", false, true, at(20002)), "… and makes the first press void");
        assert!(!asked.runs("reset", false, true, at(20003)), "also one that asks itself");
        assert!(!asked.runs("delete", false, true, at(20004)));
        assert!(asked.runs("delete", true, true, at(20005)), "asked by the Toolbox: at once");
        assert!(!asked.runs("delete", false, true, at(20006)), "and nothing is left over");
    }

    #[derive(Serialize, Deserialize)]
    #[serde(default)]
    struct Asking {
        ask: bool,
        level: u32,
    }
    impl Default for Asking {
        fn default() -> Self {
            Self { ask: true, level: 0 }
        }
    }

    /// Notes every action that reaches it.
    struct Demo(Arc<Mutex<Vec<String>>>);
    impl Program for Demo {
        type Settings = Asking;
        const META: Meta = Meta { id: "kit_serve_test", version: "1.0.0", dist: "", manifest: r#"{"id":"kit_serve_test","name":"Kit Serve Test","exe":"X.exe","protocol":1}"# };
        fn page(&self, p: &mut Builder, s: &Asking) {
            p.section("Outside", |p| {
                p.section("Inside", |p| {
                    p.buttons(|b| {
                        b.button("Log", "log");
                        if s.ask { b.danger("Delete", "delete", "Delete?") } else { b.button("Delete", "delete") };
                    });
                });
            });
            p.list("list", |l| {
                l.item(Item::default(), |p| {
                    p.buttons(|b| {
                        b.ask("Forget", "forget:a", "Forget it?");
                    })
                });
                l.add("Add", |p| {
                    p.buttons(|b| {
                        b.ask("Add all", "add_all", "Really all?");
                    })
                });
            });
        }
        fn status(&self, running: bool) -> Status {
            Status { running, ..Default::default() }
        }
        fn action(&mut self, name: &str, _s: &mut Asking) -> Option<String> {
            self.0.lock().unwrap().push(name.to_string());
            Some(format!("ran {name}"))
        }
    }

    /// The program behind a real pipe, and what reached it.
    struct Running {
        id: String,
        rt: Runtime<Demo>,
        ran: Arc<Mutex<Vec<String>>>,
    }

    impl Running {
        fn new(name: &str) -> Running {
            let id = format!("kit-serve-{name}");
            let ran = Arc::new(Mutex::new(vec![]));
            // Nothing saves here (that is `run`'s housekeeping), so the file never exists.
            let settings = Settings::<Asking>::load(std::env::temp_dir().join(format!("{id}-{}.json", std::process::id())));
            let inner = Inner { program: Demo(ran.clone()), settings, look: Look::default(), running: true, clients: vec![], save_due: None, last_status: None, last_page: None, last_tray: None, own_icon: false, nudges: 0, slept: 0, waker: None, resting: false, seen_running: true };
            let rt = Runtime { inner: Arc::new((Mutex::new(inner), Condvar::new())) };
            let server = ipc::Server::bind(&id).unwrap();
            let served = rt.clone();
            std::thread::spawn(move || {
                while let Ok(conn) = server.accept() {
                    let rt = served.clone();
                    std::thread::spawn(move || serve(rt, conn));
                }
            });
            Running { id, rt, ran }
        }

        fn connect(&self, want: Vec<Want>) -> Arc<Conn> {
            let c = ipc::connect(&self.id).unwrap();
            // An unknown language leaves the one of the test process alone – other tests check their texts in it.
            c.send(&Command::Hello(ToolboxHello { language: "xx".into(), want, ..Default::default() })).unwrap();
            c
        }

        fn ran(&self) -> Vec<String> {
            std::mem::take(&mut self.ran.lock().unwrap())
        }
    }

    fn press(c: &Conn, name: &str, confirmed: bool) {
        c.send(&Command::Action { name: name.into(), confirmed }).unwrap();
    }

    /// The next toast: its text and whether it is an error.
    fn toast(c: &Conn) -> (String, bool) {
        loop {
            if let State::Toast { text, error } = c.read().expect("the pipe closed") {
                return (text, error);
            }
        }
    }

    /// Press again: refused, with a toast that is no error, and nothing reached the program.
    fn refused(p: &Running, c: &Conn) {
        let (text, error) = toast(c);
        assert!(!text.starts_with("ran ") && !error, "{text}");
        assert_eq!(p.ran(), [""; 0]);
    }

    fn done(p: &Running, c: &Conn, name: &str) {
        assert_eq!(toast(c), (format!("ran {name}"), false));
        assert_eq!(p.ran(), [name]);
    }

    /// A Toolbox of 1.0.1 knows no question: the kit wants the button pressed twice – wherever it lies on the page.
    #[test]
    fn a_button_that_asks_is_pressed_twice() {
        let p = Running::new("twice");
        let c = p.connect(vec![Want::Page]);
        press(&c, "log", false);
        done(&p, &c, "log");
        for name in ["delete", "forget:a", "add_all"] {
            press(&c, name, false);
            refused(&p, &c);
            press(&c, name, false);
            done(&p, &c, name);
        }
        press(&c, "delete", true);
        done(&p, &c, "delete");
        // Another action between.
        press(&c, "delete", false);
        refused(&p, &c);
        press(&c, "log", false);
        done(&p, &c, "log");
        press(&c, "delete", false);
        refused(&p, &c);
        // Each connection presses for itself.
        let other = p.connect(vec![Want::Page]);
        press(&other, "delete", false);
        refused(&p, &other);
        press(&c, "delete", false);
        done(&p, &c, "delete");
    }

    #[test]
    fn the_page_as_it_is_now_decides() {
        let p = Running::new("changed");
        let c = p.connect(vec![Want::Page]);
        let ask = |on: bool| c.send(&Command::Set { key: "ask".into(), value: on.into() }).unwrap();
        press(&c, "delete", false);
        refused(&p, &c);
        ask(false);
        press(&c, "delete", false);
        done(&p, &c, "delete");
        ask(true);
        press(&c, "delete", false);
        refused(&p, &c);
        press(&c, "delete", false);
        done(&p, &c, "delete");
    }

    /// The frame's switch for the icon: the kit remembers it and the page says it; the program never hears of it.
    #[test]
    fn the_icon_is_switched_by_the_kit() {
        let p = Running::new("icon");
        let c = p.connect(vec![Want::Page]);
        let icon = |c: &Conn| loop {
            if let State::Page(page) = c.read().expect("the pipe closed") {
                return page.icon;
            }
        };
        assert_eq!(icon(&c), Some(true), "on until switched off");
        for (name, on) in [(KIT_ICON_OFF, false), (KIT_ICON_ON, true), (KIT_ICON_OFF, false)] {
            press(&c, name, false);
            assert_eq!(icon(&c), Some(on));
            assert_eq!(icon_wanted(&p.rt.lock()), on);
            assert!(p.rt.lock().save_due.is_some(), "it is saved");
        }
        press(&c, "log", false);
        done(&p, &c, "log");
    }

    /// The agent passes on what was chosen in a tray menu: nobody there could press twice.
    #[test]
    fn a_connection_without_the_page_is_never_asked() {
        let p = Running::new("tray");
        let c = p.connect(vec![Want::Status, Want::Tray]);
        press(&c, "delete", false);
        done(&p, &c, "delete");
    }

    #[test]
    fn only_a_refused_set_is_an_error() {
        let p = Running::new("error");
        let c = p.connect(vec![Want::Page]);
        c.send(&Command::Set { key: "level".into(), value: "high".into() }).unwrap();
        // In the user's words, not in serde's.
        let refused = (crate::t!("kit.set.refused"), true);
        assert_eq!(toast(&c), refused);
        c.send(&Command::Set { key: "nope".into(), value: 1.into() }).unwrap();
        assert_eq!(toast(&c), refused);
        // One that fits says nothing: the next toast is the action's.
        c.send(&Command::Set { key: "level".into(), value: 3.into() }).unwrap();
        press(&c, "log", false);
        assert_eq!(toast(&c), ("ran log".into(), false));
    }

    /// A second start says the look it found in the settings file, and that may be older than what a Toolbox said a moment
    /// ago: a `hello` that wants no states changes none.
    #[test]
    fn a_second_start_does_not_change_the_look() {
        let p = Running::new("look");
        let hello = |c: &Conn, theme: &str, want: Vec<Want>| c.send(&Command::Hello(ToolboxHello { language: "xx".into(), theme: theme.into(), want, ..Default::default() })).unwrap();
        // The answer to a press means that the hello before it is through.
        let theme = |c: &Conn| {
            press(c, "log", false);
            done(&p, c, "log");
            p.rt.look().theme
        };
        let toolbox = p.connect(vec![Want::Page]);
        hello(&toolbox, "light", vec![Want::Page]);
        assert_eq!(theme(&toolbox), "light");
        let second = p.connect(vec![]);
        hello(&second, "system", vec![]);
        assert_eq!(theme(&second), "light");
        hello(&toolbox, "dark", vec![Want::Page]);
        assert_eq!(theme(&toolbox), "dark", "the Toolbox still does");
    }

    /// The program's own window hears what a Toolbox says about the look – and nobody else does, least of all who said it.
    #[test]
    fn the_programs_window_hears_of_another_look() {
        let p = Running::new("news");
        let hello = |c: &Conn, theme: &str, zoom: f32, want: Vec<Want>| c.send(&Command::Hello(ToolboxHello { language: "xx".into(), theme: theme.into(), zoom, want, ..Default::default() })).unwrap();
        // What was said about the look until the answer to a press.
        let looks = |c: &Conn| {
            press(c, "log", false);
            let mut looks = vec![];
            loop {
                match c.read().expect("the pipe closed") {
                    State::Look { theme, zoom, .. } => looks.push((theme, zoom)),
                    State::Toast { .. } => return looks,
                    _ => {}
                }
            }
        };
        let window = p.connect(vec![Want::Page, Want::Status, Want::Look]);
        let toolbox = p.connect(vec![Want::Page]);
        assert_eq!((looks(&window), looks(&toolbox)), (vec![], vec![]), "nothing has changed");
        hello(&toolbox, "light", 1.5, vec![Want::Page]);
        assert_eq!((looks(&toolbox), looks(&window)), (vec![], vec![("light".to_string(), 1.5)]));
        // Every connection has a thread of its own: only the answer says that it was heard.
        hello(&toolbox, "light", 1.5, vec![Want::Page]);
        assert_eq!((looks(&toolbox), looks(&window)), (vec![], vec![]), "the same again");
        hello(&window, "dark", 1.0, vec![Want::Page, Want::Look]);
        assert_eq!((looks(&window), looks(&toolbox)), (vec![], vec![]), "its own change");
        p.ran();
    }

    /// The kit looks for the update itself. This program names no repository, so all it has to say is a message – which
    /// in tests goes to the log.
    #[test]
    fn kit_update_never_reaches_the_program() {
        let log = || std::fs::read_to_string(data_dir().join("log.txt")).unwrap_or_default().matches("message box: Kit Serve Test:").count();
        let before = log();
        let p = Running::new("update");
        let c = p.connect(vec![Want::Page]);
        press(&c, "delete", false);
        refused(&p, &c);
        press(&c, KIT_UPDATE, false);
        // It is another action, so the first press of Delete is void.
        press(&c, "delete", false);
        refused(&p, &c);
        press(&c, "log", false);
        done(&p, &c, "log");
        let since = Instant::now();
        while log() == before {
            assert!(since.elapsed() < Duration::from_secs(5), "the kit did not look for an update");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}
