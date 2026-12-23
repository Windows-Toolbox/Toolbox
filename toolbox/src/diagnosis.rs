//! "Copy diagnosis" and "Report a problem" (DESIGN.md 8): what helps to find a fault, as text – versions, states, the last
//! lines of the logs. In English whatever the Toolbox speaks, like the logs. It is shown before it is copied, and nothing
//! of it is sent by the Toolbox. Names, addresses and secrets are taken out (`Redact`).

use std::path::Path;

use kit::manifest::Manifest;
use kit::proto::Health;

use crate::library::{self, Entry, Library, Updatable};

/// The last lines of a log that go along.
const LINES: usize = 25;

/// Who and where this is – what must not stand in the text.
pub struct Redact {
    /// Each name in lower case, and what stands in its place.
    names: Vec<(String, &'static str)>,
}

const USER: &str = "<user>";
const PC: &str = "<pc>";
const ADDRESS: &str = "<address>";
const MAIL: &str = "<e-mail>";
const SECRET: &str = "<secret>";

impl Redact {
    /// This user on this PC.
    pub fn here() -> Redact {
        let var = |name: &str| std::env::var(name).unwrap_or_default();
        let folder = Path::new(&var("USERPROFILE")).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        Redact::new(&[&folder, &var("USERNAME")], &var("COMPUTERNAME"))
    }

    /// Names of one or two letters would hit half of all words; the folder below `Users` is found by its place all the same.
    pub fn new(users: &[&str], pc: &str) -> Redact {
        let users = users.iter().map(|name| (name.to_lowercase(), USER));
        Redact { names: users.chain([(pc.to_lowercase(), PC)]).filter(|(name, _)| name.chars().count() > 2).collect() }
    }

    /// The same text without them. Rather too much goes than too little.
    pub fn text(&self, text: &str) -> String {
        text.lines().map(|line| self.line(line)).collect::<Vec<_>>().join("\n")
    }

