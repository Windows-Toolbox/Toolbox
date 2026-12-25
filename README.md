# Windows Toolbox

One window for a collection of small Windows programs: get them with one click, start and stop them, see how they are doing,
change their settings, let them start with Windows. Every program also runs without the Toolbox.

## The programs

| Program | Repo | What it does |
|---|---|---|
| **Hardware Monitor** | [Hardware-Monitor](https://github.com/Windows-Toolbox/Hardware-Monitor) | CPU and GPU temperature in the taskbar, a window with all hardware values, power consumption with costs, fan curves, drive health, privacy mode. |
| **Discord Plus** | *coming soon* | Extensions for Discord – so far the call status: shows "In a call" while you are in a call or voice chat, for friends without access to the server or call as well |
| **Screen Zones** | [Screen-Zones](https://github.com/Windows-Toolbox/Screen-Zones) | Puts games and programs borderless into a fixed zone of the screen (16:9 left/middle/right, 21:9, halves, whole screen or an aspect ratio of your own) and keeps them there – one entry per game, at every start |
| **Steam Shortcuts** | *coming soon* | Adds games and programs to Steam (so the Steam Controller works in them) and points desktop icons at Steam – and back |
| **Cube Game** | [Cube-Game](https://github.com/Windows-Toolbox/Cube-Game) | Arena shooter: the game window keeps shrinking, shots against its edges push them back out (WASD + mouse) |
| **Multiclaude** | *coming soon* | Switches with one click which Claude subscription the next `claude` in any terminal starts with; the tray shows the Claude logo with the active account's number, a click goes to the next account |
| **Last Bastion** | *coming soon* | Real-time strategy game |

## Install

1. Download `toolbox-<version>.zip` from the [releases page](https://github.com/Windows-Toolbox/Toolbox/releases/latest).
2. Unpack it into a folder of its own that can stay, for example `C:\Tools\Toolbox` – not into *Program Files*, and do not start
   it from inside the zip.
3. Double-click `Toolbox.exe`. Then choose **Get programs** and get what you like.

**"Windows protected your PC"?** The exe is not signed, because a signature costs money every year. So Windows may warn at the
first start: *More info → Run anyway*. What the Toolbox downloads afterwards – programs and updates – is checked against the
developer's own key.

**Needs** Windows 11, 64 bit. Windows 10 should work but has not been tested, nor have virtual PCs and remote desktops. Nothing else
has to be installed. If **Smart App Control** is on in Windows 11, it may block the programs, because they are not signed.

## Kurz auf Deutsch

Ein Fenster für eine Sammlung kleiner Windows-Programme: mit einem Klick holen, starten, stoppen, einstellen und mit Windows starten
lassen. Jedes Programm läuft auch ohne die Toolbox. Alles gibt es auf Deutsch (nur Cube Game selbst ist auf Englisch), die Sprache stellst du in den Einstellungen ein.

1. `toolbox-<Version>.zip` von der [Release-Seite](https://github.com/Windows-Toolbox/Toolbox/releases/latest) laden.
2. In einen eigenen Ordner entpacken, der bleiben kann, zum Beispiel `C:\Tools\Toolbox` (nicht unter *Programme*).
3. `Toolbox.exe` doppelklicken und **Programme holen** wählen. Warnt Windows beim ersten Start: *Weitere Informationen → Trotzdem ausführen*.

Zum Entfernen: **Einstellungen → Aufräumen und deinstallieren → Alles deinstallieren…**, danach den Ordner löschen.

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
- **Icon in the taskbar**: switched off, the program shows no icon and no numbers there and still keeps running,
- **Update** (in the ⋯ menu) for a program whose manifest names its repository: asks GitHub, loads a newer release only,
  checks its signature, swaps the files (`data\` stays as it is) and starts the program again if it ran. A copy you build
  yourself shows "Built here – a new version comes with build.ps1" instead.

A kit program's page shows its settings; a change takes effect in the running program at once. A stopped program
can be configured as well: the Toolbox starts it without its work, only to show the page, and it ends again when
the page is left. A long page may have tabs, and a red button that
deletes something asks first. Everything can be reached with Tab; a frame shows where you are.

**A double-click on a program that already runs** opens its settings – in the Toolbox if it runs, else in a small window
of the program's own (a program with a window of its own, like the Hardware Monitor, opens that instead). That small window
has the same frame as in the Toolbox, and a last row for language, colours and size.

**The tray icon**: a left click opens the window; the right-click menu says first what is wrong ("▲ … crashed – start again") and
whether there are updates, then lists the running programs in their groups, each
with its status and its own entries (Start, Stop, Restart, Settings, whatever the program adds), the others under **More**, and at the end
**Quit ▸ Only the Toolbox · Toolbox and all programs · Restart the Toolbox**. The icon gets a red triangle when something went wrong while the window was closed, and a blue dot when an update is known. A running program also
shows icons of its own, with and without the Toolbox – its live displays (the temperatures) or its symbol. Windows 11 hides new icons in the
overflow (`^`) – the settings explain how to show it and have a button for the Windows settings page. Each program's icon can be switched
off on its page, the Toolbox's own in the settings; a double-click on the exe then opens the window.

**Get programs**: the signed list in this repo, `programs.json`, loaded from GitHub when you open the page. It says what a program
needs before you get it (Steam, Discord, admin rights once …). "Get" installs a program into `programs\<id>\` next to
`Toolbox.exe`; a program that is not released yet says "Coming soon" there. **Update all** brings every program up to date, one after the other.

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
  list keeps in its `data\` (settings, backups, saves – no logs). Logins (Discord Plus) stay behind unless you tick **Take logins along**: they are
  encrypted for your Windows account on this PC, so taking them along only helps if you import them here again. *Import…* shows first what it will take
  over, then puts it back (a running program restarts for it).
- **Help and privacy**: what goes online and what does not (the Toolbox sends nothing about you); *Copy diagnosis…* shows versions,
  states and the last lines of the logs with names and addresses replaced, to copy when you ask somebody for help; *Report a problem*
  opens the form on GitHub.
- **Clean up and uninstall**: everything the Toolbox and its programs put into Windows is named `WindowsToolbox`.
  *Clean up…* lists what belongs to no program any more (a program whose folder was deleted) and removes it after a
  click; *Uninstall all…* lists everything, removes it, ends every program and the Toolbox, then says
  which folders you can now simply delete and opens the Toolbox's. Only the driver PawnIO stays (see Uninstall).

**Two copies of one program**: a program is known by its `id`, and only one copy of it can be on the list. Adding a
second one (your own build next to a release) asks which of the two to keep. If a copy from another folder runs, the
Toolbox leaves it alone.

**Two copies of the Toolbox**: only one can run. If you start one from another folder, a message says which one is running,
and then that one's window opens.

**Your data**: `data\settings.json` (look, language, the list of program folders), `data\window.json` (where
the window stood), `data\recent.json` (the last messages and crashes), `data\updates.json` (what is known about newer versions) and `data\log.txt`. The folders are remembered relative to the Toolbox where possible, so
moving everything together keeps the list valid. Every program keeps its own settings in its own `data\`;
Settings → Back up settings takes all of them along in one zip, except for logins.

## Uninstall

Settings → **Clean up and uninstall** → **Uninstall all…** shows everything the Toolbox and its programs put into Windows, removes it,
and says which folders you can delete then. Nothing else stays, except for a driver a program needed (the Hardware Monitor's PawnIO):
remove that in the Windows settings under *Apps*.

## More

| File | For | What is in it |
|---|---|---|
| [README.md](https://github.com/Windows-Toolbox/Toolbox/blob/main/README.md) | Users | What it can do, how to install and remove it |
| [CHANGELOG.md](https://github.com/Windows-Toolbox/Toolbox/blob/main/CHANGELOG.md) | Users | What is new in each version; the section of a version also goes into the text of its release |
| [RELEASE.md](https://github.com/Windows-Toolbox/Toolbox/blob/main/RELEASE.md) | Users | The installation text that stands on every release page |
| [SECURITY.md](https://github.com/Windows-Toolbox/Toolbox/blob/main/SECURITY.md) | Careful users | What it changes on your PC, where it goes online, how to report a security problem |
| [DEVELOPING.md](https://github.com/Windows-Toolbox/Toolbox/blob/main/DEVELOPING.md) | Developers | Building, testing, writing a program for it |
| [DESIGN.md](https://github.com/Windows-Toolbox/Toolbox/blob/main/DESIGN.md) | Developers | Why everything is built the way it is, and the fixed formats for all programs |
| [LICENSE](https://github.com/Windows-Toolbox/Toolbox/blob/main/LICENSE) | Everybody | MIT: anyone may use the code, without warranty. The licences of the libraries used are in `THIRD-PARTY-NOTICES.txt` in the zip |
