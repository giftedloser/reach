# Changelog

## 0.4.2 (2026-12-11)

- An icon that's on takes the theme's accent, with no shaded box behind it.
- A menu button (☰) in the title strip: new connections, the library, the dock's edge and display, themes, settings and help. F10 opens it from the keyboard. Its submenus open over the desktop, and never past the screen's edge.
- The tray menu has Connect, a list of your pinned connections.
- When a connection picked from the tray or the folded rail can't open, the dock opens at it with the whole reason. A changed RemoteApp file that needs approving is only ever approved there, beside its warning.
- Right-click the title strip to show or hide its buttons, or use Settings > Dock. The menu and Settings buttons are never both hidden.
- Closing a right-click menu in Settings or an editor gives the keyboard back to it.

## 0.4.1 (2026-12-10)

- Security: updated serde_json for RUSTSEC-2026-0650.

## 0.4.0 (2026-11-30)

### Security

Reach was audited and hardened.

- Imported RemoteApp files show their hosts, gateway, signature status and requested redirections before you use them, and Reach's own device settings apply unless you choose otherwise.
- Every copy of a device redirection line in a file is replaced with Reach's setting, not only the first, and a signature that covered a changed line is removed.
- Reach warns before giving a saved sign-in to an unsigned file, remembers the exact file you approved, and asks again at launch if the file has changed since.
- Passwords stay in Windows Credential Manager, never in Reach's files or exports.
- Dependencies updated, clearing the `url` advisory (RUSTSEC-2026-0592). Dependencies are now audited weekly.

### License

- Reach is now under the [PolyForm Shield License 1.0.0](LICENSE), replacing all rights reserved.
- The installer includes `LICENSE.txt` and `THIRD-PARTY-NOTICES.txt`, which lists every open source component Reach ships with and its license, plus the Geist (OFL) and Phosphor (MIT) licenses.
- The installer's publisher is Marshall Jarvis (giftedloser).
