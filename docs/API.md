# API reference

IPTrail is a desktop program (with a console mode) that watches your public IPv4 address and logs every change. It
has no server and no account. Its interfaces are the **command line**, the **environment variables**, the **files**
it writes (including a log meant for other tools), the **public services** it asks, and the **update check**. This
page documents each: what it does, how and why. Where each public service is chosen and what it reveals is covered in
more depth in [data-sources.md](data-sources.md).

| Interface | Where |
|---|---|
| [Command line](#command-line) | `src/lib.rs`, `src/bin/iptrail-cli.rs` |
| [Environment variables](#environment-variables) | `src/install/mod.rs`, `src/gui/app.rs` |
| [Files](#files) | `src/config.rs`, `src/history.rs`, `src/net/intel_cache.rs`, `src/net/feeds.rs` |
| [Network requests](#network-requests) | `src/net/`, `src/monitor.rs` |
| [Update check and release files](#update-check) | `src/install/update.rs`, `.github/workflows/release.yml` |

---

## Command line

`IPTrail.exe` on Windows is a GUI program, so a shell doesn't wait for it and its output can land after the prompt.
The console twin **`iptrail-cli.exe`** (`src/bin/iptrail-cli.rs`) is the same program attached to the console: use it
for `--once`, `--headless` and scripts. On Linux the one program does both.

| Option | What it does |
|---|---|
| (none) | Opens the desktop app |
| `--once` | Prints the current public IP on the first line, then its location, network and flags, and exits (`0` found, `1` no address) |
| `--headless` | Monitors in the terminal without a window, printing each change, until Ctrl+C |
| `--verbose` | With `--headless`: prints every check, why it ran and when the next one is due |
| `--interval <SECS>` | Overrides the check interval for this run (5–3600 s; the setting is clamped to the same range) |
| `--no-intel` | Skips location and network lookups for this run |
| `--no-feeds` | Skips the Tor and abuse blocklist checks for this run |
| `--paths` | Prints where settings, history, the log and the cache are (`settings`, `history`, `log`, `cache` lines) and exits |
| `--demo` | Opens the app with sample data, offline (screenshots) |
| `--legacy-ui` | Windows: opens the egui window (the one Linux use) instead of GPUI |
| `--here` | Linux: runs without offering to install |
| `--portable` | Keeps data next to the program and never offers to install |
| `--uninstall` | Removes the installed app (Windows: starts the uninstaller) |
| `--updated-from <version>` | Set by the updater after replacing the program: the app says what changed |
| `-V`, `--version` / `-h`, `--help` | Version / help |

Why `--once` prints the bare address first: scripts can take the first line (`iptrail-cli --once | head -1`).

## Environment variables

| Variable | Effect |
|---|---|
| `IPTRAIL_DATA_DIR` | Use this folder for every file (tests, a second profile) |
| `IPTRAIL_PORTABLE` | Same as `--portable` |
| `IPTRAIL_THEME` | Debug builds of the Windows window: `light` or `dark`, whatever Windows is set to |
| `IPTRAIL_TRACE_RENDER=1` | Debug builds of the Windows window: print every redraw (the window must only redraw on changes) |

## Files

All in the data folder (`--paths` prints it): the install folder when installed, else next to the program.

| File | Format and purpose |
|---|---|
| `settings.json` | `interval_secs` (default 15), `adaptive` (check less often while nothing changes), `auto_start` (start monitoring at launch), `notifications`, `ip_intel` (location lookups), `threat_feeds`, `minimize_to_tray`, `close_to_tray`, `log_path` (custom log location). Missing keys take defaults; out-of-range values are clamped |
| `history.jsonl` | **One JSON object per change**, appended: `at` (local time with offset), `ip`, `previous` (the address before, or null), `intel` (location, region, country, time zone, coordinates, ISP, organization, ASN, reverse DNS, and the proxy / Tor / data-center / mobile / attacker / abuser flags, or null). JSON Lines so it can be appended to safely and read by other tools line by line |
| `ip-changes.log` (or `log_path`) | **One human-readable line per change**: `YYYY-MM-DD HH:MM:SS +HH:MM  <ip>  (was <previous>)  <place>  · <network>  [<flags>]`. The successor of 1.x's `ip.txt` |
| `cache/intel.json` | Lookups per address, kept for 7 days, so returning to a known address (home, a VPN server) costs no request |
| `cache/` feed files | The three threat lists with their `ETag` / `Last-Modified` for conditional refreshes |

## Network requests

IPTrail is built to send as little as possible:

- **Route probe, every 3 s, sends nothing.** "Connecting" a UDP socket only asks the operating system which interface
  and source address it would use to reach the internet (`src/net/route.rs`). When that answer changes (a VPN
  connected or dropped, another Wi-Fi, a cable), the public address may have changed, so it is checked at once. No
  route means nothing to check.
- **Public IP check** on a timer: the user's interval, and with `adaptive` on it doubles after every four quiet checks
  up to 5 minutes. A change, an error, a new route, waking from sleep or "Check now" starts it over. The address comes
  from plain-text HTTPS echo services, tried in order until one answers with a valid IPv4: `api.ipify.org`,
  `ipv4.icanhazip.com`, `checkip.amazonaws.com`, `v4.ident.me`.
- **Location and network** for a new address (when `ip_intel` is on and the address isn't in `cache/intel.json`):
  `http://ip-api.com/json/<ip>?fields=…` (location, network, `proxy`, `hosting`, `mobile`). It is **HTTP only** on
  the free tier, so the address travels unencrypted; turn `ip_intel` off to avoid it. After a `429` it is skipped for a
  minute and `https://ipwho.is/<ip>` is used (no proxy/hosting/mobile flags). Lookups are spaced at least 1.5 s apart.
- **Threat feeds** (when `threat_feeds` is on): the Tor exit list (refreshed hourly), blocklist.de `all.txt` (6 h) and
  FireHOL level 1 (12 h), downloaded conditionally (`If-None-Match` / `If-Modified-Since`, so an unchanged list is a
  304). Matching is local: the feeds never see your address.

## Update check

`GET https://api.github.com/repos/Akulav/iptrail/releases/latest`; drafts and pre-releases are ignored, the tag's `v`
dropped and the version compared numerically. An update is offered only when the release has this system's file and a
line for it in the release's checksums; the download must match that SHA-256 before the setup runs in update mode (Windows) or
the program is swapped in place (Linux) and restarted with `--updated-from`.

### Release files

Their names are API: installed copies look for them by name. They never change.

| File | System |
|---|---|
| `iptrail-X.Y.Z-windows-x64-setup.exe` | Windows x64: Inno Setup, installs and updates the same folder (also installs `iptrail-cli.exe`) |
| `iptrail-X.Y.Z-linux-x64` | Linux x64: the program, installs itself into a folder you pick |
| `iptrail-X.Y.Z-SHA256SUMS.txt` | SHA-256 of the two and of the source archives (`iptrail-X.Y.Z.zip`, `.tar.gz`) |

How releases are made: [RELEASING.md](RELEASING.md).
