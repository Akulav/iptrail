//! Background worker that watches the public IP and records changes.
//!
//! The worker owns all network I/O. The UI (or the headless runner) talks to it
//! through [`Command`]s and reads the shared [`State`].
//!
//! How it keeps network use low:
//! * Every few seconds it reads the local route ([`net::route`]); that sends nothing. A new
//!   route (VPN on or off, another Wi-Fi, a cable) means the public IP may have changed, so it is
//!   checked at once. No route at all means there is nothing to check.
//! * Otherwise the public IP is checked on a timer that starts at the user's interval and, with
//!   "check less often while nothing changes" on, doubles after every four quiet checks up to
//!   [`QUIET_CAP`]. A change, an error, a new route or "Check now" starts it over.
//! * Waking from sleep (the clock jumped while the thread didn't run) triggers a check.
//! * Location lookups are cached per address for a week ([`net::intel_cache`]) and ip-api.com is
//!   skipped for a minute after it says "too many requests".

use crate::config::{Paths, Settings};
use crate::history::{self, Entry, History};
use crate::net::{self, feeds::ThreatFeeds, intel::IpIntel, intel_cache::IntelCache, public_ip, route};
use chrono::{DateTime, Local};
use std::net::IpAddr;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime};

/// How often the local route is read (free: nothing is sent).
pub const ROUTE_PROBE: Duration = Duration::from_secs(3);
/// The longest wait between checks while nothing changes (adaptive mode).
pub const QUIET_CAP: Duration = Duration::from_secs(5 * 60);
/// Quiet checks at one interval before it doubles.
const QUIET_STEP: u32 = 4;
/// Pause for ip-api.com after a "too many requests" answer.
const IP_API_PAUSE: Duration = Duration::from_secs(60);
/// Smallest gap between two location lookups.
const LOOKUP_GAP: Duration = Duration::from_millis(1500);

pub enum Command {
    Start,
    Pause,
    CheckNow,
    UpdateSettings(Settings),
    ClearHistory,
    Shutdown,
}

/// What the worker reports to whoever is listening.
pub enum Event {
    /// Something in [`State`] changed (repaint).
    Updated,
    /// A new address was recorded.
    Changed(Box<Entry>),
    /// A check failed.
    Error(String),
}

pub struct State {
    pub running: bool,
    pub checking: bool,
    pub current: Option<IpAddr>,
    pub intel: Option<IpIntel>,
    pub previous: Option<IpAddr>,
    pub last_change: Option<DateTime<Local>>,
    pub last_check: Option<DateTime<Local>>,
    pub next_check: Option<Instant>,
    /// The wait until the next check as it is now (longer than the setting while quiet).
    pub interval: Duration,
    /// Why the last check happened early, if it did ("network changed", "woke from sleep").
    pub trigger: Option<&'static str>,
    /// No route to the internet: checks are paused until one appears.
    pub offline: bool,
    pub provider: Option<&'static str>,
    pub last_error: Option<String>,
    pub warnings: Vec<String>,
    pub checks: u64,
    /// Location lookups answered from the per-address cache this session.
    pub cached_lookups: u64,
    pub history: History,
}

#[derive(Clone)]
pub struct Monitor {
    tx: Sender<Command>,
    state: Arc<Mutex<State>>,
}

