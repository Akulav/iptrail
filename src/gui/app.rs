//! The root view: the dashboard, settings, footer, dialogs and the tray.

use std::net::IpAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{DateTime, Local};
use futures::StreamExt;
use gpui::{
    actions, div, img, prelude::*, px, uniform_list, App, ClickEvent, ClipboardItem, Context, Entity,
    FocusHandle, Focusable, FontWeight, Hsla, Image, ImageFormat, KeyBinding, SharedString, Subscription,
    Task, Window,
};

use super::input::{InputEvent, TextInput};
use super::theme::{alpha, Theme, R_LG, R_SM};
use super::widgets::*;
use super::{native, CurrentTheme};
use crate::config::{Paths, Settings, MAX_INTERVAL_SECS, MIN_INTERVAL_SECS};
use crate::history::Entry;
use crate::install::gui::{UpdateStatus, Updater};
use crate::install::StartupInfo;
use crate::monitor::{Command, Monitor, State, QUIET_CAP};
use crate::net::intel::{IpIntel, Risk};

const REPO_URL: &str = "https://github.com/Akulav/iptrail";

/// The intervals offered: a stepper over these instead of a fiddly slider.
const INTERVALS: [u64; 10] = [5, 10, 15, 30, 60, 120, 300, 600, 1800, 3600];

actions!(iptrail, [CheckNow, ToggleMonitoring, ToggleSettings, Dismiss, CopyIp]);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("f5", CheckNow, None),
        KeyBinding::new("ctrl-r", CheckNow, None),
        KeyBinding::new("ctrl-p", ToggleMonitoring, None),
        KeyBinding::new("ctrl-,", ToggleSettings, None),
        KeyBinding::new("escape", Dismiss, None),
        KeyBinding::new("ctrl-shift-c", CopyIp, None),
    ]);
}

pub struct IpTrail {
    monitor: Monitor,
    paths: Paths,
    settings: Settings,
    updater: Updater,
    theme: Theme,
    logo: Arc<Image>,
    focus: FocusHandle,
    settings_open: bool,
    settings_tab: usize,
    confirm_clear: bool,
    toast: Option<(SharedString, u64)>,
    toast_seq: u64,
    log_input: Entity<TextInput>,
    hwnd: Option<isize>,
    tray: Option<crate::ui::tray::Tray>,
    quitting: bool,
    _tasks: Vec<Task<()>>,
    _subs: Vec<Subscription>,
}

