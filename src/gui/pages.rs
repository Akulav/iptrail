//! The pages: overview, history, settings and about.

use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{DateTime, Local};
use gpui::{
    div, img, prelude::*, px, uniform_list, App, ClickEvent, Context, Div, FontWeight, Hsla, SharedString,
    Window,
};

use super::app::{signature, IpTrail, Page, AUTHOR_URL, REPO_URL, SIDE, TITLE};
use super::theme::{alpha, Theme, R_BUTTON, R_CARD, R_ROW};
use super::widgets::*;
use crate::config::{Settings, MAX_INTERVAL_SECS, MIN_INTERVAL_SECS};
use crate::history::Entry;
use crate::install::gui::UpdateStatus;
use crate::monitor::{Command, State, QUIET_CAP};
use crate::net::intel::{IpIntel, Risk};

/// The intervals offered: a stepper over these instead of a fiddly slider.
const INTERVALS: [u64; 10] = [5, 10, 15, 30, 60, 120, 300, 600, 1800, 3600];

/// A line of the history.
const ROW: f32 = 32.0;
/// The parts of the overview. Their heights are known, so it is known how many changes fit below.
const BAR: f32 = 34.0;
const HERO: f32 = 180.0;
const FACTS: f32 = 256.0;
const RECENT_HEAD: f32 = 44.0;
const STATUS: f32 = 30.0;
const GAP: f32 = 8.0;

/// What a page is inside: below the strip of the window's buttons, next to the side bar.
fn frame() -> Div {
    div().size_full().flex().flex_col().pt(px(TITLE + 4.)).px(px(20.))
}

/// Text that ends in "…" where there is no more room. (`truncate` only cuts it off in a flexible box:
/// GPUI measures text that can't wrap once, before the width is known.)
fn one_line(d: Div) -> Div {
    d.overflow_hidden().text_ellipsis().line_clamp(1)
}

fn small(color: Hsla) -> Div {
    div().text_size(px(12.)).line_height(px(17.)).text_color(color)
}

// --- overview ------------------------------------------------------------------------------------

impl IpTrail {
    pub fn overview(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let view = window.viewport_size();
        let (width, height) = (f32::from(view.width) - SIDE - 40.0, f32::from(view.height));
        let room =
            height - (TITLE + 4.0 + BAR + 10.0 + HERO + GAP + FACTS + GAP + RECENT_HEAD + 8.0 + STATUS);
        let fit = (room / ROW).max(0.0) as usize;

        let s = self.monitor.state();
        let bar = bar(&t, &s, cx);
        let hero = hero(&t, &s, cx);
        let signals = signals_card(&t, s.intel.as_ref(), s.current.is_some());
        let details = details_card(&t, s.intel.as_ref());
        let status = status_line(&t, &s);
        let entries = s.history.entries();
        let recent: Vec<Entry> = entries.iter().rev().take(fit).cloned().collect();
        let more = entries.len() > recent.len();
        drop(s);

        let empty = recent.is_empty();
        let rows: Vec<_> = recent
            .iter()
            .enumerate()
            .map(|(i, e)| {
                let hover = alpha(t.raised, 0.6);
                row(&t, e, i == 0, i, width - 16.0, cx).hover(move |s| s.bg(hover))
            })
            .collect();
        let recent = (fit > 0).then(|| {
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.))
                .overflow_hidden()
                .rounded(px(R_CARD))
                .bg(t.surface)
                .px(px(8.))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .h(px(RECENT_HEAD))
                        .pl(px(8.))
                        .child(heading(&t, "Latest changes"))
                        .child(div().flex_1())
                        .when(more, |d| {
                            d.child(
                                button("all", &t, Kind::Plain, "Show all").h(px(28.)).px(px(12.)).on_click(
                                    cx.listener(|this, _: &ClickEvent, window, cx| {
                                        this.go(Page::History, window, cx)
                                    }),
                                ),
                            )
                        }),
                )
                .children(rows)
                .when(empty, |d| {
                    d.child(small(t.dim).px(px(8.)).child("Every change of your address will appear here."))
                })
        });
        frame()
            .child(bar)
            .child(div().h(px(10.)).flex_none())
            .child(hero)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap(px(GAP))
                    .my(px(GAP))
                    .h(px(FACTS))
                    .child(signals.flex_1().min_w(px(0.)))
                    .child(details.flex_1().min_w(px(0.))),
            )
            .child(recent.unwrap_or_else(|| div().flex_1()))
            .child(status)
    }
}

