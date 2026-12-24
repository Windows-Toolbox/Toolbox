//! `THIRD-PARTY-NOTICES.txt` of a release: which libraries are compiled into a program, and their licences. Read from what
//! cargo has on this PC anyway – the crates' own licence files –, so nothing is installed or loaded for it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

/// What stands above the list: that the program is our own work, and why the list is so long.
const INTRO: &str = "\
Dieses Programm ist selbst geschrieben (Lizenz: LICENSE). Mit in der exe stecken Bausteine von anderen, die frei
benutzt werden dürfen, solange ihre Lizenztexte beiliegen – deshalb gibt es diese Datei. Direkt verwendet werden nur
wenige; diese bringen ihre eigenen Bausteine mit. Danke an alle, die daran arbeiten!

This program is our own work (licence: LICENSE). Compiled into the exe are building blocks made by others, free to use
as long as their licence texts come along – which is why this file exists. Only a few are used directly; those bring
building blocks of their own. Thanks to everybody who works on them!
";

/// A library in the exe.
struct Library {
    /// Named in a `Cargo.toml` of ours – not only brought along by another library.
    direct: bool,
    name: String,
    version: String,
    license: String,
    repository: String,
    folder: PathBuf,
}

/// The text for the program whose `Cargo.toml` lies in `program`. What it brings along besides libraries (a font, a
/// picture) it names itself in `assets\THIRD-PARTY.txt`.
pub fn text(program: &Path) -> Result<String, String> {
    let libraries = libraries(program)?;
    let mut out = String::from(INTRO);
    if let Ok(own) = std::fs::read_to_string(program.join("assets").join("THIRD-PARTY.txt")) {
        out.push_str(&format!("\n{}\n", own.replace("\r\n", "\n").trim_end()));
    }
    // The same text once, with everybody it belongs to.
    let mut texts: BTreeMap<String, (BTreeSet<String>, String)> = BTreeMap::new();
    for (direct, heading) in [(true, "Direkt verwendet / Used directly"), (false, "Von diesen mitgebracht / Brought along by those")] {
        let part: Vec<&Library> = libraries.iter().filter(|l| l.direct == direct).collect();
        if part.is_empty() {
            continue;
        }
        out.push_str(&format!("\n{heading} ({}):\n\n", part.len()));
        for l in part {
            let named = format!("{} {}", l.name, l.version);
            let files = license_files(&l.folder);
            let without = if files.is_empty() { " (no licence file of its own; the standard text of that licence applies)" } else { "" };
            out.push_str(&format!("  {named}  –  {}  –  {}{without}\n", l.license, l.repository));
            for file in files {
                let Ok(bytes) = std::fs::read(&file) else { continue };
                let text = String::from_utf8_lossy(&bytes).replace("\r\n", "\n").trim_matches(['\n', '\u{feff}']).trim_end().to_string();
                let key = text.split_whitespace().collect::<Vec<_>>().join(" ");
                if !key.is_empty() {
                    texts.entry(key).or_insert_with(|| (BTreeSet::new(), text)).0.insert(named.clone());
                }
            }
        }
    }
    if !texts.is_empty() {
        out.push_str("\nLizenztexte / Licence texts:\n");
    }
    for (names, text) in texts.into_values() {
        let names = names.into_iter().collect::<Vec<_>>().join(", ");
        out.push_str(&format!("\n{}\n{names}\n\n{text}\n", "=".repeat(80)));
    }
    Ok(out.replace('\n', "\r\n"))
}

const TARGET: &str = "x86_64-pc-windows-msvc";

/// What cargo answers for the program in `program`.
fn cargo(program: &Path, args: &[&str]) -> Result<String, String> {
    let failed = |e: &str| format!("cargo {}: {e}", args[0]);
    let out = Command::new("cargo").args(args).arg("--manifest-path").arg(program.join("Cargo.toml")).output().map_err(|e| failed(&e.to_string()))?;
    if !out.status.success() {
        return Err(failed(&String::from_utf8_lossy(&out.stderr)));
    }
    String::from_utf8(out.stdout).map_err(|e| failed(&e.to_string()))
}

/// Name and version of everything that ends up in the exe on Windows: the normal dependencies, all the way down – not what
/// only builds or tests it, and no macros, which run in the compiler. From `cargo tree`, because it takes the features as the
/// build does; `cargo metadata` always adds those that only the tests switch on (egui_kittest brought wgpu into the list).
fn in_the_exe(program: &Path) -> Result<BTreeSet<(String, String)>, String> {
    let tree = cargo(program, &["tree", "--edges", "normal,no-proc-macro", "--target", TARGET, "--prefix", "none", "--format", "{p}"])?;
    // `serde v1.0.229`, `toolbox-kit v0.1.0 (<folder>)`, `log v0.4.35 (*)`
    tree.lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let mut words = line.split_whitespace();
            let (name, version) = (words.next().unwrap_or_default(), words.next().and_then(|v| v.strip_prefix('v')));
            version.map(|v| (name.to_string(), v.to_string())).ok_or_else(|| format!("cargo tree: not understood: {line}"))
        })
        .collect()
}