impl IpTrail {
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        paths: Paths,
        settings: Settings,
        startup: StartupInfo,
    ) -> Self {
        // The monitor, the updater and the tray wake the window through one channel. Many wake-ups
        // in a row collapse into one redraw; nothing polls.
        let (wake_tx, mut wake_rx) = futures::channel::mpsc::unbounded::<()>();
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            let _ = wake_tx.unbounded_send(());
        });
        let monitor = {
            let wake = wake.clone();
            Monitor::spawn(paths.clone(), settings.clone(), move |event| {
                if let crate::monitor::Event::Error(e) = &event {
                    eprintln!("iptrail: {e}");
                }
                wake();
            })
        };
        let tray = match crate::ui::tray::Tray::new(wake.clone()) {
            Ok(t) => Some(t),
            Err(e) => {
                eprintln!("iptrail: tray icon unavailable: {e}");
                None
            }
        };
        let pump = cx.spawn(async move |this, cx| {
            while wake_rx.next().await.is_some() {
                while wake_rx.try_recv().is_ok() {}
                if this.update(cx, |this, cx| this.on_wake(cx)).is_err() {
                    break;
                }
            }
        });
        // Relative times ("12m ago") and the updater's schedule: once every 30 s.
        let ticker = cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_secs(30)).await;
            if this
                .update(cx, |this, cx| {
                    this.updater.tick();
                    if this.hwnd.is_none_or(native::visible) {
                        cx.notify();
                    }
                })
                .is_err()
            {
                break;
            }
        });

        let log_text = settings.log_path.as_ref().map(|p| p.display().to_string()).unwrap_or_default();
        let hint = paths.default_log.display().to_string();
        let log_input = cx.new(|cx| TextInput::new(cx, log_text, hint));
        let mut subs = vec![cx.subscribe(&log_input, |this, input, ev: &InputEvent, cx| {
            if let InputEvent::Submitted = ev {
                let text = input.read(cx).text().trim().to_string();
                this.settings.log_path = (!text.is_empty()).then(|| text.into());
                this.apply_settings(cx);
                this.show_toast("Log file saved", cx);
            }
        })];
        subs.push(cx.observe_window_appearance(window, |this, window, cx| {
            this.theme = Theme::for_appearance(window.appearance());
            cx.set_global(CurrentTheme(this.theme));
            cx.notify();
        }));
        // Minimised with "minimize to tray" on: hide into the tray.
        subs.push(cx.observe_window_bounds(window, |this, _, _| {
            if let (Some(h), true) = (this.hwnd, this.tray.is_some() && this.settings.minimize_to_tray) {
                if native::minimized(h) {
                    native::hide(h);
                }
            }
        }));
        window.on_window_should_close(cx, {
            let this = cx.entity().downgrade();
            move |window, cx| {
                let bounds = window.window_bounds();
                this.update(cx, |this, _| {
                    if this.tray.is_some() && this.settings.close_to_tray && !this.quitting {
                        if let Some(h) = this.hwnd {
                            native::hide(h);
                        }
                        return false;
                    }
                    super::save_window_state(&this.paths, bounds);
                    this.monitor.send(Command::Shutdown);
                    true
                })
                .unwrap_or(true)
            }
        });

        let toast = if let Some(from) = &startup.updated_from {
            Some(format!("Updated to {} from {from}", env!("CARGO_PKG_VERSION")))
        } else if startup.installed {
            Some("IPTrail is installed".to_string())
        } else {
            None
        };
        let mut app = Self {
            monitor,
            paths,
            settings,
            updater: Updater::new(wake),
            theme: Theme::for_appearance(window.appearance()),
            logo: Arc::new(Image::from_bytes(
                ImageFormat::Png,
                include_bytes!("../../assets/icon-64.png").to_vec(),
            )),
            focus: cx.focus_handle(),
            settings_open: false,
            settings_tab: 0,
            confirm_clear: false,
            toast: None,
            toast_seq: 0,
            log_input,
            hwnd: super::hwnd(window),
            tray,
            quitting: false,
            _tasks: vec![pump, ticker],
            _subs: subs,
        };
        if let Some(t) = toast {
            app.show_toast(t, cx);
        }
        window.focus(&app.focus);
        app
    }

    /// Something happened in the background (monitor, tray, updater).
    fn on_wake(&mut self, cx: &mut Context<Self>) {
        if let Some(tray) = &mut self.tray {
            let mut msgs = Vec::new();
            while let Some(m) = tray.poll() {
                msgs.push(m);
            }
            for msg in msgs {
                use crate::ui::tray::TrayMsg;
                match msg {
                    TrayMsg::Show => {
                        if let Some(h) = self.hwnd {
                            native::show(h);
                        }
                    }
                    TrayMsg::CheckNow => self.monitor.send(Command::CheckNow),
                    TrayMsg::ToggleMonitoring => self.toggle_monitoring(),
                    TrayMsg::Quit => self.quit(cx),
                }
            }
            let (tooltip, running) = {
                let s = self.monitor.state();
                let ip = s.current.map(|ip| ip.to_string()).unwrap_or_else(|| "no IP yet".into());
                (format!("IPTrail — {ip} ({})", if s.running { "monitoring" } else { "paused" }), s.running)
            };
            if let Some(tray) = &mut self.tray {
                tray.sync(tooltip, running);
            }
        }
        // hidden in the tray: nothing to draw
        if self.hwnd.is_none_or(native::visible) {
            cx.notify();
        }
    }

    fn quit(&mut self, cx: &mut Context<Self>) {
        self.quitting = true;
        self.monitor.send(Command::Shutdown);
        cx.quit();
    }

    fn toggle_monitoring(&self) {
        let running = self.monitor.state().running;
        self.monitor.send(if running { Command::Pause } else { Command::Start });
    }

    fn apply_settings(&mut self, cx: &mut Context<Self>) {
        self.settings = self.settings.clone().sanitized();
        if let Err(e) = self.settings.save(&self.paths) {
            self.show_toast(format!("Could not save settings: {e}"), cx);
        }
        self.monitor.send(Command::UpdateSettings(self.settings.clone()));
        cx.notify();
    }

    fn show_toast(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.toast_seq += 1;
        let seq = self.toast_seq;
        self.toast = Some((text.into(), seq));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(2600)).await;
            let _ = this.update(cx, |this, cx| {
                if this.toast.as_ref().is_some_and(|(_, s)| *s == seq) {
                    this.toast = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn copy(&mut self, text: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
        self.show_toast(format!("Copied {text}"), cx);
    }

    // ---------------------------------------------------------------------------------------------

    fn top_bar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let (running, checking, offline) = {
            let s = self.monitor.state();
            (s.running, s.checking, s.offline)
        };
        let (label, color) = match (checking, running, offline) {
            (true, ..) => ("Checking…", t.accent),
            (_, true, true) => ("Offline", t.warn),
            (_, true, false) => ("Monitoring", t.good),
            _ => ("Paused", t.warn),
        };
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(20.))
            .pt(px(12.))
            .pb(px(10.))
            .child(img(self.logo.clone()).size(px(34.)).flex_none())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .font_family(super::fonts().display)
                            .text_size(px(20.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.text)
                            .child("IPTrail"),
                    )
                    .child(div().text_size(px(12.)).text_color(t.text_3).child("Public IP monitor")),
            )
            .child(chip(&t, "", label, color))
            .child(div().flex_1())
            .child(
                button(
                    "toggle",
                    &t,
                    if running { Kind::Ghost } else { Kind::Primary },
                    if running { ph::PAUSE } else { ph::PLAY },
                    if running { "Pause" } else { "Start monitoring" },
                )
                .tooltip(tooltip("Ctrl+P"))
                .on_click(cx.listener(|this, _: &ClickEvent, _, _| this.toggle_monitoring())),
            )
            .child(
                button("check", &t, Kind::Ghost, ph::ARROW_CLOCKWISE, "Check now")
                    .tooltip(tooltip("Check the public IP now (F5)"))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, _| this.monitor.send(Command::CheckNow))),
            )
            .child(
                button(
                    "settings",
                    &t,
                    if self.settings_open { Kind::Primary } else { Kind::Ghost },
                    ph::GEAR_SIX,
                    "Settings",
                )
                .tooltip(tooltip("Ctrl+,"))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.settings_open = !this.settings_open;
                    cx.notify();
                })),
            )
    }

    fn dashboard(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let s = self.monitor.state();
        let hero = hero(&t, &s, cx);
        let stats = stats_row(&t, &s);
        let signals = signals_card(&t, s.intel.as_ref(), s.current.is_some());
        let details = details_card(&t, s.intel.as_ref());
        let entries: Arc<Vec<Entry>> = Arc::new(s.history.entries().iter().rev().cloned().collect());
        drop(s);
        let history = self.history_card(entries, cx);
        // Everything fits in the window: three columns share the height left under the hero and
        // stats, and only the history list scrolls (inside its card). Below the minimum the page
        // scrolls instead of squeezing the cards.
        let wide = window.viewport_size().width > px(1000.);
        let column = || div().flex().flex_col().gap(px(12.)).flex_1().min_w(px(0.)).min_h(px(0.));
        div()
            .id("dashboard")
            .size_full()
            .overflow_y_scroll()
            .px(px(20.))
            .pb(px(14.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(hero)
            .child(stats)
            .child(
                div()
                    .flex()
                    .gap(px(12.))
                    .flex_1()
                    .min_h(px(330.))
                    .child(column().child(signals.flex_1()))
                    .map(|d| {
                        if wide {
                            d.child(column().child(details.flex_1())).child(column().child(history))
                        } else {
                            d.child(column().child(details).child(history))
                        }
                    }),
            )
    }

    fn history_card(&mut self, entries: Arc<Vec<Entry>>, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let header = div()
            .flex()
            .items_center()
            .child(card_title(&t, ph::LIST, "Change history"))
            .child(div().flex_1())
            .child(icon_button("open-folder", &t, ph::FOLDER_OPEN, 32., "Open the log folder").on_click(
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    let log = this.settings.log_file(&this.paths);
                    let dir = log.parent().unwrap_or(this.paths.data_dir()).to_path_buf();
                    if let Err(e) = crate::ui::open_path(&dir) {
                        this.show_toast(format!("Could not open folder: {e}"), cx);
                    }
                }),
            ))
            .child(icon_button("clear", &t, ph::TRASH, 32., "Clear history").on_click(cx.listener(
                |this, _: &ClickEvent, _, cx| {
                    this.confirm_clear = true;
                    cx.notify();
                },
            )));
        let body = if entries.is_empty() {
            div()
                .py(px(36.))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(8.))
                .child(icon(ph::BROADCAST, 30., t.text_3))
                .child(div().text_color(t.text_2).child("Every address change will appear here."))
                .into_any_element()
        } else {
            let n = entries.len();
            let list = entries.clone();
            uniform_list(
                "history",
                n,
                cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                    let t = this.theme;
                    range
                        .filter_map(|i| list.get(i).map(|e| history_row(&t, e, i == 0, i, cx)))
                        .collect::<Vec<_>>()
                }),
            )
            .flex_1()
            .min_h(px(0.))
            .into_any_element()
        };
        card(&t).flex_1().min_h(px(0.)).child(header).child(body)
    }

    fn settings_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let tray = self.tray.is_some();
        let tabs: Vec<(&'static str, &'static str, usize)> = [
            Some((ph::TIMER, "Monitoring", 0)),
            Some((ph::DETECTIVE, "Intelligence", 1)),
            tray.then_some((ph::SIDEBAR, "Window", 2)),
            Some((ph::HARD_DRIVES, "Files", 3)),
        ]
        .into_iter()
        .flatten()
        .collect();
        if !tabs.iter().any(|(_, _, p)| *p == self.settings_tab) {
            self.settings_tab = 0;
        }
        let strip = div()
            .flex()
            .gap(px(4.))
            .p(px(4.))
            .rounded(px(R_SM + 2.))
            .bg(t.surface_2)
            .border_1()
            .border_color(t.border)
            .children(tabs.iter().map(|&(glyph, label, page)| {
                let active = self.settings_tab == page;
                let hover = t.surface_3;
                div()
                    .id(("tab", page))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .h(px(34.))
                    .px(px(14.))
                    .rounded(px(R_SM - 2.))
                    .cursor_pointer()
                    .text_size(px(13.5))
                    .when(active, |d| {
                        d.bg(t.surface).shadow_sm().font_weight(FontWeight::SEMIBOLD).text_color(t.text)
                    })
                    .when(!active, |d| d.text_color(t.text_2).hover(move |s| s.bg(hover)))
                    .child(icon(glyph, 16., if active { t.accent } else { t.text_2 }))
                    .child(label)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.settings_tab = page;
                        cx.notify();
                    }))
            }));
        let st = self.settings.clone();
        let toggle = |id: &'static str, on: bool, set: fn(&mut Settings, bool), cx: &mut Context<Self>| {
            setting_switch(&t, id, on, set, cx)
        };
        let body = match self.settings_tab {
            0 => {
                let idx = INTERVALS.iter().position(|&v| v >= st.interval_secs).unwrap_or(INTERVALS.len() - 1);
                let step = interval_step;
                let stepper = div()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .p(px(2.))
                    .rounded(px(R_SM))
                    .bg(t.surface_2)
                    .border_1()
                    .border_color(t.border_strong)
                    .child(icon_button("int-down", &t, ph::MINUS, 30., "Shorter").when(idx > 0, |b| b.on_click(step(-1, cx))))
                    .child(div().min_w(px(70.)).flex().justify_center().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(short_duration(Duration::from_secs(st.interval_secs))))
                    .child(icon_button("int-up", &t, ph::PLUS, 30., "Longer").when(idx + 1 < INTERVALS.len(), |b| b.on_click(step(1, cx))));
                card(&t)
                    .child(card_title(&t, ph::TIMER, "Monitoring"))
                    .child(setting_row(&t, "Check every", "How often the public IP is looked up", stepper))
                    .child(separator(&t))
                    .child(setting_row(
                        &t,
                        "Check less often while nothing changes",
                        format!(
                            "Up to every {} after quiet checks. A new network (VPN, Wi-Fi, cable) is still noticed within seconds, without any request.",
                            short_duration(QUIET_CAP)
                        ),
                        toggle("adaptive", st.adaptive, |s, v| s.adaptive = v, cx),
                    ))
                    .child(separator(&t))
                    .child(setting_row(&t, "Start monitoring when IPTrail opens", "", toggle("autostart", st.auto_start, |s, v| s.auto_start = v, cx)))
                    .child(separator(&t))
                    .child(setting_row(&t, "Notify me when the IP changes", "A desktop notification for every change", toggle("notify", st.notifications, |s, v| s.notifications = v, cx)))
                    .into_any_element()
            }
            1 => card(&t)
                .child(card_title(&t, ph::DETECTIVE, "Intelligence"))
                .child(div().text_size(px(12.5)).text_color(t.text_3).child("Free sources, no API key. Lookups are remembered per address for a week, so switching back to an address costs no request."))
                .child(setting_row(&t, "Location, network and proxy/VPN status", "ip-api.com, falling back to ipwho.is", toggle("intel", st.ip_intel, |s, v| s.ip_intel = v, cx)))
                .child(separator(&t))
                .child(setting_row(
                    &t,
                    "Tor and abuse blocklists",
                    "Tor Project exit list, blocklist.de and FireHOL level 1, kept on disk and refreshed only when they change",
                    toggle("feeds", st.threat_feeds, |s, v| s.threat_feeds = v, cx),
                ))
                .into_any_element(),
            2 => card(&t)
                .child(card_title(&t, ph::SIDEBAR, "System tray"))
                .child(setting_row(&t, "Minimize to tray", "The window hides to the tray icon when minimized", toggle("min-tray", st.minimize_to_tray, |s, v| s.minimize_to_tray = v, cx)))
                .child(separator(&t))
                .child(setting_row(&t, "Close button hides to tray", "Quit from the tray menu instead", toggle("close-tray", st.close_to_tray, |s, v| s.close_to_tray = v, cx)))
                .into_any_element(),
            _ => card(&t)
                .child(card_title(&t, ph::FILE_TEXT, "Change log file"))
                .child(div().text_size(px(12.5)).text_color(t.text_3).child("A plain-text line for every change. Leave empty for the default; press Enter to save."))
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(div().flex_1().min_w(px(0.)).child(self.log_input.clone()))
                        .child(button("log-save", &t, Kind::Primary, "", "Save").on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            let text = this.log_input.read(cx).text().trim().to_string();
                            this.settings.log_path = (!text.is_empty()).then(|| text.into());
                            this.apply_settings(cx);
                            this.show_toast("Log file saved", cx);
                        })))
                        .child(button("log-reset", &t, Kind::Ghost, "", "Reset").on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.log_input.update(cx, |i, cx| i.set_text("", cx));
                            this.settings.log_path = None;
                            this.apply_settings(cx);
                        }))),
                )
                .child(separator(&t))
                .child(setting_row(
                    &t,
                    "Data folder",
                    self.paths.data_dir().display().to_string(),
                    button("data", &t, Kind::Ghost, ph::FOLDER_OPEN, "Open").on_click(cx.listener(|this, _: &ClickEvent, _, _| {
                        let _ = crate::ui::open_path(this.paths.data_dir());
                    })),
                ))
                .child(separator(&t))
                .child(setting_row(
                    &t,
                    "Project page",
                    "Source code, releases and issues on GitHub",
                    button("gh", &t, Kind::Ghost, ph::GITHUB_LOGO, "GitHub").on_click(|_, _, cx| cx.open_url(REPO_URL)),
                ))
                .child(separator(&t))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .text_size(px(12.5))
                        .text_color(t.text_2)
                        .child(div().flex().gap(px(8.)).child(icon(ph::KEYBOARD, 15., t.text_3)).child("Shortcuts"))
                        .child("F5 or Ctrl+R: check now  ·  Ctrl+P: pause or resume  ·  Ctrl+,: settings  ·  Ctrl+Shift+C: copy the IP  ·  Esc: close"),
                )
                .into_any_element(),
        };
        div().id("settings").size_full().overflow_y_scroll().child(
            div()
                .mx_auto()
                .w_full()
                .max_w(px(860.))
                .px(px(24.))
                .pb(px(20.))
                .flex()
                .flex_col()
                .gap(px(14.))
                .child(
                    div()
                        .flex()
                        .items_end()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .font_family(super::fonts().display)
                                        .text_size(px(22.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child("Settings"),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .text_color(t.text_3)
                                        .child("Changes are saved right away."),
                                ),
                        )
                        .child(div().flex_1())
                        .child(button("close-settings", &t, Kind::Ghost, ph::X, "Close").on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.settings_open = false;
                                cx.notify();
                            }),
                        )),
                )
                .child(div().flex().child(strip))
                .child(body),
        )
    }

    fn footer(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let s = self.monitor.state();
        let status = if let Some(err) = &s.last_error {
            Some(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_color(t.bad)
                    .child(icon(ph::WARNING_CIRCLE, 14., t.bad))
                    .child(div().truncate().child(err.clone()))
                    .into_any_element(),
            )
        } else if let Some(w) = s.warnings.first() {
            Some(
                div()
                    .id("warn")
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_color(t.warn)
                    .child(icon(ph::WARNING_CIRCLE, 14., t.warn))
                    .child(div().truncate().child(w.clone()))
                    .tooltip(tooltip(s.warnings.join("\n")))
                    .into_any_element(),
            )
        } else {
            s.provider.map(|p| {
                let cached = if s.cached_lookups > 0 {
                    format!("  ·  {} lookups from cache", s.cached_lookups)
                } else {
                    String::new()
                };
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_color(t.text_3)
                    .child(div().size(px(7.)).rounded_full().bg(t.good))
                    .child(format!("Connected via {p}{cached}"))
                    .into_any_element()
            })
        };
        drop(s);
        let update: Option<gpui::AnyElement> = match self.updater.status() {
            UpdateStatus::Available(info) => Some(
                button(
                    "update",
                    &t,
                    Kind::Primary,
                    ph::ARROW_CIRCLE_UP,
                    format!("Update to {}", info.version),
                )
                .h(px(28.))
                .tooltip(tooltip("Download the new version from GitHub (verified with SHA-256)"))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.updater.download(info.clone());
                    cx.notify();
                }))
                .into_any_element(),
            ),
            UpdateStatus::Downloading { done, total } => Some(
                div()
                    .text_color(t.text_2)
                    .child(format!("Downloading update… {}%", (done * 100).checked_div(total).unwrap_or(0)))
                    .into_any_element(),
            ),
            UpdateStatus::Ready(..) => Some(
                button("apply", &t, Kind::Primary, ph::ARROW_CLOCKWISE, "Restart & update")
                    .h(px(28.))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        if this.updater.apply() {
                            this.quit(cx);
                        }
                    }))
                    .into_any_element(),
            ),
            UpdateStatus::Error(e) => Some(
                button("retry-update", &t, Kind::Subtle, "", "Retry update check")
                    .h(px(28.))
                    .tooltip(tooltip(format!("Update check failed: {e}")))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, _| this.updater.check_now()))
                    .into_any_element(),
            ),
            UpdateStatus::Checking => {
                Some(div().text_color(t.text_3).child("Checking for updates…").into_any_element())
            }
            UpdateStatus::Idle | UpdateStatus::UpToDate => Updater::enabled().then(|| {
                button("check-update", &t, Kind::Subtle, "", "Check for updates")
                    .h(px(28.))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, _| this.updater.check_now()))
                    .into_any_element()
            }),
        };
        div()
            .flex()
            .items_center()
            .gap(px(14.))
            .px(px(20.))
            .py(px(8.))
            .border_t_1()
            .border_color(t.border)
            .text_size(px(12.))
            .child(div().flex_1().min_w(px(0.)).children(status))
            .child(
                div()
                    .text_color(t.text_3)
                    .child("ip-api.com · ipwho.is · Tor Project · blocklist.de · FireHOL"),
            )
            .children(update)
            .child(
                div()
                    .id("version")
                    .text_color(t.accent)
                    .cursor_pointer()
                    .hover(|s| s.underline())
                    .child(format!("v{}", env!("CARGO_PKG_VERSION")))
                    .on_click(|_, _, cx| cx.open_url(REPO_URL)),
            )
    }

    fn confirm_view(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        if !self.confirm_clear {
            return None;
        }
        let t = self.theme;
        Some(
            div()
                .id("confirm")
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(t.scrim)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.confirm_clear = false;
                    cx.notify();
                }))
                .child(
                    div()
                        .id("confirm-box")
                        .w(px(380.))
                        .p(px(24.))
                        .rounded(px(R_LG))
                        .bg(t.surface)
                        .border_1()
                        .border_color(t.border_strong)
                        .shadow_lg()
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .child(
                            div()
                                .font_family(super::fonts().display)
                                .text_size(px(18.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("Clear history?"),
                        )
                        .child(div().text_size(px(13.5)).text_color(t.text_2).child(
                            "Removes every recorded change from IPTrail. The plain-text log file is kept.",
                        ))
                        .child(
                            div()
                                .mt(px(10.))
                                .flex()
                                .justify_end()
                                .gap(px(8.))
                                .child(button("no", &t, Kind::Ghost, "", "Cancel").on_click(cx.listener(
                                    |this, _: &ClickEvent, _, cx| {
                                        this.confirm_clear = false;
                                        cx.notify();
                                    },
                                )))
                                .child(button("yes", &t, Kind::Danger, ph::TRASH, "Clear").on_click(
                                    cx.listener(|this, _: &ClickEvent, _, cx| {
                                        this.monitor.send(Command::ClearHistory);
                                        this.confirm_clear = false;
                                        cx.notify();
                                    }),
                                )),
                        ),
                ),
        )
    }
}

