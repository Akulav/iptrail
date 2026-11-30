//! The desktop window.

mod theme;
#[cfg(windows)]
pub(crate) mod tray;
mod widgets;

use crate::config::{Paths, Settings, MAX_INTERVAL_SECS, MIN_INTERVAL_SECS};
use crate::history::Entry;
use crate::install::gui::{InstallPrompt, PromptResult, Updater};
use crate::monitor::{Command, Event, Monitor, State};
use crate::net::intel::{IpIntel, Risk};
use chrono::{DateTime, Local};
use eframe::egui::{self, Color32, FontId, Layout, RichText, ScrollArea, Ui, ViewportCommand};
use std::path::Path;
use std::time::{Duration, Instant};
use theme::{AMBER, CYAN, FAINT, GREEN, INDIGO, MUTED, RED, TEXT};
use widgets::{
    caption, card, chip, ghost_button, kv_row, pill, primary_button, section_title, signal_row, stat, Glyph,
};

pub const APP_NAME: &str = "IPTrail";
const REPO_URL: &str = "https://github.com/Akulav/ip-change-logger";

pub fn run(paths: Paths, settings: Settings, startup: crate::install::StartupInfo) -> eframe::Result {
    let icon =
        eframe::icon_data::from_png_bytes(include_bytes!("../../assets/icon-256.png")).unwrap_or_default();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(APP_NAME)
            .with_app_id("iptrail")
            .with_inner_size([1080.0, 760.0])
            .with_min_inner_size([780.0, 560.0])
            .with_icon(icon),
        ..Default::default()
    };
    eframe::run_native(APP_NAME, options, Box::new(|cc| Ok(Box::new(App::new(cc, paths, settings, startup)))))
}

struct App {
    /// Linux/macOS, started outside the install folder: install / update / just run it.
    install_prompt: Option<InstallPrompt>,
    updater: Updater,
    monitor: Monitor,
    paths: Paths,
    settings: Settings,
    logo: Option<egui::TextureHandle>,
    settings_open: bool,
    settings_tab: usize,
    log_path_edit: String,
    confirm_clear: bool,
    toast: Option<(String, Instant)>,
    #[cfg(windows)]
    tray: Option<tray::Tray>,
    quitting: bool,
    was_minimized: bool,
}

impl App {
    fn new(
        cc: &eframe::CreationContext<'_>,
        paths: Paths,
        settings: Settings,
        startup: crate::install::StartupInfo,
    ) -> Self {
        theme::apply(&cc.egui_ctx);
        let logo = load_logo(&cc.egui_ctx);
        let install_prompt = InstallPrompt::new(startup.offer.clone());

        // While the install prompt is up nothing is checked or written: if the user installs, the
        // installed copy starts with its own folder.
        let mut first = settings.clone();
        first.auto_start &= install_prompt.is_none();
        let ctx = cc.egui_ctx.clone();
        let monitor = Monitor::spawn(paths.clone(), first, move |event| {
            if let Event::Error(e) = &event {
                eprintln!("iptrail: {e}");
            }
            ctx.request_repaint();
        });

        #[cfg(windows)]
        let tray = match tray::Tray::new({
            let ctx = cc.egui_ctx.clone();
            std::sync::Arc::new(move || ctx.request_repaint())
        }) {
            Ok(t) => Some(t),
            Err(e) => {
                eprintln!("iptrail: tray icon unavailable: {e}");
                None
            }
        };

        let toast = if let Some(from) = &startup.updated_from {
            Some((format!("Updated to {} from {from}", env!("CARGO_PKG_VERSION")), Instant::now()))
        } else if startup.installed {
            Some((format!("{APP_NAME} is installed"), Instant::now()))
        } else {
            None
        };

        Self {
            install_prompt,
            updater: Updater::new({
                let ctx = cc.egui_ctx.clone();
                std::sync::Arc::new(move || ctx.request_repaint())
            }),
            log_path_edit: settings.log_path.as_ref().map(|p| p.display().to_string()).unwrap_or_default(),
            monitor,
            paths,
            settings,
            logo,
            settings_open: false,
            settings_tab: 0,
            confirm_clear: false,
            toast,
            #[cfg(windows)]
            tray,
            quitting: false,
            was_minimized: false,
        }
    }