/// What is going on, and the buttons.
fn bar(t: &Theme, s: &State, cx: &mut Context<IpTrail>) -> impl IntoElement {
    let (words, color) = match (s.checking, s.running, s.offline) {
        (true, ..) => ("Checking…", t.accent),
        (_, true, true) => ("Offline", t.warn),
        (_, true, false) => ("Monitoring", t.good),
        _ => ("Paused", t.warn),
    };
    // The next check as a clock time: it doesn't need a redraw every second the way a countdown does.
    let next = match (s.running, s.checking, s.offline, s.next_check) {
        (_, true, ..) | (false, ..) => String::new(),
        (true, _, true, _) => "Waiting for a network".into(),
        (true, false, false, Some(at)) => {
            let at = Local::now()
                + chrono::Duration::from_std(at.saturating_duration_since(Instant::now()))
                    .unwrap_or_default();
            let relaxed =
                if s.interval > Duration::from_secs(60) { ", relaxed: nothing changed" } else { "" };
            format!("Next check at {}{relaxed}", at.format("%H:%M:%S"))
        }
        (true, false, false, None) => "Starting…".into(),
    };
    let running = s.running;
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(10.))
        .h(px(BAR))
        .child(div().size(px(8.)).flex_none().rounded_full().bg(color))
        .child(heading(t, words))
        .child(div().flex_1().min_w(px(0.)).map(one_line).text_size(px(13.)).text_color(t.dim).child(next))
        .child(
            button("check", t, Kind::Plain, "Check now")
                .tooltip(tooltip("F5"))
                .on_click(cx.listener(|this, _: &ClickEvent, _, _| this.monitor.send(Command::CheckNow))),
        )
        .child(
            button(
                "toggle",
                t,
                if running { Kind::Plain } else { Kind::Accent },
                if running { "Pause" } else { "Start monitoring" },
            )
            .tooltip(tooltip("Ctrl+P"))
            .on_click(cx.listener(|this, _: &ClickEvent, _, _| this.toggle_monitoring())),
        )
}

fn hero(t: &Theme, s: &State, cx: &mut Context<IpTrail>) -> impl IntoElement {
    let words = |text: &'static str| {
        div().text_size(px(22.)).line_height(px(48.)).text_color(t.dim).child(text).into_any_element()
    };
    let address = match s.current {
        Some(ip) => div()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(
                div()
                    .text_size(px(38.))
                    .line_height(px(48.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(ip.to_string()),
            )
            .child(
                symbol_button("copy-ip", t, sym::COPY, 34., "Copy (Ctrl+Shift+C)")
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.copy(ip.to_string(), cx))),
            )
            .into_any_element(),
        None if s.offline => words("No network: waiting for a connection"),
        None if s.checking || s.running => words("Looking up your address…"),
        None => words("Not checked yet"),
    };
    let intel = s.intel.as_ref();
    let place = intel.and_then(IpIntel::place);
    let network = intel.and_then(IpIntel::network);
    let held = s.last_change.map(|at| format!("Yours since {}, {}", at.format("%b %-d, %H:%M"), ago(at)));

    let entries = s.history.entries();
    let today = Local::now().date_naive();
    let total = entries.iter().filter(|e| e.previous.is_some()).count();
    let changes_today = entries.iter().filter(|e| e.at.date_naive() == today && e.previous.is_some()).count();
    let until = s.previous.and(entries.last()).map(|e| format!("until {}", e.at.format("%b %-d, %H:%M")));
    let last = s.last_check.map(|at| at.format("%H:%M:%S").to_string());
    let why = match s.trigger {
        Some(r) => format!("{r}, {}", plural(s.checks, "check", "checks")),
        None => plural(s.checks, "check", "checks"),
    };
    div()
        .flex()
        .flex_col()
        .flex_none()
        .h(px(HERO))
        .px(px(16.))
        .rounded(px(R_CARD))
        .bg(t.surface)
        .child(
            div()
                .flex()
                .flex_1()
                .items_center()
                .gap(px(20.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w(px(0.))
                        .child(address)
                        .child(
                            div()
                                .flex()
                                .gap(px(10.))
                                .text_size(px(14.))
                                .line_height(px(20.))
                                .children(place.map(|p| div().flex_none().child(p)))
                                .children(
                                    network.map(|n| {
                                        div().min_w(px(0.)).map(one_line).text_color(t.dim).child(n)
                                    }),
                                ),
                        )
                        .children(held.map(|h| small(t.dim).pt(px(2.)).child(h))),
                )
                .child(verdict(t, intel)),
        )
        .child(div().h(px(1.)).flex_none().bg(t.line))
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(16.))
                .h(px(62.))
                .child(fact(t, "Previous address", s.previous.map(|p| p.to_string()), until))
                .child(fact(t, "Last check", last, Some(why)))
                .child(fact(t, "Changes", Some(total.to_string()), Some(format!("{changes_today} today")))),
        )
}

