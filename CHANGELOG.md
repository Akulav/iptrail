# Changelog

All notable changes to IPTrail are documented here.
The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and
the project uses [Semantic Versioning](https://semver.org/).

## [Unreleased]

## [4.3.0] - 2026-12-27

### Changed

- **A new look, the one of [Fast Apps](https://github.com/Akulav/fast-apps)**, in both windows: a side bar with Overview, History, Settings and About, flat cards without borders, the same colours, and larger, calmer type.
- On Windows the title bar is part of the window. The minimise, maximise and close buttons keep their size and the snap layouts. The highlight in the side bar and in the history glides to what is under the mouse, unless animations are turned off in Windows.
- The history has a page of its own, as a table with the time, place, provider and signals of every address. The overview shows as many of the latest changes as fit.
- Settings are on one page, and a whole card can be pressed to flip its switch.
- Looking for updates, the version and the links are on the About page. An update that is there also shows in the side bar.
- The Windows app uses Windows' own symbols, so the bundled icon font (0.5 MB) is gone.

### Added

- Windows: `Tab` goes through everything that can be pressed and shows where it is, `Ctrl+Tab` opens the next page.

### Fixed

- Text that is too long for its place ends in "…" instead of being cut off.
- `--legacy-ui` and Linux: with no network, the window says so instead of "Looking up your address…", and the project link leads to the repository's current address.

## [4.2.1] - 2026-12-27

### Changed

- Releases have one file per system. The second copies under the names from before 4.2.0 are gone: IPTrail older than 4.2.0 can't update itself any more, download the current file once.

## [4.2.0] - 2026-12-22

### Changed

- Release files are named the same way in every Akulav project: `iptrail-X.Y.Z-windows-x64-setup.exe`, `iptrail-X.Y.Z-linux-x64` and `iptrail-X.Y.Z-SHA256SUMS.txt`. The app looks for these names from now on. This release also carries the old names, so installed copies update to it as usual.

### Removed

- macOS builds: releases are for Windows and Linux only. Installed macOS copies keep working but get no more updates.

## [4.1.1] - 2026-12-21

### Added

- [docs/API.md](docs/API.md): the full API reference (command line, environment variables, files, network requests, update check).
- [docs/RELEASING.md](docs/RELEASING.md): versions, the changelog and how a tag becomes a release with checksums.

### Changed

- Releases follow the convention shared by every Akulav app ([docs/RELEASING.md](docs/RELEASING.md)): pushing a `vX.Y.Z` tag publishes the release (a push to `main` only runs the checks), and `SHA256SUMS.txt` now also lists the SHA-256 of the source archives. The workflows are `ci.yml` (checks and builds) and `release.yml`. The release file names are unchanged, so installed copies keep updating.
- Links point at the repository's current name, `Akulav/iptrail`.

## [4.1.0] - 2026-11-30

### Changed
- **The dashboard fits the window without scrolling.** Signals, network details and change history sit side by
  side under the IP and stats, and only the history list scrolls, inside its card. Each signal is one line (the
  full hint is in its tooltip), spacing is tighter and the IP is a little smaller. The egui window (Linux, macOS,
  `--legacy-ui`) opens at 1080 × 760 like the Windows one. Below about 1000 px wide the history moves under the
  network details; a window too small for everything scrolls as before.

## [4.0.0] - 2026-11-29

### Changed
- **A new window on Windows**, built with GPUI (the UI framework of the Zed editor) instead of egui. It keeps
  Windows' own title bar, so the minimise, maximise and close buttons are full size, with snap layouts on
  maximise. It is drawn only when something changes (a check, the tray, twice a minute for "5m ago"), and not at
  all while hidden in the tray: idle it uses about 2.5% of one core and 75 MB of memory. Linux and macOS keep the
  egui window; `--legacy-ui` opens it on Windows too, and it opens on its own if the new one can't.
- **Far fewer requests.** IPTrail now watches the local route to the internet every 3 seconds, which sends
  nothing: a VPN, Wi-Fi or cable change triggers a check right away. While nothing changes, checks space out
  (doubling after every four quiet checks, up to every 5 minutes): at the default 15 s that is about 300 requests
  a day instead of 5,760. Turn it off in Settings → Monitoring ("Check less often while nothing changes").
- With no network at all, checks wait for one instead of failing every interval; waking from sleep checks at once.
- The next check shows as a clock time ("next at 14:05:31") and relative times update once a minute.
- The shared design of Akulav's apps: blue-grey surfaces, a blue accent, 16 px cards and 10 px controls, in both
  windows; the Windows window follows the system's light or dark mode.

### Added
- **Lookups are remembered per address** for a week (`cache/intel.json`): switching back to an address you've
  had (home, a VPN server) costs no request to ip-api.com or ipwho.is. Lookups are spaced out, and after ip-api.com
  answers "too many requests" IPTrail uses ipwho.is for a minute.
- Threat feeds are refreshed only when they changed (`If-None-Match` / `If-Modified-Since`).
- `--headless --verbose` prints every check, why it ran (timer, network changed, woke from sleep) and the next wait.
- Keyboard shortcuts in the Windows window: F5 / Ctrl+R check now, Ctrl+P pause or resume, Ctrl+, settings,
  Ctrl+Shift+C copy the IP, Esc close.
- The window remembers its size and position (`window.json` in the data folder).

## [3.4.0] - 2026-11-22

### Changed
- **Settings is a page now**, not a small window on top: it opens in the main area with tabs (Monitoring,
  Intelligence, Window, Files). Each setting is one row with its control lined up on the right, and the on/off
  options are Windows 11 switches.
- The dashboard sits in a centred column that grows with the window, and everything fits on screen when the window is
  maximized: Network details now shows two values per row.
- Tidier buttons: Copy, Open folder and Clear are full-size buttons like the rest, and Settings stays highlighted
  while its page is open. The risk badge no longer stretches across the whole card on wide windows.

## [3.3.0] - 2026-11-21

### Changed
- **New look:** Windows 11's dark style, like Akulav's other apps: a flat #202020 window, #2b2b2b cards with hairline
  borders, the Windows accent blue, 4 px controls and 8 px cards, Segoe UI. No more glows or translucent glass.
- The repository is now `Akulav/iptrail`: links and the update check use the new name (GitHub redirects the old one).

### Fixed
- A captive portal or a broken proxy that answers with a private or local address is no longer recorded as an IP
  change.
- *Restart & update* now really quits, also when the close button is set to hide to the tray.
- A relative custom log path is taken inside the data folder, not the folder IPTrail happened to start from.

### Security
- On Linux and macOS the history, log and settings files are readable by you only (`0600`): they record where you
  have been.
- Update checks and downloads stay on HTTPS (redirects too), with size limits on what GitHub sends back; location
  answers are checked (coordinates in range) before they are shown.

### Removed
- Moving data from versions before 3.1 (the OS's config and data folders) into the install folder. Update to 3.2.1
  first if you still have it.
- The unused Debian packaging metadata.

## [3.2.1] - 2026-11-13

### Fixed
- **Settings no longer creeps wider while it is open.** The log-file row sized itself from the window's own width,
  so the window grew a pixel or so every frame (every hover, every second) and slid sideways to stay centred. It
  now has a fixed width.

## [3.2.0] - 2026-11-12

### Changed
- **New look**, in the style of Akulav's Hyve and Lumen: a deep blue-black background with soft glows, the sidebar as a floating glass panel with the app name at the top, glass cards, the current page highlighted with a gradient, softer translucent buttons and a clear accent ring around the focused text field.
- Section headings and the copy / open folder / clear buttons use a vector accent and plain text instead of colour emoji.

## [3.1.0] - 2026-11-12

### Added
- **One file per system that installs and updates itself**, like the other Akulav apps:
  `IPTrail-setup.exe` (Windows), `IPTrail-linux-x64` and, new, `IPTrail-macos-arm64` (Apple Silicon).
  Windows asks for the install folder once; Linux and macOS offer to install themselves into a folder you pick
  (with an app-menu entry and `iptrail` command, or `IPTrail.app`), or *Just run it*.
- **In-app updates**: IPTrail checks GitHub 10 seconds after start and every 6 hours; *Update* downloads the new
  version into the install folder, verifies it with SHA-256, and *Restart & update* installs it into the same folder.
- `--here`, `--portable` (or `portable.txt` next to the program) and `--uninstall`.

### Changed
- **Everything IPTrail saves now lives in its install folder**: settings, history, the change log and the
  block-list cache. Nothing goes to `%APPDATA%`, `~/.config`, `~/.local/share` or `~/.cache` any more. Files from
  3.0 are moved in on the first start, also when the install folder is on another drive.
- One build workflow: every push is checked and built for all three systems. The portable exe, zip, tar.gz and
  .deb downloads are replaced by the three files above.
- New README in the same style as the other Akulav apps.

## [3.0.0] - 2026-11-03

IPTrail 3 is a ground-up rewrite of the original C#/WinForms **IPLogger** in Rust.

### Added
- New name and identity: **IPTrail**, with a new logo and app icon.
- Cross-platform desktop app for **Windows and Linux** (egui), with a dark dashboard UI:
  current IP hero card, risk badge, stats, anonymity/threat signals, network details
  and a change timeline.
- **No API key required.** Intelligence now comes from free sources:
  ip-api.com (location, ISP/ASN, reverse DNS, proxy/hosting/mobile flags) with an
  ipwho.is fallback, the Tor Project exit list, blocklist.de and FireHOL level 1.
- Public IP detection with automatic failover across ipify, icanhazip,
  AWS checkip and ident.me — one service being down no longer looks like an IP change.
- Desktop notifications when the address changes.
- Persistent history (`history.jsonl`) that survives restarts, and changes that
  happened while the app was closed are detected on the next start.
- Settings dialog: check interval (5 s – 1 h), auto-start, notifications,
  intelligence toggles, tray behaviour and a custom log file path.
- Command line: `--once`, `--headless`, `--interval`, `--no-intel`, `--no-feeds`, `--paths`, `--demo`;
  Windows ships `iptrail-cli.exe` for terminal use.
- Windows system tray icon with Show / Check now / Pause / Quit menu.
- `.deb` package and tarball for Linux, zip and portable `.exe` for Windows,
  published automatically to GitHub Releases with SHA-256 checksums.

### Changed
- The change log moved from `ip.txt` on the desktop to the app data folder
  (`ip-changes.log`); the path is configurable.
- Intelligence is fetched only when the IP changes (2.x queried ipdata.co on every tick).
- Public IP is fetched over HTTPS (2.x used plain-HTTP checkip.dyndns.org).

### Removed
- ipdata.co integration and the `key.txt` API key file.
- The C# / .NET Framework project.

## [2.5.1] - 2021-02-20

Last release of the original Windows-only IPLogger (C#, WinForms) using ipdata.co.
Earlier 1.x/2.x versions are recorded in the git history.

[Unreleased]: https://github.com/Akulav/iptrail/compare/v4.3.0...HEAD
[4.3.0]: https://github.com/Akulav/iptrail/releases/tag/v4.3.0
[4.1.1]: https://github.com/Akulav/iptrail/releases/tag/v4.1.1
[3.0.0]: https://github.com/Akulav/iptrail/releases/tag/v3.0.0
