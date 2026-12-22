//! The tray: the icons, the menu, and what a chosen entry does.

use super::*;

/// Every running program's status line ("Name: line"), and its live displays with their program's id – in the
/// order of the list, at most 3 per program. The n-th display is the icon `ICON_FIRST_LIVE + n`. A program that
/// draws its icons itself (`own_icons`, every program of the current kit) has none here – only one of an older kit.
pub(super) fn lines_and_live(a: &Agent) -> (Vec<String>, Vec<(String, String, kit::proto::Live)>) {
    let language = i18n::language();
    let (mut lines, mut live) = (vec![], vec![]);
    for e in &a.programs {
        let Some(link) = a.links.get(e.id()) else { continue };
        if e.run.running != Some(true) {
            continue;
        }
        let name = e.manifest.name.get(&language);
        let line = if link.tray.line.is_empty() { &e.run.text } else { &link.tray.line };
        let own = if line.is_empty() { name.to_string() } else { format!("{name}: {line}") };
        if !line.is_empty() {
            lines.push(own.clone());
        }
        if !link.own_icons {
            live.extend(link.tray.live.iter().take(3).map(|d| (e.id().to_string(), own.clone(), d.clone())));
        }
    }
    (lines, live)
}

/// The Toolbox icon with every running program's status line as its tooltip, and the live displays next to it –
/// each with its own program's line. `live_shown`: how many live displays there were the last time.
pub(super) fn show_icons(a: &Agent, tray: &mut Tray, live_shown: &mut u32) {
    let (lines, live) = lines_and_live(a);
    let tip = std::iter::once(crate::NAME.to_string()).chain(lines).collect::<Vec<_>>().join("\n");
    tray.set_icon(ICON_TOOLBOX, Icon::Program, &tip);
    for (i, (_, own, display)) in live.iter().enumerate() {
        let text: String = display.text.chars().take(3).collect();
        tray.set_icon(ICON_FIRST_LIVE + i as u32, Icon::Text(&text, tray::health_color(display.state), display.stripe), own);
    }
    for i in live.len() as u32..*live_shown {
        tray.remove_icon(ICON_FIRST_LIVE + i);
    }
    *live_shown = live.len() as u32;
}

/// The tray menu (DESIGN.md 6): one line per program with its submenu, one level deep. What each entry does is
/// noted in `a.menu`; an entry's id is its position there + 1.
pub(super) fn build_menu(a: &mut Agent) -> Vec<Item> {
    let language = i18n::language();
    let mut choices: Vec<Choice> = vec![];
    let mut entry = |label: String, choice: Choice| {
        choices.push(choice);
        Item::entry(choices.len() as u32, label)
    };
    let mut items = vec![entry(t!("tray.open"), Choice::Open(None)), Item::Separator];
    for e in &a.programs {
        let id = e.id().to_string();
        let running = e.run.running == Some(true);
        let link = a.links.get(&id);
        let start_label = e.manifest.button.as_ref().map(|b| b.get(&language).to_string()).filter(|b| !b.is_empty()).unwrap_or_else(|| t!("page.start"));
        let mut sub = vec![];
        match e.kind {
            Kind::Kit => {
                if !running {
                    sub.push(entry(start_label, Choice::Start(id.clone())));
                }
                sub.push(entry(t!("tray.settings"), Choice::Open(Some(id.clone()))));
                if running {
                    // What the program wants in its menu.
                    for m in link.iter().flat_map(|l| &l.tray.menu) {
                        sub.push(entry(m.label.clone(), Choice::Program(id.clone(), m.action.clone())));
                    }
                    sub.push(entry(t!("page.restart"), Choice::Restart(id.clone())));
                    sub.push(entry(t!("page.stop"), Choice::Stop(id.clone())));
                }
            }
            Kind::Script => {
                sub.push(if running { entry(t!("page.stop"), Choice::Stop(id.clone())) } else { entry(start_label, Choice::Start(id.clone())) });
            }
            Kind::Exe => {
                sub.push(if running { Item::info(t!("status.running")) } else { entry(start_label, Choice::Start(id.clone())) });
            }
        }
        let dot = if e.run.crashed {
            "⚠"
        } else if running {
            "●"
        } else {
            "○"
        };
        let name = e.manifest.name.get(&language);
        let line = link.map(|l| l.tray.line.as_str()).filter(|l| !l.is_empty() && running).unwrap_or(if running { &e.run.text } else { "" });
        // A tab puts the status line into the menu's right column.
        let label = if line.is_empty() { format!("{dot} {name}") } else { format!("{dot} {name}\t{line}") };
        items.push(Item::Sub { label, items: sub });
    }
    if !a.programs.is_empty() {
        items.push(Item::Separator);
    }
    let quit = vec![
        entry(t!("tray.quit.toolbox"), Choice::Quit { all: false }),
        entry(t!("tray.quit.all"), Choice::Quit { all: true }),
        entry(t!("toolbox.restart"), Choice::RestartToolbox),
    ];
    items.push(Item::Sub { label: t!("tray.quit"), items: quit });
    a.menu = choices;
    items
}

/// Ends the agent's work: with `all`, every background program is asked to quit first.
pub(super) fn quit_now(a: &mut Agent, all: bool) {
    if all {
        for link in a.links.values() {
            let _ = link.conn.send(&Command::Quit);
        }
    }
    a.tell(&Tell::Bye);
}

/// "Restart the Toolbox": starts the new agent, which waits until this one has ended. A window that is open now
/// opens again; with none, the new agent stays in the tray.
pub(super) fn relaunch(a: &Agent) {
    let exe = own_exe();
    let pid = std::process::id().to_string();
    let mut args = vec![crate::AFTER, pid.as_str()];
    if a.windows.is_empty() {
        args.push(crate::BACKGROUND);
    }
    if let Err(e) = process::spawn(&exe, &args) {
        app::log(&format!("the Toolbox could not be started again: {e}"));
    }
}

/// The Toolbox's exe by its name – not necessarily the running file: `build.ps1` renames a running exe aside
/// (`Toolbox.<time>.old.exe`) and puts the new build under the name; a restart is meant to start that one.
pub(super) fn own_exe() -> PathBuf {
    let running = std::env::current_exe().unwrap_or_default();
    let named = kit::manifest::Manifest::parse(crate::META.manifest).ok().and_then(|m| m.exe).and_then(|exe| Some(running.parent()?.join(exe)));
    named.filter(|p| p.is_file()).unwrap_or(running)
}

pub(super) fn chosen(shared: &Shared, tray: &mut Tray, choice: Choice) {
    match choice {
        Choice::Open(id) => open_window(&mut lock(shared), id),
        Choice::Start(id) => act(shared, start, id),
        Choice::Stop(id) => act(shared, stop, id),
        Choice::Restart(id) => act(shared, restart, id),
        Choice::Program(id, name) => {
            if let Some(link) = lock(shared).links.get(&id) {
                let _ = link.conn.send(&Command::Action { name, confirmed: false });
            }
        }
        Choice::Quit { all } => {
            quit_now(&mut lock(shared), all);
            tray.quit();
        }
        Choice::RestartToolbox => {
            let mut a = lock(shared);
            quit_now(&mut a, false);
            relaunch(&a);
            tray.quit();
        }
    }
}