/// A number with its name above and a remark behind it.
fn fact(t: &Theme, name: &'static str, value: Option<String>, more: Option<String>) -> impl IntoElement {
    div().flex().flex_col().flex_1().min_w(px(0.)).child(small(t.dim).child(name)).child(
        div()
            .flex()
            .items_baseline()
            .gap(px(8.))
            .child(
                div()
                    .flex_none()
                    .text_size(px(15.))
                    .line_height(px(22.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(value.unwrap_or_else(|| "–".into())),
            )
            .children(more.map(|m| small(t.dim).min_w(px(0.)).map(one_line).child(m))),
    )
}

fn verdict(t: &Theme, intel: Option<&IpIntel>) -> impl IntoElement {
    let risk = intel.map(IpIntel::risk).unwrap_or(Risk::Unknown);
    let (title, detail, color, glyph) = match risk {
        Risk::Clean => ("Clean", "No proxy, Tor or abuse signals", t.good, sym::SHIELD),
        Risk::Masked => ("Masked", "VPN, proxy, Tor or data center", t.masked, sym::HIDDEN),
        Risk::Threat => ("Flagged", "On a list of attackers or abusers", t.bad, sym::WARNING),
        Risk::Unknown => ("Unknown", "Nothing known about it yet", t.dim, sym::UNKNOWN),
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(14.))
        .px(px(16.))
        .h(px(64.))
        .rounded(px(R_BUTTON))
        .bg(alpha(color, 0.1))
        .child(symbol(glyph, 24., color))
        .child(
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(16.))
                        .line_height(px(22.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(color)
                        .child(title),
                )
                .child(small(t.text).child(detail)),
        )
}

/// A line of a card: 26 px high.
fn line() -> Div {
    div().flex().flex_none().items_center().gap(px(10.)).h(px(26.)).text_size(px(13.)).line_height(px(18.))
}

fn signal(
    t: &Theme,
    name: &'static str,
    hint: &'static str,
    value: Option<bool>,
    color: Hsla,
) -> impl IntoElement {
    let (words, ink) = match value {
        Some(true) => ("Yes", color),
        Some(false) => ("No", t.good),
        None => ("Unknown", t.dim),
    };
    // One line each; what doesn't fit of the hint is in the tooltip.
    line()
        .id(name)
        .tooltip(tooltip(hint))
        .child(div().flex_none().child(name))
        .child(small(t.dim).flex_1().min_w(px(0.)).map(one_line).child(hint))
        .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).text_color(ink).child(words))
}

fn signals_card(t: &Theme, intel: Option<&IpIntel>, have_ip: bool) -> Div {
    let get = |f: fn(&IpIntel) -> Option<bool>| intel.and_then(f);
    let title = if intel.is_none() && have_ip { "Signals: turned off or still loading" } else { "Signals" };
    card(t)
        .child(heading(t, title).pb(px(4.)))
        .child(signal(t, "Anonymous", "Tor, a proxy or a VPN", get(IpIntel::anonymous), t.masked))
        .child(signal(t, "Threat", "On a list of attackers or abusers", get(IpIntel::threat), t.bad))
        .child(signal(t, "Proxy or VPN", "Detected by ip-api.com", get(|i| i.proxy), t.masked))
        .child(signal(t, "Tor exit node", "In the Tor Project's exit list", get(|i| i.tor), t.masked))
        .child(signal(
            t,
            "Data center",
            "Belongs to a hosting or cloud provider",
            get(|i| i.hosting),
            t.masked,
        ))
        .child(signal(t, "Mobile network", "Belongs to a mobile carrier", get(|i| i.mobile), t.text))
        .child(signal(
            t,
            "Known attacker",
            "blocklist.de: attacks reported in the last 48 hours",
            get(|i| i.attacker),
            t.bad,
        ))
        .child(signal(
            t,
            "Known abuser",
            "FireHOL level 1 (Spamhaus DROP, DShield, Feodo…)",
            get(|i| i.abuser),
            t.bad,
        ))
}