impl Monitor {
    pub fn spawn(paths: Paths, settings: Settings, on_event: impl Fn(Event) + Send + 'static) -> Self {
        let history = History::load(paths.history.clone());
        let last = history.last().cloned();
        let state = Arc::new(Mutex::new(State {
            running: settings.auto_start,
            checking: false,
            current: last.as_ref().map(|e| e.ip),
            intel: last.as_ref().and_then(|e| e.intel.clone()),
            previous: last.as_ref().and_then(|e| e.previous),
            last_change: last.as_ref().map(|e| e.at),
            last_check: None,
            next_check: None,
            interval: Duration::from_secs(settings.interval_secs),
            trigger: None,
            offline: false,
            provider: None,
            last_error: None,
            warnings: Vec::new(),
            checks: 0,
            cached_lookups: 0,
            history,
        }));

        let (tx, rx) = mpsc::channel();
        let worker = Worker {
            state: state.clone(),
            intel_cache: IntelCache::load(paths.cache_dir.join("intel.json")),
            settings,
            paths,
            agent: net::agent(),
            feeds: None,
            on_event: Box::new(on_event),
            quiet: 0,
            route: None,
            last_probe_wall: SystemTime::now(),
            ip_api_paused_until: None,
            last_lookup: None,
        };
        std::thread::Builder::new()
            .name("iptrail-monitor".into())
            .spawn(move || worker.run(rx))
            .expect("spawn monitor thread");

        Self { tx, state }
    }

    pub fn send(&self, cmd: Command) {
        let _ = self.tx.send(cmd);
    }

    pub fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// The wait after `quiet` checks in a row found nothing new.
pub fn adaptive_interval(base: Duration, quiet: u32, adaptive: bool) -> Duration {
    if !adaptive || base >= QUIET_CAP {
        return base;
    }
    let doublings = (quiet / QUIET_STEP).min(8);
    (base * 2u32.pow(doublings)).min(QUIET_CAP)
}

/// Whether the wall clock moved much further than the worker could have slept: the computer was
/// suspended in between.
pub fn woke_from_sleep(wall_elapsed: Duration, expected: Duration) -> bool {
    wall_elapsed > expected * 3 + Duration::from_secs(20)
}

struct Worker {
    state: Arc<Mutex<State>>,
    settings: Settings,
    paths: Paths,
    agent: ureq::Agent,
    feeds: Option<ThreatFeeds>,
    intel_cache: IntelCache,
    on_event: Box<dyn Fn(Event) + Send>,
    /// Checks in a row that found the same address.
    quiet: u32,
    route: Option<route::Route>,
    last_probe_wall: SystemTime,
    ip_api_paused_until: Option<Instant>,
    last_lookup: Option<Instant>,
}

impl Worker {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn run(mut self, rx: mpsc::Receiver<Command>) {
        // Check right away when auto-starting.
        let mut due = self.state().running.then(Instant::now);
        let mut next_probe = Instant::now() + ROUTE_PROBE;
        // Why the next check comes early (set by the route probe), shown with that check.
        let mut early: Option<&'static str> = None;

        loop {
            let running = self.state().running;
            let now = Instant::now();
            let wait = match (running, due) {
                (true, Some(at)) => at.min(next_probe).saturating_duration_since(now),
                (true, None) => next_probe.saturating_duration_since(now),
                (false, _) => Duration::from_secs(3600),
            };
            match rx.recv_timeout(wait) {
                Ok(Command::Start) => {
                    self.state().running = true;
                    self.quiet = 0;
                    due = Some(Instant::now());
                }
                Ok(Command::Pause) => {
                    let mut s = self.state();
                    s.running = false;
                    s.next_check = None;
                    drop(s);
                    due = None;
                    (self.on_event)(Event::Updated);
                }
                Ok(Command::CheckNow) => {
                    self.quiet = 0;
                    early = Some("check now");
                    due = Some(Instant::now());
                }
                Ok(Command::UpdateSettings(new)) => {
                    let timing_changed = new.interval_secs != self.settings.interval_secs
                        || new.adaptive != self.settings.adaptive;
                    self.settings = new;
                    if timing_changed && self.state().running {
                        self.quiet = 0;
                        due = Some(self.schedule());
                    }
                    (self.on_event)(Event::Updated);
                }
                Ok(Command::ClearHistory) => {
                    let mut s = self.state();
                    if let Err(e) = s.history.clear() {
                        s.last_error = Some(format!("Could not clear history: {e}"));
                    }
                    drop(s);
                    (self.on_event)(Event::Updated);
                }
                Ok(Command::Shutdown) | Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {
                    if !running {
                        continue;
                    }
                    let now = Instant::now();
                    if now >= next_probe {
                        next_probe = now + ROUTE_PROBE;
                        if let Some(reason) = self.probe() {
                            self.quiet = 0;
                            let offline = self.state().offline;
                            if offline {
                                // Nothing to reach: wait for a route instead of failing every interval.
                                due = None;
                                self.state().next_check = None;
                            } else {
                                early = Some(reason);
                                due = Some(now);
                            }
                            (self.on_event)(Event::Updated);
                        }
                    }
                    if due.is_some_and(|at| Instant::now() >= at) {
                        self.state().trigger = early.take();
                        self.check();
                        due = Some(self.schedule());
                        (self.on_event)(Event::Updated);
                    }
                }
            }
        }
    }