    fn has_tray(&self) -> bool {
        #[cfg(windows)]
        return self.tray.is_some();
        #[cfg(not(windows))]
        return false;
    }

    fn apply_settings(&mut self) {
        self.settings = self.settings.clone().sanitized();
        if let Err(e) = self.settings.save(&self.paths) {
            self.notify_toast(format!("Could not save settings: {e}"));
        }
        self.monitor.send(Command::UpdateSettings(self.settings.clone()));
    }

    fn notify_toast(&mut self, text: impl Into<String>) {
        self.toast = Some((text.into(), Instant::now()));
    }

    /// Brings the window back from the tray (the tray only exists on Windows).
    #[cfg(windows)]
    fn show_window(ctx: &egui::Context) {
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
    }

    fn hide_window(ctx: &egui::Context) {
        ctx.send_viewport_cmd(ViewportCommand::Visible(false));
    }
}

fn load_logo(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let img = image::load_from_memory(include_bytes!("../../assets/icon-64.png")).ok()?.into_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let color = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    Some(ctx.load_texture("logo", color, egui::TextureOptions::LINEAR))
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.updater.tick();
        #[cfg(windows)]
        if let Some(tray) = &mut self.tray {
            while let Some(msg) = tray.poll() {
                match msg {
                    tray::TrayMsg::Show => Self::show_window(ctx),
                    tray::TrayMsg::CheckNow => self.monitor.send(Command::CheckNow),
                    tray::TrayMsg::ToggleMonitoring => {
                        let running = self.monitor.state().running;
                        self.monitor.send(if running { Command::Pause } else { Command::Start });
                    }
                    tray::TrayMsg::Quit => {
                        self.quitting = true;
                        Self::show_window(ctx);
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    }
                }
            }
            let (tooltip, running) = {
                let s = self.monitor.state();
                let ip = s.current.map(|ip| ip.to_string()).unwrap_or_else(|| "no IP yet".into());
                let status = if s.running { "monitoring" } else { "paused" };
                (format!("IPTrail — {ip} ({status})"), s.running)
            };
            tray.sync(tooltip, running);
        }

        let tray = self.has_tray();
        let minimized = ctx.input(|i| i.viewport().minimized).unwrap_or(false);
        if minimized && !self.was_minimized && tray && self.settings.minimize_to_tray {
            Self::hide_window(ctx);
        }
        self.was_minimized = minimized;

        if ctx.input(|i| i.viewport().close_requested()) {
            if tray && self.settings.close_to_tray && !self.quitting {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                Self::hide_window(ctx);
            } else {
                self.monitor.send(Command::Shutdown);
            }
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        theme::paint_backdrop(ui.painter(), ui.max_rect());
        // Countdown and relative times tick once per second.
        ctx.request_repaint_after(Duration::from_secs(1));

        if let Some(prompt) = &mut self.install_prompt {
            let mut result = PromptResult::Open;
            egui::CentralPanel::default()
                .frame(egui::Frame::new().inner_margin(egui::Margin::same(24)))
                .show(ui, |ui| result = prompt.ui(ui, "settings, IP history and the change log"));
            match result {
                PromptResult::Open => {}
                PromptResult::Close => {
                    self.quitting = true;
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
                PromptResult::JustRun => {
                    self.install_prompt = None;
                    if self.settings.auto_start {
                        self.monitor.send(Command::Start);
                    }
                }
            }
            return;
        }

        egui::Panel::top("top")
            .frame(egui::Frame::new().inner_margin(egui::Margin { left: 24, right: 24, top: 12, bottom: 4 }))
            .show(ui, |ui| self.top_bar(ui));

        egui::Panel::bottom("footer")
            .frame(egui::Frame::new().inner_margin(egui::Margin { left: 24, right: 24, top: 6, bottom: 12 }))
            .show(ui, |ui| self.footer(ui));

        egui::CentralPanel::default()
            .frame(egui::Frame::new().inner_margin(egui::Margin { left: 24, right: 24, top: 6, bottom: 6 }))
            .show(ui, |ui| {
                if self.settings_open {
                    widgets::centered(ui, 860.0, |ui| self.settings_page(ui));
                } else {
                    widgets::centered(ui, 1400.0, |ui| self.dashboard(ui));
                }
            });

        self.clear_confirmation(&ctx);
        self.toast_overlay(&ctx);
    }

    fn on_exit(&mut self) {
        self.monitor.send(Command::Shutdown);
    }
}

// ---------------------------------------------------------------------------
// Sections

impl App {
    fn top_bar(&mut self, ui: &mut Ui) {
        let (running, checking) = {
            let s = self.monitor.state();
            (s.running, s.checking)
        };
        ui.horizontal(|ui| {
            if let Some(logo) = &self.logo {
                ui.add(egui::Image::new(logo).fit_to_exact_size(egui::vec2(34.0, 34.0)));
            }
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(RichText::new(APP_NAME).font(FontId::new(21.0, theme::strong())).color(TEXT));
                ui.label(RichText::new("Public IP monitor").size(12.0).color(MUTED));
            });
            ui.add_space(8.0);
            if checking {
                pill(ui, "Checking…", CYAN);
            } else if running {
                pill(ui, "Monitoring", GREEN);
            } else {
                pill(ui, "Paused", AMBER);
            }

            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::toggle_button(ui, self.settings_open, "⚙  Settings").clicked() {
                    self.settings_open = !self.settings_open;
                }
                if ghost_button(ui, "⟳  Check now").on_hover_text("Check the public IP immediately").clicked()
                {
                    self.monitor.send(Command::CheckNow);
                }
                let (label, color, cmd) = if running {
                    ("Pause", AMBER, Command::Pause)
                } else {
                    ("Start monitoring", GREEN, Command::Start)
                };
                if primary_button(ui, label, color).clicked() {
                    self.monitor.send(cmd);
                }
            });
        });
        ui.add_space(6.0);
    }

    fn dashboard(&mut self, ui: &mut Ui) {
        let mut copy: Option<String> = None;
        let mut open_folder = false;
        let mut ask_clear = false;

        {
            let s = self.monitor.state();
            ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                hero(ui, &s, &mut copy);
                ui.add_space(8.0);
                stats_row(ui, &s);
                ui.add_space(8.0);

                // Fits the window without scrolling: three columns, and the history list takes the
                // height that's left (card margins + header ≈ 80 px). The page scrolls only when the
                // window is too small for that.
                let list_h = (ui.available_height() - 80.0).max(160.0);
                let wide = ui.available_width() > 860.0;
                if wide {
                    ui.columns(3, |cols| {
                        signals_card(&mut cols[0], s.intel.as_ref(), s.current.is_some());
                        details_card(&mut cols[1], s.intel.as_ref());
                        history_card(&mut cols[2], &s, list_h, &mut open_folder, &mut ask_clear, &mut copy);
                    });
                } else {
                    signals_card(ui, s.intel.as_ref(), s.current.is_some());
                    ui.add_space(12.0);
                    details_card(ui, s.intel.as_ref());
                    ui.add_space(12.0);
                    history_card(ui, &s, 470.0, &mut open_folder, &mut ask_clear, &mut copy);
                }
            });
        }

        if let Some(text) = copy {
            ui.ctx().copy_text(text.clone());
            self.notify_toast(format!("Copied {text}"));
        }
        if open_folder {
            let log = self.settings.log_file(&self.paths);
            let dir = log.parent().unwrap_or(self.paths.data_dir()).to_path_buf();
            if let Err(e) = open_path(&dir) {
                self.notify_toast(format!("Could not open folder: {e}"));
            }
        }
        if ask_clear {
            self.confirm_clear = true;
        }
    }

    fn footer(&mut self, ui: &mut Ui) {
        let s = self.monitor.state();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            if let Some(err) = &s.last_error {
                ui.label(RichText::new(format!("⚠ {err}")).size(12.0).color(RED));
            } else if let Some(w) = s.warnings.first() {
                ui.label(RichText::new(format!("⚠ {w}")).size(12.0).color(AMBER))
                    .on_hover_text(s.warnings.join("\n"));
            } else if let Some(p) = s.provider {
                ui.label(RichText::new(format!("● Connected via {p}")).size(12.0).color(MUTED));
            }

            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                ui.hyperlink_to(
                    RichText::new(format!("v{}", env!("CARGO_PKG_VERSION"))).size(12.0),
                    REPO_URL,
                );
                if self.updater.ui(ui) {
                    // An update was started: quit for real (never hide to the tray) so it can replace us.
                    self.quitting = true;
                    ui.ctx().send_viewport_cmd(ViewportCommand::Close);
                }
                ui.label(
                    RichText::new("Data: ip-api.com · ipwho.is · Tor Project · blocklist.de · FireHOL")
                        .size(12.0)
                        .color(FAINT),
                );
            });
        });
    }

    /// The settings page, shown in the main area in place of the dashboard. Each tab is short enough to
    /// fit without scrolling.
    fn settings_page(&mut self, ui: &mut Ui) {
        let tray = self.has_tray();
        let tabs: &[&str] = if tray {
            &["Monitoring", "Intelligence", "Window", "Files"]
        } else {
            &["Monitoring", "Intelligence", "Files"]
        };
        self.settings_tab = self.settings_tab.min(tabs.len() - 1);
        // Same tab names map to the same pages whether or not the tray tab is there.
        let page = match tabs[self.settings_tab] {
            "Monitoring" => 0,
            "Intelligence" => 1,
            "Window" => 2,
            _ => 3,
        };

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(RichText::new("Settings").font(FontId::new(20.0, theme::strong())).color(TEXT));
                ui.label(RichText::new("Changes are saved right away.").size(12.0).color(MUTED));
            });
            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                if ghost_button(ui, "Close").clicked() {
                    self.settings_open = false;
                }
            });
        });
        ui.add_space(10.0);
        widgets::tab_strip(ui, tabs, &mut self.settings_tab);
        ui.add_space(12.0);

        let mut changed = false;
        let st = &mut self.settings;
        card(ui, |ui| match page {
            0 => {
                section_title(ui, "Monitoring");
                ui.add_space(4.0);
                setting_row(ui, "Check every", "How often the public IP is looked up", |ui| {
                    ui.spacing_mut().slider_width = 220.0;
                    changed |= ui
                        .add(
                            egui::Slider::new(&mut st.interval_secs, MIN_INTERVAL_SECS..=MAX_INTERVAL_SECS)
                                .logarithmic(true)
                                .suffix(" s"),
                        )
                        .drag_stopped();
                });
                setting_row(
                    ui,
                    "Check less often while nothing changes",
                    "Up to every 5 minutes; a new network (VPN, Wi-Fi) is still checked within seconds",
                    |ui| {
                        changed |= widgets::switch(ui, &mut st.adaptive);
                    },
                );
                setting_row(ui, "Start monitoring when IPTrail opens", "", |ui| {
                    changed |= widgets::switch(ui, &mut st.auto_start);
                });
                setting_row(
                    ui,
                    "Notify me when the IP changes",
                    "A desktop notification for every change",
                    |ui| {
                        changed |= widgets::switch(ui, &mut st.notifications);
                    },
                );
            }
            1 => {
                section_title(ui, "Intelligence");
                ui.label(RichText::new("Free sources, no API key needed.").size(12.0).color(MUTED));
                ui.add_space(4.0);
                setting_row(
                    ui,
                    "Location, network and proxy/VPN status",
                    "ip-api.com, falling back to ipwho.is",
                    |ui| changed |= widgets::switch(ui, &mut st.ip_intel),
                );
                setting_row(
                    ui,
                    "Tor and abuse blocklists",
                    "Tor Project exit list, blocklist.de and FireHOL level 1, cached locally",
                    |ui| changed |= widgets::switch(ui, &mut st.threat_feeds),
                );
            }
            2 => {
                section_title(ui, "System tray");
                ui.add_space(4.0);
                setting_row(
                    ui,
                    "Minimize to tray",
                    "The window hides to the tray icon when minimized",
                    |ui| {
                        changed |= widgets::switch(ui, &mut st.minimize_to_tray);
                    },
                );
                setting_row(ui, "Close button hides to tray", "Quit from the tray menu instead", |ui| {
                    changed |= widgets::switch(ui, &mut st.close_to_tray);
                });
            }
            _ => {
                section_title(ui, "Change log file");
                ui.label(
                    RichText::new("A plain-text line for every change. Leave empty to use the default.")
                        .size(12.0)
                        .color(MUTED),
                );
                ui.add_space(8.0);
                // Right to left: the button takes what it needs and the field fills what is left.
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        if ghost_button(ui, "Reset").clicked() {
                            self.log_path_edit.clear();
                            st.log_path = None;
                            changed = true;
                        }
                        let hint = self.paths.default_log.display().to_string();
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut self.log_path_edit)
                                .hint_text(hint)
                                .min_size(egui::vec2(0.0, 32.0))
                                .desired_width(ui.available_width()),
                        );
                        if resp.lost_focus() {
                            let trimmed = self.log_path_edit.trim();
                            st.log_path = (!trimmed.is_empty()).then(|| trimmed.into());
                            changed = true;
                        }
                    });
                });
                ui.add_space(12.0);
                ui.separator();
                ui.add_space(4.0);
                setting_row(ui, "Data folder", "Settings, history and cache", |ui| {
                    if widgets::row_button(ui, "Open data folder").clicked() {
                        let _ = open_path(self.paths.data_dir());
                    }
                });
                setting_row(ui, "Project page", "Source code, releases and issues on GitHub", |ui| {
                    if widgets::row_button(ui, "Open on GitHub").clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(REPO_URL));
                    }
                });
            }
        });
        if changed {
            self.apply_settings();
        }
    }

    fn clear_confirmation(&mut self, ctx: &egui::Context) {
        if !self.confirm_clear {
            return;
        }
        let modal = egui::Modal::new(egui::Id::unique("confirm-clear")).show(ctx, |ui| {
            ui.set_width(340.0);
            ui.label(RichText::new("Clear history?").font(FontId::new(17.0, theme::strong())));
            ui.add_space(4.0);
            ui.label(
                RichText::new("Removes every recorded change from IPTrail. The plain-text log file is kept.")
                    .color(MUTED),
            );
            ui.add_space(12.0);
            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                if primary_button(ui, "Clear", RED).clicked() {
                    self.monitor.send(Command::ClearHistory);
                    self.confirm_clear = false;
                }
                if ghost_button(ui, "Cancel").clicked() {
                    self.confirm_clear = false;
                }
            });
        });
        if modal.should_close() {
            self.confirm_clear = false;
        }
    }

    fn toast_overlay(&mut self, ctx: &egui::Context) {
        let Some((text, at)) = &self.toast else { return };
        if at.elapsed() > Duration::from_millis(2200) {
            self.toast = None;
            return;
        }
        egui::Area::new(egui::Id::unique("toast"))
            .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -48.0))
            .interactable(false)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(theme::SURFACE_HI)
                    .stroke(egui::Stroke::new(1.0, theme::tint(CYAN, 0.5)))
                    .corner_radius(theme::RADIUS)
                    .inner_margin(egui::Margin::symmetric(14, 8))
                    .show(ui, |ui| ui.label(RichText::new(text.as_str()).color(TEXT)));
            });
        ctx.request_repaint_after(Duration::from_millis(100));
    }
}