fn details_card(t: &Theme, intel: Option<&IpIntel>) -> Div {
    let i = intel.cloned().unwrap_or_default();
    let coords = match (i.latitude, i.longitude) {
        (Some(lat), Some(lon)) => Some(format!("{lat:.4}, {lon:.4}")),
        _ => None,
    };
    let rows: [(&str, Option<String>); 8] = [
        ("Location", i.place()),
        ("Provider", i.isp.clone()),
        ("Organization", i.org.clone()),
        ("ASN", i.asn.clone()),
        ("Reverse DNS", i.reverse_dns.clone()),
        ("Time zone", i.timezone.clone()),
        ("Coordinates", coords),
        ("Source", (!i.source.is_empty()).then(|| i.source.clone())),
    ];
    card(t).child(heading(t, "Network").pb(px(4.))).children(rows.into_iter().map(|(name, value)| {
        line().child(div().w(px(96.)).flex_none().text_color(t.dim).child(name)).child(
            div()
                .flex_1()
                .min_w(px(0.))
                .map(one_line)
                .when(value.is_none(), |d| d.text_color(t.dim))
                .child(value.unwrap_or_else(|| "–".into())),
        )
    }))
}

/// The bottom line: a problem if there is one, else where the address came from.
fn status_line(t: &Theme, s: &State) -> impl IntoElement {
    let (words, color, all) = if let Some(e) = &s.last_error {
        (e.clone(), t.bad, e.clone())
    } else if let Some(w) = s.warnings.first() {
        (w.clone(), t.warn, s.warnings.join("\n"))
    } else {
        let mut words = s.provider.map(|p| format!("Address from {p}")).unwrap_or_default();
        if s.cached_lookups > 0 {
            let lookups = plural(s.cached_lookups, "lookup", "lookups");
            words.push_str(&format!("  ·  {lookups} answered from memory"));
        }
        (words, t.dim, String::new())
    };
    div()
        .id("status")
        .flex()
        .flex_none()
        .items_center()
        .gap(px(7.))
        .h(px(STATUS))
        .px(px(8.))
        .when(!all.is_empty(), |d| d.child(symbol(sym::WARNING, 12., color)).tooltip(tooltip(all)))
        .child(small(color).min_w(px(0.)).map(one_line).child(words))
}

// --- history -------------------------------------------------------------------------------------

/// How wide the columns are; the place and the network share the rest.
struct Columns {
    address: f32,
    time: f32,
    network: bool,
    signals: f32,
}

fn columns(width: f32) -> Columns {
    let wide = width > 760.0;
    Columns { address: 135.0, time: if wide { 150.0 } else { 130.0 }, network: wide, signals: 165.0 }
}

/// One line of the history, `width` wide.
fn row(
    t: &Theme,
    e: &Entry,
    latest: bool,
    i: usize,
    width: f32,
    cx: &mut Context<IpTrail>,
) -> gpui::Stateful<Div> {
    let c = columns(width);
    let ip = e.ip;
    let intel = e.intel.as_ref();
    let time = if c.network { "%b %-d %Y, %H:%M:%S" } else { "%b %-d %Y, %H:%M" };
    let flags = intel.map(|i| i.flag_labels()).unwrap_or_default();
    let cell = |words: Option<String>| {
        div().flex_1().min_w(px(0.)).map(one_line).text_color(t.dim).child(words.unwrap_or_default())
    };
    div()
        .id(("entry", i))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(10.))
        .w_full()
        .h(px(ROW))
        .px(px(8.))
        .rounded(px(R_ROW))
        .text_size(px(13.))
        .line_height(px(18.))
        .tooltip(tooltip(format!("{}\n\nDouble-click to copy", e.log_line())))
        .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
            if ev.click_count() >= 2 {
                this.copy(ip.to_string(), cx);
            }
        }))
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(10.))
                .w(px(c.address))
                .child(div().size(px(7.)).rounded_full().bg(if latest { t.accent } else { t.raised }))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(ip.to_string())),
        )
        .child(div().w(px(c.time)).flex_none().text_color(t.dim).child(e.at.format(time).to_string()))
        .child(cell(intel.and_then(IpIntel::place)).text_color(t.text))
        .when(c.network, |d| d.child(cell(intel.and_then(|i| i.isp.clone()))))
        .child(
            div()
                .flex()
                .flex_none()
                .gap(px(5.))
                .w(px(c.signals))
                .overflow_hidden()
                .when(e.previous.is_none(), |d| d.child(tag("first seen", t.dim)))
                .children(
                    flags
                        .into_iter()
                        .map(|f| tag(f, if matches!(f, "attacker" | "abuser") { t.bad } else { t.masked })),
                ),
        )
}