    fn line(&self, line: &str) -> String {
        let mut line = line.to_string();
        for (name, instead) in &self.names {
            line = without_name(&line, name, instead);
        }
        words(&without_folder(&line))
    }
}

/// `name` (lower case) as a word of its own, in any case.
fn without_name(line: &str, name: &str, instead: &str) -> String {
    let chars: Vec<char> = line.chars().collect();
    let name: Vec<char> = name.chars().collect();
    let same = |at: usize| chars[at..].len() >= name.len() && chars[at..].iter().zip(&name).all(|(a, b)| a == b || a.to_lowercase().eq(b.to_lowercase()));
    let inside = |c: Option<&char>| c.is_some_and(|c| c.is_alphanumeric());
    let (mut out, mut at) = (String::new(), 0);
    while at < chars.len() {
        if same(at) && !(at > 0 && inside(chars.get(at - 1))) && !inside(chars.get(at + name.len())) {
            out.push_str(instead);
            at += name.len();
        } else {
            out.push(chars[at]);
            at += 1;
        }
    }
    out
}

/// The folder below `C:\Users\`, whoever's it is.
fn without_folder(line: &str) -> String {
    // The same length in bytes as `line`, unlike `to_lowercase`.
    let lower = line.to_ascii_lowercase();
    let (mut out, mut from) = (String::new(), 0);
    while let Some(found) = lower[from..].find("users") {
        let after = from + found + "users".len();
        let slash = |c: char| c == '\\' || c == '/';
        let name = after + line[after..].len() - line[after..].trim_start_matches(slash).len();
        out.push_str(&line[from..name]);
        from = name;
        if name > after && line[..after - "users".len()].ends_with(slash) {
            let end = line[name..].find(['\\', '/', '"', '\'', '<', '>', '|', '*', '?', ':']).map_or(line.len(), |n| name + n);
            if end > name {
                out.push_str(USER);
                from = end;
            }
        }
    }
    out.push_str(&line[from..]);
    out
}

/// Word by word: addresses, mail addresses, and what looks like a key or follows a word such as "token".
fn words(line: &str) -> String {
    let mut out = String::new();
    // The word before said that a secret follows.
    let mut secret = false;
    let mut rest = line;
    while !rest.is_empty() {
        let between = |c: char| c.is_whitespace() || "\"',;()[]{}=|".contains(c);
        let gap = rest.len() - rest.trim_start_matches(between).len();
        out.push_str(&rest[..gap]);
        rest = &rest[gap..];
        let word = &rest[..rest.find(between).unwrap_or(rest.len())];
        rest = &rest[word.len()..];
        if word.is_empty() {
            continue;
        }
        let lower = word.trim_end_matches(':').to_lowercase();
        let names_one = ["token", "secret", "password", "passwort", "authorization", "cookie", "api_key", "apikey", "code"].iter().any(|k| lower.ends_with(k));
        let assigned = word.ends_with(':') || rest.trim_start_matches(['"', '\'']).trim_start().starts_with(['=', ':']);
        if lower == "bearer" || names_one && assigned {
            secret = true;
            out.push_str(word);
        } else if word.chars().all(|c| !c.is_alphanumeric()) {
            out.push_str(word);
        } else if std::mem::take(&mut secret) {
            out.push_str(SECRET);
        } else {
            out.push_str(&one_word(word));
        }
    }
    out
}

fn one_word(word: &str) -> String {
    if word.split_once('@').is_some_and(|(name, host)| !name.is_empty() && host.contains('.')) {
        return MAIL.into();
    }
    let word = runs(word, |c| c.is_ascii_hexdigit() || c == ':' || c == '-', |run| {
        // 2001:db8::1, fe80::1 – not 19:31:05 and not `std::fs`.
        let colons = run.matches(':').count();
        let v6 = (colons >= 4 || run.contains("::")) && run.contains(|c: char| c.is_ascii_digit());
        let mac = run.split(['-', ':']).count() == 6 && run.split(['-', ':']).all(|p| p.len() == 2);
        (v6 || mac).then_some(ADDRESS)
    });
    let word = runs(&word, |c| c.is_ascii_digit() || c == '.', |run| {
        let parts: Vec<&str> = run.trim_matches('.').split('.').collect();
        (parts.len() == 4 && parts.iter().all(|p| p.parse::<u8>().is_ok())).then_some(ADDRESS)
    });
    runs(&word, |c| c.is_ascii_alphanumeric() || "_-+".contains(c), |run| {
        let has = |test: fn(&char) -> bool| run.chars().filter(test).count();
        (run.len() >= 24 && has(char::is_ascii_digit) >= 2 && has(char::is_ascii_alphabetic) >= 2).then_some(SECRET)
    })
}

/// Every run of characters that are `of` it is asked about, if no letter or digit touches it: what stands in its place?
fn runs(word: &str, of: fn(char) -> bool, instead: impl Fn(&str) -> Option<&'static str>) -> String {
    let (mut out, mut rest) = (String::new(), word);
    while !rest.is_empty() {
        let before = rest.find(of).unwrap_or(rest.len());
        out.push_str(&rest[..before]);
        rest = &rest[before..];
        let run = &rest[..rest.find(|c| !of(c)).unwrap_or(rest.len())];
        rest = &rest[run.len()..];
        let touched = out.ends_with(char::is_alphanumeric) || rest.starts_with(char::is_alphanumeric);
        match instead(run).filter(|_| !run.is_empty() && !touched) {
            Some(instead) => out.push_str(instead),
            None => out.push_str(run),
        }
    }
    out
}

/// The Toolbox and every program, with their versions: one line each. Short, for the address of "Report a problem".
pub fn versions(library: &Library, windows: &str) -> String {
    let programs = library.programs.iter().map(|e| format!("{} {}{}", e.manifest.name.key(), e.manifest.version, kit(&e.manifest)));
    [format!("Windows Toolbox {}{}", crate::META.version, own_kit()), windows.to_string()].into_iter().chain(programs).map(|l| l.trim().to_string()).collect::<Vec<_>>().join("\n")
}

/// The commit of the kit it was built with: " (kit 3a12c13)", "" if the manifest does not say it.
fn kit(manifest: &Manifest) -> String {
    manifest.kit.as_ref().map_or_else(String::new, |kit| format!(" (kit {kit})"))
}

fn own_kit() -> String {
    Manifest::parse(crate::META.manifest).map_or_else(|_| String::new(), |m| kit(&m))
}

/// Everything but the logs.
fn facts(library: &Library, windows: &str) -> Vec<String> {
    let s = &library.settings;
    let on = |on: bool| if on { "on" } else { "off" };
    let mut out = vec![
        format!("Windows Toolbox {}{}{}", crate::META.version, if crate::NEXT { " (preview)" } else { "" }, own_kit()),
        windows.to_string(),
        format!("Folder: {}", library.folder.display()),
        format!("Language {}, theme {}, size {:.0} %", s.language, s.theme, s.zoom * 100.0),
        format!("Look for updates: {}, last look: {}", on(s.update_check), if library.looked.is_empty() { "never" } else { &library.looked }),
        format!("Notifications: answers {}, alarms {}, crashes of {}", on(s.notify_answers), on(s.notify_alarms), if s.notify_programs.is_empty() { "none".into() } else { s.notify_programs.join(", ") }),
        String::new(),
        "Programs".into(),
    ];
    if library.programs.is_empty() {
        out.push("none".into());
    }
    out.extend(library.programs.iter().map(|e| program(e, library)));
    out.extend(library.missing.iter().map(|m| format!("- cannot be shown: {} ({:?})", m.folder.display(), m.problem)));
    out
}

fn program(e: &Entry, library: &Library) -> String {
    let run = &e.run;
    let mut said = vec![match (run.running, run.gave_up, run.crashed) {
        (Some(true), ..) => "running",
        (_, true, _) => "crashed three times",
        (_, _, true) => "crashed",
        _ => "not running",
    }
    .to_string()];
    if run.running == Some(true) {
        // Its own words only when something is wrong: else they may say who somebody is talking to.
        match run.state {
            Health::Warn => said.push(format!("warns: {}", run.text)),
            Health::Bad => said.push(format!("reports a problem: {}", run.text)),
            _ => {}
        }
    }
    let mut also = |is: bool, what: String| {
        if is {
            said.push(what);
        }
    };
    also(library.stuck.contains(e.id()), "does not end".into());
    also(e.files.start_missing, "its exe is missing".into());
    also(e.updatable() == Updatable::Built, "built here".into());
    also(e.autostart.as_ref().is_some_and(|a| a.state == kit::autostart::State::On), "starts with Windows".into());
    also(e.restart_after_crash(&library.settings), "restarts after a crash".into());
    if let Some(newer) = library.newer.get(e.id()) {
        said.push(format!("{} is available", newer.version));
    }
    if let Some(crash) = library.crashes.get(e.id()) {
        said.push(format!("last crash {}", crash.at));
    }
    format!("- {} {}{}: {}", e.manifest.name.key(), e.manifest.version, kit(&e.manifest), said.join(", "))
}

/// The last lines of a log, `None` if there is none.
fn last_lines(log: &Path) -> Option<Vec<String>> {
    let text = String::from_utf8_lossy(&std::fs::read(log).ok()?).into_owned();
    let lines: Vec<&str> = text.lines().collect();
    Some(lines[lines.len().saturating_sub(LINES)..].iter().map(|l| l.to_string()).collect())
}

/// The whole text. Reads the logs: slow if a drive is.
pub fn text(library: &Library, windows: &str, redact: &Redact) -> String {
    let mut out = facts(library, windows);
    let own = (library::OWN_ID.to_string(), library.data.join("log.txt"));
    for (id, log) in [own].into_iter().chain(library.programs.iter().map(|e| (e.id().to_string(), e.log()))) {
        if let Some(lines) = last_lines(&log).filter(|l| !l.is_empty()) {
            out.extend([String::new(), format!("Log of {id}, the last lines")]);
            out.extend(lines);
        }
    }
    redact.text(&out.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window::tests::{entry, library as library_of};

    fn redacted(line: &str) -> String {
        Redact::new(&["Max.M", "max"], "WOHNZIMMER").text(line)
    }

    #[test]
    fn names_go() {
        for (line, expected) in [
            (r"C:\Users\Max.M\Desktop\x.txt", r"C:\Users\<user>\Desktop\x.txt"),
            (r"c:/users/somebody else/x", r"c:/users/<user>/x"),
            (r#"{"folder":"C:\\Users\\Anna\\Tools"}"#, r#"{"folder":"C:\\Users\\<user>\\Tools"}"#),
            (r"C:\Users\Anna", r"C:\Users\<user>"),
            ("hello max, MAX! Maximum climax", "hello <user>, <user>! Maximum climax"),
            (r"\\wohnzimmer\share", r"\\<pc>\share"),
            ("3 users online", "3 users online"),
            (r"E:\Tools\Users guide.txt", r"E:\Tools\Users guide.txt"),
            ("Grüße an ÄÖÜ", "Grüße an ÄÖÜ"),
        ] {
            assert_eq!(redacted(line), expected);
        }
    }

    #[test]
    fn addresses_and_secrets_go() {
        for (line, expected) in [
            ("plug at 192.168.178.23:502 answered", "plug at <address>:502 answered"),
            ("(10.0.0.1)", "(<address>)"),
            ("from fe80::1a2b:3c4d and 2001:db8:0:1:2:3:4:5", "from <address> and <address>"),
            ("mac 00-1A-2B-3C-4D-5E", "mac <address>"),
            ("mail to a.b@example.org now", "mail to <e-mail> now"),
            (r#"{"access_token":"abc","client_secret": "x1"}"#, r#"{"access_token":"<secret>","client_secret": "<secret>"}"#),
            ("token=abc rest", "token=<secret> rest"),
            ("Authorization: Bearer abc", "Authorization: Bearer <secret>"),
            ("sent example1234567890example.GabcDe.example1234567890example1234567890 away", "sent <secret>.GabcDe.<secret> away"),
        ] {
            assert_eq!(redacted(line), expected);
        }
    }

    /// What is needed to find the fault stays.
    #[test]
    fn the_rest_stays() {
        for line in [
            "2026-12-22 19:31:05 start v1.0.1, pid 1234 (autostart)",
            "panic in \"main\" at src\\agent.rs:120:5: called `Option::unwrap()` on a `None` value",
            "   3: std::fs::read_to_string",
            "hardware_monitor ended without saying bye (crash 0xC0000005)",
            "The new token could not be read. exit code 3",
            r"E:\Software\HardwareMonitor.20261220-153012.old.exe",
            "Windows 10.0.26300",
        ] {
            assert_eq!(redacted(line), line);
        }
    }

    #[test]
    fn what_the_diagnosis_says() {
        let folder = std::env::temp_dir().join(format!("toolbox-diagnosis-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let log: String = (1..=40).map(|n| format!("line {n} from 10.0.0.{n}\n")).collect();
        std::fs::write(folder.join("log.txt"), log).unwrap();
        let run = |state, text: &str| crate::library::Run { running: Some(true), state, text: text.into(), ..Default::default() };
        let mut library = library_of(vec![
            entry("C:\\Users\\Max.M\\Good", r#"{"id":"good","name":{"de":"Gut","en":"Good"},"version":"1.2","exe":"G.exe","protocol":1}"#, run(Health::Ok, "in a call with Anna")),
            entry("C:\\Nowhere\\Bad", r#"{"id":"bad","name":"Bad","version":"2","exe":"B.exe","protocol":1}"#, run(Health::Bad, "95 °C")),
        ]);
        library.data = folder.clone();
        library.newer = [("bad".to_string(), crate::versions::Version { version: "2.1".into(), notes: String::new() })].into();
        let text = text(&library, "Windows 10.0.26300", &Redact::new(&["Max.M"], "WOHNZIMMER"));
        std::fs::remove_dir_all(&folder).ok();
        for wanted in [&format!("Windows Toolbox {}", crate::META.version), "Windows 10.0.26300", "- Good 1.2: running\n", "- Bad 2: running, reports a problem: 95 °C, 2.1 is available", "Log of toolbox, the last lines\nline 16 from <address>", "line 40 from"] {
            assert!(text.contains(wanted), "{wanted:?} is missing in:\n{text}");
        }
        for never in ["Anna", "Max", "10.0.0.", "line 15 "] {
            assert!(!text.contains(never), "{never:?} stands in:\n{text}");
        }
        assert_eq!(versions(&library, "Windows 10.0.26300").lines().skip(1).collect::<Vec<_>>(), ["Windows 10.0.26300", "Good 1.2", "Bad 2"]);
    }
}