// ---------------------------------------------------------------------------
// Dashboard pieces (pure functions of the monitor state)

fn hero(ui: &mut Ui, s: &State, copy: &mut Option<String>) {
    card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                caption(ui, "Current public IP");
                ui.add_space(2.0);
                ui.horizontal(|ui| match s.current {
                    Some(ip) => {
                        ui.label(
                            RichText::new(ip.to_string()).font(FontId::monospace(34.0)).color(Color32::WHITE),
                        );
                        if ghost_button(ui, "Copy").on_hover_text("Copy to clipboard").clicked() {
                            *copy = Some(ip.to_string());
                        }
                    }
                    None if s.checking || s.running => {
                        ui.spinner();
                        ui.label(RichText::new("Looking up your address…").size(20.0).color(MUTED));
                    }
                    None => {
                        ui.label(RichText::new("Not checked yet").size(26.0).color(MUTED));
                    }
                });
                if let Some(intel) = &s.intel {
                    ui.horizontal_wrapped(|ui| {
                        if let Some(cc) = &intel.country_code {
                            chip(ui, cc, CYAN);
                        }
                        if let Some(place) = intel.place() {
                            ui.label(RichText::new(place).color(TEXT));
                        }
                        if let Some(net) = intel.network() {
                            ui.label(RichText::new(format!("· {net}")).color(MUTED));
                        }
                    });
                }
                if let Some(at) = s.last_change {
                    ui.label(
                        RichText::new(format!("Held since {} ({})", at.format("%b %e, %H:%M"), ago(at)))
                            .size(12.5)
                            .color(FAINT),
                    );
                }
            });

            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                risk_badge(ui, s.intel.as_ref());
            });
        });
    });
}

