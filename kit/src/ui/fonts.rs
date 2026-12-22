//! The fonts of our windows: Segoe UI and its symbols from the Windows fonts folder, egui's own behind them
//! (DESIGN.md 7). Only `theme_with` comes here, so a background process never reads a font.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use egui::{FontData, FontDefinitions, FontFamily};

/// Gives `ctx` our fonts, once: later calls do nothing. The files are read once per process.
pub(super) fn install(ctx: &egui::Context) {
    let done = egui::Id::unique("kit::ui::fonts");
    if ctx.data_mut(|d| std::mem::replace(d.get_temp_mut_or(done, false), true)) {
        return;
    }
    static FONTS: OnceLock<FontDefinitions> = OnceLock::new();
    let fonts = FONTS.get_or_init(|| {
        let (fonts, problem) = definitions(&folder());
        if let Some(problem) = problem {
            crate::app::log(&format!("fonts: {problem}"));
        }
        fonts
    });
    ctx.set_fonts(fonts.clone());
}

/// The fonts folder as Windows reports it – Windows need not lie on `C:`. Empty if it does not say.
fn folder() -> PathBuf {
    use windows_sys::Win32::Foundation::MAX_PATH;
    use windows_sys::Win32::UI::Shell::{CSIDL_FONTS, SHGetFolderPathW};
    let mut path = [0u16; MAX_PATH as usize];
    let result = unsafe { SHGetFolderPathW(std::ptr::null_mut(), CSIDL_FONTS as i32, std::ptr::null_mut(), 0, path.as_mut_ptr()) };
    if result < 0 {
        return PathBuf::new();
    }
    let end = path.iter().position(|&c| c == 0).unwrap_or(path.len());
    PathBuf::from(String::from_utf16_lossy(&path[..end]))
}

/// The fonts with what lies in `folder` in front, and what was wrong with it. Without Segoe UI it is egui's fonts
/// alone: the symbol font has letters too and would otherwise write everything.
fn definitions(folder: &Path) -> (FontDefinitions, Option<String>) {
    let mut fonts = FontDefinitions::default();
    let text = match read(&folder.join("segoeui.ttf")) {
        Ok(font) => font,
        Err(e) => return (fonts, Some(format!("{e} – egui's own fonts are used"))),
    };
    let mut ours = vec![("Segoe UI", text)];
    let problem = match read(&folder.join("seguisym.ttf")) {
        Ok(font) => {
            ours.push(("Segoe UI Symbol", font));
            None
        }
        Err(e) => Some(format!("{e} – Segoe UI is used without it")),
    };
    // Fixed-width text keeps egui's fixed-width font in front.
    for (family, at) in [(FontFamily::Proportional, 0), (FontFamily::Monospace, 1)] {
        let names = fonts.families.entry(family).or_default();
        let at = at.min(names.len());
        names.splice(at..at, ours.iter().map(|(name, _)| name.to_string()));
    }
    fonts.font_data.extend(ours.into_iter().map(|(name, font)| (name.to_string(), Arc::new(font))));
    (fonts, problem)
}

fn read(file: &Path) -> Result<FontData, String> {
    let bytes = std::fs::read(file).map_err(|e| format!("{} could not be read ({e})", file.display()))?;
    check(&bytes).map_err(|e| format!("{} is not usable ({e})", file.display()))?;
    Ok(FontData::from_owned(bytes))
}