impl IpTrail {
    /// The row of the history under the mouse, wherever the list is scrolled to.
    fn row_under_mouse(&self, count: usize, window: &Window) -> Option<usize> {
        let list = self.list.0.borrow().base_handle.clone();
        let (bounds, mouse) = (list.bounds(), window.mouse_position());
        if self.covered() || !window.is_window_hovered() || !bounds.contains(&mouse) {
            return None;
        }
        let y = f32::from(mouse.y - bounds.top() - list.offset().y);
        Some((y / ROW) as usize).filter(|i| *i < count)
    }

    pub fn history(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let width = f32::from(window.viewport_size().width) - SIDE - 40.0;
        let entries: Arc<Vec<Entry>> = {
            let s = self.monitor.state();
            Arc::new(s.history.entries().iter().rev().cloned().collect())
        };
        let count = entries.len();
        let changes = entries.iter().filter(|e| e.previous.is_some()).count();
        let words = plural(changes as u64, "change of your address", "changes of your address");

        self.hot_row = self.row_under_mouse(count, window);
        let glow = self.row_glow.follow(self.hot_row.map(|i| i as f32 * ROW), window);
        let list = self.list.0.borrow().base_handle.clone();
        let (shown, scrolled) = (f32::from(list.bounds().size.height), -f32::from(list.offset().y));

        self.measure((shown, count as f32 * ROW), window);
        let c = columns(width);
        let name = |words: &'static str| small(t.dim).child(words);
        let names = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .h(px(32.))
            .px(px(8.))
            .border_b_1()
            .border_color(t.line)
            .child(name("Address").w(px(c.address)).flex_none().pl(px(17.)))
            .child(name("Since").w(px(c.time)).flex_none())
            .child(name("Place").flex_1().min_w(px(0.)))
            .when(c.network, |d| d.child(name("Provider").flex_1().min_w(px(0.))))
            .child(name("Signals").w(px(c.signals)).flex_none());

        let body = if entries.is_empty() {
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(6.))
                .pb(px(60.))
                .child(div().text_size(px(20.)).font_weight(FontWeight::SEMIBOLD).child("Nothing yet"))
                .child(div().text_color(t.dim).child("Every change of your address will appear here."))
                .into_any_element()
        } else {
            let rows = uniform_list(
                "history",
                count,
                cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                    let t = this.theme;
                    range
                        .filter_map(|i| entries.get(i).map(|e| row(&t, e, i == 0, i, width, cx)))
                        .collect::<Vec<_>>()
                }),
            )
            .track_scroll(self.list.clone())
            .size_full();
            div()
                .id("rows")
                .relative()
                .flex_1()
                .min_h(px(0.))
                .mb(px(10.))
                .overflow_hidden()
                .on_mouse_move(cx.listener(move |this, _, window, cx| {
                    if this.row_under_mouse(count, window) != this.hot_row {
                        cx.notify();
                    }
                }))
                .on_hover(cx.listener(|_, _: &bool, _, cx| cx.notify()))
                .children(glow.map(|(top, alpha_now)| {
                    div()
                        .absolute()
                        .top(px(top - scrolled + 1.))
                        .left(px(0.))
                        .right(px(0.))
                        .h(px(ROW - 2.))
                        .rounded(px(R_ROW))
                        .bg(alpha(t.raised, 0.6 * alpha_now))
                }))
                .child(rows)
                .children(scroll_line(&t, shown, count as f32 * ROW, scrolled))
                .into_any_element()
        };
        frame()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(10.))
                    .h(px(BAR))
                    .child(heading(&t, "History"))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .map(one_line)
                            .text_size(px(13.))
                            .text_color(t.dim)
                            .child(words),
                    )
                    .child(button("folder", &t, Kind::Plain, "Open the log folder").on_click(cx.listener(
                        |this, _: &ClickEvent, _, cx| {
                            let log = this.settings.log_file(&this.paths);
                            let dir = log.parent().unwrap_or(this.paths.data_dir()).to_path_buf();
                            if let Err(e) = crate::ui::open_path(&dir) {
                                this.show_toast(format!("Could not open the folder: {e}"), cx);
                            }
                        },
                    )))
                    .when(count > 0, |d| {
                        d.child(
                            button("clear", &t, Kind::Plain, "Clear…")
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.ask_clear(cx))),
                        )
                    }),
            )
            .child(div().h(px(6.)).flex_none())
            .child(names)
            .child(body)
    }
}