// --- dashboard pieces (pure functions of the monitor state) --------------------------------------

fn hero(t: &Theme, s: &State, cx: &mut Context<IpTrail>) -> impl IntoElement {
    let ip_line = match s.current {
        Some(ip) => div()
            .flex()
            .items_center()
            .gap(px(12.))
            .child(
                div()
                    .font_family(super::fonts().mono)
                    .text_size(px(34.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.text)
                    .child(ip.to_string()),
            )
            .child(
                icon_button("copy-ip", t, ph::COPY, 34., "Copy (Ctrl+Shift+C)")
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.copy(ip.to_string(), cx))),
            ),
        None if s.offline => {
            div().text_size(px(24.)).text_color(t.text_2).child("No network: waiting for a connection")
        }
        None if s.checking || s.running => {
            div().text_size(px(24.)).text_color(t.text_2).child("Looking up your address…")
        }
        None => div().text_size(px(24.)).text_color(t.text_2).child("Not checked yet"),
    };
    let meta = s.intel.as_ref().map(|intel| {
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .text_size(px(14.))
            .children(intel.country_code.clone().map(|cc| chip(t, "", cc, t.accent)))
            .children(intel.place().map(|p| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .text_color(t.text)
                    .child(icon(ph::MAP_PIN, 14., t.text_3))
                    .child(p)
            }))
            .children(intel.network().map(|n| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .text_color(t.text_2)
                    .child(icon(ph::BUILDINGS, 14., t.text_3))
                    .child(n)
            }))
    });
    let held = s.last_change.map(|at| {
        div().text_size(px(12.5)).text_color(t.text_3).child(format!(
            "Held since {} ({})",
            at.format("%b %e, %H:%M"),
            ago(at)
        ))
    });
    card(t).child(
        div()
            .flex()
            .items_center()
            .gap(px(20.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.))
                    .gap(px(4.))
                    .child(kicker(t, "Current public IP"))
                    .child(ip_line)
                    .children(meta)
                    .children(held),
            )
            .child(risk_badge(t, s.intel.as_ref())),
    )
}