fn risk_badge(ui: &mut Ui, intel: Option<&IpIntel>) {
    let risk = intel.map(IpIntel::risk).unwrap_or(Risk::Unknown);
    let (title, sub, color, icon) = match risk {
        Risk::Clean => ("Clean", "No proxy, Tor or abuse signals", GREEN, Glyph::Check),
        Risk::Masked => ("Masked", "VPN, proxy, Tor or data-center address", INDIGO, Glyph::Shield),
        Risk::Threat => ("Flagged", "Listed on an attack/abuse blocklist", RED, Glyph::Alert),
        Risk::Unknown => ("Unknown", "No intelligence yet", FAINT, Glyph::Question),
    };
    egui::Frame::new()
        .fill(theme::tint(color, 0.10))
        .stroke(egui::Stroke::new(1.0, theme::tint(color, 0.40)))
        .corner_radius(theme::RADIUS)
        .inner_margin(egui::Margin::symmetric(16, 12))
        .show(ui, |ui| {
            // Compact: in the hero's right-to-left layout it would otherwise fill the whole row.
            ui.set_min_width(190.0);
            ui.set_max_width(320.0);
            ui.horizontal(|ui| {
                widgets::glyph(ui, icon, color, 34.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(RichText::new(title).font(FontId::new(18.0, theme::strong())).color(color));
                    ui.label(RichText::new(sub).size(11.5).color(MUTED));
                });
            });
        });
}

