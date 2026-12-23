# Developing

## Making a new program from the template

1. Copy this folder into an empty folder next to the Toolbox's and make it a git repo of its own.
2. Change the names marked with ◆ in `Cargo.toml`, and the texts in README, SECURITY, CHANGELOG and RELEASE.
3. Run `build.ps1`. It builds and installs into `dist\` (the exe, `program.json`, README); your settings are in `dist\data\`, which
   no build touches.
4. In the Toolbox: Settings → For developers → **Add program…** → this folder. Start, Stop, the page and "Start with Windows" work at
   once.
5. Write your program: settings in `Settings`, one line per setting in `page`, the work in `work`. Texts go into
   `assets\i18n.json` (German and English); the tests check that every id there is used and has both languages.
6. Optional: `assets\icon.ico` – the exe, the tray and the Toolbox show it.
7. Does it keep a login? Name the setting in `Program::SECRETS`, and it stands encrypted in `settings.json`.

What a program may use from the kit and what the page can show stand in the Toolbox's `DESIGN.md` (15.2 the building blocks of a
page, 15.7 the kit's functions).

**The page**: what the program is there for first; "Good to know" folded and last. Status, Start, Stop, the log, the folder and
"Start with Windows" are in the frame the kit draws around it.

## Building and testing

Requirement: [Rust](https://rustup.rs). `build.ps1` – nothing pops up; the first build takes a few minutes. The kit comes from the
Toolbox's repo on GitHub (`main`).

`cargo test` – the page names only settings that exist, every text exists in every language, status and tray say what they should.

## A release

`release.ps1 -Check` rehearses it: the zip stays in `target\release-check\`, nothing is uploaded. `release.ps1` signs the zip with the
release key and publishes it on GitHub; the version comes from `Cargo.toml`, what is new from `CHANGELOG.md`. The Toolbox's repo must lie next to
this one – the rules are there (`sign\release.ps1`). To appear under **Get programs**, the program gets an entry in the Toolbox's
`programs.json` (signed again with `cargo run -p sign -- file programs.json`); with `"soon": true` it is only announced there.
