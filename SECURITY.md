# Security

## What the Toolbox does to your PC

- **No admin rights.** The Toolbox itself never asks for them. A program that needs them for one thing asks once, when you click
  its **Set up** (today only the Hardware Monitor). The removal of what was set up that way asks once more.
- **Network.** The Toolbox goes online only to GitHub (`api.github.com`, `github.com`, `raw.githubusercontent.com` and the servers GitHub
  hands downloads out from): when you open **Get programs**, get or update something, click **Check now**, or if you switched on
  **Look for updates**. It sends nothing about you or your PC; GitHub sees your IP address, as with every website. What a
  program does online stands in the program's own SECURITY.md.
- **What it writes outside its folder:** the entries for "Start with Windows" (`HKCU\…\Run`, names beginning with `WindowsToolbox`)
  and the shortcut in the Start menu – both only if you switch them on. Settings → **Clean up and uninstall** lists and removes them.
- **What it keeps:** settings, window place, last messages and a log, in `data\` next to the exe.

## How it is protected

- **Downloads are signed.** Programs and updates are installed only if their Ed25519 signature fits: an update the key of the version
  you have, a new program the key in the signed list `programs.json`, and that list the key compiled into the Toolbox. Somebody who
  takes over the GitHub account cannot push an update without the private key.
- **Logins** that a program keeps are encrypted with Windows' own data protection (DPAPI) for your Windows account.
- **Programs talk through named pipes** that only your own Windows account can open. No port is open.
- **Admin rights** go through a short-lived helper with a fixed list of steps compiled into the program. What later runs with admin rights
  lies in `C:\Program Files\WindowsToolbox\`, where only administrators can write.

## Honest limits

- The exe files carry no Windows signature (it costs money every year), so Windows warns at the first start. For the first
  download you rely on GitHub and HTTPS.
- A program that already runs under your Windows account can do what you can do: read the settings, talk to the pipes, replace files in
  the Toolbox's folder. The Toolbox cannot protect against that.
- There is one release key. If it is lost, the next version has to be downloaded by hand once.

## Report a problem privately

Please do not open a public issue for a security problem. On GitHub, choose **Security → Report a vulnerability** in the
repo of the program it is about. Say what you did, what happened, and which version it was.