fn stats_row(ui: &mut Ui, s: &State) {
    let entries = s.history.entries();
    let today = Local::now().date_naive();
    let changes_today = entries.iter().filter(|e| e.at.date_naive() == today && e.previous.is_some()).count();

    let next = match (s.running, s.checking, s.next_check) {
        (_, true, _) => "checking now".to_string(),
        (true, false, Some(at)) => {
            format!("next in {}", short_duration(at.saturating_duration_since(Instant::now())))
        }
        (true, false, None) => "starting…".to_string(),
        (false, ..) => "monitoring paused".to_string(),
    };

    ui.columns(3, |cols| {
        let (prev, prev_sub) = match s.previous {
            Some(p) => (
                p.to_string(),
                entries.last().map(|e| format!("until {}", e.at.format("%b %e, %H:%M"))).unwrap_or_default(),
            ),
            None => ("—".to_string(), "no change recorded yet".to_string()),
        };
        stat(&mut cols[0], "Previous IP", &prev, &prev_sub, s.previous.is_some());
        let last = s.last_check.map(|t| t.format("%H:%M:%S").to_string()).unwrap_or_else(|| "—".into());
        stat(&mut cols[1], "Last check", &last, &next, false);
        let total = entries.iter().filter(|e| e.previous.is_some()).count();
        stat(
            &mut cols[2],
            "Changes",
            &total.to_string(),
            &format!(
                "{changes_today} today · {}",
                plural(s.checks, "check this session", "checks this session")
            ),
            false,
        );
    });
}

