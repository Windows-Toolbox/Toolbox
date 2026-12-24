# Windows Toolbox – design

Where the Toolbox and its programs are going, why, and what is still to build. What exists today and how to use
it stands in README.md; this file describes the target and the road to it (section 11). The fixed formats are in
section 15.

Decisions taken:

- **Everything is Rust.** The Toolbox and every program of ours; the last Python code, the Hardware Monitor's
  monitor, was ported in M4 (2026-11-24, section 10). Only its small bridge to LibreHardwareMonitor is C#.
- **One compact look** for every window of ours, drawn with egui: the layout of the Last Bastion map editor (panels,
  lists, fields), sizes and colours of the Hardware Monitor's window (2026-12-22, section 7).
- **Settings of all programs are shown and changed in the Toolbox window** (like Steam's library) and take effect
  in the running program immediately. The program defines its page; the Toolbox displays it (section 4.4).
- **The Toolbox's tray icon** holds every program's menu and status; a running program shows icons of its own next to
  it (section 6).
- **Install = unpack the release zip.** No setup program (section 9).
- **Every program is its own git project** with its settings in its own folder. This repo holds only
  the Toolbox and the shared library, so it stays small (section 3).
- **A small C# bridge** is the one piece of own code that is not Rust (section 10).
- **The folder is tidy**: sources and generated files never mix; a handful of files per program (section 3).
- **LibreHardwareMonitor is not rewritten.** It stays the developers' library, unmodified and updatable (section 10).
- **Only the bridge runs with admin rights**, never a program of ours as a whole. The bridge and
  LibreHardwareMonitor are installed into a folder that only admins can write to (section 10).
- **Everything optional is opt-in** (section 2).
- **A program only ever sends its state**; nothing is answered, so replies and updates cannot be mixed up (4.3).
- **At most one process per program holds its pipe and writes its settings** – stopped or running (section 5).
- **Renderer: glow (OpenGL) only.** On a PC without usable OpenGL the window shows a clear message instead of
  staying empty; no wgpu fallback (it would cost ~6 MB in every exe with a window) (section 7).
- **All repos live in the GitHub organization `Windows-Toolbox`** (display name "Windows Toolbox"), not under the
  personal account: one link shows every program
  that is released (the repo of one that is still marked `soon` in `programs.json` is private, 15.5). Names of folders, repos and exes: table in section 3.

A throw-away prototype (M0, 2026-11-16) checked every assumption this design rests on; where a section quotes a
measurement or a finding, it comes from there or from building the programs since.

---

## 1. Where this goes

The Toolbox is a **library and launcher**, not a framework that programs live inside of. Each program is an exe of
its own that runs without the Toolbox; the Toolbox finds it through its `program.json`, shows its status, starts and
stops it, and draws the settings page the program sends. The core of that works today (README.md). What is still
missing falls into three groups:

- **Installing and updating without building.** Today every program is built from its repo or unpacked by hand.
  The goal: download the Toolbox once, get every program with one click ("Get programs"), update each one from
  its signed release (section 9).
- **The Hardware Monitor in Rust** – done (M4, 2026-11-24): the bridge, the setup steps, the detail window drawn in
  egui (sections 4.5, 9, 10).
- **The rest of the Toolbox's frame**: restart after a crash, setup and uninstall per program, export / import of
  all settings, clean up, the Start menu shortcut (sections 8, 9).

Section 11 lists them in order.

---

---

## 2. Principles

1. **A program is an `.exe` that needs nothing from the Toolbox.** Its settings page, its settings file, its tray
   menu, its autostart, its own setup steps – all inside the program. Delete the Toolbox and every program still
   works. (Steam model: Steam lists, starts and updates games; it is not part of them.)
2. **The Toolbox is a library/launcher.** It finds manifests, shows status, starts/stops, **displays each program's
   settings page**, installs/removes, updates. It contains no code of any program – a page arrives as data from the
   program (4.4).
3. **Shared code is linked in, not looked up at runtime.** Programs written here use one library crate
   (`toolbox-kit`) for theme, settings, texts, tray, IPC, autostart. It is compiled into each `.exe`.
4. **Every fact exists once.** No ports, task names or defaults that have to match somewhere else – they are derived
   from the program's `id` or live in one Rust struct.
5. **Idle costs nothing.** A background process blocks in the Windows message loop (0 % CPU) and has no GUI library
   loaded. Windows exist only while they are open.
6. **User functions are files and buttons** – never command-line switches. (Internal arguments between our own
   processes are fine; the user never types them.)
7. **Opt-in.** Everything optional is off by default and can be switched on: start with Windows (Toolbox and every
   program), temperatures in the taskbar, looking for updates, shortcuts, anything that touches the network or
   Windows outside the program's folder. A freshly unpacked program does nothing nobody asked for. The kit enforces
   the easy half: a switch in a settings struct starts as `false` unless written otherwise.
8. **Portable stays.** Everything lives in the folder; moving the folder and starting `Toolbox.exe` repairs what
   Windows remembers by path (autostart, shortcuts). A path is repaired **only when the old target no longer
   exists** – so two copies of the same program (your own build and a release) do not take the entry away from
   each other, and moving a folder still works.

---

## 3. The big picture

```
                       ┌────────────────────────── Toolbox.exe ──────────────────────────┐
                       │  agent role (always running)        window role (while open)    │
   tray icon ◄─────────┤  Win32 message loop, tray menu  ───►  egui window: library,     │
                       │  no egui, no GPU, 0 % CPU             status, install, update   │
                       └───────────────┬─────────────────────────────┬───────────────────┘
                                       │ reads                       │ talks to
                                       ▼                             ▼
                         program.json of every             \\.\pipe\windows-toolbox.<id>
                         added program folder              status · page · set · action · tray · quit
                                                                     ▲
        ┌──────────────────────┬─────────────────────┬───────────────┴──────┬──────────────────────┐
        │ HardwareMonitor.exe  │ DiscordPlus.exe     │ CubeGame.exe         │ LastBastion.exe      │
        │ kit program          │ kit program         │ kit program          │ external exe         │
        │ background + window  │ background + window │ just a game          │ no kit               │
        └──────────────────────┴─────────────────────┴──────────────────────┴──────────────────────┘
                                   each one its own folder and git repo, anywhere on disk
```

### Folder layout (target)

Three rules keep every folder tidy:

1. **This repo is only the Toolbox and the shared library.** No program lives here. It stays small no matter how
   many programs exist.
2. **Every program is a git repo of its own**, and all of them look the same: a handful of entries.
3. **A repo contains only what you write.** Everything a build or a running program creates goes to that repo's
   `dist\` (ignored by git) – that folder *is* the installed program.

```
Toolbox/                        this repo (GitHub: Windows-Toolbox/Toolbox)
├─ README.md
├─ DESIGN.md
├─ Cargo.toml                   lists the crates below so one command builds them (Cargo.lock: pinned versions, written by cargo)
├─ .cargo/config.toml           the Visual C++ runtime is linked in (section 9)
├─ build.ps1                    release build → dist\ (the trick from Last Bastion: a running exe is renamed aside)
├─ release.ps1                  build + zip + GitHub release (section 9)
├─ kit/                         toolbox-kit: what programs and the Toolbox share (section 5)
├─ toolbox/                     the Toolbox → Toolbox.exe   (src\, assets\: icon and i18n.json, compiled in)
├─ demo/                        Kit Demo: the smallest kit program – the kit's tests talk to it (section 13)
├─ sign/                        the signing tool behind every release.ps1 (15.6)
├─ template/                    copy `kit-program\` from here to start a new program
└─ dist/                        (ignored) Toolbox.exe + data\ with its settings.json, window.json, recent.json, updates.json and log.txt
```

The programs lie wherever you like. Practical is one folder for all of them – on this PC
`E:\Software\Windows Toolbox\` – with one repo per program below it:

```
Windows Toolbox/                just a folder, not a repo
├─ .cargo/config.toml           one small file for all repos below: shared build folder, local kit (see below)
├─ target/                      the shared build folder (created by cargo)
├─ Toolbox/                     this repo (above) – placed here too, so it uses the shared build folder
├─ Hardware Monitor/            its own git repo
│  ├─ Cargo.toml                also holds the manifest: [package.metadata.toolbox] (4.1)
│  ├─ README.md
│  ├─ build.ps1
│  ├─ release.ps1
│  ├─ src/                      includes bridge.cs (section 10)
│  ├─ assets/                   icon, i18n.json, detail_window.json
│  └─ dist/                     (ignored) the installed program:
│     ├─ HardwareMonitor.exe
│     ├─ LhmBridge.exe          built from src\bridge.cs by build.ps1; "Set up" installs it (section 10)
│     ├─ program.json           generated by the build (4.1)
│     └─ data/                  its settings.json, log.txt, power log – yours, never overwritten by an update
├─ Discord Plus/                same shape
├─ Cube Game/                   same shape
├─ Last Bastion/                an external exe: its build writes a program.json into its dist\
├─ Screen Zones/                same shape as Hardware Monitor
├─ Steam Shortcuts/             same shape
└─ Multiclaude/                 same shape
```

**Names** (decided 2026-11-16): the folder carries the program's name; the GitHub repo the same with `-` for the
space (GitHub allows no spaces); the exe has no space (one program starting another never trips over quoting –
Task Manager and taskbar still show the name with space, from the compiled-in resource); the `id` stays lower case
with `_`; pipe, task and autostart entry are derived from it.

| Program | Folder | GitHub | Exe | `id` |
|---|---|---|---|---|
| Toolbox | `Toolbox` | `Windows-Toolbox/Toolbox` | `Toolbox.exe` | `toolbox` |
| Hardware Monitor | `Hardware Monitor` | `Windows-Toolbox/Hardware-Monitor` | `HardwareMonitor.exe` | `hardware_monitor` |
| Discord Plus | `Discord Plus` | `Windows-Toolbox/Discord-Plus` | `DiscordPlus.exe` | `discord_plus` |
| Cube Game | `Cube Game` | `Windows-Toolbox/Cube-Game` | `CubeGame.exe` | `cube_game` |
| Last Bastion | `Last Bastion` | `Windows-Toolbox/Last-Bastion` | `LastBastion.exe` | `last_bastion` |
| Screen Zones | `Screen Zones` | `Windows-Toolbox/Screen-Zones` | `ScreenZones.exe` | `screen_zones` |
| Steam Shortcuts | `Steam Shortcuts` | `Windows-Toolbox/Steam-Shortcuts` | `SteamShortcuts.exe` | `steam_shortcuts` |
| Multiclaude | `Multiclaude` | `Windows-Toolbox/Multiclaude` | `Multiclaude.exe` | `multiclaude` |
| the kit | `Toolbox\kit` | inside `Toolbox` | – | crate `toolbox-kit` |

GitHub addresses do not care about upper and lower case; still, every file writes them exactly as in this table,
so a search finds all of them.

The Toolbox does not care about that folder: every program is added on its own with **Add program…** (4.2), from
wherever it is.

**What ties a program to this repo** is one line in its `Cargo.toml`:
`toolbox-kit = { git = "https://github.com/Windows-Toolbox/Toolbox" }`. Cargo fetches the library when building
and remembers the exact commit in the program's `Cargo.lock`; `cargo update` moves a program to the newest kit when
*you* decide.

**The common folder earns its keep through one file**, `Windows Toolbox\.cargo\config.toml`. Cargo reads such a
file from every folder above the project it builds, so it applies to all program repos at once and belongs to
none of them:

- **One shared build folder.** Without it every repo gets its own `target\` – several GB each, and egui compiled
  again for every program. With it, what one program has compiled the next one reuses.
- **The local kit.** On your PC it redirects `toolbox-kit` from the git address to the `kit\` folder on disk, so a
  change in the kit shows up in every program at the next build, without committing or `cargo update`. Someone who
  clones a single program does not have that file and simply gets the kit from git.

Both are standard Cargo settings and combine from a parent folder as described (M0: two repos below one
`.cargo\config.toml`, one shared `target\`, the local kit used by both; a single repo copied elsewhere fetched the
kit from git). Three things to know:

- **The git address must hold the kit.** Cargo fetches the git source even when `[patch]` redirects it, and fails
  if there is no `toolbox-kit` package there. A kit change a program needs is pushed before that program's
  release.
- **On your PC `Cargo.lock` pins no kit commit.** With the redirect active, the lock file records the kit without a
  source; a program built here (also its release) uses whatever the local `kit\` holds. Only a single clone without
  the parent file pins a commit. That is wanted – the release is built from the kit you see – but it means a
  release build is only reproducible together with the kit's state at that time.
- The kit is found inside this repo's workspace (root `Cargo.toml` with `kit` as a member) by its package name.

The file `Windows Toolbox\.cargo\config.toml` (today only the patch; the shared build folder is still to come –
until then every repo builds into its own `target\`):

```toml
[build]
target-dir = "target"

[patch."https://github.com/Windows-Toolbox/Toolbox"]
toolbox-kit = { path = "Toolbox/kit" }
```

**Versions do not have to match.** Each `.exe` has its kit compiled in and runs on its own. The only meeting point
is the conversation over the pipe (4.3), and that is kept compatible by rule.

When started with `cargo run` during development, a program uses the same `dist\data\` as the built one, so there
is one set of settings, not two.

**`dist\` is generated, except `dist\data\`.** That folder is yours. Therefore `build.ps1` replaces only the files
it creates itself and never deletes `dist\` as a whole; a "clean build" clears the shared `target\`, not `dist\`.

---

## 4. How programs are connected

### 4.1 The manifest – `program.json`

JSON, one small file per program:

```json
{
  "id": "hardware_monitor",
  "name": "Hardware Monitor",
  "version": "2.0",
  "category": "General",
  "description": "CPU and GPU temperature in the taskbar …",
  "exe": "HardwareMonitor.exe",
  "repository": "Windows-Toolbox/Hardware-Monitor",
  "protocol": 1,
  "background": true
}
```

**Written by hand only for an external `.exe`.** A kit program has no `program.json` among its sources:
name, version, description and repository already stand in `[package]` of its `Cargo.toml`, the rest (`id`,
`category`, `background`, texts per language) in `[package.metadata.toolbox]` right below. The kit's build helper
compiles that into the exe and writes `program.json` from it; `build.ps1` puts the file into `dist\`. So the
version exists once, and `protocol` is filled in by the kit that was compiled in.

| Field | Meaning |
|---|---|
| `id`, `name`, `version`, `category`, `description` | who it is and which group it stands in (section 8). A text can be a string or one per language: `"name": { "de": "…", "en": "…" }`; the label of the start button (`button`, 15.3) works the same way |
| `exe` | what "Start"/"Play" runs – an `.exe` relative to the manifest |
| `protocol` | the program serves its pipe, and this is the newest protocol version it speaks (4.3). Without it the Toolbox only knows "process running or not". |
| `repository` | `owner/name` on GitHub. With it the Toolbox can update the program and download it again – both kinds (section 9). |
| `update_key` | the public key its releases are signed with. An update is only installed if its signature fits the key of the version already installed (section 9). |
| `background` | keeps running without a window → the Toolbox's tray icon carries its menu (section 6); included in "quit/restart all programs" |

Derived from `id`, never written down: pipe name `\\.\pipe\windows-toolbox.<id>`, scheduled task
`WindowsToolbox\<id>`, autostart entry `WindowsToolbox.<id>`, settings file `data\settings.json` in the program's
folder.

### 4.2 Two kinds of programs

| Kind | What you write | What the Toolbox can do | Example |
|---|---|---|---|
| **External exe** | `program.json` with `exe`, placed **in the other repo** | start, show "running" (by process), open folder, update | Last Bastion |
| **Kit program** | a crate using `toolbox-kit` | all of the above + its full settings page inside the Toolbox, live status, clean stop, language, install steps | Hardware Monitor, Discord Plus, Screen Zones, Steam Shortcuts, Multiclaude, Cube Game |

Where manifests are found: only in the folders added with the button **Add program…** – one folder, one program
(folder picker; the list is stored in the Toolbox's `data\settings.json`, relative where possible so that moving
everything together keeps working). The Toolbox reads `dist\program.json` in the chosen folder if there is one (a
built program), otherwise `program.json` in the folder itself (a program unpacked from its release
zip). **Remove** on a program's page takes it off the list again; its folder is not touched.

- **A folder of programs.** If the chosen folder holds no manifest itself, the Toolbox looks one level below it
  and offers every program it finds there – on a new PC one click on `Windows Toolbox\` instead of one per
  program.
- **One `id`, one entry.** Two copies of the same program share pipe name and autostart entry, so only one can be
  on the list. Adding the second one asks which of the two to keep.

**Scripts were a third kind until 2026-12-22.** The Toolbox started a `.ps1` (`run` in the manifest), showed its options and
ended it with everything it had started. The user decided to take this kind out for now; the one example, the script for Rayman
Legends, had already been replaced by Screen Zones. An old list may still hold one, and nothing of it is touched:

- Its folder stands under "Needs attention" on the Overview and under Settings → For developers with the reason "the
  Toolbox can no longer start the script “…”; its folder stays as it is", and a ✕ that takes the line off the list.
  It is no program: no page, no id that is taken, no entry in the tray menu.
- **Add program…** does not take one and says so; what else the folder holds is added.
- Its `data\` is no longer part of an export, and the one in an older export is left out at an import (15.8).

How such a file is read: 15.3.

An external exe such as Last Bastion only needs one `program.json` that its `build.ps1` writes into `dist\` (its
DESIGN.md 12.7).

### 4.3 Talking to a running program – named pipes instead of ports

One named pipe per program, its name derived from the `id` – no port numbers that would have to match anywhere.
One JSON object per line in each direction.

Every kit program gets this for free from the kit. **Nothing is ever answered.** The program sends its current
state whenever it changes; the other side sends commands and keeps the newest state it has seen. There are no
request ids, and a reply can never be confused with an update that happened to arrive at the same moment.

The first message in each direction is `hello`:

- from the Toolbox: `{ "protocol": 1, "language": "de", "theme": "dark", "zoom": 1.0, "want": ["status", "page"] }`.
  `want` names the states this connection is interested in: the agent wants `status` and `tray`, the window
  `page` of the program it is showing, the program's own window (4.4) `page`, `status` and `look`.
- from the program: `{ "protocol": 1, "id": …, "version": …, "pid": … }`.

**States** – sent by the program: once after `hello`, then again on every change.

| State | Content |
|---|---|
| `status` | `{ "running": true, "state": "ok", "text": "CPU 52 °C · GPU 47 °C" }` – `running`: are the workers switched on (roles, section 5); `text` is what the Toolbox shows behind "Running" |
| `page` | the program's settings page as data: sections, building blocks, current values (4.4) |
| `tray` | what the program wants in the tray, as data: a status line, its menu entries, optionally small live displays (section 6) |
| `toast` | a one-off message for the bottom bar: the result of an `action`, or that a `set` was refused – only that is marked as an error (15.1) |
| `look` | another connection has changed language, colours or size: what holds now. Only the program's own window wants it (4.4) |
| `bye` | the program is about to end on purpose. A pipe that closes without it means: crashed (section 8). |

**Commands** – sent to the program:

| Command | Effect |
|---|---|
| `set` | `{ "key": "icon_interval", "value": 1 }` – change one setting. The program applies it **at once** and saves it. The changed page arrives as a state, like every other change. |
| `action` | `{ "name": "connect" }` – a button on the page was pressed; if the button asks a question, the user has said yes (15.2) |
| `start`, `stop` | switch the workers on or off (section 5) |
| `show` | open the program's own window (the Hardware Monitor's detail window) and bring it to the front; a program without one shows its settings (4.4) |
| `hello` again | language, theme or zoom were changed in the Toolbox; the program switches and remembers them |
| `quit` | end cleanly; the caller waits on the process handle. With the workers on, the kit first switches them off and gives the worker up to 3 s to end its work (where a program saves – the Hardware Monitor's logs); a Windows shutdown or log off (`WM_ENDSESSION` to the tray thread's window) ends the same way |

**Sliders.** While a slider is being dragged, the Toolbox sends `set` for every step, shows its own value and
ignores pushed values for that key until the mouse button is released – otherwise the handle would jump. The
program applies each value at once but writes the file with a short delay (and when it ends), not per step.

The pipe is also the **single-instance lock**: if it already exists, a second start – a double-click on the exe of a
running program – sends `hello`, `start` and `show` over it and ends. This `hello` wants no states, and a `hello` that
wants none changes neither language nor look, so a double-click leaves both alone (2026-12-22; before, a German program
in a light theme turned English and dark). For a running program built with an older kit it still carries the language,
theme and zoom from the settings file. That alone would not do: what a Toolbox said last is only saved a moment later.
First it allows other processes to come to the front (`AllowSetForegroundWindow`): the click happened here, the window
that opens for it belongs to another process.

Because a program in its own repo may be built with an older or newer kit than the Toolbox, the first message of a
connection carries a **protocol version**. It is still 1, and what is added keeps to the rules at the start of section
15: a program of 1.0.x runs with a newer Toolbox, and a new program with the Toolbox 1.0.1 (2026-12-22). Both sides
ignore fields and messages they do not know. That alone is not enough – 1.0.x loses a whole page to one block it cannot
read –, so what may be added is limited there, and tests with the frozen readers of 1.0.x watch over it (section 13).
A building block the Toolbox does not know yet, or cannot read, is shown as a line "This part of the page needs a newer
Toolbox"; the rest of the page stays. Existing commands and fields are never given a new meaning.

`hello` carries the **Toolbox's language and look** (light/dark, zoom). A program remembers them, so the window it
opens itself – the detail window, its own settings window – looks like the Toolbox. A program that was not running
while they were changed picks them up the next time the Toolbox connects.

Before any Toolbox has said so, a **new** program – one without a settings file – follows Windows, dark or light (theme
`system`, 2026-12-22), and so does a new Toolbox. Whoever has a settings file keeps his theme; one that is missing or
invalid there means `dark`, as before. The program notes the `system` in its settings (`_toolbox`), so that it is still
there when the first changed setting has written a file.

No program of ours runs with admin rights (section 10), so Toolbox and programs talk as equals: the pipe accepts
the logged-in user and nobody else. (M0: security descriptor
`D:P(A;;GA;;;<user SID>)` plus `PIPE_REJECT_REMOTE_CLIENTS`. Pipe handles are opened overlapped: on a synchronous
handle Windows serialises all I/O, and a reader waiting for the next line would block every write.)

The exact messages are listed in section 15.1.

### 4.4 Where a program's settings UI lives

**The program defines its page, the Toolbox displays it.** Everything stays in the one Toolbox window, but no code
of the program runs inside the Toolbox.

How: a page is *described* with building blocks (section, text, choice, switch, slider, entry, buttons, list …,
15.2). The description is plain data that can be sent over the pipe:

```
 program (HardwareMonitor.exe)                              Toolbox window
 ─────────────────────────────                              ──────────────
 fn page(p, settings) { … }  ──►  page as JSON  ──pipe──►   kit draws it with egui
                                                            user moves a slider
 apply now + save            ◄──  set key value ◄─pipe───   
 page again (new values)     ──────────────────────────►    redraw
```

- **Instant**: `set` reaches the running program directly – no file to notice, no "reload", for every setting
  of every program.
- **Live**: the program pushes the page again when a status line changes; the Toolbox only listens while that page
  is visible.
- **Program not running**: the Toolbox starts its `.exe` with the workers switched off – no tray entry, only "serve
  my page and save changes" – and it ends when the Toolbox leaves the page. So settings can be changed for a
  stopped program too, and the code that draws up the page is still only in the program. **Start** on that page
  sends `start` to this very process instead of launching a second one (section 5).
- **Without the Toolbox**: the program's tray menu has "Settings". If a Toolbox runs, it opens on this page; if none
  runs, none is started for it (user's decision 2026-12-11), and the program shows the same page in a small window of its
  own – the kit function that draws a page in the Toolbox draws it there as well, and the same frame around it (below).
  One description, one renderer, two places. **Built 2026-12-09** as `kit::window`, written once for every program: a program switches on the kit's feature
  `window` (one line in its `Cargo.toml`) and writes no egui code. The window is a second process of the same exe
  (`--page-window`), at first at the bottom right over the tray, later where it was closed (section 7, 2026-12-22); it
  talks to the background over the program's pipe exactly like the Toolbox's window (`hello` wanting page and status,
  `set` and `action` back, toasts) and closes when the program ends. A second "Settings" brings the open one to the
  front. The price, accepted by the user: Discord Plus, Screen Zones and Steam Shortcuts grow from ~1.3 to ~8–10 MB; the
  background process does not load egui. Only a program without the feature starts the Toolbox it last knew (section 6)
  on this page, and without one names its settings file in a message.
- **A double-click on a running program** opens its settings, too (2026-12-22): its page in the running Toolbox, else in
  the window of its own. That is what `Program::show` does unless a program brings its own – the Hardware Monitor opens
  its detail window, Cube Game brings the game to the front. Before, it showed nothing. Built without the feature
  `window` and without a `show` of its own, a program still does nothing. The program only knows that a Toolbox runs, not
  whether it is on that Toolbox's list: if it is not, the Toolbox comes to the front on its Overview and says so (1.0.1: with
  some other program).

**The frame around the page** (2026-12-22, `kit\src\ui\frame.rs`) is the same for every program, in the Toolbox (`Host::Toolbox`)
and in a program's own window (`Host::Alone`). It is plain facts in (`Facts`), a description out (`describe`, a pure
function that holds every rule), then the drawing (`show`), which says what the user wants (`Event`). The frame does
nothing itself.

- **Head**: icon, name, the status – shape, word, the program's own text (a "running" at its beginning is
  left out: "Running – no game yet" becomes "Running · no game yet") and the version –, the description, at the right **one
  main button** and `⋯`. In a narrow window the buttons stand below. When an update begins nothing moves: the room for its
  steps is kept from the start (`Facts::steps`), and below the text the step stands behind `⋯`. Only where not even that fits
  – the smallest window at 200 % – it takes a line of its own.
- **The main button**, the first that applies:

  | Situation | Button |
  |---|---|
  | an update is under way | its step instead of a button |
  | runs, has a window of its own (`window`, 15.3) | **Open** |
  | runs, kit program | **Stop** |
  | runs, plain exe | none: nobody can stop it but itself |
  | the start file is not there | none, a notice instead |
  | crashed, or crashed too often | **Restart** |
  | stopped | the manifest's `button`, else **Start** |

- **The ⋯ menu** holds the rest, only what applies: Open and Stop where they are not the main button, Restart\*, Open folder,
  Open log, Open settings file, README, Update\* – alone it is "Check for updates", which asks before it installs, and only
  offered while the background process runs the very exe the window runs (15.1) – or the line that the copy is built here,
  and last, in red, "Remove from the list …"\*, the one entry that asks: the program leaves the list and no longer starts
  with Windows, its folder and settings stay, and if it runs it keeps running. (\* only in the Toolbox.)
- **Notices**, the most urgent first: it did not end when it was asked to, with the red button "End by force"\* – also while it
  is shown as not running (section 8) · the start file is missing: "A virus scanner may have removed it." and "Download
  again"\*, if the manifest names a repository and a key (section 9) · crashed, with "Open log" · crashed three times in ten minutes · switched off by
  Windows · another copy starts with Windows · the page did not come, with why Windows did not start the program if
  that was it (`Facts::page_error`), the way to the log if there is one, and "Try again". A program that starts to run is
  asked for its page again by itself.
- **"Last crash: 2026-12-22 19:31"**\*, a grey line below the status, for 14 days after a crash (section 8).
- **Switches** of a program with `background`: "Start with Windows" and, only in the Toolbox, "Restart after a crash"
  (section 8). They never stand inside a notice (contrast, section 7).

While a page is asked for the frame shows that it waits. The window gives a program it has started for its page 20 s,
because Windows holds some starts for a good five; it goes on drawing meanwhile, and the wait ends at once when another
place is chosen or the program has ended. A program that does not run and lacks its exe gets one notice, not two. While an
update swaps the files nothing is started for a page. The room of a second status line is kept for 10 s, so that nothing
below jumps while a program tells its temperatures.

**In the program's own window** the last row holds language, colours and size, as long as no Toolbox runs – else they are the
Toolbox's. A change counts at once, and the program saves it (a new `hello`). The window looks for a Toolbox, for the
autostart entry and for its files when the program says something and when it gets the focus, never on a timer. What a
Toolbox changes meanwhile the program passes on to it (`look`, 15.1), so the row never brings an old look back. It asks for
the Toolbox in daily use only: next to a preview alone (section 13) the row stays.

In the Toolbox the line at the bottom says which folder or file an entry of the menu opens, and "Update" is grey while another
program is being updated (`Facts::paths`, `Facts::update_waits`). "Download again" waits in the same way (`Facts::fetch_waits`);
while it runs the step stands where the main button would be, and the notice keeps its height without the button.

Set up and Uninstall per program (section 9) are entries of the program's own page, not of the frame.

### 4.5 When building blocks are not enough

A described page can only show what the kit has a block for. Three ways past that limit, from cheap to powerful –
they build on each other and none has to exist on day one:

| Step | What | Good for | Cost |
|---|---|---|---|
| **1. More blocks** | add to the kit as needed: table, value list, graph, progress bar, image, list editor | almost everything, including most of the Hardware Monitor's detail window (tables of values) | one block = a struct + a draw function, written once, usable by all programs |
| **2. Canvas block** | the program sends drawing commands (lines, rectangles, text, colours) and receives mouse events for a rectangle on the page | one-off custom widgets without teaching the Toolbox anything: the fan-curve editor, the power chart | written once in the kit; the program then draws freely, but through messages (fine for a chart, not for a game) |
| **3. Embedded window** | a block that reserves an area; the program's own egui window is placed *inside* the Toolbox window there (a Win32 child window) | anything egui can do, at full speed | fiddly: focus, resizing, DPI. **(verify)** before relying on it |

Plan: add step-1 blocks whenever a page needs one (the `list` block for Screen Zones was the first). The canvas
is **not** built for now (decided 2026-11-24): the fan-curve editor and the power chart stay in the Hardware
Monitor's detail window, which remains a window of its own and draws them itself in egui. For anything that fits no
block, a program opens **its own window**, as the Hardware Monitor's detail window does. So the limit never blocks a
feature; it only decides whether something appears inside the Toolbox or beside it.

Considered and rejected:

- *Compiling each program's page into the Toolbox* – no limits at all, but the Toolbox would have to be rebuilt for
  every program and a program in its own repo could not take part – the coupling this design avoids.
- *A plug-in DLL per program that draws with egui directly* – Rust guarantees no stable interface between separately
  built files; Toolbox and program would need the exact same compiler and egui version or crash.
- *Pages as HTML in an embedded browser* – unlimited, but a browser engine in the Toolbox, a second look, and
  nothing of the egui work could be shared.

---

## 5. `toolbox-kit` – the shared library

One crate, modules by task, compiled into every exe. The public functions are listed in 15.7.

| Module | What it does |
|---|---|
| `app` | `app::run(program, worker)`: decides the role (background/window), single instance, pipe server, the log, a panic in it, and the order of the end with its guard (below) |
| `file` | read and write the user's files so that none is lost: written aside and renamed – tried again for up to 2 s while something else holds the file –, an unreadable one put aside |
| `settings` | `Settings<T>`: load/save a `#[derive(Serialize, Deserialize, Default)]` struct with `#[serde(default)]`; unknown keys are kept; invalid values fall back per field |
| `page` | describe a page as data: sections and building blocks bound to settings fields; turn `set`/`action` back into changes (4.4) |
| `ui` | the look and what windows are built from (section 7), and the renderer that draws a described page with egui – used by the Toolbox and by a program's own settings window. Its files are listed below |
| `window` | (feature `window`) the program's settings page in a window of its own, in the same frame as in the Toolbox (4.4) |
| `icon` | the icon compiled into an exe, read as a picture without running any of its code |
| `i18n` | texts per language from `assets\i18n.json`; `t!("page.status")`. Release builds compile the file in (`include_str!`); debug builds read it from `assets\` at start, so a text can be changed without compiling |
| `secret` | encrypt and decrypt a login for this Windows account (DPAPI); `Program::SECRETS` names the settings that stand encrypted in `settings.json` |
| `ipc`, `proto` | pipe server/client; the messages (15.1) |
| `tray` | describe status line, menu and live displays; hand them to the Toolbox for its menu, and show them in the program's own icons (section 6); icons drawn from text (temperature numbers, via GDI) |
| `autostart` | Run key – direct API calls, name derived from `id`; also reads whether Windows has the entry disabled (Task Manager → Startup, section 8) |
| `process` | start without a console, hold a process (wait for it, its exit code, end it), run a helper elevated through its scheduled task (no prompt), is Windows ending the session, efficiency mode (EcoQoS) |
| `update` | one function for both kinds of programs and the Toolbox itself: look for a release, download, check its signature, swap files; the same code installs a program from "Get programs" (section 9) |
| `http` | GET and POST over `https://`, through WinHTTP |
| `setup` | idempotent steps a program declares: download + SHA-256 + unzip, winget package, copy into the protected folder, task (section 9) |
| `manifest` | read `program.json` (the Toolbox) |
| `build` | for a program's `build.rs`: generates `program.json` from `Cargo.toml` and embeds it (4.1), and has the linker write a map of a release build (below) |

**`kit::ui` in files** (2026-12-22). Everything is reached as `kit::ui::…`; which file it lives in is nobody else's
business (`ui.rs` only passes the names on):

| File in `kit\src\ui\` | What it holds |
|---|---|
| `theme.rs` | colours of both themes, text sizes, spacing – and the test of their contrast |
| `fonts.rs` | Segoe UI from the Windows fonts folder |
| `text.rs` | kinds of text: page title, explaining line, column heading |
| `widgets.rs` | switch, buttons by rank, status line, notice, ⋯ menu, folding section, tabs, choices |
| `ask.rs` | the question before something happens |
| `focus.rs` | the frame around the focused widget; the page that scrolls along with the focus |
| `frame.rs` | the frame around a program's page (4.4). The one file whose names are not passed on: `kit::ui::frame::…`, because `Kind`, `Run` or `Event` alone would say too little |
| `toast.rs` | short messages, the link under the mouse |
| `icons.rs` | the programs' icons, loaded beside the drawing; a letter where an exe has none |
| `viewport.rs` | how a window starts out, where it stands, its icon, the message without OpenGL |
| `page.rs` | the page renderer; `page\list.rs` the block `list`, `page\figures.rs` tiles, screen, pictures |

### What a kit program looks like

```rust
#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    icon_interval: f32,      // seconds
    close_to_tray: bool,     // a switch: off unless switched on (opt-in)
}
impl Default for Settings {
    fn default() -> Self { Self { icon_interval: 2.0, close_to_tray: false } }
}