    /// Plan the next check from the quiet streak; returns when it is due.
    fn schedule(&mut self) -> Instant {
        let interval = adaptive_interval(
            Duration::from_secs(self.settings.interval_secs),
            self.quiet,
            self.settings.adaptive,
        );
        let at = Instant::now() + interval;
        let mut s = self.state();
        s.interval = interval;
        s.next_check = Some(at);
        at
    }

    /// Read the route; `Some(reason)` when a check should happen now (or, when offline, stop).
    fn probe(&mut self) -> Option<&'static str> {
        let wall = SystemTime::now();
        let slept = wall.duration_since(self.last_probe_wall).is_ok_and(|d| woke_from_sleep(d, ROUTE_PROBE));
        self.last_probe_wall = wall;
        let now = route::current();
        let before = self.route.replace(now);
        let was_offline = self.state().offline;
        self.state().offline = now.offline();
        match before {
            // The first reading only sets the baseline.
            None => None,
            Some(_) if now.offline() => (!was_offline).then_some("offline"),
            Some(_) if was_offline => Some("back online"),
            Some(b) if b != now => Some("network changed"),
            _ if slept => Some("woke from sleep"),
            _ => None,
        }
    }

    fn check(&mut self) {
        self.state().checking = true;
        (self.on_event)(Event::Updated);

        let result = public_ip::fetch(&self.agent);
        let now = Local::now();

        let (ip, known, needs_intel) = {
            let mut s = self.state();
            s.checking = false;
            s.last_check = Some(now);
            s.checks += 1;
            match result {
                Ok(lookup) => {
                    s.provider = Some(lookup.provider);
                    s.last_error = None;
                    (lookup.ip, s.current, s.intel.is_none())
                }
                Err(e) => {
                    s.last_error = Some(e.clone());
                    drop(s);
                    self.quiet = 0;
                    (self.on_event)(Event::Error(e));
                    return;
                }
            }
        };

        if known == Some(ip) {
            self.quiet = self.quiet.saturating_add(1);
            // Same address. Retry intel if an earlier lookup failed.
            if needs_intel && self.wants_intel() {
                if let Some(intel) = self.gather_intel(ip) {
                    let mut s = self.state();
                    s.intel = Some(intel.clone());
                    if s.history.last().is_some_and(|e| e.ip == ip) {
                        let _ = s.history.update_last_intel(intel);
                    }
                }
            }
            return;
        }
        self.quiet = 0;

        let intel = if self.wants_intel() { self.gather_intel(ip) } else { None };
        let entry = Entry { at: now, ip, previous: known, intel: intel.clone() };

        let log_file = self.settings.log_file(&self.paths);
        let mut s = self.state();
        s.previous = known;
        s.current = Some(ip);
        s.intel = intel;
        s.last_change = Some(now);
        let mut io_errors = Vec::new();
        if let Err(e) = s.history.push(entry.clone()) {
            io_errors.push(format!("history: {e}"));
        }
        if let Err(e) = history::append_line(&log_file, &entry.log_line()) {
            io_errors.push(format!("{}: {e}", log_file.display()));
        }
        if !io_errors.is_empty() {
            s.last_error = Some(format!("Could not write log ({})", io_errors.join("; ")));
        }
        drop(s);

        // The very first address ever seen is not a "change" worth a popup.
        if self.settings.notifications && known.is_some() {
            crate::notify::ip_changed(&entry);
        }
        (self.on_event)(Event::Changed(Box::new(entry)));
    }