fn signals_card(ui: &mut Ui, intel: Option<&IpIntel>, have_ip: bool) {
    card(ui, |ui| {
        section_title(ui, "Anonymity & threat signals");
        ui.add_space(4.0);
        let get = |f: fn(&IpIntel) -> Option<bool>| intel.and_then(f);
        // Rows only as tall as their pills, so this card and the details below it fit a maximized window.
        ui.spacing_mut().interact_size.y = 22.0;
        egui::Grid::new("signals").num_columns(2).spacing([12.0, 3.0]).striped(false).show(ui, |ui| {
            signal_row(ui, "Anonymous", "Tor or proxy/VPN detected", get(IpIntel::anonymous), INDIGO);
            signal_row(ui, "Threat", "Listed as attacker or abuser", get(IpIntel::threat), RED);
        });
        ui.separator();
        egui::Grid::new("signal-details").num_columns(2).spacing([12.0, 3.0]).show(ui, |ui| {
            signal_row(ui, "Proxy / VPN", "ip-api.com proxy, VPN or Tor detection", get(|i| i.proxy), INDIGO);
            signal_row(ui, "Tor exit node", "Tor Project bulk exit list", get(|i| i.tor), INDIGO);
            signal_row(ui, "Data center", "Hosting / cloud provider range", get(|i| i.hosting), INDIGO);
            signal_row(ui, "Mobile network", "Cellular carrier", get(|i| i.mobile), CYAN);
            signal_row(
                ui,
                "Known attacker",
                "blocklist.de — attacks reported in the last 48 h",
                get(|i| i.attacker),
                RED,
            );
            signal_row(
                ui,
                "Known abuser",
                "FireHOL level 1 (Spamhaus DROP, DShield, Feodo…)",
                get(|i| i.abuser),
                RED,
            );
        });
        if intel.is_none() && have_ip {
            ui.add_space(6.0);
            ui.label(
                RichText::new("Intelligence lookups are disabled or still loading.").size(12.0).color(FAINT),
            );
        }
    });
}