fn page(p: &mut kit::page::Builder, s: &Settings) {
    p.section(t!("page.refresh"), |p| {
        p.text(t!("page.refresh.text"));
        p.choice(t!("page.refresh.icons"), "icon_interval", &[(0.5, "0.5 s"), (1.0, "1 s"), (2.0, "2 s")]);
        p.switch(t!("page.close_to_tray"), "close_to_tray");
        p.buttons(|b| {
            b.button(t!("page.open_log"), "open_log");
        });
    });
}
```

**A new setting = one field + one line in the page.** Defaults, validation, loading, saving, sending the page and
applying `set` are the kit's job – one place instead of several that would have to agree.

### The roles of an exe

One file, several ways it runs – so that the part that runs all day stays tiny:

- **background role**: pipe server, settings, and the workers with their tray data. Plain Win32 message loop.
  Never initialises egui or a graphics context. The workers can be **on** (the program "runs") or **off** (it
  only serves its settings page to the Toolbox, 4.4) – the same process either way, switched with `start` and
  `stop`. With the workers off it ends as soon as **nobody who wants its `page`** is connected any more (after
  2 s). Not "nobody at all": the agent is connected to every running program for status and tray, and would keep
  a stopped program alive forever (found in M0). That way exactly one process holds the pipe and writes
  `settings.json`, and Start can never mistake an open settings page for a running program.
  **An older build** (2026-11-25): `build.ps1` and an update rename the running exe (`X.<time>.old.exe`) and put
  the new one under its name. Windows then reports the running process under the new name, so the agent tells
  (`process::runs_from(pid, exe)`, the pid from the program's `hello`): **Start** on a process of an older build
  quits it and starts the new exe instead of switching its workers on; and an agent that connects to a running
  program of an older build (after "Restart the Toolbox", at any start of the Toolbox) starts it again from the new
  exe – toast "new version loaded". Without this the old build kept running while the page was open (a stopped
  program whose page is shown does not end).
- **window role**: an egui window (the detail window; the settings page when there is no Toolbox). A second process
  of the same `.exe`, started by the background role on a click or on `show`; it ends when the window closes and
  gives all its memory back.

A double-click starts a program that does not run; on one that runs it means *show yourself*: its own window if it has
one, else its settings (4.4). Programs without a background part (Cube Game) simply have no background role.

Why two processes instead of one hidden window: a hidden egui window keeps its renderer in memory, and egui's event
loop is known to be awkward to wake from tray events while its window is hidden. Two roles avoid both by
construction. Confirmed in M0 (release build, glow):

| Process | Private memory | CPU while idle (10 s) |
|---|---|---|
| Toolbox agent (tray, pipe) | ~4 MB | 0 ms |
| Toolbox window (open) | 70–125 MB, mostly the graphics driver | 0–16 ms |
| a kit program, workers off, serving its page | ~2.5 MB | 0 ms |

The window's memory is given back completely when it closes – the reason for the split. A single process that
creates and destroys its window was therefore not pursued.

### The log

`data\log.txt`, the same for every kit program and the Toolbox (2026-12-22). At 1 MB it is set aside as `log.old.txt`.

- **A line for the start and one for the end** of every background process whose workers ran:
  `start v1.0.3, kit 3a12c13, pid 1234 (by hand)` – or `autostart`, `Toolbox`, `Toolbox, after a crash`, `a program, for its settings`,
  `new version or restart` – and `end: asked to quit`, `Quit in its own menu`, `Windows shuts down`, `update`, `nobody needs it
  any more`; the agent has `Quit in the menu`, `restart` and `uninstall` as well. Whoever starts a program says who he is with the internal
  argument `--by`. A process that only served its page, a settings window and a second start write neither line. A start without an
  end was a crash, or the power went.
- **The same message again** within 2 minutes is only counted. The count is written at 10, 100, 1000 … and before
  the next other message: `(the same 41 more times, last at 19:31:07)`.
- **A panic** writes a block: `PANIC in thread "worker" (v1.0.3, pid 1234): …`, then up to 32 lines
  `  HardwareMonitor.exe+0x1a2b3c` – where the program was, innermost first. The threads have names for that (`worker`,
  `housekeeping`, `icon`, `pipe`, `guard`; in the agent also `follow <id>`, `watch`, `update`). The process ends with code 101.

**From a panic to a function: the map.** The exes hold no names (`strip`), so the linker writes a list of all functions beside each
release build: `target\release\deps\<name>.map` (`/MAP`). `kit::build::manifest()` asks for it, so every program gets one with its next
release build. To use it: add 0x140000000 to the number from the log and look in the column `Rva+Base` for the greatest address
that is not above the sum, also under "Static symbols"; that line names the function. The map fits only the
build it was written with, and the next one overwrites it: whoever wants to read crashes of a release keeps its map. It
is neither installed nor part of a release.

### How a program ends

One order for every reason to end (`finish` in `kit\src\app.rs`, 2026-12-22); only the first call counts:

1. the guard starts (below), and the end's line goes to the log;
2. the workers are switched off and get up to 3 s to put their work away;
3. the settings are saved if something is due;
4. `bye` to every connection, behind what still waits for it and each on a thread of its own, so that it is the last word and one
   that does not read holds up nobody;
5. `Program::shutdown()`, then the tray icons go;
6. it waits for the byes, at most 500 ms from when they were sent, and ends with code 0.

**The guard** is a thread that ends the process if this takes too long: after 4.5 s, but not before 1.5 s have passed since the save
came back, and after 8 s in any case. It writes `the program did not end in time` and ends with code 0, too. (Windows gives a
program about 5 s at a shutdown.) So a program may live for up to 8 s after it was asked to end, also after its `bye`.

A save that fails while the program runs is tried again after a minute. While the program runs, the file is written without the runtime
locked: if another program holds it, the save waits up to 2 s, but neither the worker nor the page nor the tray does.

---

## 6. Tray icons

**One rule for all: every program draws its own tray icons, the Toolbox draws only its own.** Changed 2026-12-09 –
before, the Toolbox drew the programs' live displays and a program drew its icons only while no Toolbox ran. That
meant two sets of icons taking turns (`Toolbox.exe` with a Toolbox, the program's exe without one), and since
Windows remembers an icon's place per exe and uid (below), they kept dropping out of the taskbar. The drawing code
is still written once – in `kit::tray` – and the Toolbox's menu still lists every program with its line and
entries (`tray` in 4.3).

Left click on the Toolbox icon opens the window. Its menu (rebuilt 2026-12-23): what is wrong and what is new comes first, then
what runs, in the groups of the window (section 8; their headings only if there is more than one); what does not run is one line
further down – or stands there directly if nothing runs:

```
▲ Discord Plus crashed – start again         (does it)
■ 1 update available …                       (opens the Overview)
──────────────────────────────────────
Open Toolbox
──────────────────────────────────────
TOOLS
● Hardware Monitor   CPU 52 °C · GPU 47 °C   ▸  Settings · Refresh rate · Restart · Stop
EXTRAS
● Multiclaude                                ▸  Settings · Restart · Stop
      Switch to account 2
