# CLAUDE.md

Guidance for Claude Code (and other contributors) working in this repository.

## What this is

**IPTrail** (repo: `ip-change-logger`) — a Rust desktop app + CLI that polls the
machine's public IPv4 address, records every change, and shows location /
network / anonymity / threat signals from free, keyless sources. It replaced a
C# WinForms app called IPLogger (last version 2.5.1); the Rust rewrite started at 3.0.0.

## Commands

```bash
cargo run                     # GUI
cargo run -- --demo           # GUI with sample data, offline (use for screenshots)
cargo run -- --once           # CLI one-shot (hits the network)
cargo test
cargo fmt --all               # rustfmt.toml: max_width 110
cargo clippy --all-targets -- -D warnings   # CI enforces zero warnings
cargo run --example gen_icon  # regenerate assets/icon*.png + icon.ico
```

Before finishing a change, run fmt, clippy (`-D warnings`) and tests — CI runs
the same on Windows and Linux.

## Layout

- `src/lib.rs` — `run()`: arg parsing, `--once` / `--headless` / `--demo`, starts UI
- `src/main.rs` (GUI subsystem on Windows) and `src/bin/iptrail-cli.rs` (console)
  — one-line entry points calling `iptrail::run()`
- `src/monitor.rs` — background worker thread; `Command` in, `Event` out,
  `Arc<Mutex<State>>` shared with the UI. All network/disk I/O happens here.
- `src/net/` — `public_ip` (provider failover), `intel` (ip-api.com → ipwho.is,
  `IpIntel`, `Risk`), `feeds` (Tor / blocklist.de / FireHOL, cached on disk)
- `src/history.rs` — `history.jsonl` + human-readable `ip-changes.log`
- `src/config.rs` — `Settings` (serde, `#[serde(default)]`) and `Paths`
- `src/gui/` — **Windows** window in GPUI 0.2.2 (`app.rs` side bar, title strip, dialogs, tray;
  `pages.rs`; `glow.rs`; `input.rs`; `theme.rs`; `widgets.rs`). It draws its own title bar (`WindowControlArea`). `cfg(windows)`; falls back to `src/ui/` if it can't open, `--legacy-ui` forces it.
  A change to what the window shows goes into both UIs.
- `src/ui/` — eframe/egui 0.37 app (Linux, `--legacy-ui`): `mod.rs`, `theme.rs`, `widgets.rs`,
  `tray.rs` (Windows only, shared by both UIs: it calls a wake callback)
- `src/net/route.rs` (route probe, no traffic), `src/net/intel_cache.rs` (lookups per address)
- `docs/` — architecture, API reference, data sources, development, releasing

## Conventions & gotchas

- **The look is that of Fast Apps** (`../fast-apps`, `crates/common/src/theme.rs` and `page.rs`): same colours, 196 px side
  bar, 12 px cards and 10 px buttons without borders, Segoe UI, plain wording. Take new pieces from there.
- GPUI: `.truncate()` only cuts text off in a flexible box, use `one_line` in `pages.rs`; a shadow with blur 0 isn't
  drawn; pages with text that wraps need a width in pixels.

- **egui 0.37 API**: `eframe::App` has `ui(&mut self, ui, frame)` and
  `logic(&mut self, ctx, frame)`. `logic` also runs while the window is hidden,
  which is what makes tray "Show" work. Panels are `egui::Panel::top/bottom(..).show(ui, ..)`.
  `Id::new` is deprecated → `Id::unique`. Default renderer is wgpu (no `glow`).
- Don't render emoji for status icons (egui draws color emoji); use the vector
  `widgets::glyph` or plain text.
- Never hold the `State` mutex across a network call.
- Intel is optional everywhere: `Option<bool>` means "unknown", not "no".
- Keep new settings backwards compatible — every `Settings` field needs a default.
- ip-api.com's free tier is HTTP-only; keep the HTTPS ipwho.is fallback and the
  docs note about it.
