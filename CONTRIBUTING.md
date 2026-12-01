# Contributing

Reach is built in a private workspace alongside Orbit and Moon, which share its
interface kit, and published here as snapshots. Pull requests can't be merged
here, but bug reports and ideas are welcome as issues.

## Build

Windows, a current stable Rust toolchain and the Windows SDK.

```sh
cargo run --locked --release -p reach
```

## Checks

```sh
cargo fmt --all --check
cargo clippy --release --all-targets -- -D warnings
cargo test --release
```

## Style

- The UI is deliberately compact. Keep new controls at the existing sizes, use
  sentence-case labels, and prefer one quiet affordance over several loud ones.
- Settings save to plain TOML and apply live; new settings should too.
- No network access, accounts or telemetry. Remote Desktop makes the connections.

## Dev tools

| Variable | Effect |
|---|---|
| `REACH_CONFIG_DIR=<dir>` | Use a separate config folder. |
| `REACH_DEMO=1` | Start Reach with a made-up library that is never saved. |

The README screenshots are made from the real app with the scripts in `apps/reach/scripts`.

## Building installers

```powershell
scripts\package.ps1                # → dist\Reach-<version>-windows-x64-setup.exe
```

`package.ps1` needs [Inno Setup 6](https://jrsoftware.org/isinfo.php) and [cargo-about](https://github.com/EmbarkStudios/cargo-about)
(`cargo install --locked cargo-about@0.9.3`), which writes the THIRD-PARTY-NOTICES.txt
each installer carries (see `about.toml`). It reads the
version from Reach's `Cargo.toml` and keeps your user folder's path out of the binaries.