// --- settings and about --------------------------------------------------------------------------

impl IpTrail {
    /// How large a scrolled page is, is known only after it was drawn: draws once more if that
    /// changed, so that the scroll line is right.
    fn measure(&mut self, now: (f32, f32), window: &Window) {
        if self.measured != Some(now) {
            self.measured = Some(now);
            window.request_animation_frame();
        }
    }

    /// A page of cards: in the middle, no wider than is good to read, and it scrolls.
    fn cards(
        &mut self,
        title: Option<&'static str>,
        cards: Vec<gpui::AnyElement>,
        window: &Window,
    ) -> impl IntoElement {
        let t = self.theme;
        // said in pixels, so that the height of text that wraps is right at once
        let width = (f32::from(window.viewport_size().width) - SIDE - 60.0).min(720.0);
        let shown = f32::from(self.scroll.bounds().size.height);
        let all = shown + f32::from(self.scroll.max_offset().height);
        let line = scroll_line(&t, shown, all, -f32::from(self.scroll.offset().y));
        self.measure((shown, all), window);
        let title = title.map(|words| {
            let line = div().flex_none().pb(px(8.)).text_size(px(20.)).line_height(px(28.));
            line.font_weight(FontWeight::SEMIBOLD).child(words)
        });
        div().size_full().pt(px(TITLE)).pr(px(4.)).pb(px(4.)).child(
            div()
                .relative()
                .size_full()
                .child(
                    div().id("cards").size_full().overflow_y_scroll().track_scroll(&self.scroll).child(
                        div()
                            .mx_auto()
                            .w(px(width))
                            .pt(px(16.))
                            .pb(px(16.))
                            .flex()
                            .flex_col()
                            .gap(px(GAP))
                            .children(title)
                            .children(cards),
                    ),
                )
                .children(line),
        )
    }