- **Never commit a real public IP** (screenshots, tests, docs). Use RFC 5737
  ranges: `192.0.2.0/24`, `198.51.100.0/24`, `203.0.113.0/24`.
- `iptrail.exe` uses `windows_subsystem = "windows"` in release; shells don't wait for it,
  so terminal use on Windows goes through `iptrail-cli.exe`. `attach_console()` is a
  best-effort fallback for the GUI binary.
- Tray is Windows-only by design (avoids GTK deps on Linux).

## Install, update and data location (same model as Akulav/akulav-mc-launcher)

- `src/install/` — `mod.rs` (install folder, marker `.iptrail-install`, data root,
  Windows/Inno + Linux self-install, download/verify/apply), `update.rs` (GitHub releases +
  checksums), `gui.rs` (install prompt, update button).
- **Everything the app writes lives in the install folder** (`Paths::discover` → `install::data_root`):
  settings, history, log, cache, downloaded update. Never the OS config/data/cache folders or the temp folder.
- Windows: `installer/iptrail.iss` (asks for the folder once, `/UPDATE /DIR=` reuses it; installs
  `IPTrail.exe` + `iptrail-cli.exe`). **Never change its AppId.** Linux: the binary offers to install
  itself into a folder the user picks (remembered in `<config dir>/iptrail/install-dir`).
- Linux-only code can be cross-checked from Windows: `rustup target add x86_64-unknown-linux-gnu`, `pip install
  ziglang`, `CC_x86_64_unknown_linux_gnu` pointing at a wrapper running `python -m ziglang cc -target x86_64-linux-gnu`
  (drop the `--target=` flag the cc crate adds), then `cargo clippy --target x86_64-unknown-linux-gnu --all-targets`.
- Network: don't add requests on a timer. Use the route probe and the adaptive interval in `monitor.rs`;
  cache what can be cached (`intel_cache`, conditional feed refresh).
- GPUI views redraw only on `cx.notify()`: no per-frame timers (`glow.rs` asks for frames only until it has settled); `IPTRAIL_TRACE_RENDER=1` (debug builds)
  prints every redraw.

## Versioning & releases

- Version lives only in `Cargo.toml`; follow SemVer and update `CHANGELOG.md`
  (Keep a Changelog format) in the same commit.
- The convention shared by every Akulav app (docs/RELEASING.md): release commit `vX.Y.Z: <summary>`, tagged
  `vX.Y.Z`. `.github/workflows/ci.yml` lints, tests and builds on every push/PR; pushing the tag runs `release.yml`,
  which publishes `iptrail-X.Y.Z-windows-x64-setup.exe`, `iptrail-X.Y.Z-linux-x64` and
  `iptrail-X.Y.Z-SHA256SUMS.txt` (also covering the source archives; names are API: installed copies look for them), with the
  matching CHANGELOG section as notes. `bash .github/scripts/version.sh` checks version file and changelog agree.
- `Cargo.lock` is committed; CI uses `--locked`.

## License

Source-available (see `LICENSE`), not open source. Don't add dependencies with
licenses that conflict with distributing binaries, and don't remove notices.

## graphify

This project has a knowledge graph at graphify-out/ with god nodes, community structure, and cross-file relationships. It is local only (`graphify-out/` is git-ignored).

Rules:
- When graphify-out/graph.json exists, run `graphify query "<question>"` before your first grep, search or source-file read for a codebase question, and put this rule in every subagent prompt that explores code. Read raw files only for lines the graph or an earlier read already located. Use `graphify path "<A>" "<B>"` for relationships and `graphify explain "<concept>"` for focused concepts.
- Read graphify-out/GRAPH_REPORT.md only for broad architecture review or when query/path/explain do not surface enough context.
- After modifying code, run `graphify update .` to keep the graph current (AST-only, no API cost). If graphify-out/ is missing, rebuild it the same way.