# How IPTrail works

IPTrail is a single Rust binary with two front ends — the desktop window and the
command line — sharing one monitoring engine.

```
                  ┌───────────────────────────── iptrail-monitor thread ─────────────────────────────┐
 UI / headless ── Command ──▶  Worker loop                                                           │
 (main thread)                 │  every N seconds (or "Check now"):                                  │
      ▲                        │   1. public_ip::fetch  ── ipify → icanhazip → AWS → ident.me        │
      │                        │   2. same IP?  done (retry intel if it failed earlier)              │
      │                        │   3. new IP:   intel::lookup  ── ip-api.com → ipwho.is              │
      │                        │                feeds::check   ── Tor / blocklist.de / FireHOL       │
      │                        │   4. append history.jsonl + ip-changes.log, notify                  │
      │                        └──────────────┬──────────────────────────────────────────────────────┘
      │                                       │ writes
      └── reads (Mutex) ─────────────  Arc<Mutex<State>>  ◀──┘
      └── Event (repaint / Changed / Error) ◀── on_event callback
```

## Modules

| File | Responsibility |
|---|---|
| `src/lib.rs` | `run()`: argument parsing, `--once`, `--headless`, `--demo`, launching the UI |
| `src/main.rs`, `src/bin/iptrail-cli.rs` | GUI-subsystem and console entry points (Windows needs both) |
| `src/config.rs` | `Settings` (JSON) and `Paths` (platform data directories) |
| `src/monitor.rs` | Background worker, `Command`s in, `Event`s out, shared `State` |
| `src/history.rs` | `Entry`, `History` (JSON Lines), plain-text log lines |
| `src/net/public_ip.rs` | "What is my IP" providers with failover |
| `src/net/intel.rs` | `IpIntel`, risk scoring, ip-api.com and ipwho.is clients |
| `src/net/feeds.rs` | Downloaded blocklists, `IpSet` (single IPs + IPv4 CIDRs), disk cache, conditional refresh (ETag / If-Modified-Since) |
| `src/net/route.rs` | The local route to the internet, read by "connecting" a UDP socket (nothing is sent) |
| `src/net/intel_cache.rs` | Location lookups per address, kept a week in `cache/intel.json` |
| `src/notify.rs` | Desktop notifications |
| `src/demo.rs` | Sample data for `--demo` (RFC 5737 addresses only) |
| `src/gui/` | **Windows:** the GPUI window (`app.rs` side bar, title strip, dialogs, tray; `pages.rs` overview, history, settings, about; `glow.rs` the gliding highlight; `input.rs` text field; `theme.rs` the colours of Fast Apps; `widgets.rs`). It draws its own title bar and tells Windows which button is which (`WindowControlArea`), so snap layouts work. Falls back to egui if it can't open; `--legacy-ui` forces egui |
| `src/ui/mod.rs` | The egui app (Linux, `--legacy-ui`): the same pages, with the system's title bar |
| `src/ui/theme.rs` | Palette, fonts (system UI font when available), widget styling |
| `src/ui/widgets.rs` | Cards, buttons, switches, tags, symbols drawn as lines |
| `src/ui/tray.rs` | Windows tray icon and menu |

## Threading

- **Main thread** runs the window's event loop. On Windows (GPUI) the monitor, the
  updater and the tray wake the window through one channel; it redraws only then and
  twice a minute for relative times, while the highlight under the mouse is moving
  (a fraction of a second), and not at all while hidden in the tray (tray
  commands are still handled on wake-up). The egui window (`App::logic`) works as
  before: it is called every frame and while hidden.
- **`iptrail-monitor`** does all network and disk I/O. It never holds the state
  lock during a network call.
- **Notification threads** are short-lived so a slow D-Bus/WinRT call can't stall
  monitoring.

## Change detection

The last recorded entry in `history.jsonl` is loaded at startup and treated as
the current address. If the first check returns something else, that is recorded
as a change — so a switch that happened while IPTrail was closed is not missed.

A failed check (all four providers down, no network) is reported at the bottom of the overview
and never recorded as a change.

### When it checks

The diagram above shows one check. What decides when checks happen:

- **The route probe.** Every 3 s the worker asks the OS which local address it would
  use to reach the internet (a UDP "connect", which sends nothing). A different answer
  means a VPN came up or went down, Wi-Fi switched, or a cable was plugged in: the
  public IP is checked at once. No answer at all means offline: checks wait for a route
  instead of failing on a timer.
- **Adaptive timer.** Otherwise checks run on the user's interval; with "check less
  often while nothing changes" on (the default), the wait doubles after every four quiet
  checks, up to 5 minutes. A change, an error, a new route or "Check now" resets it. At
  the default 15 s this is about 300 requests a day instead of 5,760.
- **Sleep.** When the wall clock jumps much further than the worker slept, the computer
  was suspended: it checks right away.
- **Lookups.** Location lookups are cached per address for 7 days (`cache/intel.json`);
  feed flags are always worked out fresh from the local feeds. Lookups are spaced at
  least 1.5 s apart, and ip-api.com is skipped for a minute after an HTTP 429.

## Risk verdict

| Verdict | When |
|---|---|
| **Flagged** | listed by blocklist.de (attacker) or FireHOL level 1 (abuser) |
| **Masked** | proxy/VPN, Tor exit or data-center address, but not flagged |
| **Clean** | at least one signal known and none positive |
| **Unknown** | no intelligence available (lookups disabled or failed) |

`anonymous = tor || proxy` and `threat = attacker || abuser` mirror the
`is_anonymous` / `is_threat` fields IPLogger 2.x showed from ipdata.co.

## File formats

**`history.jsonl`** — one JSON object per line:

```json
{"at":"2026-11-03T20:06:41.123+01:00","ip":"203.0.113.18","previous":"198.51.100.24",
 "intel":{"country":"Switzerland","country_code":"CH","city":"Zurich","isp":"Example VPN AG",
          "asn":"AS64511 Example VPN AG","proxy":true,"hosting":true,"tor":false,
          "attacker":false,"abuser":false,"source":"ip-api.com", "...": "..."}}
```

**`ip-changes.log`** — one human-readable line per change (see the README).

**`settings.json`** — every field is optional; missing fields take defaults:

```json
{
  "interval_secs": 15,
  "auto_start": true,
  "notifications": true,
  "ip_intel": true,
  "threat_feeds": true,
  "minimize_to_tray": true,
  "close_to_tray": false,
  "log_path": null
}
```
