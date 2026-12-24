# Developing

This repo holds the Toolbox, the library the programs share (`toolbox-kit`) and the tools around them. How everything works and why
stands in [DESIGN.md](DESIGN.md); this file is the way in. For using the Toolbox: [README.md](README.md).

## Building

**From source** (needs [Rust](https://rustup.rs)):

```
git clone https://github.com/Windows-Toolbox/Toolbox.git
cd Toolbox
.\build.ps1
```

`build.ps1` builds the release version and installs it into `dist\` – that folder *is* the installed Toolbox:
`dist\Toolbox.exe`, `dist\program.json`, and `dist\data\` with your settings (never touched by a build). It also
works while the Toolbox is running: the running exe is renamed aside and the new one starts next time.

Then start `dist\Toolbox.exe` and add programs with **Add program…** (on the first page, later
under Settings → For developers). A program is any folder with a
`program.json` – your clone of its repo after its own `build.ps1`, or its unpacked release zip. Choosing a folder
that holds several programs (e.g. `E:\Software\Windows Toolbox\`) adds all of them at once.

The Visual C++ runtime is linked into every exe, so nothing has to be installed on the PC that runs it.

## Two kinds of programs

| Kind | What you write | What the Toolbox can do |
|---|---|---|
| **External exe** | `program.json` with `exe`, in the other program's repo | start it, show "running" (by its process), open its folder, update it if it names its repository and key |
| **Kit program** | a Rust program using `toolbox-kit` | all of the above + its settings page inside the Toolbox, live status, its menu under the tray icon, a clean stop, language and look |

All fields of `program.json`: [DESIGN.md 15.3](DESIGN.md#153-programjson).

### A kit program

A kit program is a Rust crate with `toolbox-kit` as a dependency:

```toml
kit = { package = "toolbox-kit", git = "https://github.com/Windows-Toolbox/Toolbox" }
```

Its manifest is not written by hand: name, version and description come from `[package]` of its `Cargo.toml`, the
rest from `[package.metadata.toolbox]` ([DESIGN.md 15.4](DESIGN.md#154-packagemetadatatoolbox-kit-programs)); the
kit's build helper writes `program.json` and compiles name, icon and version into the exe. Settings are one struct,
the page is described in a few lines, and the kit does the rest: loading and saving, the pipe to the Toolbox, the
tray, autostart, texts in several languages. A new program starts as a copy of `template\kit-program\` – its
README says which names to change; `demo\` is the kit's own test program, the programs above are the bigger ones.
How it works: [DESIGN.md 5](DESIGN.md#5-toolbox-kit--the-shared-library), the formats in
[DESIGN.md 15](DESIGN.md#15-formats).

## This repo

```
Toolbox/
├─ Cargo.toml        the workspace: one command builds everything below
├─ build.ps1         release build of the Toolbox → dist\
├─ release.ps1       a signed release of the Toolbox on GitHub (sign\release.ps1 holds the rules)
├─ programs.json     the list of "Get programs", with its signature programs.json.sig
├─ kit/              toolbox-kit, the library every program and the Toolbox share
├─ toolbox/          the Toolbox (src\: agent, window, list of programs; assets\: icon and texts)
├─ demo/             Kit Demo: the smallest kit program – the kit's tests talk to it
├─ sign/             behind every release.ps1: its rules, the signing tool, the list of licences
├─ template/
│  └─ kit-program/   the template of a new kit program
└─ dist/             (ignored) the installed Toolbox and its data\
```

`Toolbox.exe` runs in two roles: the **agent** – always running, the tray icon, the list of programs, the pipe
`\\.\pipe\windows-toolbox.toolbox`; it sleeps in the Windows message loop until something happens – and the
**window**, a second process that exists only while the window is open and gives all its memory back when it
closes.

**All repos in one folder**: with the programs cloned next to this repo (`E:\Software\Windows Toolbox\<program>\`),
one small file `Windows Toolbox\.cargo\config.toml` points every program at the local `kit\` instead of the git
address – a change in the kit shows up in every program at its next build, without committing:

```toml
[patch."https://github.com/Windows-Toolbox/Toolbox"]
toolbox-kit = { path = "Toolbox/kit" }
```

Someone who clones a single program does not have that file and gets the kit from GitHub.

## Testing

```
cargo test --workspace
```

Nothing pops up: pages and tray menus are tested as data, the agent runs in a sandbox (its own pipe names, no tray
icon, its own data folder) and is talked to the way the window does, and every page of the window is drawn into
memory. Details: [DESIGN.md 13](DESIGN.md#13-testing-without-windows).

## Releases

`release.ps1` in every repo makes a release of its program. The rules stand once, in `sign\release.ps1` of this repo:

- What is released is what GitHub has: the repo and this one (the kit is compiled in) are clean and at `origin/main`.
- `build.ps1 -Into <folder> -ForRelease` builds into a folder of its own – `dist\` and your data are not touched – and stops if the
  exe holds the path of your user folder. So keep the clones outside of it.
- The zip gets README, `Liesmich.txt`, LICENSE and `THIRD-PARTY-NOTICES.txt` (every library in the exe, with its licence: first those used directly, then what they bring along).
- The text of the release is `RELEASE.md` plus the section of `CHANGELOG.md` whose heading is the version.
- `sign` signs the zip; zip and signature become the GitHub release `v<version>`.

**`release.ps1 -Check`** rehearses all that: the zip stays in `target\release-check\`, signed with a key made for this one time;
nothing is uploaded and the release key is not touched.

The private key lies in `%USERPROFILE%\.windows-toolbox\release-key`, outside every repo – keep it safe and backed up; whoever
has it can release updates every installed program accepts. The public key is compiled into the kit, so an update is only installed
if it is signed with the key of the installed version ([DESIGN.md 15.6](DESIGN.md#156-signed-releases)).

## Checklist

Everything the Toolbox can do today, to go through by hand after a rebuild:

- [ ] Double-click opens the window; a second double-click brings the same window to the front
- [ ] The bar at the left: every program in its group with icon and status; Overview, Get programs, Settings
- [ ] The Overview: a card per program, its button works, "Page ›" leads to the page; a crashed program stands on top
- [ ] The first start (an empty `data\`): the welcome, its button for the Windows settings, "Got it" – it does not come back
- [ ] Recently: a message that came while the window was closed stands there; Clear empties it
- [ ] The window opens where it was closed, in the same size, also maximised
- [ ] Start, Stop, Restart (in ⋯) – for a kit program and a game; Open for the Hardware Monitor and a running Cube Game
- [ ] A program from a release whose exe was renamed: "… is missing", and "Download again" brings it back
- [ ] A program that hangs: "could not be stopped" on the Overview and its page, End by force ends it
- [ ] End a program in Task Manager: "Crashed", then "Last crash" on its page
- [ ] Shut Windows down and start it again: no program is said to have crashed
- [ ] A setting on a program's page takes effect at once; a stopped program shows its page too
- [ ] Text typed into a field is kept when another program, place or tab is clicked, or the window is closed
- [ ] A second double-click on a running program (Kit Demo) opens its settings, with and without the Toolbox
- [ ] Tab moves a visible frame through the page, and the page scrolls along
- [ ] Start with Windows and Restart after a crash, on and off
- [ ] ⋯: Open folder, README, Remove from the list (asks first) and add it again (Settings → For developers)
- [ ] Colours, language and size – also with Ctrl + mouse wheel; running programs follow
- [ ] Get programs shows the list in its groups and what a program needs; Update (in ⋯) says "built here" or finds a release
- [ ] Export, then Import shows its plan before anything changes; without the tick the zip holds no Discord login
- [ ] Check now says what it found; with an old copy: the blue dot, what is new, Update, then "New in version …" once
- [ ] Copy diagnosis shows the text first and holds no name of yours; Report a problem opens the form on GitHub
- [ ] Notifications: all off at first; with one switched on it comes only while the window is closed or in the taskbar
- [ ] Clean up lists first; Uninstall all lists first (cancel it)
- [ ] The tray icon: tooltip with status lines, menu with problems first and every program, the red triangle after a crash until the
  window was open, Quit and Restart the Toolbox
- [ ] Closing the window ends nothing
- [ ] A Toolbox.exe from another folder says that one is running already, then opens that one's window