fn risk_badge(t: &Theme, intel: Option<&IpIntel>) -> impl IntoElement {
    let risk = intel.map(IpIntel::risk).unwrap_or(Risk::Unknown);
    let (title, sub, color, glyph) = match risk {
        Risk::Clean => ("Clean", "No proxy, Tor or abuse signals", t.good, ph::SHIELD_CHECK),
        Risk::Masked => ("Masked", "VPN, proxy, Tor or data-center address", t.brand_b, ph::DETECTIVE),
        Risk::Threat => ("Flagged", "Listed on an attack/abuse blocklist", t.bad, ph::SHIELD_WARNING),
        Risk::Unknown => ("Unknown", "No intelligence yet", t.text_3, ph::QUESTION),
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(12.))
        .w(px(270.))
        .px(px(16.))
        .py(px(14.))
        .rounded(px(R_LG - 4.))
        .bg(alpha(color, 0.1))
        .border_1()
        .border_color(alpha(color, 0.4))
        .child(icon(glyph, 32., color))
        .child(
            div()
                .flex()
                .flex_col()
                .min_w(px(0.))
                .child(
                    div().text_size(px(18.)).font_weight(FontWeight::SEMIBOLD).text_color(color).child(title),
                )
                .child(div().text_size(px(12.)).text_color(t.text_2).child(sub)),
        )
}

