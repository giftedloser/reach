<a href="https://loserlabs.dev/reach"><img src="apps/reach/assets/brand/card.webp" width="100%" alt="Reach: every remote desktop you have, one key away. Windows." /></a>

<p align="center">
  <img alt="Status: alpha" src="https://img.shields.io/badge/status-alpha-A9B8FF?style=flat-square&labelColor=0A0B0D">
  <a href="https://github.com/giftedloser/reach/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/giftedloser/reach?style=flat-square&label=release&color=A9B8FF&labelColor=0A0B0D"></a>
  <img alt="Platform: Windows" src="https://img.shields.io/badge/platform-Windows-A9B8FF?style=flat-square&labelColor=0A0B0D">
  <a href="LICENSE"><img alt="License: PolyForm Shield" src="https://img.shields.io/badge/license-PolyForm%20Shield-A9B8FF?style=flat-square&labelColor=0A0B0D"></a>
  <a href="https://loserlabs.dev/reach"><img alt="loserlabs.dev/reach" src="https://img.shields.io/badge/site-loserlabs.dev%2Freach-A9B8FF?style=flat-square&labelColor=0A0B0D"></a>
</p>

<p align="center">Part of Univrs, with <a href="https://github.com/giftedloser/orbit">Orbit</a> and <a href="https://github.com/giftedloser/moon">Moon</a>.</p>

<p align="center">
<img src="apps/reach/assets/screenshots/desktop-rail.png" width="49%" alt="Reach folded to its rail on the right edge of a night desktop">
<img src="apps/reach/assets/screenshots/desktop.png" width="49%" alt="Reach open on the right edge of a night desktop: pinned desktops and RemoteApps">
</p>

## Why Reach

Microsoft retired its Remote Desktop app and its RD feed support, and the Windows App that replaced it still doesn't support them. So I'm building the client I need.

Reach sits on the left or right edge of a display as a slim rail, and opens into a searchable library of desktops and RemoteApps. It shares Orbit's and Moon's interface: the same themes, controls, menus, settings card and dithered backdrop, with a shooting star for its scene and Starlight for its accent.

## What it does

- **The rail** reserves its strip of the screen like the taskbar, so maximized windows, Remote Desktop's included, stop at it. A fullscreen session covers it until it leaves fullscreen. Folded, it takes no keyboard: the open shortcut is the only key it answers to. Unplug its display and it moves to the main one, then back when that display returns.
- **Open and fold the panel** with one toggle: **Ctrl+Alt+R** from any app, or a click on the star and then on the button in its place. Resting the pointer on the rail opens it too. Type to search, use ↑ ↓ to choose, and press ↵ to connect or to switch to a session that's already open. Esc folds the dock and gives the keyboard back.
- **Connections** are desktops (an address, an optional RD Gateway) or RemoteApps (the publisher's `.rdp` file). Add them with **+**, import an existing `.rdp` file or drop it on the dock, or type an address and press ↵ to connect without saving. Right-click a connection for Connect, Edit, Pin, Duplicate, Copy address and Delete.
- **Groups**: right-click a group's name to edit it (its name and the connections in it), move it up or down, add a desktop to it, or fold them all. **+ > New group** makes one. Removing a group keeps its connections, under Other.
- **Credentials** are sign-ins you save once and tick for any number of connections, one at a time or everything set up for that account. A connection with none asks as Windows does. Passwords are kept in Windows Credential Manager, never in Reach's files. When a connection launches, Reach gives Remote Desktop its sign-in for that host, for this Windows session only (a generic entry, which Credential Guard allows). If you already keep a saved sign-in for that host, it's updated instead. A RemoteApp opens from a copy of its file with that user name, unless the publisher signed the user name.
- **Moving your library**: **+ > Import**, dropping the file on the dock, or Settings > Library imports a Reach library file or a backup exported from the older Reach 2 app (desktops, RemoteApps, pins, and tabs as groups), and exports yours. Passwords never travel; each credential asks for its password once.
- **The menu** (☰, or F10) has new connections, import and export, the dock's edge and display, and help. Right-click the title strip to choose which buttons it shows. The tray icon's menu has **Connect**, your pinned connections one click away.
- **Settings** (the sliders icon) has themes, accent and backdrop; the dock's edge, display, spacing, width and hover; what Remote Desktop is asked for (window size, displays, colour, connection quality, Windows keys, clipboard and devices, sound, unverified servers); the list's spacing and details; fonts; and shortcuts. Quit is under About and in the tray menu.

A running Remote Desktop window shows as **Open**. That means the window is open, not that the session connected: Windows handles the sign-in prompts and certificate checks.

<p align="center"><img src="apps/reach/assets/screenshots/desktop-settings.png" alt="Reach's Remote Desktop settings open on the right edge of the desktop: display, experience, devices and security"></p>

## Themes

Reach starts in its own theme: the near-black neutral Orbit and Moon use, with a Starlight accent. **Reach Blue** is a deep indigo and **Reach Light** is for daytime. **Follow Windows** switches between Reach and Reach Light with the system.

<p align="center">
<img src="apps/reach/assets/screenshots/desktop-blue.png" width="49%" alt="Reach in Reach Blue">
<img src="apps/reach/assets/screenshots/desktop-light.png" width="49%" alt="Reach in Reach Light">
</p>

## Install

The Windows installer is on the [Releases page](https://github.com/giftedloser/reach/releases). Reach runs on Windows 10 and 11, and uses Remote Desktop Connection (`mstsc.exe`), which Windows includes.

## Build from source

```sh
cargo run --locked --release -p reach
```

`REACH_DEMO=1` starts with a sample library that is never saved, and `REACH_CONFIG_DIR` points Reach at another settings folder. The icon is drawn by `scripts/make-icon.py`, and the desktop pictures in this README by `scripts/make-desktop.py` from the screenshots in `assets/screenshots`.

## Under the hood

Reach keeps `settings.toml` and `library.toml` in `%APPDATA%\Reach`. Themes you import go in its own `themes` folder there. Connection files Reach writes for Remote Desktop go in `%TEMP%\Reach` and are removed when their session ends.

## Security

Reach was audited and hardened in November 2026:

1. Passwords live in Windows Credential Manager, never in Reach's files or exports.
2. Imported RemoteApp files show their hosts, gateway, signature status and requested redirections before you use them. Reach's own device settings apply unless you choose otherwise.
3. Reach warns before giving a saved sign-in to an unsigned file, and asks again if the file changes after you approved it.

Dependencies are audited weekly. Report a vulnerability privately through **Security → Report a vulnerability**.

## Roadmap

1. RD Web feed subscriptions: paste your feed URL, pick a saved credential for the feed and gateway, and every published app loads in its folders and stays current

## License

Reach is licensed under the [PolyForm Shield License 1.0.0](LICENSE).
You can use it, change it and share it for any purpose, at home or at work,
except to offer a product that competes with Reach or with anything else built on
it. Anyone you share it with must get the license and its Required Notice line
along with it. It comes with no warranty.

Geist, Geist Mono and Geist Serif by Vercel ([SIL Open Font License](kit/assets/fonts/OFL.txt)).
Icons from [Phosphor](https://phosphoricons.com) ([MIT](kit/assets/icons/LICENSE-phosphor)).
UI framework: [GPUI](https://www.gpui.rs) by Zed Industries.