fn details_card(ui: &mut Ui, intel: Option<&IpIntel>) {
    card(ui, |ui| {
        section_title(ui, "Network details");
        ui.add_space(4.0);
        let i = intel.cloned().unwrap_or_default();
        let coords = match (i.latitude, i.longitude) {
            (Some(lat), Some(lon)) => Some(format!("{lat:.4}, {lon:.4}")),
            _ => None,
        };
        // Plain text rows don't need button-height rows; keep the card short enough to fit maximized.
        ui.spacing_mut().interact_size.y = 22.0;
        let place = i.place();
        let rows: [(&str, Option<&str>); 8] = [
            ("Location", place.as_deref()),
            ("ISP", i.isp.as_deref()),
            ("Organization", i.org.as_deref()),
            ("ASN", i.asn.as_deref()),
            ("Reverse DNS", i.reverse_dns.as_deref()),
            ("Time zone", i.timezone.as_deref()),
            ("Coordinates", coords.as_deref()),
            ("Source", (!i.source.is_empty()).then_some(i.source.as_str())),
        ];
        if ui.available_width() > 560.0 {
            // Two label/value pairs per row: half the height, so the dashboard fits a maximized window.
            ui.columns(2, |cols| {
                for (c, half) in rows.chunks(4).enumerate() {
                    egui::Grid::new(("details", c)).num_columns(2).spacing([16.0, 5.0]).show(
                        &mut cols[c],
                        |ui| {
                            for (k, v) in half {
                                kv_row(ui, k, *v);
                            }
                        },
                    );
                }
            });
        } else {
            egui::Grid::new("details").num_columns(2).spacing([16.0, 5.0]).show(ui, |ui| {
                for (k, v) in &rows {
                    kv_row(ui, k, *v);
                }
            });
        }
    });
}

fn history_card(
    ui: &mut Ui,
    s: &State,
    list_h: f32,
    open_folder: &mut bool,
    ask_clear: &mut bool,
    copy: &mut Option<String>,
) {
    card(ui, |ui| {
        ui.horizontal(|ui| {
            section_title(ui, "Change history");
            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                if ghost_button(ui, "Clear").on_hover_text("Clear history").clicked() {
                    *ask_clear = true;
                }
                if ghost_button(ui, "Folder").on_hover_text("Open the log folder").clicked() {
                    *open_folder = true;
                }
            });
        });
        ui.add_space(6.0);

        let entries = s.history.entries();
        if entries.is_empty() {
            ui.add_space(20.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("🛰").size(28.0).color(FAINT));
                ui.label(RichText::new("Every address change will appear here.").color(MUTED));
            });
            ui.add_space(20.0);
            return;
        }

        ScrollArea::vertical().id_salt("history").max_height(list_h).auto_shrink([false, true]).show(
            ui,
            |ui| {
                for (idx, entry) in entries.iter().rev().enumerate() {
                    history_row(ui, entry, idx == 0, copy);
                }
            },
        );
    });
}