fn stat(
    t: &Theme,
    glyph: &'static str,
    label: &'static str,
    value: String,
    sub: String,
    mono: bool,
) -> impl IntoElement {
    card(t)
        .flex_1()
        .min_w(px(0.))
        .gap(px(4.))
        .child(
            div().flex().items_center().gap(px(6.)).child(icon(glyph, 14., t.text_3)).child(kicker(t, label)),
        )
        .child(
            div()
                .text_size(px(20.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(t.text)
                .truncate()
                .when(mono, |d| d.font_family(super::fonts().mono))
                .child(value),
        )
        .child(div().text_size(px(12.)).text_color(t.text_3).truncate().child(sub))
}

fn stats_row(t: &Theme, s: &State) -> impl IntoElement {
    let entries = s.history.entries();
    let today = Local::now().date_naive();
    let changes_today = entries.iter().filter(|e| e.at.date_naive() == today && e.previous.is_some()).count();
    // The next check as a clock time: it doesn't need a redraw every second the way a countdown does.
    let next = match (s.running, s.checking, s.offline, s.next_check) {
        (_, true, ..) => "checking now".to_string(),
        (true, _, true, _) => "waiting for a network".to_string(),
        (true, false, false, Some(at)) => {
            let at = Local::now()
                + chrono::Duration::from_std(at.saturating_duration_since(Instant::now()))
                    .unwrap_or_default();
            let relaxed =
                if s.interval > Duration::from_secs(60) { "  ·  relaxed, nothing changed" } else { "" };
            format!("next at {}{relaxed}", at.format("%H:%M:%S"))
        }
        (true, false, false, None) => "starting…".to_string(),
        (false, ..) => "monitoring paused".to_string(),
    };
    let (prev, prev_sub) = match s.previous {
        Some(p) => (
            p.to_string(),
            entries.last().map(|e| format!("until {}", e.at.format("%b %e, %H:%M"))).unwrap_or_default(),
        ),
        None => ("—".to_string(), "no change recorded yet".to_string()),
    };
    let last = s.last_check.map(|t| t.format("%H:%M:%S").to_string()).unwrap_or_else(|| "—".into());
    let total = entries.iter().filter(|e| e.previous.is_some()).count();
    let trigger = s.trigger.map(|r| format!(" ({r})")).unwrap_or_default();
    div()
        .flex()
        .gap(px(14.))
        .child(stat(t, ph::ARROW_CLOCKWISE, "Previous IP", prev, prev_sub, s.previous.is_some()))
        .child(stat(t, ph::CLOCK, "Last check", format!("{last}{trigger}"), next, false))
        .child(stat(
            t,
            ph::PULSE,
            "Changes",
            total.to_string(),
            format!("{changes_today} today · {} this session", plural(s.checks, "check", "checks")),
            false,
        ))
}

fn signal_row(
    t: &Theme,
    label: &'static str,
    hint: &'static str,
    value: Option<bool>,
    color: Hsla,
) -> impl IntoElement {
    let (text, c) = match value {
        Some(true) => ("Yes", color),
        Some(false) => ("No", t.good),
        None => ("Unknown", t.text_3),
    };
    // One line per signal so the card fits beside the others; the hint is shortened, the tooltip has it all.
    div()
        .id(label)
        .flex()
        .items_center()
        .gap(px(10.))
        .tooltip(tooltip(hint))
        .child(div().flex_none().text_size(px(13.5)).text_color(t.text).child(label))
        .child(div().flex_1().min_w(px(0.)).text_size(px(11.5)).text_color(t.text_3).truncate().child(hint))
        .child(chip(t, "", text, c))
}

fn signals_card(t: &Theme, intel: Option<&IpIntel>, have_ip: bool) -> gpui::Div {
    let get = |f: fn(&IpIntel) -> Option<bool>| intel.and_then(f);
    card(t)
        .gap(px(7.))
        .child(card_title(t, ph::SHIELD_CHECK, "Anonymity & threat signals"))
        .child(signal_row(t, "Anonymous", "Tor or proxy/VPN detected", get(IpIntel::anonymous), t.brand_b))
        .child(signal_row(t, "Threat", "Listed as attacker or abuser", get(IpIntel::threat), t.bad))
        .child(separator(t))
        .child(signal_row(
            t,
            "Proxy / VPN",
            "ip-api.com proxy, VPN or Tor detection",
            get(|i| i.proxy),
            t.brand_b,
        ))
        .child(signal_row(t, "Tor exit node", "Tor Project bulk exit list", get(|i| i.tor), t.brand_b))
        .child(signal_row(t, "Data center", "Hosting / cloud provider range", get(|i| i.hosting), t.brand_b))
        .child(signal_row(t, "Mobile network", "Cellular carrier", get(|i| i.mobile), t.accent))
        .child(signal_row(
            t,
            "Known attacker",
            "blocklist.de: attacks reported in the last 48 h",
            get(|i| i.attacker),
            t.bad,
        ))
        .child(signal_row(
            t,
            "Known abuser",
            "FireHOL level 1 (Spamhaus DROP, DShield, Feodo…)",
            get(|i| i.abuser),
            t.bad,
        ))
        .when(intel.is_none() && have_ip, |c| {
            c.child(
                div()
                    .text_size(px(12.))
                    .text_color(t.text_3)
                    .child("Intelligence lookups are disabled or still loading."),
            )
        })
}

fn details_card(t: &Theme, intel: Option<&IpIntel>) -> gpui::Div {
    let i = intel.cloned().unwrap_or_default();
    let coords = match (i.latitude, i.longitude) {
        (Some(lat), Some(lon)) => Some(format!("{lat:.4}, {lon:.4}")),
        _ => None,
    };
    let rows: [(&str, Option<String>); 8] = [
        ("Location", i.place()),
        ("ISP", i.isp.clone()),
        ("Organization", i.org.clone()),
        ("ASN", i.asn.clone()),
        ("Reverse DNS", i.reverse_dns.clone()),
        ("Time zone", i.timezone.clone()),
        ("Coordinates", coords),
        ("Source", (!i.source.is_empty()).then(|| i.source.clone())),
    ];
    card(t).child(card_title(t, ph::GLOBE, "Network details")).children(rows.into_iter().map(|(k, v)| {
        div()
            .flex()
            .gap(px(14.))
            .text_size(px(13.))
            .child(div().w(px(110.)).flex_none().text_color(t.text_3).child(k))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .text_color(if v.is_some() { t.text } else { t.text_3 })
                    .child(v.unwrap_or_else(|| "—".into())),
            )
    }))
}

fn history_row(t: &Theme, e: &Entry, latest: bool, i: usize, cx: &mut Context<IpTrail>) -> gpui::AnyElement {
    let ip: IpAddr = e.ip;
    let mut sub = e.at.format("%a %b %e %Y, %H:%M:%S").to_string();
    if let Some(place) = e.intel.as_ref().and_then(IpIntel::place) {
        sub.push_str(&format!("  ·  {place}"));
    }
    let flags = e.intel.as_ref().map(|i| i.flag_labels()).unwrap_or_default();
    let hover = t.surface_2;
    div()
        .id(("entry", i))
        .h(px(52.))
        .flex()
        .items_center()
        .gap(px(12.))
        .px(px(10.))
        .rounded(px(R_SM))
        .when(latest, |d| d.bg(t.accent_soft))
        .when(!latest, |d| d.hover(move |s| s.bg(hover)))
        .cursor_pointer()
        .tooltip(tooltip(format!("{}\n\nDouble-click to copy", e.log_line())))
        .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
            if ev.click_count() >= 2 {
                this.copy(ip.to_string(), cx);
            }
        }))
        .child(div().size(px(9.)).flex_none().rounded_full().bg(if latest { t.accent } else { t.text_3 }))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.))
                .gap(px(2.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(
                            div()
                                .font_family(super::fonts().mono)
                                .text_size(px(14.5))
                                .text_color(t.text)
                                .child(ip.to_string()),
                        )
                        .when(e.previous.is_none(), |d| d.child(chip(t, "", "first seen", t.text_3)))
                        .children(flags.into_iter().map(|f| {
                            chip(t, "", f, if matches!(f, "attacker" | "abuser") { t.bad } else { t.brand_b })
                        })),
                )
                .child(div().text_size(px(12.)).text_color(t.text_3).truncate().child(sub)),
        )
        .into_any_element()
}