    fn wants_intel(&self) -> bool {
        self.settings.ip_intel || self.settings.threat_feeds
    }

    /// Location for `ip`: from the per-address cache, or looked up (politely: spaced out, and
    /// without ip-api.com while it asks us to slow down).
    fn location(&mut self, ip: IpAddr, warnings: &mut Vec<String>) -> Option<IpIntel> {
        if let Some(hit) = self.intel_cache.get(ip) {
            self.state().cached_lookups += 1;
            return Some(hit);
        }
        if let Some(last) = self.last_lookup {
            let since = last.elapsed();
            if since < LOOKUP_GAP {
                std::thread::sleep(LOOKUP_GAP - since);
            }
        }
        self.last_lookup = Some(Instant::now());
        let use_ip_api = self.ip_api_paused_until.is_none_or(|t| Instant::now() >= t);
        let (result, limited) = net::intel::lookup_with(&self.agent, ip, use_ip_api);
        if limited {
            self.ip_api_paused_until = Some(Instant::now() + IP_API_PAUSE);
        }
        match result {
            Ok(i) => {
                self.intel_cache.put(ip, &i);
                Some(i)
            }
            Err(e) => {
                warnings.push(format!("IP lookup failed: {e}"));
                None
            }
        }
    }

    /// Location lookup and threat-feed check. Returns `None` only if nothing at all could be learned.
    fn gather_intel(&mut self, ip: IpAddr) -> Option<IpIntel> {
        let mut warnings = Vec::new();
        let mut intel = if self.settings.ip_intel { self.location(ip, &mut warnings) } else { None };

        if self.settings.threat_feeds {
            let cache_dir = self.paths.cache_dir.clone();
            let feeds = self.feeds.get_or_insert_with(|| ThreatFeeds::new(cache_dir));
            let (verdict, problems) = feeds.check(&self.agent, ip);
            warnings.extend(problems);
            if verdict.tor.is_some() || verdict.attacker.is_some() || verdict.abuser.is_some() {
                let i = intel
                    .get_or_insert_with(|| IpIntel { source: "threat feeds".into(), ..Default::default() });
                i.tor = verdict.tor;
                i.attacker = verdict.attacker;
                i.abuser = verdict.abuser;
            }
        }

        self.state().warnings = warnings;
        intel
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_checks_back_off_to_the_cap() {
        let base = Duration::from_secs(15);
        assert_eq!(adaptive_interval(base, 0, true), base);
        assert_eq!(adaptive_interval(base, 3, true), base);
        assert_eq!(adaptive_interval(base, 4, true), Duration::from_secs(30));
        assert_eq!(adaptive_interval(base, 8, true), Duration::from_secs(60));
        assert_eq!(adaptive_interval(base, 1000, true), QUIET_CAP);
        assert_eq!(adaptive_interval(base, 1000, false), base, "off: always the setting");
        let long = Duration::from_secs(1800);
        assert_eq!(adaptive_interval(long, 100, true), long, "a setting above the cap is kept");
    }

    #[test]
    fn sleep_is_told_apart_from_a_busy_moment() {
        assert!(!woke_from_sleep(Duration::from_secs(4), ROUTE_PROBE));
        assert!(!woke_from_sleep(Duration::from_secs(25), ROUTE_PROBE));
        assert!(woke_from_sleep(Duration::from_secs(600), ROUTE_PROBE));
    }
}