/// Whether this is a complete TrueType file. egui panics on a font it cannot read, and a panic ends the process
/// (`app::init`), so this has to be known before. A collection (`ttcf`) is refused: neither of our files is one.
fn check(bytes: &[u8]) -> Result<(), String> {
    let u16_at = |at: usize| bytes.get(at..at + 2).map(|b| u16::from_be_bytes([b[0], b[1]]));
    let u32_at = |at: usize| bytes.get(at..at + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]));
    if u32_at(0) != Some(0x0001_0000) {
        return Err("no TrueType header".into());
    }
    let count = u16_at(4).ok_or("cut off in the header")? as usize;
    let mut missing = vec!["cmap", "glyf", "head", "hhea", "hmtx", "loca", "maxp"];
    for record in (0..count).map(|i| 12 + i * 16) {
        let (Some(offset), Some(length)) = (u32_at(record + 8), u32_at(record + 12)) else {
            return Err("cut off in the list of tables".into());
        };
        let tag = &bytes[record..record + 4];
        if offset as u64 + length as u64 > bytes.len() as u64 {
            return Err(format!("table {} reaches past the end", String::from_utf8_lossy(tag)));
        }
        missing.retain(|name| name.as_bytes() != tag);
        // Every size is divided by the units per em; the format allows 16 to 16384.
        if tag == b"head" && (length < 54 || !u16_at(offset as usize + 18).is_some_and(|units| (16..=16384).contains(&units))) {
            return Err("table head is broken".into());
        }
    }
    if missing.is_empty() { Ok(()) } else { Err(format!("without {}", missing.join(", "))) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn segoe() -> Vec<u8> {
        std::fs::read(folder().join("segoeui.ttf")).unwrap()
    }

    /// A folder of the test's own with these files in it.
    fn folder_with(name: &str, files: &[(&str, &[u8])]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("kit-fonts-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (file, bytes) in files {
            std::fs::write(dir.join(file), bytes).unwrap();
        }
        dir
    }

    #[test]
    fn a_broken_file_is_refused() {
        let whole = segoe();
        assert_eq!(check(&whole), Ok(()));
        assert_eq!(check(&std::fs::read(folder().join("seguisym.ttf")).unwrap()), Ok(()));

        for length in [0, 3, 4, 5, 11, 12, 20, 100, whole.len() / 2] {
            assert!(check(&whole[..length]).is_err(), "cut off after {length} bytes");
        }
        let changed = |at: usize, new: &[u8]| {
            let mut bytes = whole.clone();
            bytes[at..at + new.len()].copy_from_slice(new);
            check(&bytes)
        };
        assert!(changed(0, b"ttcf").is_err(), "a collection's header over something else");
        assert!(check(b"ttcf\0\x01\0\0\0\0\0\x01\xff\xff\xff\xff").is_err(), "a collection whose font lies outside");
        assert!(changed(4, &[0, 0]).is_err(), "no tables");
        assert!(changed(4, &[0xff, 0xff]).is_err(), "more tables than there are");
        assert!(changed(12 + 8, &[0xff; 8]).is_err(), "a table past the end");
        assert!(check(&vec![0; 10_000]).is_err());
    }

    #[test]
    fn what_is_missing_falls_back() {
        let own = FontDefinitions::default();
        let whole = segoe();
        let (fonts, problem) = definitions(&folder());
        assert_eq!(problem, None);
        assert_eq!(fonts.families[&FontFamily::Proportional][..2], ["Segoe UI", "Segoe UI Symbol"]);
        assert_eq!(fonts.families[&FontFamily::Proportional][2..], own.families[&FontFamily::Proportional]);
        assert_eq!(fonts.families[&FontFamily::Monospace][0], own.families[&FontFamily::Monospace][0]);

        // Nothing there, an empty file, half a file: egui's fonts, and one line that says why.
        for (name, files) in [("none", vec![]), ("empty", vec![("segoeui.ttf", &whole[..0])]), ("half", vec![("segoeui.ttf", &whole[..whole.len() / 2])])] {
            let dir = folder_with(name, &files);
            let (fonts, problem) = definitions(&dir);
            assert!(fonts == own, "{name}");
            assert!(problem.is_some_and(|p| p.contains("segoeui.ttf") && !p.contains('\n')), "{name}");
            let _ = std::fs::remove_dir_all(dir);
        }

        let dir = folder_with("no-symbols", &[("segoeui.ttf", &whole)]);
        let (fonts, problem) = definitions(&dir);
        assert_eq!(fonts.families[&FontFamily::Proportional][1..], own.families[&FontFamily::Proportional]);
        assert!(problem.is_some_and(|p| p.contains("seguisym.ttf")));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn installed_once_per_context() {
        let ctx = egui::Context::default();
        let first = || ctx.fonts(|f| f.definitions().families[&FontFamily::Proportional][0].clone());
        let pass = || ctx.run_ui(Default::default(), |ui| drop(ui.label("Aä°"))).textures_delta.clear();
        crate::ui::theme(&ctx, "dark", 1.0);
        pass();
        assert_eq!(first(), "Segoe UI");
        // Other fonts stay when the theme changes: it does not install its own again.
        ctx.set_fonts(FontDefinitions::default());
        pass();
        crate::ui::theme(&ctx, "light", 1.0);
        pass();
        assert_ne!(first(), "Segoe UI");
    }

    /// Our two fonts have the symbols of our pages without the search through all of Windows' fonts.
    #[test]
    fn symbols_come_with_the_fonts() {
        let ctx = egui::Context::default();
        crate::ui::theme(&ctx, "dark", 1.0);
        ctx.run_ui(Default::default(), |_| {}).textures_delta.clear();
        let font = egui::FontId::proportional(13.0);
        let missing: String = ctx.fonts_mut(|f| "●○▲■◆⋯⚠⚒⚙✓▸°·…".chars().filter(|&c| !f.has_glyph(&font, c)).collect());
        assert!(missing.is_empty(), "missing: {missing}");
    }
}