○ More (3)                                   ▸  ○ Cube Game ▸ Play · Settings   …
──────────────────────────────────────
Quit ▸  Only the Toolbox · Toolbox and all programs · Restart the Toolbox
```

A program that does not end and an alarm that lasts (below) stand at the top too, and lead to its page. The entry people want most of
a program – `known::main_action`: Multiclaude's switch, Discord Plus' call status – stands under its line, one click away.

**The mark on the icon**: a red triangle for a crash, a program that does not end or a lasting alarm, until the window has been in sight
once; a blue dot while an update is known. One in the taskbar (minimised) is not in sight: the window tells the agent (`Ask::Away`).

**Notifications** (`kit::notify`, `agent\notices.rs`, 2026-12-23), **all off by default**, each with a switch of its own in the settings:

| Switch | Says | When |
|---|---|---|
| Answers to clicks | what came of a click in the tray menu | no window in sight |
| Alarms | red for 5 s from a program whose red is an alarm (`known::alarms`: the Hardware Monitor); a program crashed so often that it is not started again | red: always, once in 10 minutes for each program; giving up: no window in sight |
| Crashes and restarts, per program | it crashed, it was started again | no window in sight |

They are the plain ones of the tray icon (`NIF_INFO`): nothing in the registry, a click opens the program's page or the Overview, and what
comes at the same time is one notification. While a game fills the screen Windows shows none (`SHQueryUserNotificationState`). A
hardware alarm then comes as a message box above the game that does not take the keyboard (`notify::insist`, user's decision
2026-12-22); nothing else ever does. Whatever the switches say, all of it is in the log and under Recently. The watch for red is one thread for 5 s
when red begins, no timer.
That a pump stands still the Hardware Monitor says in its status, as red, so it comes the same way.

The status line and the entries behind `▸` come from the program; Open/Restart/Stop/Play the Toolbox adds itself.
The same status lines are the icon's tooltip, so hovering shows the temperatures without a click.

**The temperatures.** The Hardware Monitor's two icons *are* its display: numbers you read without touching
the mouse. Under a single Toolbox icon they are one hover or one click away instead. For that reason a program can
also declare **live displays** – a short text, a colour and optionally a coloured stripe under it, e.g. `52` in
green over a blue stripe (CPU) – shown as small icons of their own. A left click on one sends `show` – the
program's own window, or its page (2026-11-24: a temperature that opens the Toolbox is what nobody wants) – unless
the display names an action for its click (`click`, 2026-12-20): Multiclaude switches to the next account. One switch
on the Hardware Monitor page, "Temperatures in the taskbar", turns them on. Default: **off** (opt-in, section 2).

**A program's icons** – rule in `kit::app`, the same with and without a Toolbox: while its workers run, the program
shows icons of its own. **The program decides which**: its live displays (uids 2–4; the n-th entry of `live` is
always the same uid) – the Hardware Monitor its two numbers and nothing else; only a program that names none gets
its own symbol (uid 1), so that it stays reachable (user's decision 2026-11-27). Each icon has the status line as
tooltip and the same menu: its menu entries, then **Settings** (its page in the running Toolbox – if none runs, the page
opens in a window of the program's own, 4.4, and no Toolbox is started for it, user's decision 2026-12-11; only a
program without that window starts the Toolbox from where it lay at its last `hello`, 15.1), **Start with Windows** (background programs; a check mark when on – the same entry the switch on its page
writes, and the same rule: off only removes this copy's), **Check for updates** (programs with a repository,
section 9) and **Quit**. What a menu entry answers – in the Toolbox a toast – comes as a message box. Windows lists
the icons under the program's own name in its taskbar settings.

**Whether icons show at all** is the user's (2026-12-23), one switch for each, all **on** by default – they are how one reaches a
program that has no window:

| Where | What |
|---|---|
| the frame of every kit program's page, "Icon in the taskbar" | all of this program's icons, its live displays too. The kit does it and keeps it in the program's `settings.json` (`_tray_icon`); the program never hears of it (`kit.icon.on` / `kit.icon.off`, 15.1) |
| the page of the Hardware Monitor, "Which" | both numbers, only the CPU's or only the GPU's. The one that is left out has an empty text, so the other keeps its uid and its place |
| the settings of the Toolbox | the Toolbox's own icon (`Settings::tray_icon`). For a notification it is there for 20 s, because Windows takes none without an icon (`Agent::lend_icon`) |

Without an icon a program is reached through the Toolbox or by a double-click on its exe (a first start by hand then calls `Program::show`
too, or nothing would be seen of it), the Toolbox by a double-click on `Toolbox.exe`.
There is no common list of all icons: like Start with Windows, the switch belongs to the program and works without a Toolbox.

**The order of live displays** is the user's: they drag the icons where they like, and Windows keeps each one's
place. The program follows: whenever it updates its icons, the kit reads where they stand (`Shell_NotifyIconGetRect`
– one call per icon, no polling of its own; Windows tells nobody about a drag) and, if the left-to-right order
changed, calls `Program::arranged`, which may keep it in the settings. The Hardware Monitor orders its status line
by it; its former setting "Icon order" is gone (2026-12-09). Icons in the overflow, or standing on the same place,
say nothing – the last order stays. Icons of other programs in between do not matter: only which one stands
further left counts.

No polling between program and Toolbox: the agent connects to every running program when it starts, a program
connects to the agent when it starts, and a closed pipe tells either side that the other one is gone.

**Windows 11 hides new tray icons** in the overflow (`^`) until the user drags them out or switches them on under
Settings → Personalisation → Taskbar → Other system tray icons. That goes for the Toolbox icon and for every live
display. Two consequences:

- The steps are described where they are needed: on the Toolbox's settings page and right next to the switch
  "Temperatures in the taskbar", with a button that opens that Windows settings page.
- Windows remembers the choice per icon, under `HKCU\Control Panel\NotifyIconSettings`, keyed by **exe path +
  icon uid**. Each icon therefore gets a fixed uid that never changes: 1 = the Toolbox's or a program's symbol,
  2, 3, … = live displays (no GUIDs – Windows ties a GUID to one exe path and refuses it after a move). M0 measured:
  - **Update** (exe renamed aside, a different build at the same path): same entry, the choice is kept.
  - **Moved folder**: a new entry, the choice is lost. The Toolbox's settings page and the live-display switch say
    so ("after moving the folder, switch the icons on again").

Cost while idle: a running program pushes `tray` only when its line changes (the Hardware Monitor at its icon
rate, Discord Plus a few times a day); the agent wakes for that message and sleeps again.

---

## 7. Look and feel

egui through **eframe** (the standard way to run egui as a normal Windows program; Last Bastion's editor uses egui
through macroquad instead, which redraws every frame – right for a game, wrong for a tool).

- **Reactive drawing**: egui only redraws on input or when asked (`request_repaint_after`). A page with live values
  asks for a redraw at its refresh rate while visible; everything else draws nothing while idle.
- **Renderer**: `glow` (OpenGL), decided after M0 (release build, same window):

  | | glow | wgpu |
  |---|---|---|
  | Toolbox.exe | 7.6 MB | 12.9 MB |
  | window drawn, from process start | 230–380 ms | 770–875 ms |
  | private memory of the open window | 70–125 MB | ~395 MB |

  On a PC where OpenGL is missing or too old (virtual machine without graphics driver, very old driver), creating
  the window fails. The kit catches that and shows a plain Windows message box saying what is missing ("this PC
  has no usable OpenGL – install the graphics driver"), and writes it to `log.txt`. No wgpu fallback.
- **eframe features**: `default-features = false`, then `glow`, `default_fonts`, `system_fonts`, `clipboard`,
  `links`, `accesskit`.
- **One compact look** (2026-12-22): `kit::ui::theme(ctx, theme, zoom)`, applied by every window of ours. Until then only
  the Hardware Monitor's window was compact, and the others had the bigger sizes and egui's own colours of the editor's
  `style()`.
  - **Sizes**: text 11 / 13 / 13 / 17 / 12 (small / body / button / heading / monospace), 8×4 between two things, 8×3
    inside a button, corners of 5. `theme_with(…, Density::Normal)` still gives the former 12 / 15 / 15 / 19 / 14 to a
    window that asks for them; none of ours does.
  - **Colours**: one palette per theme in `kit\src\ui\theme.rs`, the only place that holds their values (besides
    the grounds of the letter tiles in `icons.rs`). Code takes a
    colour by what it says – `accent` (headings, links), `good`, `warn`, `bad`, `muted` (what explains rather than
    states) – or by the ground it is: `card_fill`, `side_fill`, `chosen_fill`, `notice_bad_fill` … egui's own widgets
    get the same palette through the style.
  - **Contrast**: every text colour has at least 4.5:1 on every ground, grey text too; a switch and the focus frame have
    at least 3:1. A test computes all pairs in both themes (section 13). One exception: the track of a switch that is on
    has 2.9:1 on a dark card – its white knob carries it. Text is therefore never dimmed further.
  - **Text fields** have a thin edge on a light page, at least 3:1: their white ground is hardly another one than the
    page's, and on a white card an empty field could not be seen at all. In the dark their ground shows them.
  - The colours of the **live displays** in the taskbar (`kit::tray::health_color`) are others, made for that ground.
- **Light, dark, like Windows** and the zoom are settings of the Toolbox; programs receive them in `hello` (4.3) and use
  them for their own windows. New installations follow Windows (4.3).
- **Font**: Segoe UI, then Segoe UI Symbol, then egui's own fonts (fixed-width text keeps egui's font in front). The two
  files are read from the fonts folder Windows reports, once per process, and only by a process with a window. egui
  panics on a font it cannot read, and a panic ends the process, so each file is checked before: without a usable
  `segoeui.ttf` it is egui's fonts alone, and a line in `log.txt`. Characters none of them has come from Windows' other
  fonts (eframe's `system_fonts`). Nothing is shipped.
- **Widgets**, for the Toolbox and for every program's own window. Each tells a screen reader its name, what it is and
  whether it is on:

  | `kit::ui::…` | What |
  |---|---|
  | `toggle` | a switch with its label; a click on the label counts too |
  | `button` with a `Rank` | `Plain` grey, `Primary` blue (the main thing to do here, at most one per tab), `Danger` red (takes something away), `Link` text only |
  | `status_line` with a `Shape` and a `Tone` | a status: a shape and the words for it, which can be marked and copied |
  | `notice` | a coloured box – red, yellow, blue – with a text and what can be done about it |
  | `more_menu` | the ⋯ button for what is needed less often |
  | `ask` with a `Question` | a question over the window. Its button names what it does ("Delete", not "Yes"). Cancel has the focus, Esc and a click outside mean no; nothing behind it can be clicked or reached with Tab. Afterwards the focus is back on the button that asked. In a window too narrow for both buttons they stand one below the other |
  | `tab_bar` | tabs as text, the chosen one underlined in the accent |
  | `segmented` | choices in one frame, the chosen one filled; an optional small number after each |
  | `program_icon_tile` | the icon in a program's exe, else a tile with the first letter of its name in a colour that belongs to its id |
  | `heading`, `hint`, `caption` | a page's title; the small line that explains; a column heading in small spaced capitals |
  | `section` | from the editor: a blue heading that folds shut with a click |
  | `bar_button` | **not for anything new**: the buttons of the bar at the top the window had until 2026-12-22. Nothing uses it any more; it stays because names under `kit::ui` do |

  The side bar, the cards and the list of "Get programs" are the Toolbox's own (`toolbox\src\window\`), made of these.
  The side bar brings the chosen program into sight when it was chosen elsewhere and when the size changes.
- **A status is a shape and a word**, never a colour alone. The shapes are painted, not letters: a screen reader reads
  the word only. The frame, the side bar, the Overview, a page's `status` lines and a list's entries use them.

  | Shape | A program | On a page |
  |---|---|---|
  | ● `Dot` | runs and is well: green; grey if it says nothing about that | `ok`: green; grey if nothing is known |
  | ○ `Ring` | does not run | an entry of a list with groups that the program calls `unknown`: not active |
  | ◆ `Diamond` | runs and warns | `warn` |
  | ▲ `Triangle` | is not well, has crashed, or its start file is missing while it does not run | `bad` |
  | ■ `Square` | an update; not drawn anywhere yet | – |

- **Use by keyboard**: `focus_frame` draws a frame in the accent, 2 points thick and 2 outside the widget, around whatever
  Tab or an arrow key has reached; it goes with the next click. `page_scroll`, the scroll area around a page, scrolls to
  a widget reached that way. Both windows use both, and a list's rows and picture options answer to Enter and Space.
  Everything that can be clicked has a name for a screen reader, and a button that stands on a page more than once is told
  with what it belongs to ("Cube Game: Get"). What can move while the focus is on it – a row of the side bar, a card, a line that
  needs attention – has an id of its own (`UiBuilder::scope_id`), else the focus is lost when something comes above it.
- **Drawing a page** (4.4, 15.2). A text right after a switch, a slider, a choice or a text field stands small and close
  under it. In a list's row the tags, the button and the note go under the title when they would leave it less than 160
  points. Typed text is never lost: a field sends its `set` when it is left, also straight into another field, and when
  it disappears – another tab, a folded section, another program, the window closes (`PageView::leave`).
- **Toasts** disappear by themselves: after 4 seconds, up to 12 for a long text, an error after 8 at the earliest. Only an
  error is red.
- **A window remembers its place** (2026-12-22): the Toolbox's and a program's own settings window (the Hardware Monitor's
  detail window keeps its own code). When it closes, the window's process writes size, position and "maximised" in
  pixels to `data\window.json` – never to `settings.json`, which belongs to the background process. Closed while
  minimised, it leaves the file as it is. The place counts if its middle is still on a screen and the size fits there,
  else the window opens at the bottom right of the screen the mouse is on, over the tray. Sizes and places use the scale
  of the screen the window stands on; on a screen with another scale than the main one eframe cannot be told every
  place, so the window is moved there before it is shown (`viewport_remembered`, `WindowPlace::settle`).
- **Layout** of the Toolbox window (2026-12-22): a bar at the left with every place to go, the chosen place beside it, one line
  at the bottom. It opens with 1000×660 points and can be made as small as 640×400.
  - **The side bar** is 228 points wide; in a window narrower than 640 points – with the text enlarged – it shrinks along, down
    to 96. From the top: Overview; the programs in their groups, which scroll; at the bottom, always in sight, "Get
    programs" and "Settings". A program's row has its icon, its name and its status; what does not fit is cut with … and shown
    in full on hover.
  - **The line at the bottom** says what the button under the mouse opens, else the last message.
  - **The Overview** has cards in one to three columns, none narrower than 240 points if there is more than one, all of the
    same height, so that no card jumps while a program tells its temperatures.
  - Every place keeps its own scroll position.
- Built in: scrolling by redrawing (nothing to smear), zoom (`Ctrl` + wheel), DPI scaling, tooltips.
- **Symbols** written as letters: egui 0.37's own fonts lack `●`, `✓` and `▸`; Segoe UI Symbol has all that are used, and
  without it eframe's `system_fonts` finds them in Windows. Two kit tests check the list (section 13).

---

## 8. The Toolbox itself

`Toolbox.exe`, two roles as in section 5.

**Agent (background)** – started by the first double-click, or with Windows if that is switched on (Run key):
the Toolbox's tray icon with every program's menu and status (section 6), pipe `windows-toolbox.toolbox`
(`show [id]`, `quit`, 15.1). It sleeps until a click or a message from a program
arrives. Kit programs push their status. A plain exe cannot report by itself; its process is looked at when it is needed:
when the tray menu opens, and once a second while a window is open. With the window closed there is no timer at all.

**A start is followed to its end** (2026-12-22). A program announces itself to the Toolbox in daily use only (`started`, 15.1), so
a preview (section 13) would go on calling it stopped. After Start the agent therefore holds the process and waits for its pipe itself,
on a thread of its own: at most 20 s for the pipe, then up to 10 s until its status says that it runs. If it ends before that – also
one whose pipe was there already – or no pipe comes, the message says why: "X could not be started: it ended
again at once (code 0xC0000005)" or "it does not answer". A second click on Start meanwhile does nothing. A program that opens its
pipe and then says nothing is not reported: it is connected and stays "not running". If its process was there before the click, only
serving its page, it gets `start` and 10 s to say that it runs; if it does not, "it does not answer" is said. Of a plain exe only the
error Windows itself reports is known.

**Whose process is it?** A pipe belongs to an id, not to a folder, so what answers need not be the program on the list. The
agent compares the file it runs from with the listed one:

| It runs from | Then |
|---|---|
| the listed exe | an ordinary program |
| an exe a build or an update put aside (`<name>.<time>.old.exe` in the same folder) | started again from the new one, "new version loaded" (section 5) |
| another folder: a second copy | it is followed like the listed one and left alone, with a line in the log. "Start" ends it only if it merely serves its page; "Restart" changes to the listed copy |

**A stop is followed as well.** Stop and Restart wait 10 s, and so does a Start that first has to end an older build or another copy. Then
"X could not be stopped." is said and the program counts as **stuck** (`Library::stuck`) until its connection ends or it leaves the
list – after a failed Stop also until it says that its workers are off: it was only late. A program that hangs only while serving its
page is stuck too, although it is shown as not running. The Overview names it under "Needs attention", and its page has the red button **End
by force**. That ends the process itself, and what the program has not saved is lost. It is only done to a process that is certain: the one the agent
holds, the one at the other end of the pipe and the one named in its `hello` must be the same, and it must run
from the listed exe or from one put aside. A process is never looked up by the name of its exe. If that is not certain, Windows refuses or
it is still there after 5 s, a message names Task Manager; it is kept under Recently.

Of Stop and Restart the last click counts: Restart while a Stop is being waited for ends the program and starts it again, Stop during a
Restart leaves it off. Two ends are not followed like this: "Toolbox and all programs" asks every program to quit and ends without
waiting for them, and an update waits 10 s but goes on without a message (only the log has it) – the files of a program that still
runs are put aside.

**The files** of the programs – is the start file there, a log, a settings file, a README, which exe, is it built here, does
Windows start another copy – are looked at in the same rhythm, once a second and only while a window is open. A drive that is
asleep makes one wait for seconds, so nobody waits for it: not under the agent's lock, each drive on a thread of its own that
ends with the look, and not asked again before it has answered. The window asks no disk about a program, it believes what the
agent has seen (`library::Files`). The start file counts as missing only if its folder can be reached.

**Crashes.** The agent is connected to every running kit program anyway. If such a pipe closes without a `bye`
(4.3), the program did not end on purpose, and its entry shows "crashed" at once, in the menu and on its page, with a link to its
`log.txt` (the kit writes a panic there, section 5). What follows is decided 2 s later (2026-12-22), when the exit code is known:

- Windows is ending the session, or the end was asked for (Stop, Quit, End by force): no crash. That also counts if the Stop or the
  End by force failed and the program ends later, by itself or in Task Manager – until it is started again.
- Else a line in the Toolbox's log, `<id> ended without saying bye (panic)` – or `(crash 0xC0000005)`, `(exit code 1)`,
  `(exit code not known)`. If the workers ran, the time is kept for "Last crash" and the crash stands under Recently. A process that only served its
  page has nothing to restart and is not counted.

"Restart after a crash" is a switch per background program, off by
default; switched on, the agent starts the program again – at most three times in ten minutes, then it gives up
and says so (a message, the log, and "gave up" on its page until the program runs again). It does not start one that is back
already or is just being updated. The switch is stored in
the Toolbox's settings (`restart_after_crash`, a list of ids), next to "Start with Windows" on the program's page.

**Messages are not lost** (2026-12-22). The line at the bottom shows a message for seconds and only while the window is open. So
the agent keeps what somebody may have missed in `data\recent.json`, and the Overview shows it as **Recently**: the answer to a
click when no window was in sight to take it, and always what happened by itself – a crash, a restart after one, giving up, a start or stop
that failed, End by force, an update of the Toolbox. At most 10, each for 14 days and cut at 300 characters, the newest first; the same
text again moves up instead of standing there twice. Old ones go when the agent starts and when one is added, never by a timer.
"Clear" empties the list. The last crash of each program lies in the same file and stays until its 14 days are over or the program leaves the list. The
file is no setting: it is not exported.

**A second copy of the Toolbox** (2026-12-22). Only one Toolbox can run. A double-click on `Toolbox.exe` in another folder than
the running one's used to open the running one's window without a word. Now a message box says first which folder and version runs
and which was clicked, and how to change over. A second start from the same folder, the start with
Windows and the preview (section 13) say nothing.

**Window** – opened by icon click, double-click on `Toolbox.exe`, or `show`. It has four kinds of places (rebuilt 2026-12-22, variant
A of the drafts), reached through the side bar (section 7). It opens on the Overview, or on the program `show` names; an id
that is not on the list leads to the Overview with a message. `show` without an id only brings it to the front.

- **Overview**: how many programs run, then **Needs attention** – only if something does, in this order: a second copy of a
  listed program was added (keep or replace), a folder on the list that shows no program (or holds a script, 4.2), could not
  be stopped, crashed, crashed too often, the
  start file is missing, not well, a warning that has lasted 5 s without a break (a short peak of the temperature would
  make the page jump). A program is there once, with the most urgent. That Windows does not start it is no reason. Then a card
  per program: icon, name, status, the main button of its page (4.4), "Page ›". Below them **Recently** with "Clear", if there is
  anything; a message that stands under "Needs attention" word for word is not repeated. With no program on the list a
  text on how to get one stands there instead of the cards.
- **The welcome** (2026-12-22) is part of the Overview when the Toolbox runs for the first time – when it had no settings file (key
  `_welcome` in it). It says what the Toolbox is, with "Get programs …" as the main button, and has small cards: *The icon in the
  taskbar at the bottom* (with the button for the Windows settings), *You can simply close this window*, and only where it
  applies *Give the Toolbox a folder of its own*, with the steps to move: the Toolbox lies in Downloads, in Documents, on
  the desktop or in a OneDrive folder (section 9). It stays, also below the cards of the first programs, until **Got it**
  is clicked, and never comes back. Whoever has settings already never sees it.
- **A program**: its page inside the frame (4.4). Only the visible page is connected to its program, and only while the window
  is open.
- **Get programs** (section 9): the signed list, loaded when the page is opened by a click and never by itself, in the same
  groups as the side bar; under its description what a program needs, before it is got ("needs Steam", "asks once for admin rights …", 15.5);
  "Get", the step under way, or "on the list". One at a time: while something is got or updated the other
  buttons are grey and say why. **Update all** stands on top if something can be updated.
- **Settings**, in sections: look and language (sent to every running kit program with `hello`) · start and updates (start
  with Windows, Start menu, **Look for updates** and "Check now" (section 9), the Toolbox's own update, making the tray icon visible,
  section 6) · notifications (section 6) · back up (**export / import all
  settings**, 15.8) · Toolbox (folder, restart, quit, quit all) · help and privacy (below) · clean up and uninstall (section 9) · for developers,
  folded at every start of the window (**Add program…**, the folders on the list, which copies are built here). What an import, a
  clean-up or an uninstall will do is listed first, and the button below the list confirms it; there is no dialog on top.

**Help and privacy** (2026-12-23). A paragraph says what goes online: nothing about the user and no crash reports, only the list of
programs and updates. **Copy diagnosis…** (`toolbox\src\diagnosis.rs`) collects versions, states and the last 25 lines of each log, always in
English; it is shown first and copied by a button of its own. User name, PC name, IP, MAC and mail addresses, long keys and what
follows a word like "token" are replaced before (`Redact`; rather too much than too little). What a program says in its status goes in
only when it warns. **Report a problem** opens GitHub's form for a new issue in the browser with the versions filled in; the user sends it there.

**Groups.** Tools, Games, Extras, then any other category under its own name, in the order of the list. General, Tools and no
category are Tools. The English text of a category decides, so the grouping is the same in every language.

**What the Toolbox knows by itself** (`toolbox\src\known.rs`): where a program keeps logins (15.8), whose red is an alarm, and which
entry of a tray menu stands in the Toolbox's own (section 6). And, for an offer of "Get programs", which has no manifest, its
group and what it needs – as long as the signed list does not say so itself (`needs`, 15.5). What a manifest or the list says comes first.
Until 2026-12-23 the table also said which programs have a window and belong to Extras; their manifests say it now.

**An older agent.** `build.ps1` and an update put the running exe aside: the old agent runs on, and the next window it opens
is of the new build. The window sees that with the first library (`Library::pid`: 0 or missing = from before this field,
else `process::runs_from` with its own exe – a version would not tell, a rebuilt copy has the same one). Then a notice with
"Restart the Toolbox" stands above every page, and the main button stays Stop instead of Open, which that agent does not know.
How the two talk is private to this exe (`talk.rs`): a new field needs `serde(default)`, a new message must be one the other
side can do without.

A minimised window is not drawn by egui, so what must not wait – the agent has ended, or it asks the window to come back –
is heard in `App::logic`. Closing the window ends nothing.

### What Windows shows

- **Task Manager, processes**: every exe carries its name, icon and description as a compiled-in resource
  (section 9), so the list reads "Hardware Monitor", not "pythonw.exe".
- **Task Manager, Startup tab**: an autostart entry appears there under the same name – and can be disabled
  there, which leaves the Run key in place. The kit reads that state too. "Start with Windows" then shows
  "switched off by Windows" with a button that switches it back on, instead of claiming "on".
- **Taskbar**: agent and window are two processes of one exe. A fixed application id (AppUserModelID,
  `WindowsToolbox.<id>`, set first thing in `main`) makes Windows treat them as one program, so pinning the window
  to the taskbar and clicking the pin work as expected. The pin shows the name and icon compiled into the exe
  ("Windows Toolbox").
- **Start menu**: a switch "Show in the Start menu" in the settings (off by default) creates one shortcut to
  `Toolbox.exe`; it is repaired after a move like every other path (section 2).
- **Settings → Installed apps**: deliberately no entry. The Toolbox is portable; it is removed by Settings →
  Uninstall all and deleting the folder (section 9).

### Start-up cost

One native exe that reads a handful of small JSON files. Measured in M0, from process start to the drawn
window: 230–380 ms – including starting the program behind the shown page and receiving its page (the Python
Toolbox before it needed ~1080 ms). The agent is ready ~40–50 ms after its start.

---

## 9. Install, update, uninstall

### Install

**Download the release zip, unpack, double-click `Toolbox.exe`.** There is no setup program. Nothing to copy,
nothing to compile, no Python, no Rust – Rust is only needed by someone who builds. Nothing else has to be on
the PC either: the Visual C++ runtime is linked into every exe (see "Building"), and the C# bridge uses the .NET
Framework that is part of Windows.

**Programs come with one click: "Get programs".** The Toolbox window has a list of the known programs (a small
signed file, `programs.json`, in this repo; loaded from GitHub when the list is opened – never on its own). A
click on one downloads its release zip, checks it, unpacks it into `programs\<id>\` next to `Toolbox.exe` and
puts it on the list – the same code as an update. So a new PC needs one download by hand, the Toolbox; everything
else happens inside it. Unpacking a zip yourself and **Add program…** stay possible for programs that are not on
that list.

**The two classic mistakes are caught.** If `Toolbox.exe` (or any kit program) is started from inside the zip
preview – Windows then runs it from a temporary folder – or from a folder it cannot write to, it would lose its
settings. The kit notices both at start and says what to do ("unpack the zip first", "move the folder out of
Program Files", for example to `C:\Tools`) instead of running half-working. A third place works but is a bad one:
Downloads, Documents, the desktop, a OneDrive folder – they get cleaned up or copied to the cloud. The welcome says so once
(section 8), with the way out: quit the Toolbox and all programs (those from "Get programs" lie in the same folder), move the whole
folder, start again.

**A hint where the download is.** The `.exe` files are not signed (signing costs money). Windows SmartScreen can
therefore warn once at the first start of a downloaded program ("Windows protected your PC" → *More info → Run
anyway*), and a virus scanner may look twice at an unsigned program that downloads updates. The release page of
every repo and the top of its README say so in two lines, so the warning is expected instead of alarming. Programs
the Toolbox downloads itself (updates) and programs you build yourself are not affected.

What remains are the things a *program* needs from Windows, and they belong to that program:

```rust
// hardware-monitor (src/bridge.rs) – the steps of "Set up" on its page, in this order
vec![
    Step::Winget   { id: "namazso.PawnIO", name: "PawnIO", version, service: "PawnIO" },  // done: the service exists
    Step::Download { name: "LibreHardwareMonitor", version, url, sha256, into: "lhm" },  // from lhm.json
    Step::Copy     { file: "LhmBridge.exe", into: "", sha256 },  // from next to the exe; done: same bytes
    Step::Task     { run: "LhmBridge.exe" },                     // \WindowsToolbox\hardware_monitor, no trigger
]
```

`into` and `run` are places in the **protected folder** `C:\Program Files\WindowsToolbox\<id>\`, which only admins can
write to. Everything that later runs with admin rights without a prompt lies there and nowhere else (section 10
says why).

Each step checks first whether it is already done – without admin rights: the service through the service manager,
a download by the checksum stamp `.sha256` the helper leaves in its folder, a copy by its bytes, the task by
`schtasks /query /xml` (its command and `HighestAvailable`). A step can also be *outdated* (another LHM version,
a newer bridge): "Set up" replaces it. What is pending runs in two parts:

- **Without admin rights**, in the program: the downloads, into a temporary folder, each checked by its SHA-256.
- **With admin rights, one prompt**: the program starts its own exe again (`ShellExecuteEx` with `runas`) with
  the internal argument `--kit-setup`, which `app::init` takes before anything else. That short-lived helper does what is compiled
  into the exe and ends: winget in the version the step names, unpacking, copying, registering the task from an XML
  (`schtasks /create /xml`, as the user whose SID the program passed, `HighestAvailable`, no trigger, no time limit, never twice).
  Before it replaces or removes something in the protected folder it ends every process that runs from there (a running bridge locks its
  files). It writes only below `C:\Program Files\WindowsToolbox\` and registers or removes only tasks below `\WindowsToolbox\`.

**The helper believes nobody** (2026-12-23). Until then a job file in the temporary folder told it what to do – and every program of the
user could have changed that file between the click and the "Yes". Now:

- `setup::plan(Plan { id, steps, description })` at the start of `main` compiles the steps in; the helper hears only `install` or
  `remove <ids>`, whose task it is to be, the language, and where the downloads lie.
- It checks the SHA-256 of every download and of every file it copies on the very bytes it writes. The checksum of a file of our own (the
  bridge) comes from the build (`Step::Copy.sha256`); without one a release build refuses.
- It starts Windows' own programs by their full path, and winget only from below `Program Files\WindowsApps`. The task's XML
  is written in the protected folder.
- It answers over a pipe that admits the user and administrators, and with exit code 40, "I have answered". In a sandbox it refuses.

"Set up" in the Toolbox just asks the program to do this and shows the result on its page; a program started alone
with missing requirements shows the same button itself – for now as an entry of its tray menu (the Hardware
Monitor: "Set up …" while it is not set up, 2026-11-27); the result comes as a message box when no page is open. Programs that need nothing (Cube Game, Discord Plus)
have no such button. Built in M4, step 1 (2026-11-24), and tested by hand: one prompt, every step green
afterwards, the bridge started by the task with admin rights, Uninstall with one prompt.

### Building (developer PC)

Each repo has the same small `build.ps1`: `cargo build --release` → copies the exe and the generated
`program.json` into its `dist\` (the running-exe rename trick from Last Bastion's `build.ps1`; it never deletes
`dist\`, section 3). Requirement: Rust, already installed.

Two settings are the same in every repo and come with `template\`:

- **The Visual C++ runtime is linked in** (`crt-static`, in the repo's own `.cargo\config.toml`; four programs lacked the file
  until 2026-12-23, and `release.ps1` now stops if an exe needs the runtime). Otherwise an
  exe needs `VCRUNTIME140.dll`, which a fresh Windows may not have – and then it does not start at all. M0 checked
  the import tables: with it, the exes import only Windows' own DLLs.

  ```toml
  [target.x86_64-pc-windows-msvc]
  rustflags = ["-C", "target-feature=+crt-static"]
  ```
- **A release profile** in `Cargo.toml`: `lto = true`, `strip = true`, `codegen-units = 1`. Result in M0: the
  Toolbox with egui 7.6 MB, a program without window (background role only) ~0.6 MB.

**No user name in the exe** (2026-12-22). Rust writes the
paths of the sources into an exe, and those of the crates lie below `C:\Users\<name>`. The build passes
`--remap-path-prefix`, which turns that into `~` – through `--config`, because the variable `RUSTFLAGS` would switch off
`crt-static`. Afterwards it searches the exe for the user folder. A hit is a warning; for a release (`build.ps1 -ForRelease`, which `release.ps1`
uses) it is the end, before anything is installed, packed or signed. One thing the remap does not reach: the kit compiles in where
`dist\` lies. **So a release is made from a clone outside the user folder.** If the path of the user folder holds a `'`, there is no remap, and the build
says so.

