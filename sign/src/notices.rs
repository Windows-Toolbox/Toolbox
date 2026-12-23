//! `THIRD-PARTY-NOTICES.txt` of a release: which libraries are compiled into a program, and their licences. Read from what
//! cargo has on this PC anyway – the crates' own licence files –, so nothing is installed or loaded for it.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

/// A library in the exe.
struct Library {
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
    let mut out = String::from("This program contains the following open source software. Thank you!\n");
    if let Ok(own) = std::fs::read_to_string(program.join("assets").join("THIRD-PARTY.txt")) {
        out.push_str(&format!("\n{}\n", own.replace("\r\n", "\n").trim_end()));
    }
    out.push_str("\nLibraries (name, version, licence, source):\n\n");
    // The same text once, with everybody it belongs to.
    let mut texts: BTreeMap<String, (BTreeSet<String>, String)> = BTreeMap::new();
    for l in &libraries {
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
    for (names, text) in texts.into_values() {
        let names = names.into_iter().collect::<Vec<_>>().join(", ");
        out.push_str(&format!("\n{}\n{names}\n\n{text}\n", "=".repeat(80)));
    }
    Ok(out.replace('\n', "\r\n"))
}

/// Everything that ends up in the exe on Windows: the normal dependencies, all the way down – not what only builds or tests
/// it, and no macros, which run in the compiler.
fn libraries(program: &Path) -> Result<Vec<Library>, String> {
    let out = Command::new("cargo")
        .args(["metadata", "--format-version", "1", "--filter-platform", "x86_64-pc-windows-msvc", "--manifest-path"])
        .arg(program.join("Cargo.toml"))
        .output()
        .map_err(|e| format!("cargo metadata: {e}"))?;
    if !out.status.success() {
        return Err(format!("cargo metadata: {}", String::from_utf8_lossy(&out.stderr)));
    }
    let all: Value = serde_json::from_slice(&out.stdout).map_err(|e| format!("cargo metadata: {e}"))?;
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let (packages, nodes) = (list(&all["packages"]), list(&all["resolve"]["nodes"]));
    let packages: HashMap<&str, &Value> = packages.iter().filter_map(|p| Some((p["id"].as_str()?, p))).collect();
    let nodes: HashMap<&str, &Value> = nodes.iter().filter_map(|n| Some((n["id"].as_str()?, n))).collect();
    let is_macro = |id: &str| packages.get(id).is_some_and(|p| list(&p["targets"]).iter().any(|t| list(&t["kind"]).iter().any(|k| k == "proc-macro")));

    let root = all["resolve"]["root"].as_str().ok_or("Cargo.toml names no package – give the folder of the program itself")?;
    let (mut seen, mut open) = (BTreeSet::from([root.to_string()]), vec![root.to_string()]);
    while let Some(id) = open.pop() {
        for dep in nodes.get(id.as_str()).map(|n| list(&n["deps"])).unwrap_or_default() {
            let Some(pkg) = dep["pkg"].as_str() else { continue };
            let normal = list(&dep["dep_kinds"]).iter().any(|k| k["kind"].is_null());
            if normal && !is_macro(pkg) && seen.insert(pkg.to_string()) {
                open.push(pkg.to_string());
            }
        }
    }
    let text = |p: &Value, key: &str| p[key].as_str().unwrap_or_default().to_string();
    let mut found: Vec<Library> = seen
        .iter()
        // Our own: not from somebody else.
        .filter(|id| *id != root)
        .filter_map(|id| packages.get(id.as_str()))
        .filter(|p| !text(p, "repository").contains("github.com/Windows-Toolbox/"))
        .map(|p| Library {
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

    /// The Toolbox itself: the big ones are in, with their texts, the fonts too; nothing of ours and no macro.
    #[test]
    fn the_toolboxs_own() {
        let text = text(&Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("toolbox")).unwrap();
        for part in ["  eframe 0.", "  winit 0.", "  ed25519-dalek 3.", "Apache License", "SIL OPEN FONT LICENSE", "UBUNTU FONT LICENCE", "Permission is hereby granted"] {
            assert!(text.contains(part), "{part}");
        }
        for part in ["toolbox-kit", "  serde_derive ", "egui_kittest"] {
            assert!(!text.contains(part), "{part}");
        }
        let home = std::env::var("USERPROFILE").unwrap_or_default();
        assert!(home.is_empty() || !text.contains(&home), "no path of this PC");
    }
}