    pub fn settings_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let st = self.settings.clone();
        let switch = |id, title, detail: String, on: bool, set: fn(&mut Settings, bool)| {
            switch_card(id, &t, title, detail, on)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    set(&mut this.settings, !on);
                    this.apply_settings(cx);
                }))
                .into_any_element()
        };
        let mut cards = vec![
            switch(
                "adaptive",
                "Check less often while nothing changes",
                format!(
                    "Up to every {} minutes after quiet checks. A new network (VPN, Wi-Fi, cable) is still noticed within \
                     seconds, without any request.",
                    QUIET_CAP.as_secs() / 60
                ),
                st.adaptive,
                |s, v| s.adaptive = v,
            ),
            switch(
                "autostart",
                "Start monitoring when IPTrail opens",
                "Otherwise it waits until you press the button.".into(),
                st.auto_start,
                |s, v| s.auto_start = v,
            ),
            switch(
                "notify",
                "Tell me when the address changes",
                "A notification from Windows for every change.".into(),
                st.notifications,
                |s, v| s.notifications = v,
            ),
            switch(
                "intel",
                "Location, network and VPN",
                "Asks ip-api.com, or ipwho.is if that fails. Answers are kept for a week, so going back to an address \
                 costs no request."
                    .into(),
                st.ip_intel,
                |s, v| s.ip_intel = v,
            ),
            switch(
                "feeds",
                "Tor and abuse lists",
                "From the Tor Project, blocklist.de and FireHOL. They are kept on disk, and your address is looked up \
                 in them here."
                    .into(),
                st.threat_feeds,
                |s, v| s.threat_feeds = v,
            ),
        ];
        if self.has_tray() {
            cards.push(switch(
                "min-tray",
                "Minimize to the tray",
                "The window hides next to the clock instead of in the taskbar.".into(),
                st.minimize_to_tray,
                |s, v| s.minimize_to_tray = v,
            ));
            cards.push(switch(
                "close-tray",
                "Keep running when closed",
                "Closing hides the window next to the clock. To quit, right-click the icon there.".into(),
                st.close_to_tray,
                |s, v| s.close_to_tray = v,
            ));
        }
        cards.insert(0, self.interval_card(cx).into_any_element());
        cards.push(self.log_card(cx).into_any_element());
        cards.push(
            setting(
                &t,
                "Data folder",
                self.paths.data_dir().display().to_string(),
                button("data", &t, Kind::Plain, "Open").on_click(cx.listener(
                    |this, _: &ClickEvent, _, _| {
                        let _ = crate::ui::open_path(this.paths.data_dir());
                    },
                )),
            )
            .into_any_element(),
        );
        self.cards(Some("Settings"), cards, window)
    }

    fn interval_card(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let secs = self.settings.interval_secs;
        let at = INTERVALS.iter().position(|&v| v >= secs).unwrap_or(INTERVALS.len() - 1);
        let stepper = div()
            .flex()
            .flex_none()
            .items_center()
            .rounded(px(R_BUTTON))
            .bg(t.raised)
            .child(
                symbol_button("less", &t, sym::REMOVE, 32., "More often")
                    .when(at == 0, |b| b.opacity(0.4))
                    .on_click(interval_step(-1, cx)),
            )
            .child(
                div()
                    .w(px(56.))
                    .flex()
                    .justify_center()
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(short_duration(Duration::from_secs(secs))),
            )
            .child(
                symbol_button("more", &t, sym::ADD, 32., "Less often")
                    .when(at + 1 == INTERVALS.len(), |b| b.opacity(0.4))
                    .on_click(interval_step(1, cx)),
            );
        setting(&t, "Check every", "How often your public address is looked up.", stepper)
    }

    fn log_card(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        card(&t)
            .flex_none()
            .child(heading(&t, "Log file"))
            .child(
                div()
                    .pt(px(2.))
                    .pb(px(10.))
                    .text_size(px(13.))
                    .line_height(px(18.))
                    .text_color(t.dim)
                    .child("A line of plain text for every change. Leave it empty for the usual place."),
            )
            .child(
                div()
                    .flex()
                    .gap(px(10.))
                    .child(div().flex_1().min_w(px(0.)).child(self.log_input.clone()))
                    .child(button("log-save", &t, Kind::Accent, "Save").on_click(cx.listener(
                        |this, _: &ClickEvent, _, cx| {
                            let text = this.log_input.read(cx).text().trim().to_string();
                            this.set_log_path(text, cx);
                        },
                    )))
                    .child(button("log-reset", &t, Kind::Plain, "Reset").on_click(cx.listener(
                        |this, _: &ClickEvent, _, cx| {
                            this.log_input.update(cx, |i, cx| i.set_text("", cx));
                            this.set_log_path(String::new(), cx);
                        },
                    ))),
            )
    }

    pub fn about(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let head = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(20.))
            .pt(px(4.))
            .pb(px(16.))
            .child(img(self.logo.clone()).size(px(88.)).flex_none())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(24.))
                            .line_height(px(32.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("IPTrail"),
                    )
                    .child(div().text_color(t.dim).child(format!("Version {}", env!("CARGO_PKG_VERSION"))))
                    .child(signature(&t, 16.)),
            );
        let info =
            |title: &'static str, detail: &'static str| setting(&t, title, detail, div()).into_any_element();
        let mut cards = vec![
            head.into_any_element(),
            info(
                "Watches your public address and notes every change",
                "No ads, no telemetry, no account. Written in Rust, drawn by your graphics card.",
            ),
        ];
        if let Some(control) = self.update_button("update", cx) {
            let detail: SharedString = match self.updater.status() {
                UpdateStatus::UpToDate => "This is the newest version.".into(),
                UpdateStatus::Available(info) => format!("Version {} is there.", info.version).into(),
                UpdateStatus::Ready(info, _) => format!("Version {} is ready.", info.version).into(),
                UpdateStatus::Error(e) => format!("The last look failed: {e}").into(),
                _ => "Looks for a new version on GitHub every 6 hours.".into(),
            };
            cards.push(setting(&t, "Updates", detail, control).into_any_element());
        }
        cards.push(info(
            "Thanks to",
            "ip-api.com, ipwho.is, the Tor Project, blocklist.de and FireHOL for what they tell about an address. \
             GPUI, the framework of the Zed editor, draws this window.",
        ));
        let keys = [
            ("F5, Ctrl+R", "Check now"),
            ("Ctrl+P", "Pause, go on"),
            ("Ctrl+Shift+C", "Copy the address"),
            ("Ctrl+Tab", "Next page"),
            ("Ctrl+,", "Settings"),
            ("Esc", "Back to the overview"),
        ];
        cards.push(
            card(&t)
                .flex_none()
                .child(heading(&t, "Keys").pb(px(4.)))
                .child(div().flex().flex_wrap().children(keys.map(|(key, what)| {
                    line()
                        .w(gpui::relative(0.5))
                        .child(div().w(px(100.)).flex_none().child(key))
                        .child(div().text_color(t.dim).child(what))
                })))
                .into_any_element(),
        );
        cards.push(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(10.))
                .pt(px(8.))
                .child(
                    button("akulav", &t, Kind::Accent, "Akulav on GitHub")
                        .on_click(|_, _, cx| cx.open_url(AUTHOR_URL)),
                )
                .child(
                    button("project", &t, Kind::Plain, "Project page")
                        .on_click(|_, _, cx| cx.open_url(REPO_URL)),
                )
                .child(div().flex_1())
                .child(small(t.dim).child("© 2026 Akulav. Source-available."))
                .into_any_element(),
        );
        self.cards(None, cards, window)
    }
}

