//! The Windows Toolbox (DESIGN.md 8): one exe, two roles. The **agent** runs all day – tray icon, the list of
//! programs, their status – on a plain Windows message loop, without egui. The **window** is a second process of
//! the same exe that exists only while it is open.
#![windows_subsystem = "windows"]

mod agent;
mod backup;
mod catalog;
mod diagnosis;
mod known;
mod groups;
mod library;
mod recent;
mod system;
mod talk;
mod versions;
mod window;

pub const META: kit::Meta = kit::meta!();

/// The developer's preview, built by `build.ps1 -Next` into `dist-next\`: it runs next to the Toolbox in daily use
/// (DESIGN.md 13) – with a pipe, an autostart entry and a name of its own. Fixed when it is compiled, so no variable
/// reaches the programs it starts. It follows the same programs; it never starts one a second time, because a
/// program's own pipe allows only one.
pub const NEXT: bool = option_env!("TOOLBOX_CHANNEL").is_some();
/// What the window, the tray icon and the Start menu shortcut are called.
pub const NAME: &str = if NEXT { "Windows Toolbox (next)" } else { "Windows Toolbox" };
/// The agent's pipe, and the name of its autostart entry.
pub const PIPE: &str = if NEXT { "toolbox_next" } else { kit::ipc::TOOLBOX };

/// Internal arguments between our own processes (never typed by a user).
/// The agent starts the window: `--window [id]`.
pub const WINDOW: &str = "--window";
/// The agent starts without opening the window (start with Windows; tests).
pub const BACKGROUND: &str = "--background";
/// "Restart the Toolbox": the new agent first waits until the old one (this process id) has ended – otherwise it
/// would find the old one's pipe, take it for a running Toolbox and end at once. `--after <pid>`.
pub const AFTER: &str = "--after";
/// How long the new agent waits for the old one at most.
const AFTER_WAIT: std::time::Duration = std::time::Duration::from_secs(10);

fn main() {
    kit::texts!();
    kit::app::init(&META);
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == WINDOW) {
        window::run(args.get(1).cloned());
    } else {
        let after = args.iter().position(|a| a == AFTER).and_then(|i| args.get(i + 1)?.parse::<u32>().ok());
        if let Some(pid) = after {
            kit::process::wait_exit(pid, AFTER_WAIT);
        }
        // Started with Windows (the Toolbox's own Run entry, DESIGN.md 8): only the tray icon.
        agent::run(!args.iter().any(|a| a == BACKGROUND || a == kit::autostart::ARGUMENT));
    }
}

#[cfg(test)]
mod compat;

#[cfg(test)]
mod tests {
    /// Every text id used in the code exists, in every language (DESIGN.md 13).
    #[test]
    fn texts_are_complete() {
        kit::i18n::check_ids(env!("CARGO_MANIFEST_DIR")).unwrap();
    }
}