/// A switch bound to one setting.
fn setting_switch(
    t: &Theme,
    id: &'static str,
    on: bool,
    set: fn(&mut Settings, bool),
    cx: &mut Context<IpTrail>,
) -> impl IntoElement {
    let this = cx.entity().downgrade();
    switch(id, t, on, move |v, _, cx| {
        let _ = this.update(cx, |this, cx| {
            set(&mut this.settings, v);
            this.apply_settings(cx);
        });
    })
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

impl Focusable for IpTrail {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for IpTrail {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(debug_assertions)]
        if std::env::var_os("IPTRAIL_TRACE_RENDER").is_some() {
            eprintln!("render {:?}", Instant::now());
        }
        let t = self.theme;
        let top = self.top_bar(cx);
        let main: gpui::AnyElement = if self.settings_open {
            self.settings_page(cx).into_any_element()
        } else {
            self.dashboard(window, cx).into_any_element()
        };
        let footer = self.footer(cx);
        let confirm = self.confirm_view(cx);
        let toast = self.toast.as_ref().map(|(text, _)| {
            div().absolute().bottom(px(56.)).left(px(0.)).right(px(0.)).flex().justify_center().child(
                div()
                    .px(px(14.))
                    .py(px(8.))
                    .rounded(px(R_SM))
                    .bg(t.surface_3)
                    .border_1()
                    .border_color(t.border_strong)
                    .shadow_lg()
                    .text_color(t.text)
                    .child(text.clone()),
            )
        });
        div()
            .id("root")
            .key_context("IpTrail")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &CheckNow, _, _| this.monitor.send(Command::CheckNow)))
            .on_action(cx.listener(|this, _: &ToggleMonitoring, _, _| this.toggle_monitoring()))
            .on_action(cx.listener(|this, _: &ToggleSettings, _, cx| {
                this.settings_open = !this.settings_open;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &Dismiss, window, cx| {
                if this.confirm_clear {
                    this.confirm_clear = false;
                } else {
                    this.settings_open = false;
                }
                window.focus(&this.focus);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &CopyIp, _, cx| {
                let ip = this.monitor.state().current;
                if let Some(ip) = ip {
                    this.copy(ip.to_string(), cx);
                }
            }))
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(t.bg)
            .text_color(t.text)
            .font_family(super::fonts().ui)
            .text_size(px(14.))
            .child(top)
            .child(div().flex_1().min_h(px(0.)).child(main))
            .child(footer)
            .children(toast)
            .children(confirm)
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
