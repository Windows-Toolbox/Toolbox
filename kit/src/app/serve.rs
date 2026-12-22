//! One connection: its `hello`, then its commands.

use super::*;

pub(super) fn serve<P: Program>(rt: Runtime<P>, conn: Arc<Conn>) {
    // The first line must be the caller's hello; anything else closes the connection (15.1).
    let Some(first) = conn.read_line() else { return };
    let Ok(Command::Hello(hello)) = serde_json::from_str::<Command>(&first) else { return };
    let (tx, rx) = sync_channel::<String>(256);
    {
        let conn = conn.clone();
        std::thread::spawn(move || {
            for line in rx {
                if conn.send_line(&line).is_err() {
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
    let toast = |text: String| {
        if let Ok(line) = serde_json::to_string(&State::Toast { text }) {
            let _ = tx.try_send(line);
        }
    };
    while let Some(line) = conn.read_line() {
        let Ok(cmd) = serde_json::from_str::<Command>(&line) else { continue };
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
                Err(why) => {
                    // Refused: the reason as a toast, and the unchanged page, so a control that already moved
                    // snaps back (15.1).
                    toast(why);
                    push(&mut g, true, None);
                }
            },
            Command::Action { name } => {
                if let Some(text) = act(&mut g, &name) {
                    toast(text);
                }
                nudge(&mut g, &rt);
                push(&mut g, false, None);
            }
            Command::Start => {
                if !g.running {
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
            Command::Quit => finish(&rt, g),
            Command::Hello(h) => greet(&mut g, &conn, h),
            Command::Unknown => {}
        }
    }
    rt.lock().clients.retain(|c| !Arc::ptr_eq(&c.conn, &conn));
}

/// A `hello` – the first one of a connection or a later one: remember language and look, note what the
/// connection wants, and send it the states it asked for.
pub(super) fn greet<P: Program>(g: &mut Inner<P>, conn: &Arc<Conn>, hello: ToolboxHello) {
    let look = Look { language: if i18n::is_language(&hello.language) { hello.language } else { g.look.language.clone() }, theme: hello.theme, zoom: hello.zoom };
    if look != g.look {
        i18n::set_language(&look.language);
        g.settings.set_extra(LOOK_KEY, serde_json::to_value(&look).unwrap_or_default());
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