/// One step along [`INTERVALS`] (−1 shorter, +1 longer).
fn interval_step(
    delta: isize,
    cx: &mut Context<IpTrail>,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let this = cx.entity().downgrade();
    move |_, _, cx| {
        let _ = this.update(cx, |this, cx| {
            let i = INTERVALS.iter().position(|&v| v >= this.settings.interval_secs).unwrap_or(0) as isize;
            let j = (i + delta).clamp(0, INTERVALS.len() as isize - 1) as usize;
            this.settings.interval_secs = INTERVALS[j].clamp(MIN_INTERVAL_SECS, MAX_INTERVAL_SECS);
            this.apply_settings(cx);
        });
    }
}

fn plural(n: u64, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// "5m ago" at minute precision (the window redraws twice a minute when idle, not every second).
fn ago(at: DateTime<Local>) -> String {
    let secs = (Local::now() - at).num_seconds().max(0) as u64;
    if secs < 60 {
        "just now".into()
    } else {
        format!("{} ago", short_duration(Duration::from_secs(secs / 60 * 60)))
    }
}

pub fn short_duration(d: Duration) -> String {
    let s = d.as_secs();
    match s {
        0..=59 => format!("{s}s"),
        60..=3599 if s.is_multiple_of(60) => format!("{}m", s / 60),
        60..=3599 => format!("{}m {}s", s / 60, s % 60),
        3600..=86_399 if s.is_multiple_of(3600) => format!("{}h", s / 3600),
        3600..=86_399 => format!("{}h {}m", s / 3600, (s % 3600) / 60),
        _ => format!("{}d {}h", s / 86_400, (s % 86_400) / 3600),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_read_naturally() {
        assert_eq!(short_duration(Duration::from_secs(15)), "15s");
        assert_eq!(short_duration(Duration::from_secs(300)), "5m");
        assert_eq!(short_duration(Duration::from_secs(125)), "2m 5s");
        assert_eq!(short_duration(Duration::from_secs(3600)), "1h");
        assert_eq!(short_duration(Duration::from_secs(90_000)), "1d 1h");
    }

    #[test]
    fn interval_presets_cover_the_allowed_range() {
        assert_eq!(INTERVALS[0], MIN_INTERVAL_SECS);
        assert_eq!(*INTERVALS.last().unwrap(), MAX_INTERVAL_SECS);
    }
}