/// The libraries of others in the exe, by name.
fn libraries(program: &Path) -> Result<Vec<Library>, String> {
    let mut inside = in_the_exe(program)?;
    let all: Value = serde_json::from_str(&cargo(program, &["metadata", "--format-version", "1", "--filter-platform", TARGET])?).map_err(|e| format!("cargo metadata: {e}"))?;
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let text = |p: &Value, key: &str| p[key].as_str().unwrap_or_default().to_string();
    let root = all["resolve"]["root"].as_str().ok_or("Cargo.toml names no package – give the folder of the program itself")?;
    let packages: Vec<Value> = list(&all["packages"]).into_iter().filter(|p| inside.remove(&(text(p, "name"), text(p, "version")))).collect();
    if !inside.is_empty() {
        return Err(format!("cargo metadata does not know what cargo tree names: {inside:?}"));
    }
    // Our own – the program and the kit – are not from somebody else; what they name is used directly.
    let (own, others): (Vec<Value>, Vec<Value>) = packages.into_iter().partition(|p| text(p, "id") == root || text(p, "repository").contains("github.com/Windows-Toolbox/"));
    let own: BTreeSet<String> = own.iter().map(|p| text(p, "id")).collect();
    let direct: BTreeSet<String> = list(&all["resolve"]["nodes"])
        .iter()
        .filter(|n| own.contains(&text(n, "id")))
        .flat_map(|n| list(&n["deps"]))
        .filter(|d| list(&d["dep_kinds"]).iter().any(|k| k["kind"].is_null()))
        .map(|d| text(&d, "pkg"))
        .collect();
    let mut found: Vec<Library> = others
        .iter()
        .map(|p| Library {
            direct: direct.contains(&text(p, "id")),
            name: text(p, "name"),
            version: text(p, "version"),
            license: p["license"].as_str().unwrap_or("see its licence file").to_string(),
            repository: p["repository"].as_str().map_or_else(|| format!("https://crates.io/crates/{}", text(p, "name")), str::to_string),
            folder: Path::new(p["manifest_path"].as_str().unwrap_or_default()).parent().unwrap_or(Path::new("")).to_path_buf(),
        })
        .collect();
    found.sort_by(|a, b| (&a.name, &a.version).cmp(&(&b.name, &b.version)));
    Ok(found)
}

/// Is this the name of a licence file? `LICENSE-MIT`, `license-apache-2.0`, `COPYING`, `UFL.txt` – not a source file.
fn is_license(name: &str) -> bool {
    let name = name.to_lowercase();
    let word = ["licen", "copying", "notice", "unlicense", "ofl", "ufl", "copyright"].iter().any(|w| name.starts_with(w)) || name.contains("-license");
    let kind = name.rsplit_once('.').map_or("", |(_, e)| e);
    word && !["rs", "toml", "json", "html", "py"].contains(&kind)
}

/// In the crate's folder and one below (`fonts\OFL.txt`).
fn license_files(folder: &Path) -> Vec<PathBuf> {
    let list = |dir: &Path| -> Vec<PathBuf> { std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect() };
    let mut files: Vec<PathBuf> = vec![];
    for path in list(folder) {
        if path.is_dir() {
            let licenses = path.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().starts_with("licen"));
            files.extend(list(&path).into_iter().filter(|p| p.is_file() && (licenses || is_license(&p.file_name().unwrap_or_default().to_string_lossy()))));
        } else if is_license(&path.file_name().unwrap_or_default().to_string_lossy()) {
            files.push(path);
        }
    }
    files.sort();
    files
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn licence_files_by_name() {
        for name in ["LICENSE", "license-apache-2.0", "LICENSE-MIT.txt", "COPYING", "OFL.txt", "UFL.txt", "emoji-icon-font-mit-license.txt", "UNLICENSE"] {
            assert!(is_license(name), "{name}");
        }
        for name in ["license.rs", "README.md", "Cargo.toml", "lib.rs"] {
            assert!(!is_license(name), "{name}");
        }
    }

    /// The Toolbox itself: the big ones are in, with their texts, the fonts too; nothing of ours, no macro, and nothing that
    /// only its tests use (egui_kittest and the wgpu it draws with).
    #[test]
    fn the_toolboxs_own() {
        let text = text(&Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("toolbox")).unwrap();
        for part in ["  eframe 0.", "  winit 0.", "  ed25519-dalek 3.", "Apache License", "SIL OPEN FONT LICENSE", "UBUNTU FONT LICENCE", "Permission is hereby granted"] {
            assert!(text.contains(part), "{part}");
        }
        for part in ["toolbox-kit", "  serde_derive ", "  syn ", "egui_kittest", "  wgpu ", "  egui-wgpu ", "  naga "] {
            assert!(!text.contains(part), "{part}");
        }
        // What our Cargo.toml files name stands first, what came along with it below.
        let (direct, brought) = text.split_once("Brought along by those").unwrap();
        for part in ["  eframe 0.", "  egui 0.", "  serde 1.", "  ed25519-dalek 3."] {
            assert!(direct.contains(part), "{part}");
        }
        assert!(!direct.contains("  winit 0.") && brought.contains("  winit 0."));
        let home = std::env::var("USERPROFILE").unwrap_or_default();
        assert!(home.is_empty() || !text.contains(&home), "no path of this PC");
    }
}