**A release** is made by the second file, `release.ps1`. It only calls `sign\release.ps1` in this repo, where the rules stand once for all
programs (2026-12-23): both repos clean and at `origin/main`, the kit in `program.json` the one of this repo; `build.ps1 -Into … -ForRelease`
into a folder of its own; README, `Liesmich.txt`, LICENSE and the licences of all libraries (`sign notices`) into it; pack, **sign**, publish as GitHub release
`v<version>` of exactly that commit, with `RELEASE.md` and the version's section of `CHANGELOG.md` as text. It refuses a version that was already
released. `-Check` rehearses it with a key made for this one time and uploads nothing.
Name, icon and description in Task Manager come from a resource compiled into each exe by a build script.

### Update

A user PC has no source, so:

- **User PC**: on a click on "Check for updates" (automatic checking is a switch, off by default) the kit asks
  GitHub for the latest release of *that* repo (the manifest names it:
  `"repository": "Windows-Toolbox/Hardware-Monitor"`), downloads the zip, checks its signature, swaps the files (a running
  exe is renamed aside, `data\` is never touched), restarts what was running.
- **Developer PC** (the program sits in a `dist\` below a git repo): the update button is replaced by the hint
  "run `build.ps1`".

An update is the same for every kind of program – load the zip, replace everything except `data\`, start again –
so it is **one function, `kit::update`, for both kinds** and for the Toolbox itself: an external
`.exe` only needs `repository` and `update_key` in its manifest. The Toolbox calls it for the programs on its list ("Update" on a
program's page, "Update all" under "Get programs"); a kit program calls the same function itself when it runs without
a Toolbox (**Check for updates** in its own tray menu, 2026-11-27, and in the ⋯ menu of its own window, 2026-12-22: it asks before installing, then starts the new
exe with `--after <pid>` – the new one waits until the old one has ended and given up the pipe – and ends; a
developer copy is told to run `build.ps1`). Every program is updated on its own, each with its own version.

**Look for updates** (2026-12-23, `toolbox\src\agent\check.rs`) is a switch, off by default. With it the agent asks GitHub for the latest
version of every program that can be updated and of the Toolbox: when it starts, when its window is opened or comes back
from the taskbar, and when the last look is a day old – never twice within 15 minutes, and later again after an error. A thread that sleeps does it; there is
none while the switch is off. **It only shows**: a blue dot at the program, on the Overview and on the tray icon, and what is new. It loads and
installs nothing before a click. "Check now" does the same once, without the switch. What is known lies in `data\updates.json`.

**What is new** comes from the text of the GitHub release (`update::notes`: the part under the heading with the version, as plain
text). It stands on the page beside "Update", in the question of a program that updates itself, and once after the update as "New in
version …" until "Got it".

**Download again** (2026-12-22) is for a program whose exe is gone, most likely because a virus scanner took it. The button stands
beside "… is missing" on its page (4.4). It is the same way as an update, with the same check of the signature, only that the version already
installed is allowed (`update::reinstall`); an older one is refused. `data\` stays as it is. Not for the Toolbox itself, and only
for a program whose manifest names a repository and a key.

If an update brings a new bridge or a new LibreHardwareMonitor version, the copy in the protected folder is older
than the one the program expects: its page shows "Set up" again, and that asks for admin rights once.

**Updates are signed.** A checksum lying in the same release as the zip would only catch a broken download:
whoever can replace the zip can replace the checksum. So `release.ps1` signs the zip with a private key
(Ed25519) that lies on the developer PC outside every repo, and the public key stands in the program's manifest
(`update_key`; kit programs get it from the kit). An update is installed only if its signature fits the key of
the version **already installed** – a taken-over GitHub account alone cannot push an update. `programs.json` is
signed the same way and carries each program's key, so the first install from "Get programs" is checked too.
The price: the private key has to be kept safe and backed up. If it is lost, the next version has to be
downloaded by hand once. The checksum of LibreHardwareMonitor is pinned in the program's code and needs none of
this.

### Uninstall

Per program: **Uninstall** on its page – the program undoes its own steps (task, protected folder, autostart);
then its folder can be deleted. Settings → Uninstall all does that for all programs and removes the Toolbox's Run key and
shortcuts. PawnIO stays installed (`winget uninstall namazso.PawnIO`).

**Clean up.** With a portable program the natural way to get rid of it is to delete its folder – which leaves a
task, a Run key or a protected folder behind. Because every such name starts with `WindowsToolbox`, the Toolbox
can find them: Settings → Clean up lists the entries whose program no longer exists and removes them after a click
(one admin prompt if a task or a protected folder is among them). Nothing is removed without being listed first.
Before it looks, what names an exe that is gone but belongs to a program on the list (a moved folder) is pointed at
the new place – a moved program is not "left over".

Built in M6 (2026-11-22) for the Run entries `WindowsToolbox.<id>` and the Start menu shortcut; tasks and
protected folders joined in M4 (2026-11-24): `kit::setup::installed()` lists the ids that have a task below
`\WindowsToolbox\` or a folder in `C:\Program Files\WindowsToolbox\`, and one whose id is not on the list is left
over. All of them are removed together, through the same helper as Uninstall – one prompt for all. The Python
monitor's task is called `HardwareMonitor` (without the prefix) and is not found; it leaves with the Python
monitor.

**Uninstall all**, built the same way: the settings list every trace (all `WindowsToolbox.<id>` entries, the Start
menu shortcut, every program's task and protected folder) and say that Windows asks once for the ones set up with
admin rights and that a driver such as PawnIO stays; "Uninstall and quit" removes them, ends every program and the
Toolbox, then a message box lists the folders that can now simply be deleted
(the Toolbox's and every program's outside it) and the Toolbox's folder opens. Deleting them is left to the user –
a folder may be a developer's git clone, and an exe cannot delete the folder it runs from. A per-program
**Uninstall** comes from `kit::setup::remove` (M4): task and protected folder; a winget package only if the program
asks for it (other programs may use the same driver).

---

## 10. The programs

| Program | Kind | State |
|---|---|---|
| **Discord Plus** | kit program, background | done (Rust) |
| **Screen Zones** | kit program, background | done |
| **Steam Shortcuts** | kit program, background | done |
| **Multiclaude** | kit program, background: start scripts `claude`/`claude1`/`claude2` in front of the PATH, a file says which account `claude` starts | done |
| **Cube Game** | kit program without background role: Play runs the game on the worker's thread until the window closes (`Runtime::stop`) | done (Rust; own Win32 windows + tiny-skia, not macroquad – the window *is* the arena) |
| **Last Bastion** | external exe | done – its `program.json` lies in its repo |
| **Hardware Monitor** | kit program, background; its detail window is the same exe in a second role | done (Rust; the bridge `LhmBridge.exe` in C#) – see below and section 11 |

Each program's README holds its details and its checklist (section 14).

### Hardware Monitor – the one hard question

**LibreHardwareMonitor stays exactly what it is**: the developers' unmodified `LibreHardwareMonitorLib.dll`,
downloaded in a pinned version with checksum, and updated by changing version + URL + SHA-256 in one place.
PawnIO likewise. Only our own code (~240 KB of Python around it) is rewritten.

The question was only how Rust *calls* a .NET library – the Python monitor used pythonnet:

| | How | For | Against |
|---|---|---|---|
| **A. Bridge process** (chosen) | a tiny C# program `LhmBridge.exe` (one file, ~150 lines) loads the DLL and passes values on as JSON lines over a pipe: `open`, `read`, `set_fan` | LHM untouched and isolated; a new LHM version needs no change on our side as long as its sensor names stay | the one piece of own code that is not Rust; one more process with the .NET runtime in memory (as pythonnet does in the Python monitor); needs a C# build – the `csc.exe` shipped with Windows (`Framework64\v4.0.30319`, C# 5) is enough (M0: 7 KB exe against LHM 0.9.6, no extra config file) |
| B. Host .NET inside the Rust process | load the .NET runtime through its hosting API and call LHM from Rust | 100 % Rust, one process | fragile, lots of `unsafe`, hard to debug |

Plan: **A.** The Nvidia temperature comes straight from `nvml.dll` (part of the driver) in the Python monitor;
that shortcut moves to Rust unchanged.

### Admin rights: only the bridge

The Python monitor ran as a whole with admin rights (CPU and mainboard sensors need them) and took commands on
a TCP port – any program of your user could send them too. The Rust monitor:

```
 Toolbox ◄──pipe──► HardwareMonitor.exe ◄──pipe──► LhmBridge.exe ──► LibreHardwareMonitorLib.dll ──► PawnIO
 (normal)           (normal: tray data, page,       (admin: open, read, set_fan – nothing else)
                     detail window, logs, curves)
```

- `HardwareMonitor.exe` runs like every other program, without admin rights. Its windows, its page and an
  embedded window (4.5) need no special handling.
- `LhmBridge.exe` is the only thing with admin rights: ~150 lines that pass sensor values on and set a fan speed.
  It has no settings, no files of its own, no window.
- The monitor starts the bridge through a **scheduled task** that "Set up" registers once (one admin prompt). The task has no trigger of its own – it only exists so that the start needs no prompt. Whether the
  monitor starts with Windows is its ordinary, opt-in autostart.
- **The task must not be a back door.** It runs a file with admin rights and without asking. If that file lay in
  `dist\`, where every program of your user may write, swapping `LhmBridge.exe` or the DLL it loads would hand out
  admin rights silently. So "Set up" copies the bridge and LibreHardwareMonitor into
  `C:\Program Files\WindowsToolbox\hardware_monitor\`, which only admins can write to, and the task points there.
  The price: this one part is not portable (it does not need to be – the task no longer depends on where the
  program's folder lies), and a new bridge or LHM version asks for admin rights once.
- Because a task cannot hand over stdin/stdout, monitor and bridge talk over a named pipe that admits the
  logged-in user. The bridge ends when that connection closes. It does **not** try to find out who is calling:
  any check would rest on files the user can replace. The protection is what the bridge can do at all – read
  sensors, set a fan speed within the limits the mainboard allows – and that is deliberately everything a program
  of your user can reach through it.
  M0 tested the whole path with one admin prompt: bridge + LHM copied to `C:\Program Files\WindowsToolbox\…`
  (writable only by TrustedInstaller, SYSTEM, Administrators – a normal process could not replace the exe), a task
  without trigger and with highest privileges, started by a normal process without a prompt, the bridge elevated
  and connected after 0.7–1 s, CPU temperature read (without admin rights it reads 0). A pipe with the plain
  user-only access rule works from the normal process to the elevated one – no integrity label is needed. The
  bridge ended as soon as the connection closed.
- **Fans go back to automatic** when the connection closes, for whatever reason: before it ends, the bridge hands
  every fan it has set back to the mainboard. A crashed monitor never leaves a fan stuck at its last speed.
- Without the task (not set up, or started on a PC without admin rights) the monitor still runs and shows what
  needs no admin rights.

Things to keep from the Python monitor: fast start (CPU/GPU first, rest later), reading only what the open tab
shows, efficiency mode, power log, fan curves, drive health, privacy mode. The detail window's *content* stays
editable without compiling: `detail_window_content.py` becomes a data file (`detail_window.json`) that is read each
time the window opens – the same "save, reopen, see it" loop.

---

## 11. Roadmap – what is still to come

Each step ends in a state that can be used daily and committed. The order follows what is needed first; the
numbers continue the milestones the work so far was done in (M0 prototype, M1 kit + Toolbox, M2 the script page
and Last Bastion, M3 Discord Plus, M5 Cube Game, plus Screen Zones and Steam Shortcuts in between).

**M3, the rest – releases and updates** (built and released 2026-11-22):

- **Update** on a program's page and **Update all** (section 9; since 2026-12-22 under "Get programs") – for every program whose manifest
  names `repository` and `update_key`, and for the Toolbox itself (in its settings). The agent does it on a thread
  of its own and shows each step on the page (looking – loading version x – installing version x). Only a newer
  release is loaded. A kit program is ended before the swap (its page-only process too, so the window reconnects
  to the new exe) and started again if it ran; a plain exe is left running – its files are put
  aside and the new ones count from the next start. The Toolbox restarts itself after its own update ("Update
  all" does it last). On a developer copy the button gives way to the hint "built here – run `build.ps1`".
  Checked for real on 2026-11-22 with the Screen Zones release v1.0.0 from GitHub in a sandbox: 0.9.0 → 1.0.0,
  also while it ran (ended, swapped, started again).
- **A release without our files** (the Python Toolbox's v1.0.0 from 2026-10) is not an error: its version still
  decides "up to date"; only a download of it would fail (`Release::zip` is an `Option`).
- **Get programs**: `programs.json` in this repo's root with `programs.json.sig` (15.5); a place of its own in the side bar
  since 2026-12-22, and a button on the welcome page ("Get programs …"). A click on "Get" loads the latest release, checks it against the key the
  signed list names, unpacks it into `programs\<id>\` next to `Toolbox.exe`, puts it on the list and shows its
  page. Checked for real on 2026-11-22 in a sandbox: the list from GitHub, then all five programs got.
- **All releases again as 1.0.0** (2026-11-24): every earlier release and its tag was deleted on GitHub, and the
  Toolbox and every program were released anew as v1.0.0 – a clean start now that everything is Rust. An installed
  copy with a higher version (2.x, 3.0.0) does not see 1.0.0 as an update: such a PC gets the programs fresh. The
  version numbers below are the history before that.
- **The releases** (2026-11-22, all signed with the key of 15.6): Toolbox v2.0.0 (`release.ps1` and `RELEASE.md`
  in this repo, like every program's), Cube Game v2.0.0, Discord Plus v2.0.0, Hardware Monitor v2.0.0 (with
  `python\`, without `runtime\` and `lhm\` – "Set up" makes those), Steam Shortcuts v1.0.0; Screen Zones v1.0.0 was
  released before. Not tried yet: a fresh PC from the Toolbox zip alone, and Hardware Monitor's "Set up" from a
  release.
- **`template\kit-program\`**, from Discord Plus: a small background program (settings, page, status, tray menu,
  worker, the three tests) with `build.ps1`, `release.ps1` and its README on how to make a new program from it. A
  copy outside this repo builds against the kit on GitHub and runs (checked 2026-11-22).
- **The two classic mistakes** (section 9): `kit::app::init` stops a program started from a zip preview
  (Explorer's `Temp1_<name>.zip`, 7-Zip's `7zO…`, WinRAR's `Rar$EX…`) or from a folder whose `data\` it cannot
  write, with a message in the language of Windows that says what to do. Checked with a real exe in both places.
- **Done 2026-11-27**: a kit program that runs without a Toolbox offers updates itself (section 9).
- **Done 2026-12-09**: a program's own settings window without a Toolbox (4.4, `kit::window`, feature `window`).

**M4 – Hardware Monitor in Rust** – done 2026-11-24. Before, its repo held a Rust program that connected
the Python monitor to the Toolbox (page, Start/Stop, status, settings); the monitor itself – sensors, tray icons,
detail window – was Python with its own runtime, started with admin rights through a task. The port:

- the C# bridge as the only elevated part, installed into the protected folder (section 10);
- the monitor without admin rights; status line and live displays through the Toolbox's tray (section 6 – the
  Toolbox shows live displays already);
- the detail window in Rust, its content still a data file (`detail_window.json`);
- fan curves and the power chart drawn by the detail window itself (no canvas block – 4.5, decided 2026-11-24);
- **Set up / Uninstall** on a program's page with `kit::setup` (PawnIO, LibreHardwareMonitor, the bridge, the
  task) – section 9;
- an **Open** entry for a program's own window in the tray menu;
- `kit::process::run_task(name)` and `efficiency_mode()`.

Four steps, each tested by hand before it was committed; the Python monitor ran until the last one
(plan agreed 2026-11-24):

1. **The bridge and `kit::setup`** – done 2026-11-24. `bridge\LhmBridge.cs` (C# 5, built by `build.ps1` with the
   csc.exe of Windows against the LHM of `lhm.json`): `open` (CPU and GPU first, the rest in the background while
   reading goes on), `read`, `set_fan`, `release`, `drives` (DiskInfoToolkit, raw facts only), every fan back and
   LHM closed when the connection ends, gone after a minute without one. Set up / Test / Uninstall as a preview
   section on the page; Clean up and Uninstall all know tasks and protected folders. Measured on the developer
   PC: connected 0.1 s after the start, CPU and GPU open in 0.7 s, one read 90 ms.
2. **The monitor without a window** – done 2026-11-24, as a preview: the switch "Use the Rust version" on the page
   (off by default) makes Start run the Rust monitor instead of the Python one, also while running, never both.
   Temperatures through the bridge (each round only the CPU; Nvidia through `nvml.dll`), status line and live
   displays (CPU blue, GPU green stripe), rates, efficiency mode, privacy mode in the tray menu, fan curves
   applied (`fans.rs`, the rules of `fans.py`), power estimate and log in the Python format, the smart plug
   (Anker SOLIX Smart Plug Gen 2: Modbus TCP, port 502, found by mDNS `_anker_power._udp.local`; its own log
   `hardware_monitor_plug.json` from the plug's kWh counter, so time without the monitor is counted too) – the
   same settings file, so curves and the power log carry over. Hand test passed. `cargo test real -- --ignored`
   reads bridge and plug for real (sets no fan). The bridge is compiled only when its source changed: this csc
   gives other bytes every time, and other bytes are "outdated" for Set up.
3. **The detail window** – done 2026-11-24: `HardwareMonitor.exe --window [tab]`, a process of its own that tells
   the monitor over a pipe what it shows (`link.rs`) and gets one state per round; closed, it gives all its memory
   back. egui, its content in `detail_window.json`. The list tabs (select, copy, fold, explanations), Power (bar
   chart; with the plug a switch between measured and estimated), Fans (the curve editor, as in Python for now – to
   be rethought with the user), Drive health (the rules of CrystalDiskInfo, in Rust) and Hardware data
   (`LhmBridge.exe --hardware-data`: WMI and DXCore as JSON on stdout, without admin rights; what it means is worked
   out in Rust). Found on the way: a nudge that came while the worker was busy was lost (`Runtime::sleep`), and a
   pipe client gone before `accept` blocked the server for good – both fixed in the kit.
4. **Python out** – done 2026-11-24: `python\` deleted, the switch "Use the Rust version" and everything that talked
   to the Python part gone. Fan curves and the window's place moved into `settings.json` (taken over once from
   `hardware_monitor.json`). The old task `HardwareMonitor` is removed with v2's "Remove setup" before updating –
   only the developer's PCs ever had it. The release zip holds exe, bridge, manifest, README and
   `detail_window.json`.

**M6 – the rest of the frame** (built 2026-11-22, Toolbox v2.1.0):

- **Restart after a crash** on the page of every background kit program, off by default (section 8). Tested with
  the agent and a program played by the test: three crashes are started again (the `start` arrives), the fourth
  gives up, the program's own return clears it.
- **Start the Toolbox with Windows** and **Show in the Start menu** in the settings (section 8). The Run
  entry is `WindowsToolbox.toolbox` with `--autostart` (the agent then opens no window); the shortcut
  `%APPDATA%\Microsoft\Windows\Start Menu\Programs\Windows Toolbox.lnk` is written through COM (`IShellLinkW`, the
  `windows` crate that eframe brings along anyway) and carries the application id `WindowsToolbox.toolbox`, so
  Windows takes it and the running Toolbox for one program. Both follow a move: the agent re-points them at its
  start if they name an exe that is gone. Another copy's entry or shortcut is shown, never removed by "off".
  Checked in a sandbox: the shortcut's target, folder, icon and application id as Windows reads them.
- **Export / import all settings** (15.8): the file dialog, then for an import first what it will do
  (the Toolbox, which programs, which are left out because they are not on the list) and a button. A running kit
  program ends before its file is replaced (it would write its old settings back) and starts again; the window
  takes language, colours and size from the imported settings.
- **Clean up** and **Uninstall all** in the settings (section 9).
- In the sandbox the Run key lies where Windows does not look and the shortcut in the test's data folder; Uninstall
  opens no folder there and its message goes to the log. Tested by hand on the real PC (2026-11-22): restart after
  a crash, starting with Windows (only the tray icon), the Start menu entry (pinned: one taskbar icon), export /
  import, Clean up, Uninstall all. After that, Uninstall all got its closing message listing the folders to delete.
- **Toolbox v2.1.1** (2026-11-22), before reinstalling on a second PC: the export takes each program's whole `data\`
  (15.8); the closing message of Uninstall all marks folders that lie in a git repo. With it, Hardware Monitor
  v2.0.1 got "Remove setup" (task and, if asked, PawnIO) – what Uninstall all leaves, as its README says. Not tried
  yet: a laptop from the zip alone (Get programs, Set up, Remove setup, Uninstall all).

**Screen Zones – more per game** (concept 2026-11-18, not built yet; details in its README):

- **Recognised by several programs** (`exes`, a list instead of `exe`; an old `exe` is read as a list of one). Each
  is put into the zone; one may be marked *launcher* – started, never placed.
- **Mouse kept in the zone** while the game is active (`ClipCursor`) – a switch per entry. Alt+Tab and the Windows
  key let it go (the Windows key too since 2026-12-09, the user's choice after the hand test).
- **Which screen, per entry** (2026-11-22): with several screens, each entry names the screen its zone is placed
  on; one default on the page ("the screen the game opens on" as today, or a fixed screen), used by every entry
  that has no screen of its own and when its screen is missing.

**Screen Zones – the dashboard** (built 2026-11-27, the user's choices from a design board): the page in the look of
the Hardware Monitor's power tab, with new kit blocks every page can use – `tiles` (held now, entries, last played,
keys), `screen` (the main screen to scale: the places the entries use, what is held, dashed the entry under the
mouse or chosen), picture buttons for the zones, a small zone picture and "2 days ago" in each row, the name changed
where it stands. The switches Groups and Detail stay. Taken out on the way: the waiting time per entry (all 0; a
game that rebuilds its window is put back at once anyway) and "Play" with its tray entries (games are started the
usual way). The picture on the page only shows – choosing a zone by clicking into it was left out, because zones
overlap (a click in the middle could mean five of them).

**Later, when a page needs it**: more step-1 blocks (4.5); the embedded window (4.5, step 3) only after it was
verified.

---

## 12. What it costs, and settled decisions

### What gets worse

- **Compiling.** A changed line needs a build (seconds with incremental builds) instead of a restart. Content that
  is edited often stays in data files for that reason (detail window, i18n during development).
- **Pages are limited to the kit's building blocks**; 4.5 describes the ways past that.
- **Temperatures are only always visible** with the live displays switched on (off by default).
- **The Hardware Monitor port was real work** (M4) – the technical risk, calling the .NET library through an
  elevated bridge, did not bite: M0 tested the path, M4 built on it.
- **Unsigned downloads**: Windows may warn at the first start of a downloaded program (section 9).

### Open decisions

None at the moment.

Settled: everything optional is opt-in, so "Temperatures in the taskbar" is off by default; release zip instead
of clone + setup (the project goal is "unzip = runs", for the developer "clone + `build.ps1` = runs"); settings per
program folder, with a button "Export all settings" in the Toolbox as the replacement for copying one `data\`;
the C# bridge for LibreHardwareMonitor, and only it with admin rights, installed in a folder only admins can
write to; "Restart after a crash" exists as a switch, off by default; "Get programs" is part of the core, not a
later extra; releases are signed with an own key.

---

## 13. Testing without windows

Automatic tests show nothing: they may run while somebody uses the PC. (Opening the real window for a look at it is
fine – user's decision 2026-11-16.) The design makes that easy, because the
parts that matter are data:

- **Pages and tray menus** are described as data before anything is drawn. A test builds the page for given
  settings and checks the description – which blocks, which values, which entries – with no window at all.
- **Page keys**: every key a page names (`"icon_interval"`) must be a field of the settings struct – a typo would
  otherwise be a switch that does nothing. The kit has one test function for that; it builds the page and looks
  each key up. Every program calls it in one line, and `template\` already contains that line.
- **The conversation** (`status`, `page`, `set`, `action`, `tray`) is tested by starting a program with its
  workers off and talking to its pipe: send `set`, read the pushed page, look at the saved file.
- **Settings**: load a file with missing, unknown and invalid fields; check what comes out.
- **Texts**: every id used in the code exists in `i18n.json` in every language (one test in the kit, run for
  every program).
- **Symbols**: every symbol the pages use (`●○⚠⚒⚙✓▸°·…`) is found – an egui context without a window, asked per
  character: once in our two fonts (section 7), once in egui's fonts with the system font provider.
- **Formats** (2026-12-22): programs and Toolboxes of 1.0.x are in use, so their readers are part of the tests. The types
  of v1.0.0 and v1.0.1 are frozen as test code (`kit\tests\old\`, for the Toolbox's own files in `toolbox\src\compat.rs`)
  – not a dependency on the old kit, which `[patch]` on this PC would turn into today's. `kit\tests\formats.rs` checks:
  - **Golden files** (`kit\tests\golden\`, `toolbox\tests\golden\`), recorded once from v1.0.1: today's code writes them
    byte for byte and reads the same values; v1.0.1 does too; v1.0.0 finds everything it knows. There is no switch that
    writes them again, on purpose: when such a test fails, the format broke, and the code is repaired, not the file.
  - What came later (tabs, looks and questions of buttons, `confirmed`, errors in toasts, `window`, `look`): both old readers
    read it and find what they know. It is not in golden files, because v1.0.1 could not write it.
  - A new variant of a block, state or command does not compile there until it is named, and then needs a test of its own
    among what came later.
  - The `programs.json` in this repo can be read by both old versions, entry for entry.
- **Contrast** (`everything_can_be_read` in `kit\src\ui\theme.rs`): the ratio of every text colour on every ground, as the
  functions and egui's style hand them out, in both themes (section 7). A new colour or ground is added to its lists.
- **Widgets**: the kit draws them without a window and looks at what came out – painted shapes, texts with their colours,
  and what a screen reader gets: name, role, chosen or not (`testing::Screen` in `kit\src\ui\widgets.rs`). Clicks and
  keys are events of egui's input, time as well.
- **A window's place** is arithmetic over a list of screens, tested for 100 %, 150 % and two screens with different
  scales. Whether Windows does the same on two real screens stays a hand test.
- **A sandbox for everything that starts a process**: the internal environment variable `TOOLBOX_SANDBOX` gives
  every name Windows knows (pipes, scheduled tasks) a suffix, shows no tray icon and no message box, and puts a window off
  the screen; `TOOLBOX_DATA_DIR_<ID>` gives one program another data folder. So a test never meets the Toolbox or
  the programs that are really in use. A test that waits for an answer has a time limit – a wrong expectation
  must fail, not hang.
- **The trap of the second start** (2026-12-22): since a double-click opens the settings (4.4), a test that starts a
  program a second time would open a real window – with no Toolbox in the sandbox the program starts its own
  `--page-window`. Such a test first binds a pretend Toolbox (`ipc::Server::bind(ipc::TOOLBOX)`, `PretendToolbox` in
  `demo\tests\chain.rs`) and waits for its `show`; `started` arrives there as well, on a connection of its own, before
  or after.
- **Off-screen when a window is needed** (measurements, a screenshot): in the sandbox, or with the internal
  environment variable `TOOLBOX_OFFSCREEN`, the window lies at −20000/−20000, without taskbar entry and never
  activated; `PrintWindow` captures it. Scaling is not trustworthy there (no monitor) – a drawing check at real
  scale stays a hand test.
- **A program's life and its log** (2026-12-22, `demo\tests\chain.rs`): the lines of start and end, the order of the end, a
  `shutdown` that hangs, a client that does not read, a panic with its code 101. Kit Demo does such things only in the sandbox, when a variable
  of the test asks for it.
- **The agent and programs that misbehave** (2026-12-22, `toolbox\tests\agent.rs`): one that ends at once, one that never
  answers, one that does not end, one that crashes; a second copy; messages that no window took; a list with a script on it. A
  process is ended by force only if the test itself has started it. **No test sends a message of Windows' shutdown**: it would reach
  the programs in use. What a kit program and the agent do then is a hand test.
- **Setup steps**: each step's "already done?" check runs without changing anything.
- **The drawing itself**: egui draws into memory instead of a window. That catches a crash in drawing code and checks what
  the window chooses by itself (place, tab). (Mouse messages posted to an off-screen window do not arrive as clicks –
  M1 tried.)
- **The frame around a page** (4.4) is a pure function from facts to a description: a table over kind × state × own window
  × whose window it is, without drawing anything.
- **Pictures and clicks** (`egui_kittest`, 2026-12-22, `toolbox\src\window\tests\`): the Toolbox's window is drawn into
  pictures – the Overview with 0, 1, 7 and 30 programs, a program's page in every state, "Get programs", the settings, a
  page with every block, dark and light, some of them in the smallest window and at 200 % – and compared with those in
  `toolbox\tests\snapshots\`; clicks go through the names a screen reader sees. After a wanted change
  `UPDATE_SNAPSHOTS=1` writes the pictures anew, and the changed ones are looked at before they are committed. They
  hold for this PC's Windows fonts. One test after the other makes its renderer: several at the same moment crashed the
  graphics driver.
- **In German** (`tests\german.rs`), whose words are longer: every place at four sizes, and pictures (`german_*`) of the main
  ones at 150 % and in the smallest window. The language belongs to the process, so these tests run in one of their own; all
  others are in English.
- **The whole window** (2026-12-22, `tests\mod.rs`): with 0, 7 and 30 programs, at 1000×660, 640×400 and 640×400 with the text
  twice as large, every place is opened with the mouse and filled with everything it can hold. Then everything that
  reacts to a click has a name, no two different buttons have the same one, nothing stands beside the page and
  nothing over something else. The same again with nothing but Tab and Enter: everything is reached, and the focus is never
  out of sight.
- **The whole way** (2026-12-22, `tests\whole_way.rs`): one story from the first start to an empty Overview – the welcome and "Got it", "Get programs"
  with what a program needs, one that is stuck although it is shown as not running, a missing exe and "Download again", a script's
  folder and its ✕, Recently and "Clear". Every button is pressed with the mouse and again with Tab and Enter, in three sizes, in
  English and in German; the test answers as the agent does. That the Overview and a program's page agree about a stuck
  program is a table of its own (`tests\home.rs`).
- **Texts nobody uses**: every id in the Toolbox's `i18n.json` stands somewhere in its code (`every_text_is_used`).
- **Never the programs in use**: a window in a test looks for programs by their ids. So the Toolbox's test exe enters a
  sandbox of its own before `main` (`SANDBOX` in `tests\mod.rs`), however it is started. Before, on 2026-12-22, tests with the
  id of the Hardware Monitor changed the colours and the size of the one that was running.
- **The preview** (`build.ps1 -Next`): a second Toolbox in `dist-next\`, called "Windows Toolbox (next)", that runs next
  to the one in daily use – its pipe (`toolbox_next`), autostart entry, shortcut and settings are its own. It follows
  the same programs and never starts one a second time. Clean up and Uninstall all are refused there. Both tell a
  program language and look; the last one to say so wins.

- **By hand** stay: Windows' shutdown, "Get" and "Download again" with GitHub, the message box of a second copy, and reading a
  crash with the map (section 5).

All of it runs with `cargo test`, without admin rights and without a window.

---

## 14. Working from this document

This file fixes the direction. Three rules make it enough to build from without deciding things on the way:

1. **The formats are fixed in section 15** – every building block with its fields; the exact JSON of `hello`, of
   every state and every command; the fields of `program.json`, of `[package.metadata.toolbox]` and of
   `programs.json`; how a release is signed; the public functions of each kit module. Two sessions must not be able
   to invent two different formats; a new format is written there first.
2. **Nothing is assumed that was not checked**: an assumption is marked *(verify)* until it was measured or tried,
   and crates and versions are looked up when they are added, not taken from memory (15.7).
3. **Every port starts with a checklist of what the old program can do**, written from its old code and its
   README before the first line of Rust: every setting, every menu entry, every command, every special case
   (for the Hardware Monitor e.g. fast start, privacy mode, power log, fan curves, task repair, efficiency mode).
   The list lives in the new repo's README and is ticked off; the port is done when nothing is left unticked or
   consciously dropped. The old code is the specification – this document only names the features in passing.

Rules that hold for all work on this project:

- **Nothing pops up** while building or in automatic tests: no windows, no consoles (section 13).
- **User functions are files and buttons**, never command-line switches (section 2).
- **Instructions belong on the program's page**, where they are needed – not only in a README.
- **Opt-in**: a new switch is off by default; do not ask what the default should be (section 2).
- **One fact, one place**: if a value has to be written twice, derive it or move it into the kit.
- **Ask before deciding** something this document leaves open, with a recommendation; then write the decision
  into this file so it is not asked again.
- **Keep this file true**: when the build shows that something here is wrong, the file is corrected in the same
  commit.
- Code, comments and documents in English; each milestone ends usable and committed.

---

## 15. Formats

Fixed after M0. Each list is complete for protocol 1.

**What may change** (2026-12-22; before, it only said "both sides ignore what they do not know", which is not enough:
one block that cannot be read costs 1.0.x the whole page). Programs of 1.0.x run with a newer Toolbox, and new programs
run with the Toolbox 1.0.1. So the protocol stays 1, and:

1. Only this is added: a new optional field, a new `type`, a new word in an enum whose readers have an unknown variant
   (`state` and `want` in 1.0.x; `look` of an area only since 2026-12-22, so it gets no new word yet).
2. A known field never becomes null, never goes missing and never changes its type or meaning. A new field is left out
   while it has its default value: a program that uses nothing new sends the same bytes as with 1.0.1.
3. A page stays usable when a new field is ignored. A new field is never the only carrier of something the user needs.
4. Something new that holds blocks is never a block: 1.0.x drops an unknown block with everything in it.
5. An entry of `programs.json` always has `id`, `name`, `repository` and `update_key`: without one of them 1.0.x reads
   none of the list.
6. A field of a settings file keeps its type for ever. No `skip_serializing_if` in a settings struct, and no new field in
   a nested one if it has to survive a downgrade (only unknown keys at the top level are kept).
7. Action names that start with `kit.` belong to the kit.
8. `Status`, `Tray`, `MenuEntry`, `Live`, `Tile`, `Screen` and `page::Button` get no new field: programs write them as
   literals and would no longer compile. `Block`, `State::Toast`, `Command::Action` and `ToolboxHello` are built by no
   program and may grow.

`kit\tests\formats.rs` and `toolbox\src\compat.rs` hold this fast: the types of v1.0.0 and v1.0.1, frozen as test code,
read what today's code writes, and golden files hold what v1.0.1 wrote. The golden files are never written again – when
such a test fails, the code is wrong.

What that means for tabs, looks and questions (15.2), errors (15.1) and `window` (15.3), all added on 2026-12-22:

| | Toolbox 1.0.1 | newer Toolbox |
|---|---|---|
| **program of 1.0.x** | as before | as before: sections, plain buttons, the program's own questions; no `window` in its manifest, so the main button is Stop |
| **newer program** | tabs are sections one below the other, all buttons plain, a button with a question is pressed twice, an error looks like any toast, `window` has no effect | tabs, looks, questions and errors as they are meant; `window` makes the main button Open (4.4) |

### 15.1 Pipe messages

One JSON object per line (UTF-8, `\n`), each with a `type`. Pipe names: `\\.\pipe\windows-toolbox.<id>` for a
program, `\\.\pipe\windows-toolbox.toolbox` for the agent. Both sides use `min(own protocol, other protocol)`.

**To a program** (from the agent or the window):

| `type` | Fields | Example |
|---|---|---|
| `hello` | `protocol` (number), `language` (`"de"`, `"en"`), `theme` (`"dark"`, `"light"`, `"system"`), `zoom` (number, 1.0 = 100 %), `want` (list of `"status"`, `"page"`, `"tray"`, `"look"`), `exe` (string, optional: where the Toolbox's exe lies – sent by the agent, remembered by the program for "Settings" without a running Toolbox, section 6; added 2026-12-09) | `{"type":"hello","protocol":1,"language":"de","theme":"dark","zoom":1.0,"want":["status","page"]}` |
| `set` | `key` (string), `value` (any JSON) | `{"type":"set","key":"icon_interval","value":1.0}` |
| `action` | `name` (string), `confirmed` (bool, missing = false: the user was asked the button's question and said yes – 15.2; added 2026-12-22) | `{"type":"action","name":"connect"}` |
| `start`, `stop`, `show`, `quit` | – | `{"type":"start"}` |

The first message on a connection must be `hello`; a program closes a connection that starts with anything else.
A later `hello` replaces language, look and `want` of that connection. A `hello` with an empty `want` leaves language and
look alone (2026-12-22): it comes from a second start of the program, which shows nothing.

**`kit.update`** is an action the kit carries out itself (2026-12-22): the background process looks for a newer
version of its program, as "Check for updates" in the program's own tray menu does – it asks before it installs, and
says what came of it in a message box. The program never hears of it, and it needs no `confirm`. A background process
with an older kit does not know it and passes it on to the program, which ignores an action it does not know. So it
may only be offered where it is certain that the background process has this kit or a newer one: the program's own window
offers it while the background process runs the very exe the window runs (`process::runs_from`, 4.4). Only the pipe knows this action: in the `menu` or as the `click` of a live display, the program's own tray
icons would hand it to the program.

**`kit.icon.on`, `kit.icon.off`** (2026-12-23) are carried out by the kit too: they show or remove the program's icons in the taskbar
(section 6) and are kept in its settings; the answer is the changed `page`. Whether a program knows them its page says: `icon` is there.

**From a program**:

| `type` | Fields | When |
|---|---|---|
| `hello` | `protocol`, `id`, `version` (string), `pid` (number), `own_icons` (bool, missing = false: the program draws its tray icons itself – section 6; added 2026-12-09, no longer read since 2026-12-23: every program does) | first, as the answer to the caller's `hello` |
| `status` | `running` (bool: workers on), `state` (`"ok"`, `"warn"`, `"bad"`), `text` (string, may be empty) | after `hello` if wanted, then on every change |
| `page` | `blocks` (list, 15.2), `icon` (bool, missing = the program cannot do without: does it show its icons in the taskbar? Filled in by the kit; added 2026-12-23) | after `hello` if wanted, then on every change |
| `tray` | `line` (string), `menu` (list of `{"label","action"}`), `live` (list of `{"text","state"}`, optionally `"stripe"`, `"logo"`, `"click"`; at most 3, text at most 3 characters, empty = no icon for this one, the others keep theirs (2026-12-23); see below) | after `hello` if wanted, then on every change |
| `toast` | `text`, `error` (bool, missing = false; added 2026-12-22) | once, only to the connection whose command caused it: a refused `set` (`error` is true, and only then), the result of an `action`, "Press again to confirm." (15.2) |
| `look` | `language`, `theme`, `zoom` (as in `hello`; added 2026-12-22) | if wanted, when the `hello` of another connection has changed them; an older kit sends none |
| `bye` | – | to every connection, right before the program ends on purpose |

**Live displays** (`live` in `tray`): each entry becomes one tray icon of the program itself (uids 2, 3, 4 – section
6; of the Toolbox only for a program of an older kit), shown only while the program's switch for it is on. The icon is
the text drawn large in the colour of its `state` (`ok` green, `warn` yellow, `bad` red) on a transparent ground – the
CPU/GPU icons of the Hardware Monitor, e.g. `[{"text":"52","state":"ok"},{"text":"81","state":"warn"}]`. `"stripe"` (a
number, `0xRRGGBB`) puts a coloured stripe under it, which tells two displays apart (2026-11-24). With `"logo":true`
the program's icon stands small (17/20) in the top left corner and one character (7/10 of the height) in the bottom
right one, with a gap of a pixel or two where it covers the logo – Multiclaude: the Claude logo with the active
account's number (2026-12-20); the exe's icon should hold that size (17 px for 20). `"click":"<action>"` runs that
action on a left click instead of `show`. Both only in the program's own icons. The limits come from the size of a
tray icon (16×16 pixels at 100 % Windows scaling, 32×32 at 200 %): two digits are well readable, a third one (`100`)
only just; more characters are cut off. The icon is drawn in exactly that size, in Bahnschrift SemiBold, the digits
about 4/5 of its height, the stripe 2 pixels (2026-11-27, the user's choice from five variants: drawn at 32 px and
shrunk by Windows, bold Segoe UI filled the whole icon and went soft). At most three icons per program, so one program
cannot fill the taskbar; what the icons show and where the colour changes is decided by the program.

A refused `set` is answered with a `toast` and the unchanged `page`, so a control that already moved snaps back. The toast
says in the user's language that the value does not fit; the setting's key goes to `log.txt`.
A slider's `set` carries a float; an integer field accepts it when it is whole.

A line that is no valid message is skipped, on both sides. The first one of a connection is written to the log, with its
type and what is wrong with it, never with what it holds (`Conn::read`, 2026-12-22).

**To the agent** (`windows-toolbox.toolbox`; no `hello` needed):

| `type` | Fields | Effect |
|---|---|---|
| `show` | `id` (optional) | open the window, on this program's page if given |
| `started` | `id` | a program announces itself when it starts its workers; the agent then connects to it like to every running program (no polling, section 6) |
| `quit` | `all` (bool, optional) | end the agent – with `all`, every background program first |

The Toolbox's own window uses the same pipe for more (`window`, `add`, `start`, … and the agent's answers
`library`, `toast`, …; `toolbox\src\talk.rs`). Those messages are **private to `Toolbox.exe`**: they may change with any
version and no program may rely on them. Window and agent are the same exe, but not always the same build: `build.ps1`
and an update rename the running exe aside, the old agent runs on, and the next window it opens is the new build. So a
new field there has a default, and a new message must be one the other side can do without – an older agent drops it.

### 15.2 Building blocks of a page

Every block is an object with a `type`. A `key` is a field of the program's settings struct; `value` is its current
value, filled in by the kit. A key may also be a **path** into the settings, its parts joined by `.`: a field of a
field, or an entry of a list by its number – `games.0.zone` is the field `zone` of the first entry of the list
`games`. So a program with a list of things (Screen Zones: one entry per game) gives each entry its own switches.
The Toolbox only passes keys on, so this needs no newer Toolbox; a `set` for an entry that no longer exists is
refused like an unknown key.

| `type` | Fields | Drawn as |
|---|---|---|
| `section` | `title`, `blocks` (list), `open` (bool, missing = true), `tab` (string, missing = none; see below) | blue heading that folds shut with a click, then its blocks, indented |
| `text` | `text` | a grey paragraph; right after a control small and close under it |
| `status` | `text`, `state` (`ok`/`warn`/`bad`) | a line with the shape and colour of its state (section 7) |
| `switch` | `label`, `key`, `value` (bool) | a switch; sends `set` with true/false |
| `slider` | `label`, `key`, `value`, `min`, `max`, `step` (numbers), `unit` (string) | a slider with its value; the slider rule of 4.3. JSON knows no NaN and no infinity, and a `null` in their place would make the block unreadable: `Builder::slider` turns such a value or `max` into `min`, such a `min` or `step` into 0 |
| `choice` | `label`, `key`, `value`, `options` (list of `{"value","label"}`, optionally `"state"`: `warn`/`bad`, `"picture"` and `"text"`) | the options side by side in one frame, the current one filled – or, if they do not fit on one line or one of them has a `state`, a button for each, wrapping; an option with a `state` gets a thin frame in that colour (added 2026-11-17 – an older Toolbox shows a plain button). When the options have a `picture` (`{"frame":[w,h],"rect":[x,y,w,h]}`: a part of a whole, in the same units), they are picture buttons of one width – the picture with its part filled in, the label, `text` in grey under it (Screen Zones: the zones, 2026-11-27) |
| `entry` | `label`, `key`, `value` (string), `secret` (bool, default false) | a one-line text field, dots if `secret`; sends `set` once when the field is left (click elsewhere, Tab, Enter – or it disappears: another tab, another program, the window closes) and only if the text changed – not per keystroke. While typing, pushed pages do not overwrite the field. |
| `buttons` | `buttons` (list of `{"label","action"}`, optionally `"look"` and `"confirm"`; see below) | a row of buttons, coloured by their `look`; each sends `action`, one with a `confirm` after its question |
| `list` | `key` (string, tells lists apart), `items`, `groups` (list of `{"id","label","open"}`, in their order), `sorts` (list of `{"id","label"}`), `add` (`{"label","blocks"}`, optional), `empty` (text while there is no item). An item: `id` (stable), `title`, `subtitle`, `state` (`ok`/`warn`/`bad`/`unknown`) and `text` (the shape in front of the entry and what it means), `group`, `tags` (list of short texts), `button` (`{"label","action"}`, optional), `order` (`{"sort id": number}`, smaller first, missing last), `picture` (as in `choice`, optional: a small picture before the tags), `note` (a short grey text at the right end of the row), `rename` (`{"key","hint"}`, optional: the title is that setting – with Detail the title itself is the text field, without Detail a button "Rename" in the open entry shows the field with `hint` over it), `blocks` | many entries; two switches the user combines: Groups (a folding heading per group, else one list with chips per group) and Detail (the chosen entry beside the list, under it when narrow; else it opens under its row, one at a time); filter field (Ctrl+F), sort menu ("Active first" by the order of `groups`, the program's `sorts`, A–Z) – all worked out in the renderer, nothing is sent; rows do not reorder while the mouse is over them; an entry that is new or changed its group is marked for a moment (added 2026-11-18, section 11) |
| `tiles` | `tiles` (list of `{"caption","value","text","hint"}`) | figures side by side, each in a tile – a small caption, a big value, a grey line, `hint` while the mouse is over it; as many in a row as fit, the rows as even as possible (added 2026-11-27, the Hardware Monitor's tiles for every page) |
| `screen` | `caption`, `size` (`[w,h]` pixels), `taskbar` (its height at the bottom, 0 = none), `areas` (list of `{"rect":[x,y,w,h],"label","text","look","item"}`, `look`: `plain` / `active` / `chosen`), `list` (the `key` of a list on the page), `hint` | a screen to scale; `plain` areas quiet with their label in the corner, then the taskbar, `active` ones framed in the accent colour with label and text in the middle, `chosen` ones dashed with their label in a box. An area with an `item` is drawn only while that entry of `list` is under the mouse, chosen (Detail) or open – so the picture follows the list without a round trip. It only shows; nothing on it is clicked (added 2026-11-27, Screen Zones) |

A `section` may carry `"open": false` – it starts folded (missing = open, as before 2026-11-18). A `slider` or
`entry` whose label and control do not fit side by side puts the label above.

**What cannot be read.** Every list of blocks – the page's, a section's, a list entry's, that of `add` – is read block by
block (2026-12-22). A block with an unknown `type`, or one that cannot be read, becomes a line "This part of the page
needs a newer Toolbox", and the blocks around it stay. (1.0.x does so only for an unknown `type`; any other error costs
it the page, and it goes on showing the one before.) A `look` it does not know is a plain one. Blocks still to come (4.5) get their
fields here when they are built: `combo`, `table`, `graph`, `canvas`.

**Tabs** (2026-12-22; a field, not a block, because of rule 4). `tab` is an id, never shown, and counts only for a
section that lies directly on the page. What it means:

- Two or more different ids make a tab bar. A tab is called like the first section with its id, and that section's
  heading is not drawn again. Sections with the same id share the tab, further ones keep their heading.
- Blocks on the page without a `tab` stand above the bar, in their order.
- With fewer than two ids, and in a section inside another block, `tab` means nothing: an ordinary section.
- The page starts with the first tab whose first section is `open`, else with the first one. From then on the user
  chooses, and the choice is kept by id while the window runs. The page never switches by itself; only when the chosen
  tab is gone does the start rule count again.
- A `screen` and the `list` it belongs to lie in the same tab.
- Order for programs: set up, content, good to know. A finished set-up and "good to know" are sent with
  `"open": false` – the Toolbox 1.0.1 shows them folded.
- A page without `tab` gets no tabs by itself.

```json
{"type":"section","title":"Fans","blocks":[],"open":false,"tab":"fans"}
```

**Buttons** (2026-12-22). `look`: `plain` (left out), `primary` (what the page is there for, at most one per tab),
`danger` (it deletes or resets something), `link` (it only opens something). `confirm` is the text of a question that is
asked before the action runs: its title is the label, its buttons are Cancel and the label again, red for `danger`. The
button in the row of a list's entry (`button`) has neither.

```json
{"label":"Delete","action":"delete","look":"danger","confirm":"Delete all measured values?"}
```

Whoever draws the page – the Toolbox, the program's own settings window – asks (`ui::ask`) and after a yes sends the
`action` with `"confirmed":true`; after a no it sends nothing. A Toolbox that does not know the question – 1.0.1 – must
not run it at a single click either, so the program's kit sees to it (`kit\src\app\serve.rs`), when the command arrives:

- If the connection wants `page`, the page **as it is now** has a button with this action and a question – in a section,
  in a list's entry or under `add` –, and `confirmed` is false, the action does not run. The connection gets the toast
  "Press again to confirm.", and the kit remembers action and time for this connection.
- The same action again on the same connection within 8 seconds runs, and nothing is remembered any more. Later it counts
  as a first press again. Any other action in between makes the first press void.
- A connection that does not want `page` (the agent, for an entry of the tray menu) is never asked, nor are the program's
  own tray icons.

A program that already asks by itself in `action` (a message box) sends no `confirm` before it drops its own question.

### 15.3 `program.json`

| Field | Type | Kinds | Notes |
|---|---|---|---|
| `id` | string `[a-z0-9_]+` | all | pipe, task and autostart names derive from it (4.1) |
| `name`, `description`, `category` | text | all | text = a string or `{"de": "…", "en": "…"}`; a missing language falls back to `en`, then to the first one |
| `version` | string | all | |
| `exe` | path relative to the manifest | all | what Start/Play runs. A file without it is refused (one with `run`: below) |
| `button` | text | all | label of the start button (default "Start"; Last Bastion: "Play") |
| `protocol` | number | kit program | newest protocol it speaks. With it the manifest is that of a kit program, without it that of an external exe |
| `background` | bool | kit program | has a background role (tray, "quit all") |
| `window` | bool, missing = false | kit program | `show` opens or brings forward a window of the program's own while it runs (the Hardware Monitor's details, a game) – not the kit's settings window, and not the kit's feature `window`. The Toolbox then offers Open instead of Stop (4.4). Left out when false (added 2026-12-22) |
| `repository` | `"owner/name"` | all, optional | updates (section 9) |
| `update_key` | base64, 32 bytes | all with `repository` | Ed25519 public key (15.6) |
| `kit` | string, optional | kit program | the commit of the kit it was built with, `+` behind it if the kit had uncommitted changes; written by the build, shown in the ⋯ menu, the log and the diagnosis (added 2026-12-23) |

Kit programs never write it by hand (15.4). Example, an external exe:

```json
{
  "id": "last_bastion",
  "name": "Last Bastion",
  "version": "1.0",
  "category": { "de": "Spiele", "en": "Games" },
  "description": { "de": "Echtzeit-Strategiespiel …", "en": "Real-time strategy game …" },
  "exe": "LastBastion.exe",
  "button": { "de": "Spielen", "en": "Play" }
}
```

**An old file with `run`** (2026-12-22). Until then `run`, `launch`, `options` and `hint` described a script (4.2). Such a file can still be
read, and `run` alone decides: if it is there and not null, the manifest is a script's, also if it names an `exe`
(`Manifest::is_script`). It is then never started and never put on the list; a list that holds it already shows its folder with the reason (4.2). `run`,
`launch`, `options` and `hint` are fields like any other the kit does not know: kept, and written back unchanged. A
file with neither `run` nor `exe` is refused, as before. These four names are not used for anything else, because a Toolbox 1.0.x still
starts what they say.

### 15.4 `[package.metadata.toolbox]` (kit programs)

```toml
[package]
name = "hardware-monitor"
version = "2.0.0"                                   # -> "version"
description = "CPU and GPU temperature …"           # -> "description" (en), unless given below
repository = "https://github.com/Windows-Toolbox/Hardware-Monitor"   # -> "repository": "Windows-Toolbox/Hardware-Monitor"

[package.metadata.toolbox]
id = "hardware_monitor"
exe = "HardwareMonitor.exe"                         # the name build.ps1 gives the exe in dist\
category = "Tools"                                  # "Tools", "Games" or "Extras" (section 8)
background = true
name = { de = "Hardware-Monitor", en = "Hardware Monitor" }
description = { de = "…", en = "…" }                # optional, overrides [package].description
window = true                                       # optional, default false: it has a window of its own (15.3)
button = { de = "Spielen", en = "Play" }            # optional: label of the start button (default "Start")
icon = "assets/icon.ico"                            # optional: this is the default; without the file, no icon
dist = "dist"                                       # optional: this is the default; where build.ps1 installs
```

The kit's build helper (`kit::build::manifest()` in `build.rs`) reads this (through `cargo metadata`, so the kit
needs no TOML reader), adds `protocol` and – for a program with a GitHub `repository` – `update_key` (the kit's
`UPDATE_KEY`, unless `[package.metadata.toolbox]` names an own `update_key`), embeds the manifest in the
exe and writes it next to the build output as `<package>.program.json` (several programs may share one build
folder); `build.ps1` copies it into `dist\` as `program.json`. A key it does not know (known are those above and
`update_key`) is a warning of the build and has no effect, a `window` that is neither true nor false an error
(2026-12-22). The same build script puts the resource with name,
icon and version into the exe, for Task Manager and the taskbar.

### 15.5 `programs.json` ("Get programs")

In this repo's root, with `programs.json.sig` next to it (15.6; `sign file programs.json` after every change –
a test fails while the two do not fit). Both are `-text` in `.gitattributes`: the signature is over the exact
bytes, so git must never change their line endings. Loaded from
`https://raw.githubusercontent.com/Windows-Toolbox/Toolbox/main/programs.json` (and `….sig`) only when the list
is opened, checked against `kit::UPDATE_KEY`. The signature comes first: if it does not fit, nothing of the list is
read. Then it is read entry by entry (2026-12-22): one that lacks a field or has a wrong type is left out and hides no
other, and unknown fields are ignored. (1.0.x reads the list as a whole, so rule 5 holds as long as it is in use.)
Entries whose id is no `[a-z0-9_]+` and the Toolbox itself are left out, too.

```json
{
  "programs": [
    {
      "id": "discord_plus",
      "name": { "de": "Discord Plus", "en": "Discord Plus" },
      "description": { "de": "…", "en": "…" },
      "repository": "Windows-Toolbox/Discord-Plus",
      "update_key": "<base64>",
      "needs": [{ "de": "braucht Discord auf diesem PC", "en": "needs Discord on this PC" }]
    }
  ]
}
```

`needs` (optional, 2026-12-22) says what a program needs, before it is got: a list of texts, each shown as a line under the
description. If it is there it counts, and an empty list means "nothing"; empty texts are left out. If it is missing, the Toolbox's own table
fills in (section 8). 1.0.x ignores it.

`soon` (optional, 2026-12-23; missing = false): the program is shown, but in the place of "Get" stands "Coming soon", and the agent does not get
it either. For one whose repo is still private or has no release. To release it: make the repo public, publish the release, then take
`soon` out here and sign the list again. No new Toolbox is needed for that. An older Toolbox ignores the field and says that there is no release.

`toolbox/tests/programs.json` is a copy for the tests and their pictures, as the list is for the first release.

### 15.6 Signed releases

- **Algorithm**: Ed25519 (`ed25519-dalek`). Signed is the zip file's exact bytes.
- **Private key**: 32-byte seed, base64, in `%USERPROFILE%\.windows-toolbox\release-key` – outside every repo.
  Backed up by hand. A small binary `sign` in this repo's workspace (`sign\`) creates the key once and signs files;
  `release.ps1` of every repo calls it: `sign key` shows the public key (and creates the private one the first
  time – an existing but unreadable key file is an error, never a reason for a new key), `sign pack <dist> <zip>`
  packs the folder without `data\` and writes `<zip>.sig`, `sign file <file>` writes `<file>.sig` (for
  `programs.json`), `sign notices <program> <file>` writes the licences of everything in the exe
  (from `cargo tree`, so without what only the tests use; the libraries used directly stand first). The key was created on 2026-11-16; its public half is `kit::UPDATE_KEY`.
- **Public key**: base64 of the 32 bytes, `update_key` in the manifest (kit programs: a constant in the kit).
- **Release assets**: `<id>-<version>.zip` and `<id>-<version>.zip.sig` (base64 of the 64-byte signature),
  release tag `v<version>`. The zip holds the exe, `program.json` and what else the program
  needs, README, `Liesmich.txt`, LICENSE and `THIRD-PARTY-NOTICES.txt`, without a folder around them: an update looks for `program.json` at the top.
- **Check**: an update is installed only if the signature fits the `update_key` of the **installed** version; a
  first install from "Get programs" checks against the key in the signed `programs.json`, which itself is checked
  against the key compiled into the Toolbox. No key rotation: a lost key means one manual download (section 9).

### 15.7 Kit modules – public functions

Every module below exists in `kit\src\` in this form.

| Module | Public functions |
|---|---|
| `lib` | `PROTOCOL` · `UPDATE_KEY` (15.6) · `Meta { id, version, dist, manifest }` · `meta!()` – the program's facts from its `Cargo.toml`, through its build script |
| `app` | `trait Program { type Settings; const META; const SECRETS – settings that stand encrypted in the file (`secret`); fn page(&self, &mut page::Builder, &Settings); fn status(&self, running: bool) -> Status; fn tray(&self) -> Tray; fn applied(&mut self, &Settings); fn action(&mut self, &str, &mut Settings) -> Option<String> – may change settings, which are then applied and saved like after a `set`; fn arranged(&mut self, order: &[usize], &mut Settings) – the live displays were dragged, `order` left to right, may change settings the same way; fn show(&mut self) – a second start, a click on a live display; without one of its own the settings: `open_in_toolbox`, else the own window (4.4); called with the runtime locked, so it must neither use the `Runtime` nor wait for the user; fn shutdown(&mut self) }` · `run(program, worker)` – role, single instance, pipe, settings, delayed saving, the program's **own tray icons** while its workers run, with and without a Toolbox (section 6: the line, its live displays, its menu, Settings – the page in the running Toolbox, else in the own window (4.4) –, Start with Windows, Check for updates, Quit), `autostart::repair` and `update::clean_up` at start, `AFTER` (`--after <pid>`: wait for the old version first) · `Runtime::{changed, running, wait_running, with, update, look}` · `Runtime::page_shown()` – is the page shown somewhere; if not, say a result with `tell` · `Runtime::stop()` – the worker ends its work itself (a game whose window was closed): workers off, and the program ends once nobody looks at its page · `Runtime::sleep(time)` – a worker's pause that a `set`, an action, Start or Stop end at once · `Runtime::nudge()` ends it from another thread · `Runtime::news() -> News`, `News::wait(time)` – the same news for a thread that is not the worker · `open_in_toolbox(id) -> bool` – whether a Toolbox was told, not whether it knows the program · `init(&meta)` – first thing in every exe: application id, data folder, a panic → a block in the log (section 5), and the two classic mistakes (`wrong_place(folder, data)`: zip preview, no write access – a message and exit) · `data_dir()` · `program_dir()` · `log(msg)` · `message_box(title, text, error)` · `tell(title, text, error)` – the same on a thread of its own · `confirm(title, text) -> bool` (Yes/No) · `Look { language, theme, zoom }` · `thread(name, f)` – a thread with a name, which the log gives with a panic · `BY` (`--by toolbox`, `crash`, `program`: who starts it), `how_started(args)` – for the line of the start · `WORKERS_OFF`, `PAGE_WINDOW` · `data_dir_variable(id)` for tests |
| `file` | `read(path)` – tries a locked file again for up to 2 s · `write(path, bytes)` – written aside, on the disk, then renamed; that is tried again for up to 2 s while something holds the file · `put_aside(path, why)` – an unreadable file becomes `<name>.broken-<time>.json` · `local_time()` – `2026-12-22 19:31` |
| `settings` | `Settings::<T>::load(path)` – missing fields default, invalid ones fall back one by one, unknown ones kept; a file that cannot be read gives the defaults and is put aside by the next `.save()`, never overwritten · `.value` · `.existed` · `.save()` (`file::write`) · `extra(key)` / `set_extra(key, value)` – a value next to the struct's fields · `reveal(keys)` – these text fields are encrypted in the file from now on |
| `secret` | `protect(text)`, `unprotect(text)`, `is_protected(text)` – DPAPI, for this Windows account; written as `dpapi:<base64>`. Old plain text is read as it is |
| `page` | `Page { blocks, icon }` · `Block` (15.2) · `ActionButton`, `ButtonLook` – the buttons of the block `buttons`, `Button` – that of an entry's row · `Builder::{section, section_closed, tab, text, status, switch, slider, choice, choice_marked, choice_pictures, entry, secret, buttons, tiles, screen, list, finish}` · `ListBuilder::{group, sort, empty, add, item, item_renamed}` · `ButtonRow::{button, primary, danger, link, ask}` – `danger` and `ask` with a question · `apply_set(&settings, key, value) -> Result<T, String>` · `lookup(&value, key)` – a key may be a path (`games.0.zone`, 15.2) · `check_keys::<Settings>(page)` for the test, `check_keys_with(&settings, page)` for a page whose keys point into a list |
| `proto` | `Command`, `State`, `Status`, `Health`, `Tray`, `MenuEntry`, `Live`, `ToolboxHello`, `Want`, `AgentCommand`, `PROTOCOL`, `KIT_UPDATE` (`kit.update`), `KIT_ICON_ON`, `KIT_ICON_OFF` (`kit.icon.on`, `kit.icon.off`; 15.1) – the messages of 15.1 as serde types |
| `ipc` | `pipe_name(id)` · `Server::bind(id)` (`AlreadyExists` = runs already) · `Server::bind_with_admins(id)` – administrators may connect, too (the helper of `setup`) · `Server::accept()` · `connect(id)` · `connect_wait(id, timeout)` · `exists(id)` · `Conn::{send, send_line, read, read_line, server_pid, close}` – `server_pid`: which process serves the pipe, as Windows knows it · `TOOLBOX` · `sandbox()` |
| `ui` | **Look**: `theme(ctx, theme, zoom)` · `theme_with(ctx, theme, zoom, Density)` · `THEMES` · `ACCENT`, `GOOD`, `WARN`, `BAD`, for a light ground `ACCENT_ON_LIGHT`, `GOOD_ON_LIGHT`, `WARN_ON_LIGHT`, `BAD_ON_LIGHT` · `accent(ui)`, `good`, `warn`, `bad`, `muted`, `health_color(ui, Health)` · the grounds `card_fill(ui)`, `side_fill`, `chosen_fill`, `notice_bad_fill`, `notice_info_fill`, `notice_warn_fill`, `primary_fill`, `primary_hover_fill`, `danger_fill`, `danger_hover_fill`, `danger_border`, `switch_off_fill`, `switch_on_fill` · **Widgets** (section 7): `toggle(ui, &mut on, label)` · `button(ui, label, Rank)` · `status_line(ui, Shape, Tone, text)` · `notice(ui, Tone, text, add)` / `notice_with(ui, Tone, text, details, add)` · `more_menu(ui, add)` · `ask(ctx, &Question) -> Option<bool>` – call it in every frame until it answers · `tab_bar(ui, labels, chosen)` · `segmented(ui, salt, choices, chosen)` · `section(ui, title, salt, add)` / `section_folded(…, open, add)` · `bar_button(ui, text, chosen)` (unused, section 7) · `heading(ui, text)`, `hint(ui, text)`, `caption(ui, text)` / `caption_galley` · `program_icon_tile(ui, id, name, exe, stamp, side)` – reads the icon on a thread of its own; `load_icons_directly(ctx)` for tests · **Keyboard**: `focus_frame(ctx)` · `page_scroll(ui, add)` · **Frame** (4.4; under its own name `ui::frame::…`): `describe(&Facts, Host) -> Frame` – what is to be shown, as data · `show(ui, &Facts, Host) -> Vec<Event>` – draws it and says what the user wants; `Remove` comes after yes · `Facts` (`Default`: a stopped kit program), `Paths`, `Host`, `Kind`, `Run`, `Autostart`, `PageState`, `Event`; `Frame { status, note, main, menu, notices, switches }` with `Status::line()` · **Page**: `PageView::show(ui, &Page) -> Vec<Command>` – inside `push_id(<the program's id>)` · `PageView::leave() -> Vec<Command>` – before another page is shown or the window closes: what was typed and not sent yet · **Messages**: `Toast::{show, ui}` · `link_target(&response, target)` / `hovered_target(ctx)` – the bottom bar · **Window**: `viewport(title)` – how every window starts out · `viewport_remembered(title, size, file) -> (ViewportBuilder, WindowPlace)` – where it was closed, else in the corner · `WindowPlace::settle(ctx)` once it exists, `::note(ctx)` in every `App::logic`, `::write()` in `App::on_exit` · `viewport_in_corner(title, size)` / `bottom_right(size)` – at the bottom right of the screen the mouse is on · `system_scale()` · `work_area(x, y)` · `use_program_icon()` · `no_window(title, error)` – the message when OpenGL is missing |
| `icon` | `exe_icon(path, px) -> Option<Vec<u8>>` – the icon in an exe as `px`×`px` RGBA, `None` if it has none; the exe is only mapped as data, a damaged file does no harm. Reads the file, so not for the thread that draws |
| `tray` | `create(handler) -> Waker` · `run_loop()` · `Tray::{set_icon(uid, Icon, tip), remove_icon, notify(uid, &Notification), quit}` – setting what an icon shows already costs nothing · `Tray::left(uid)` – where an icon stands in the taskbar (`None` in the overflow) · `Icon::{Program, Text(text, color, stripe), Logo(text, color), Marked(Mark)}` · `Mark::{News, Problem}` – a blue dot, a red triangle in the corner · `program_icon(size)` · `text_icon(text, color, stripe)` · `logo_icon(text, color)` – the program's icon small with one character beside it · `health_color(Health)` – the colour of a live display (not that of `ui`) · `Event::{LeftClick(uid), Menu, Chosen, Wake, Notified, EndSession}` (`Notified`: a click on a notification; Windows ends the session – save now), `Item` · `forget(uid)` – removes an icon at once from any thread, for a process about to end (otherwise it stays until the mouse passes over it) |
| `notify` | `Notification { title, text, warning }` – for `Tray::notify` · `seen_now()` – would Windows show one now, or does a game fill the screen · `insist(title, text) -> bool` – a message box above everything that does not take the keyboard, one at a time; waits until it is closed (section 6) |
| `process` | `Process::{open(pid), pid, wait(timeout), exit_code, exe, end}` – a process that is held, so its id cannot pass to another one · `start(exe, args) -> Process` / `spawn(exe, args) -> pid` – without a console window · `windows_ends()` – Windows is shutting down or logging off · `open(target)` – a file, a folder, an address · `copy_text(text)` – the clipboard, for a page's "Copy" button · `wait_exit(pid, timeout)` · `running(exe) -> pids` · `runs_from(pid, exe) -> Option<bool>` – does it run from this file, or from one that was renamed aside (section 5); a junction on the way does not count · `quote(arg)` · `run_task(name)` – a scheduled task, through `schtasks /run` (M4) · `efficiency_mode(on)` – Windows 11's efficiency mode and idle priority for this process (M4) |
| `i18n` | `t!("id")`, `t!("id", name = value)` · `texts!()` – loads the program's `assets\i18n.json` · `LANGUAGES` · `set_language(lang)` · `language()` · `system_language()` · `check_ids(crate_dir)` for the test |
| `manifest` | `Manifest::parse(json)` · `Manifest::read(folder)` (`dist\program.json`, else `program.json`) · `Manifest::find(folder)` – the folder or one level below it · `Manifest::kind() -> Kit/Exe` · `Manifest::is_script()` – an old file with `run` (15.3) · `Text::{get(lang), key(), is_empty()}` |
| `build` | `build::manifest()` for `build.rs` (15.4): `program.json`, the facts for `meta!()`, and the resource with icon, name and version – written by hand as a `.res` file, so no resource compiler has to be installed; in a release build also the map of the exe (section 5) |
| `autostart` | `read(id) -> Entry { state, target }` · `state(id) -> Off/On/DisabledByWindows` – also reads Windows' "switched off" note · `set(id, Some(exe) / None)` – `Some` switches a disabled entry back on · `repair(id, exe)` – re-points an entry whose exe no longer exists (moved folder), leaves one whose exe exists alone · `all()` – the ids of every `WindowsToolbox.<id>` entry (Clean up) · `ARGUMENT` (`--autostart`: started by Windows, no window) · direct registry calls in HKCU, no PowerShell |
| `http` | `get(url, headers, limit)` · `post_form(url, fields, limit)` · `Response::{status, body, ok(), text()}` · `encode(s)` – through WinHTTP (part of Windows: no crate, the PC's proxy and certificates); `https://` only, fixed user agent `windows-toolbox`, nothing about the user or the PC sent along |
| `window` | (feature `window`) `run(&Meta, &Look)` – the program's settings page in a window of its own, in the frame of 4.4 (`Host::Alone`), a second process started with `app::PAGE_WINDOW`; it remembers its place in `data\window.json` (section 7) |
| `update` | `latest(repository, id) -> Option<Release { version, zip: Option, signature: Option, notes }>` – a release without our two files still tells its version · `notes(description, version)`, `shortened(text, most)` · `download(release, key)` – checks the signature before anything else · `install(zip, folder, id, newer_than) -> Manifest` – the manifest inside the signed zip must name `id` and a newer version; names outside the folder or in `data\` refused; unpacked aside first, files in use put aside, a failed swap undone · `reinstall(zip, folder, id, installed)` – the same for "Download again": the installed version is allowed once more, an older one is not · `clean_up(folder)` – what an update put aside · `developer_copy(home)` – own builds are not updated · `verify`, `compare_versions`, `base64_encode/decode`, `zip::{write, read}` (stored + deflate, `miniz_oxide`) · `KEY` |
| `setup` | `plan(Plan { id, steps, description })` – once at the start of `main`, before `app::init` · `Step::{Winget { id, name, version, service }, Download { name, version, url, sha256, into }, Copy { file, into, sha256 }, Task { run }}` · `Step::name()` · `done(id, &step) -> Done::{Yes, No, Outdated}` · `pending(id, &steps)` · `present(id)` – task or protected folder there · `run()` – downloads, then one admin prompt · `remove(id)` · `remove_all(&ids)` – Clean up / Uninstall all · `installed() -> ids` · `protected_root()`, `protected_dir(id)`, `task_name(id)` · `service_exists(name)` · `HELPER` (`--kit-setup`) · `ROOT_VARIABLE` for tests (section 9) |

**Crates used in M0** (looked up 2026-11-15): `eframe` / `egui` 0.37.0 (features in section 7),
`egui_system_font_provider` 0.37.0 (through eframe's `system_fonts`), `windows-sys` 0.61.2, `serde` 1.0.229,
`serde_json` 1.0.154; Rust 1.99.0, edition 2024. Added in M1 (looked up 2026-11-16): `rfd` 0.18.0 – the folder
dialog of **Add program…**; only the Toolbox uses it. Added ahead of M3 (looked up 2026-11-16): `ed25519-dalek`
3.0.0 (signatures; the kit checks, `sign` signs), `miniz_oxide` 0.9.1 (deflate in release zips), `getrandom` 0.4.3
(only `sign`, for the key). No HTTPS crate: `kit::http` uses WinHTTP. Added in M6 (2026-11-22): `windows` 0.62.2 in
the Toolbox only, for the Start menu shortcut (COM) – eframe already depended on it, so nothing new is compiled
but its COM parts. `sha2` 0.11.1 (2026-11-24) for `setup`: the SHA-256 of what it downloads. Only for tests
(2026-12-22): `egui_kittest` 0.37.0 in the Toolbox (pictures and clicks, section 13).

### 15.8 Exported settings

One zip, written by Settings → Export (`toolbox\src\backup.rs`), read by Settings → Import:

```
windows-toolbox-settings.json      {"version": "<Toolbox version>", "programs": [{"id": "screen_zones", "name": {…}}],
                                    "without_logins": true}   only if logins were left behind (added 2026-12-23)
toolbox/settings.json              the Toolbox's data\settings.json as it was saved
programs/<id>/<path>               every file in each listed program's data\ (next to its exe), subfolders kept – without logs
                                   (log.txt, log.old.txt, *.log) and *.tmp; only programs whose data\ holds a file
```

Import: from the Toolbox's file it takes language, colours, size and the switches (`restart_after_crash`, `update_check`, `notify_…`); its list of folders is
added to the list here as far as the folders exist (relative ones resolved from this Toolbox's folder). A program's
file is put back only if that program is on the list (after that addition) – by id, so it does not matter where its
folder lies. A program's files are written into its `data\` (each aside first, then renamed); files there that are not
in the zip stay. Ids outside `[a-z0-9_]+`, a `settings.json` that is no JSON object and zips without the index are
refused; a path with `..`, `\`, `:` or an empty part is skipped. A zip of 2.1.0 (only `settings.json` per program) has
the same layout and is read as before. What an older zip holds of a script is left out, as of every program that is not on the
list (4.2). `data\recent.json`, `data\updates.json` and `data\window.json` of the Toolbox are not in the zip.

**Logins stay behind** (2026-12-23) unless "Take logins along" is ticked for this export; the tick is not remembered. `known::logins` says
which they are: Discord Plus' `login.json` and the key `client_secret` in its settings. Files put aside as unreadable (`*.broken-*`) and a
`settings.json` that cannot be read stay behind with them, they may hold the same. An import never takes away a login that is here and
not in the zip. Until
2.1.0 only `settings.json` went along; looking at a reinstall on 2026-11-22 showed what that would lose: Steam
Shortcuts' backups, the Hardware Monitor's fan curves and energy history, Discord Plus' login, Cube Game's profile.