fn history_row(ui: &mut Ui, e: &Entry, latest: bool, copy: &mut Option<String>) {
    let accent = if latest { CYAN } else { theme::BORDER };
    let resp = egui::Frame::new()
        .fill(if latest { theme::tint(CYAN, 0.06) } else { Color32::TRANSPARENT })
        .corner_radius(theme::RADIUS)
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 36.0), egui::Sense::hover());
                ui.painter().circle_filled(egui::pos2(rect.center().x, rect.top() + 9.0), 4.5, accent);
                if !latest {
                    ui.painter().circle_stroke(
                        egui::pos2(rect.center().x, rect.top() + 9.0),
                        4.5,
                        (1.0, FAINT),
                    );
                }
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(e.ip.to_string()).font(FontId::monospace(15.0)).color(TEXT));
                        if e.previous.is_none() {
                            chip(ui, "first seen", FAINT);
                        }
                        if let Some(intel) = &e.intel {
                            for flag in intel.flag_labels() {
                                let color = if matches!(flag, "attacker" | "abuser") { RED } else { INDIGO };
                                chip(ui, flag, color);
                            }
                        }
                    });
                    let mut sub = e.at.format("%a %b %e %Y, %H:%M:%S").to_string();
                    if let Some(place) = e.intel.as_ref().and_then(IpIntel::place) {
                        sub.push_str(&format!("  ·  {place}"));
                    }
                    ui.add(egui::Label::new(RichText::new(sub).size(12.0).color(MUTED)).truncate());
                });
            });
        })
        .response;
    let resp = resp.interact(egui::Sense::click());
    if resp.double_clicked() {
        *copy = Some(e.ip.to_string());
    }
    resp.on_hover_text(e.log_line() + "\n\nDouble-click to copy");
}

// ---------------------------------------------------------------------------
// Helpers

/// One settings row: label and hint on the left, the control lined up on the right edge.
fn setting_row(ui: &mut Ui, label: &str, hint: &str, control: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.set_min_height(48.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.add_space(6.0);
            ui.label(RichText::new(label).color(TEXT));
            if !hint.is_empty() {
                ui.label(RichText::new(hint).size(12.0).color(MUTED));
            }
        });
        ui.with_layout(Layout::right_to_left(egui::Align::Center), control);
    });
}

fn plural(n: u64, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn ago(at: DateTime<Local>) -> String {
    let secs = (Local::now() - at).num_seconds().max(0) as u64;
    format!("{} ago", short_duration(Duration::from_secs(secs)))
}

fn short_duration(d: Duration) -> String {
    let s = d.as_secs();
    match s {
        0..=59 => format!("{s}s"),
        60..=3599 => format!("{}m {}s", s / 60, s % 60),
        3600..=86_399 => format!("{}h {}m", s / 3600, (s % 3600) / 60),
        _ => format!("{}d {}h", s / 86_400, (s % 86_400) / 3600),
    }
}

pub(crate) fn open_path(path: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(path)?;
    #[cfg(windows)]
    let mut cmd = std::process::Command::new("explorer");
    #[cfg(target_os = "macos")]
    let mut cmd = std::process::Command::new("open");
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut cmd = std::process::Command::new("xdg-open");
    cmd.arg(path).spawn().map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_are_compact() {
        assert_eq!(short_duration(Duration::from_secs(5)), "5s");
        assert_eq!(short_duration(Duration::from_secs(125)), "2m 5s");
        assert_eq!(short_duration(Duration::from_secs(7_260)), "2h 1m");
        assert_eq!(short_duration(Duration::from_secs(90_000)), "1d 1h");
    }
}
