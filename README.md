# Windows Toolbox

One window for a collection of small Windows programs: start and stop them, see their status,
change their settings, let them start with Windows. Every program lives in a git repo of its own and runs without
the Toolbox as well; the Toolbox lists, starts and shows them – like Steam does with games.

This repo holds the Toolbox, the library the programs share (`toolbox-kit`) and the tools around them. What is
planned next stands in [DESIGN.md](DESIGN.md); this file describes what exists today.

## The programs

| Program | Repo | What it does | Kind |
|---|---|---|---|
| **Hardware Monitor** | [Hardware-Monitor](https://github.com/Windows-Toolbox/Hardware-Monitor) | CPU and GPU temperature in the taskbar, a window with all hardware values, power consumption with costs, fan curves, drive health, privacy mode. | kit program |
| **Discord Plus** | [Discord-Plus](https://github.com/Windows-Toolbox/Discord-Plus) | Extensions for Discord – so far the call status: shows "In a call" while you are in a call or voice chat, for friends without access to the server or call as well | kit program |
| **Screen Zones** | [Screen-Zones](https://github.com/Windows-Toolbox/Screen-Zones) | Puts games and programs borderless into a fixed zone of the screen (16:9 left/centre/right, 21:9, halves) and keeps them there – one entry per game, at every start | kit program |
| **Steam Shortcuts** | [Steam-Shortcuts](https://github.com/Windows-Toolbox/Steam-Shortcuts) | Adds games and programs to Steam (so the Steam Controller works in them) and points desktop icons at Steam – and back | kit program |
| **Cube Game** | [Cube-Game](https://github.com/Windows-Toolbox/Cube-Game) | Arena shooter: the game window keeps shrinking, shots against its edges push them back out (WASD + mouse) | kit program |
| **Multiclaude** | [Multiclaude](https://github.com/Windows-Toolbox/Multiclaude) | Switches with one click which Claude subscription the next `claude` in any terminal starts with; the tray shows the Claude logo with the active account's number, a click goes to the next account | kit program |
| **Last Bastion** | [Last-Bastion](https://github.com/Windows-Toolbox/Last-Bastion) | Real-time strategy game; only its `program.json` ties it to the Toolbox | external exe |

Each program's README describes how to set it up, use it and how it works.

## Getting started

**From a release**: download `toolbox-<version>.zip` from the
[releases](https://github.com/Windows-Toolbox/Toolbox/releases), unpack it into a folder of its own (not inside
*Program Files*) and double-click `Toolbox.exe`. The exe is not signed (that costs money), so Windows SmartScreen
may warn once at the first start: *More info → Run anyway*. Programs then come with one click under **Get
programs**; updates with **Update** – both checked against the release key. The first start shows a short welcome; it
goes with **Got it**. Choose a folder that stays, for example `C:\Tools`: if the Toolbox lies in Downloads, Documents, on
the desktop or in OneDrive, the welcome says so.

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

Nothing needs to be installed besides: no Python, no runtime, no setup program. The Visual C++ runtime is linked
into every exe.

## Using the Toolbox

**The window** has a bar at the left with every place to go: the **Overview**, the programs in the groups Tools, Games and
Extras (each with its icon and what it is doing), and at the bottom **Get programs** and **Settings**. The chosen place
stands beside it. The window opens on the Overview.

**The Overview** first shows what needs attention, if anything does – a program that crashed, one that is not well, a folder
that is gone, one that could not be stopped – and then a card for every program with its status, its main button and "Page ›".
Below, **Recently** lists the last messages, so none is missed while the window is closed; **Clear** empties it.

**A program's page** has the same frame around it for all programs:

- its status (running, not running, crashed – a program whose connection broke off without saying goodbye) with the
  program's own words,
- one **main button**: **Start** (or the program's own word, "Play") – while it runs **Stop**, or **Open** if the program has a
  window of its own; after a crash **Restart**. If a program does not start or does not stop, a message says so,
- **End by force** if a program does not react to being stopped – what it has not saved is lost,
- **Download again** if its exe is gone, for example because a virus scanner took it; its settings stay,
- **Last crash** with date and time, for 14 days,
- the **⋯ menu** with the rest: Stop, Restart, **Open folder**, **Open log**, **Open settings file**, **README**, Update, and
  **Remove from the list …**, which asks first (the folder stays untouched, and a running program keeps running),
- **Start with Windows** for programs that keep running in the background – off until switched on. If Windows has
  switched the entry off (Task Manager → Startup) or another copy of the program starts with Windows, the page says
  so; switching on makes Windows start this copy,
- **Restart after a crash** for the same programs – off until switched on; at most three times in ten minutes, then
  the Toolbox gives up and says so,
- **Update** (in the ⋯ menu) for a program whose manifest names its repository: asks GitHub, loads a newer release only,
  checks its signature, swaps the files (`data\` stays as it is) and starts the program again if it ran. A copy you build
  yourself shows "built here – run build.ps1" instead.

A kit program's page shows its settings; a change takes effect in the running program at once. A stopped program
can be configured as well: the Toolbox starts it without its work, only to show the page, and it ends again when
the page is left. A long page may have tabs, and a red button that
deletes something asks first. Everything can be reached with Tab; a frame shows where you are.

**A double-click on a program that already runs** opens its settings – in the Toolbox if it runs, else in a small window
of the program's own (a program with a window of its own, like the Hardware Monitor, opens that instead). That small window
has the same frame as in the Toolbox, and a last row for language, colours and size. Programs learn this with their next
version.

**The tray icon**: a left click opens the window; the right-click menu says first what is wrong ("▲ … crashed – start again") and
whether there are updates, then lists the running programs in their groups, each
with its status and its own entries (Start, Stop, Restart, Settings, whatever the program adds), the others under **More**, and at the end
**Quit ▸ Only the Toolbox · Toolbox and all programs · Restart the Toolbox**. The icon gets a red triangle when something went wrong while the window was closed, and a blue dot when an update is known. A running program also
shows icons of its own, with and without the Toolbox – its live displays (the temperatures) or its symbol. Windows 11 hides new icons in the
overflow (`^`) – the settings explain how to show it and have a button for the Windows settings page.

**Get programs**: the signed list in this repo, `programs.json`, loaded from GitHub when you open the page. It says what a program
needs before you get it (Steam, Discord, admin rights once …). "Get" installs a program into `programs\<id>\` next to
`Toolbox.exe`; **Update all** brings every program up to date, one after the other.

**Updates**: nothing asks for updates by itself unless you switch on **Look for updates** (Settings → Start and updates). Then the Toolbox
looks when it starts, when you open its window again and once a day, and shows a blue dot and what is new; it installs nothing before you click.
**Check now** does it once.

**Notifications** (Settings → Notifications) are all off until switched on: the answer to a click in the tray menu, alarms (the Hardware
Monitor reports red for several seconds – this one also comes up in a game –, or a program crashed too often), and the crashes and
restarts of each program.

**Settings**: colours (dark, light, like Windows – a new installation starts like Windows), language (German, English), size
(also Ctrl + mouse wheel); for the Toolbox itself **Start the Toolbox with Windows** (only the tray icon), **Show in the Start
menu**, **Update the Toolbox**, **Restart** and **Quit**; and, folded under **For developers**, **Add program…** with the folders of
all programs on the list. Language, colours and size are handed to every running kit program, so their own windows look the
same. You can simply close the window – the Toolbox and the programs keep running. It opens again where you closed it, in
the same size. Also there:

- **Back up settings**: *Export…* writes one zip with the settings of the Toolbox and everything every program on the
  list keeps in its `data\` (settings, backups, saves – no logs). Logins (Discord Plus) stay behind unless you tick **Take logins along** – then do
  not pass the file on. *Import…* shows first what it will take
  over, then puts it back (a running program restarts for it).
- **Help and privacy**: what goes online and what does not (the Toolbox sends nothing about you); *Copy diagnosis…* shows versions,
  states and the last lines of the logs with names and addresses replaced, to copy when you ask somebody for help; *Report a problem*
  opens the form on GitHub.
- **Clean up and uninstall**: everything the Toolbox and its programs put into Windows is named `WindowsToolbox`.
  *Clean up…* lists what belongs to no program any more (a program whose folder was deleted) and removes it after a
  click; *Uninstall all…* lists everything, removes it, ends every program and the Toolbox, then says
  which folders you can now simply delete and opens the Toolbox's. What a program set up with admin rights itself (the Hardware Monitor's task, PawnIO) stays.

**Two copies of one program**: a program is known by its `id`, and only one copy of it can be on the list. Adding a
second one (your own build next to a release) asks which of the two to keep. If a copy from another folder runs, the
Toolbox leaves it alone.

**Two copies of the Toolbox**: only one can run. If you start one from another folder, a message says which one is running,
and then that one's window opens.

**Your data**: `dist\data\settings.json` (look, language, the list of program folders), `dist\data\window.json` (where
the window stood), `dist\data\recent.json` (the last messages and crashes), `dist\data\updates.json` (what is known about newer versions) and `dist\data\log.txt`. The folders are remembered relative to the Toolbox where possible, so
moving everything together keeps the list valid. Every program keeps its own settings in its own `dist\data\`;
Settings → Back up settings takes all of them along in one zip, except for logins.

### Checklist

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
├─ release.ps1       a signed release of the Toolbox on GitHub (RELEASE.md: its text)
├─ programs.json     the list of "Get programs", with its signature programs.json.sig
├─ kit/              toolbox-kit, the library every program and the Toolbox share
├─ toolbox/          the Toolbox (src\: agent, window, list of programs; assets\: icon and texts)
├─ demo/             Kit Demo: the smallest kit program – the kit's tests talk to it
├─ sign/             the developer's signing tool behind every release.ps1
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

Programs publish signed releases with their own `release.ps1`: it builds, zips `dist\` without `data\`, signs the zip
with `sign` and publishes it on GitHub. The private key lies in `%USERPROFILE%\.windows-toolbox\release-key`, outside
every repo – keep it safe and backed up; whoever has it can release updates every installed program accepts. The
public key is compiled into the kit, so an update is only installed if it is signed with the key of the installed
version ([DESIGN.md 15.6](DESIGN.md#156-signed-releases)).

The `.exe` files themselves are not signed (signing costs money): Windows SmartScreen may warn once at the first
start of a downloaded program – *More info → Run anyway*.

## License

[MIT](LICENSE).
