# Changelog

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
