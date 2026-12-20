Unpack the zip anywhere – a folder of its own, not inside *Program Files* – and double-click `Toolbox.exe`. Your
settings go into `data\` next to it. Programs come with one click under **Get programs** in the Toolbox, or with
**Add program…** from a folder you unpacked yourself.

The `.exe` is not signed (signing costs money). Windows SmartScreen may therefore warn once at the first start:
*More info → Run anyway*. Updates that the Toolbox downloads afterwards are checked against its own signature and
do not ask.

## New in 1.0.1

- **Programs draw their own taskbar icons**, with and without the Toolbox – so they stay where you dragged them
  instead of changing hands whenever the Toolbox starts or quits. Programs of an older version are drawn by the
  Toolbox as before. New windows open at the bottom right of the screen the mouse is on.
- **A program's settings without the Toolbox:** "Settings" in a program's tray menu opens its page in a window of
  its own when no Toolbox runs (programs that support it, e.g. the Hardware Monitor 1.0.3).
- **Your settings are never lost:** a settings file that is locked or broken at the start is put aside instead of
  being overwritten with the defaults; files are only put in place once they are really on the disk.
- **Quit and a Windows shutdown wait** until a program has saved its work.
- **A new version is loaded right away:** Start, or restarting the Toolbox, replaces a program that still runs an
  older version.
- **Get programs** lists Multiclaude.
- Pages can show tiles, a screen with its areas, choices with pictures and lists whose entries can be renamed (for
  the Screen Zones dashboard).
