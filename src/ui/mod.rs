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
use theme::{ACCENT, BAD, DIM, GOOD, MASKED, TEXT, WARN};
use widgets::{
    bold, button, card, detail, fact, heading, one_line, setting, signal, small, switch_card, tag, Glyph,
    Kind,
};

pub const APP_NAME: &str = "IPTrail";
const AUTHOR_URL: &str = "https://github.com/Akulav";
const REPO_URL: &str = "https://github.com/Akulav/iptrail";

/// The side bar.
const SIDE: f32 = 196.0;
/// A line of the history.
const ROW: f32 = 32.0;

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Overview,
    History,
    Settings,
    About,
}

const PAGES: [(Page, Glyph, &str); 4] = [
    (Page::Overview, Glyph::Globe, "Overview"),
    (Page::History, Glyph::Clock, "History"),
    (Page::Settings, Glyph::Sliders, "Settings"),
    (Page::About, Glyph::Heart, "About"),
];

/// What a page wants done once it no longer holds the monitor's state.
#[derive(Default)]
struct Wishes {
    copy: Option<String>,
    open_folder: bool,
    clear: bool,
    show_all: bool,
}

pub fn run(paths: Paths, settings: Settings, startup: crate::install::StartupInfo) -> eframe::Result {
    let icon =
        eframe::icon_data::from_png_bytes(include_bytes!("../../assets/icon-256.png")).unwrap_or_default();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(APP_NAME)
            .with_app_id("iptrail")
            .with_inner_size([1080.0, 760.0])
            .with_min_inner_size([820.0, 580.0])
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
    page: Page,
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
            page: Page::Overview,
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
    let img = image::load_from_memory(include_bytes!("../../assets/icon-256.png")).ok()?.into_rgba8();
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

        egui::Panel::left("side")
            .resizable(false)
            .show_separator_line(false)
            .exact_size(SIDE)
            .frame(egui::Frame::new().fill(theme::SURFACE).inner_margin(egui::Margin::symmetric(10, 12)))
            .show(ui, |ui| self.side_bar(ui));

        // cards have their own margins, so that the scroll bar is at the window's edge
        let side = if matches!(self.page, Page::Overview | Page::History) { 20 } else { 4 };
        egui::CentralPanel::default()
            .frame(egui::Frame::new().inner_margin(egui::Margin {
                left: side,
                right: side,
                top: 16,
                bottom: 4,
            }))
            .show(ui, |ui| match self.page {
                Page::Overview => self.overview(ui),
                Page::History => self.history(ui),
                Page::Settings => self.settings_page(ui),
                Page::About => self.about(ui),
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
    fn side_bar(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add_space(10.0);
            ui.label(RichText::new(APP_NAME).font(bold(20.0)));
        });
        ui.add_space(12.0);
        for (page, symbol, name) in PAGES {
            if widgets::side_item(ui, symbol, name, self.page == page).clicked() {
                self.page = page;
            }
        }
        ui.with_layout(Layout::bottom_up(egui::Align::Min), |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.add_space(10.0);
                if widgets::signature(ui, 13.0).clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(AUTHOR_URL));
                }
            });
            // only while there is something to do about an update; the rest is on the about page
            use crate::install::gui::UpdateStatus as Status;
            let offer = matches!(
                self.updater.status(),
                Status::Available(_) | Status::Downloading { .. } | Status::Ready(..)
            );
            if offer {
                self.update_control(ui);
            }
        });
    }

    fn update_control(&mut self, ui: &mut Ui) {
        if self.updater.ui(ui) {
            // An update was started: quit for real (never hide to the tray) so it can replace us.
            self.quitting = true;
            ui.ctx().send_viewport_cmd(ViewportCommand::Close);
        }
    }

    fn overview(&mut self, ui: &mut Ui) {
        let mut wishes = Wishes::default();
        {
            let s = self.monitor.state();
            if let Some(cmd) = bar(ui, &s) {
                self.monitor.send(cmd);
            }
            ui.add_space(2.0);
            hero(ui, &s, &mut wishes);
            ui.columns(2, |cols| {
                signals_card(&mut cols[0], s.intel.as_ref(), s.current.is_some());
                details_card(&mut cols[1], s.intel.as_ref());
            });
            egui::Panel::bottom("status")
                .show_separator_line(false)
                .frame(egui::Frame::new().inner_margin(egui::Margin { left: 8, right: 8, top: 4, bottom: 6 }))
                .show(ui, |ui| status_line(ui, &s));
            latest_card(ui, &s, &mut wishes);
        }
        self.fulfil(ui, wishes);
    }

    fn fulfil(&mut self, ui: &Ui, wishes: Wishes) {
        if let Some(text) = wishes.copy {
            ui.ctx().copy_text(text.clone());
            self.notify_toast(format!("Copied {text}"));
        }
        if wishes.open_folder {
            let log = self.settings.log_file(&self.paths);
            let dir = log.parent().unwrap_or(self.paths.data_dir()).to_path_buf();
            if let Err(e) = open_path(&dir) {
                self.notify_toast(format!("Could not open the folder: {e}"));
            }
        }
        if wishes.clear {
            self.confirm_clear = true;
        }
        if wishes.show_all {
            self.page = Page::History;
        }
    }

    fn history(&mut self, ui: &mut Ui) {
        let mut wishes = Wishes::default();
        {
            let s = self.monitor.state();
            let entries = s.history.entries();
            let changes = entries.iter().filter(|e| e.previous.is_some()).count();
            ui.horizontal(|ui| {
                heading(ui, "History");
                let words = plural(changes as u64, "change of your address", "changes of your address");
                ui.label(RichText::new(words).size(13.0).color(DIM));
                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                    wishes.clear = !entries.is_empty() && button(ui, Kind::Plain, "Clear…").clicked();
                    wishes.open_folder = button(ui, Kind::Plain, "Open the log folder").clicked();
                });
            });
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add_space(6.0);
            if entries.is_empty() {
                ui.add_space(ui.available_height() * 0.4);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new("Nothing yet").font(bold(20.0)));
                    ui.add_space(6.0);
                    ui.label(RichText::new("Every change of your address will appear here.").color(DIM));
                });
            } else {
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(ui.available_width(), 28.0), egui::Sense::hover());
                let names = ["Address", "Since", "Place", "Provider", "Signals"];
                for (cell, name) in cells(rect).into_iter().zip(names) {
                    if let Some(cell) = cell {
                        let left = cell.left() + if name == "Address" { 17.0 } else { 0.0 };
                        let at = egui::pos2(left, cell.center().y);
                        ui.painter().text(
                            at,
                            egui::Align2::LEFT_CENTER,
                            name,
                            FontId::proportional(12.0),
                            DIM,
                        );
                    }
                }
                widgets::separator(ui);
                let last = entries.len() - 1;
                ScrollArea::vertical().auto_shrink([false, false]).show_rows(
                    ui,
                    ROW,
                    last + 1,
                    |ui, range| {
                        for i in range {
                            history_row(ui, &entries[last - i], i == 0, &mut wishes.copy);
                        }
                    },
                );
            }
        }
        self.fulfil(ui, wishes);
    }

    fn settings_page(&mut self, ui: &mut Ui) {
        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            widgets::centered(ui, 720.0, |ui| self.settings_cards(ui));
        });
    }

    fn settings_cards(&mut self, ui: &mut Ui) {
        ui.label(RichText::new("Settings").font(bold(20.0)));
        ui.add_space(4.0);
        let tray = self.has_tray();
        let mut changed = false;
        let st = &mut self.settings;
        setting(ui, "Check every", "How often your public address is looked up.", 300.0, |ui| {
            ui.spacing_mut().slider_width = 200.0;
            let range = MIN_INTERVAL_SECS..=MAX_INTERVAL_SECS;
            let slider = egui::Slider::new(&mut st.interval_secs, range).logarithmic(true).suffix(" s");
            let resp = ui.add(slider);
            changed |= resp.drag_stopped() || (resp.changed() && !resp.dragged());
        });
        changed |= switch_card(
            ui,
            "Check less often while nothing changes",
            "Up to every 5 minutes after quiet checks. A new network (VPN, Wi-Fi, cable) is still noticed within \
             seconds, without any request.",
            &mut st.adaptive,
        );
        changed |= switch_card(
            ui,
            "Start monitoring when IPTrail opens",
            "Otherwise it waits until you press the button.",
            &mut st.auto_start,
        );
        changed |= switch_card(
            ui,
            "Tell me when the address changes",
            "A desktop notification for every change.",
            &mut st.notifications,
        );
        changed |= switch_card(
            ui,
            "Location, network and VPN",
            "Asks ip-api.com, or ipwho.is if that fails. Answers are kept for a week, so going back to an address \
             costs no request.",
            &mut st.ip_intel,
        );
        changed |= switch_card(
            ui,
            "Tor and abuse lists",
            "From the Tor Project, blocklist.de and FireHOL. They are kept on disk, and your address is looked up \
             in them here.",
            &mut st.threat_feeds,
        );
        if tray {
            changed |= switch_card(
                ui,
                "Minimize to the tray",
                "The window hides next to the clock instead of in the taskbar.",
                &mut st.minimize_to_tray,
            );
            changed |= switch_card(
                ui,
                "Keep running when closed",
                "Closing hides the window next to the clock. To quit, right-click the icon there.",
                &mut st.close_to_tray,
            );
        }
        card(ui, |ui| {
            heading(ui, "Log file");
            let words = "A line of plain text for every change. Leave it empty for the usual place.";
            ui.label(RichText::new(words).size(13.0).color(DIM));
            // Right to left: the button takes what it needs and the field fills what is left.
            ui.allocate_ui_with_layout(
                egui::vec2(ui.available_width(), 34.0),
                Layout::right_to_left(egui::Align::Center),
                |ui| {
                    if button(ui, Kind::Plain, "Reset").clicked() {
                        self.log_path_edit.clear();
                        st.log_path = None;
                        changed = true;
                    }
                    let field = egui::TextEdit::singleline(&mut self.log_path_edit)
                        .hint_text(self.paths.default_log.display().to_string())
                        .margin(egui::Margin::symmetric(10, 8))
                        .desired_width(ui.available_width());
                    if ui.add(field).lost_focus() {
                        let trimmed = self.log_path_edit.trim();
                        st.log_path = (!trimmed.is_empty()).then(|| trimmed.into());
                        changed = true;
                    }
                },
            );
        });
        let folder = self.paths.data_dir().display().to_string();
        setting(ui, "Data folder", &folder, 90.0, |ui| {
            if button(ui, Kind::Plain, "Open").clicked() {
                let _ = open_path(self.paths.data_dir());
            }
        });
        ui.add_space(8.0);
        if changed {
            self.apply_settings();
        }
    }

    fn about(&mut self, ui: &mut Ui) {
        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            widgets::centered(ui, 720.0, |ui| self.about_cards(ui));
        });
    }

    fn about_cards(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            if let Some(logo) = &self.logo {
                ui.add(egui::Image::new(logo).fit_to_exact_size(egui::vec2(88.0, 88.0)));
            }
            ui.add_space(10.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.add_space(4.0);
                ui.label(RichText::new(APP_NAME).font(bold(24.0)));
                ui.label(RichText::new(format!("Version {}", env!("CARGO_PKG_VERSION"))).color(DIM));
                if widgets::signature(ui, 16.0).clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(AUTHOR_URL));
                }
            });
        });
        ui.add_space(8.0);
        setting(
            ui,
            "Watches your public address and notes every change",
            "No ads, no telemetry, no account. Written in Rust, drawn by your graphics card.",
            0.0,
            |_| {},
        );
        if Updater::enabled() {
            let words = "Looks for a new version on GitHub every 6 hours.";
            setting(ui, "Updates", words, 180.0, |ui| self.update_control(ui));
        }
        setting(
            ui,
            "Thanks to",
            "ip-api.com, ipwho.is, the Tor Project, blocklist.de and FireHOL for what they tell about an address. \
             egui draws this window.",
            0.0,
            |_| {},
        );
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if button(ui, Kind::Accent, "Akulav on GitHub").clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(AUTHOR_URL));
            }
            if button(ui, Kind::Plain, "Project page").clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(REPO_URL));
            }
            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(small("© 2026 Akulav. Source-available.", DIM));
            });
        });
    }

    fn clear_confirmation(&mut self, ctx: &egui::Context) {
        if !self.confirm_clear {
            return;
        }
        let modal = egui::Modal::new(egui::Id::unique("confirm-clear")).show(ctx, |ui| {
            ui.set_width(340.0);
            ui.label(RichText::new("Clear the history?").font(bold(18.0)));
            ui.add_space(4.0);
            ui.label(
                RichText::new("Removes every recorded change from IPTrail. The plain-text log file is kept.")
                    .size(13.0)
                    .color(DIM),
            );
            ui.add_space(12.0);
            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                if button(ui, Kind::Danger, "Clear").clicked() {
                    self.monitor.send(Command::ClearHistory);
                    self.confirm_clear = false;
                }
                if button(ui, Kind::Plain, "Cancel").clicked() {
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
            .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(SIDE / 2.0, -24.0))
            .interactable(false)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(theme::RAISED)
                    .corner_radius(theme::R_BUTTON)
                    .inner_margin(egui::Margin::symmetric(16, 8))
                    .show(ui, |ui| ui.label(RichText::new(text.as_str()).size(13.0)));
            });
        ctx.request_repaint_after(Duration::from_millis(100));
    }
}

// ---------------------------------------------------------------------------
// Pieces of the overview (pure functions of the monitor state)

/// What is going on, and the buttons.
fn bar(ui: &mut Ui, s: &State) -> Option<Command> {
    let mut wish = None;
    let (words, color) = match (s.checking, s.running, s.offline) {
        (true, ..) => ("Checking…", ACCENT),
        (_, true, true) => ("Offline", WARN),
        (_, true, false) => ("Monitoring", GOOD),
        _ => ("Paused", WARN),
    };
    let next = match (s.running, s.checking, s.offline, s.next_check) {
        (_, true, ..) | (false, ..) => String::new(),
        (true, _, true, _) => "Waiting for a network".into(),
        (true, false, false, Some(at)) => {
            format!("Next check in {}", short_duration(at.saturating_duration_since(Instant::now())))
        }
        (true, false, false, None) => "Starting…".into(),
    };
    ui.horizontal(|ui| {
        let (dot, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
        ui.painter().circle_filled(dot.center(), 4.0, color);
        heading(ui, words);
        ui.label(RichText::new(next).size(13.0).color(DIM));
        ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
            let (kind, name, cmd) = if s.running {
                (Kind::Plain, "Pause", Command::Pause)
            } else {
                (Kind::Accent, "Start monitoring", Command::Start)
            };
            if button(ui, kind, name).clicked() {
                wish = Some(cmd);
            }
            if button(ui, Kind::Plain, "Check now").clicked() {
                wish = Some(Command::CheckNow);
            }
        });
    });
    wish
}

fn hero(ui: &mut Ui, s: &State, wishes: &mut Wishes) {
    let intel = s.intel.as_ref();
    card(ui, |ui| {
        ui.horizontal(|ui| {
            let room = ui.available_width() - VERDICT - 16.0;
            ui.vertical(|ui| {
                ui.set_width(room);
                ui.spacing_mut().item_spacing.y = 2.0;
                let words = |ui: &mut Ui, text: &str| {
                    ui.label(RichText::new(text).size(22.0).color(DIM));
                };
                ui.horizontal(|ui| match s.current {
                    Some(ip) => {
                        ui.label(RichText::new(ip.to_string()).font(bold(36.0)));
                        let copy = widgets::symbol_button(ui, Glyph::Copy, 34.0, "Copy the address");
                        if copy.on_hover_text("Copy").clicked() {
                            wishes.copy = Some(ip.to_string());
                        }
                    }
                    None if s.offline => words(ui, "No network: waiting for a connection"),
                    None if s.checking || s.running => words(ui, "Looking up your address…"),
                    None => words(ui, "Not checked yet"),
                });
                ui.spacing_mut().interact_size.y = 20.0;
                ui.horizontal(|ui| {
                    if let Some(place) = intel.and_then(IpIntel::place) {
                        ui.label(place);
                    }
                    if let Some(network) = intel.and_then(IpIntel::network) {
                        one_line(ui, RichText::new(network).color(DIM));
                    }
                });
                if let Some(at) = s.last_change {
                    ui.label(small(format!("Yours since {}, {}", at.format("%b %-d, %H:%M"), ago(at)), DIM));
                }
            });
            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| verdict(ui, intel));
        });
        widgets::separator(ui);

        let entries = s.history.entries();
        let today = Local::now().date_naive();
        let total = entries.iter().filter(|e| e.previous.is_some()).count();
        let changes_today =
            entries.iter().filter(|e| e.at.date_naive() == today && e.previous.is_some()).count();
        let until = s.previous.and(entries.last()).map(|e| format!("until {}", e.at.format("%b %-d, %H:%M")));
        let or_none = |v: Option<String>| v.unwrap_or_else(|| "–".into());
        ui.columns(3, |cols| {
            let previous = or_none(s.previous.map(|p| p.to_string()));
            fact(&mut cols[0], "Previous address", &previous, &until.unwrap_or_default());
            let last = or_none(s.last_check.map(|t| t.format("%H:%M:%S").to_string()));
            fact(&mut cols[1], "Last check", &last, &plural(s.checks, "check", "checks"));
            fact(&mut cols[2], "Changes", &total.to_string(), &format!("{changes_today} today"));
        });
    });
}

/// How wide the verdict about an address is.
const VERDICT: f32 = 232.0;

fn verdict(ui: &mut Ui, intel: Option<&IpIntel>) {
    let risk = intel.map(IpIntel::risk).unwrap_or(Risk::Unknown);
    let (title, words, color, symbol) = match risk {
        Risk::Clean => ("Clean", "No proxy, Tor or abuse signals", GOOD, Glyph::Check),
        Risk::Masked => ("Masked", "VPN, proxy, Tor or data center", MASKED, Glyph::Shield),
        Risk::Threat => ("Flagged", "On a list of attackers or abusers", BAD, Glyph::Alert),
        Risk::Unknown => ("Unknown", "Nothing known about it yet", DIM, Glyph::Question),
    };
    let (rect, _) = ui.allocate_exact_size(egui::vec2(VERDICT, 64.0), egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, theme::R_BUTTON, theme::tint(color, 0.1));
    widgets::glyph(p, symbol, rect.left_center() + egui::vec2(28.0, 0.0), 22.0, color);
    let left = rect.left_center() + egui::vec2(52.0, 0.0);
    let align = egui::Align2::LEFT_CENTER;
    p.text(left - egui::vec2(0.0, 11.0), align, title, bold(16.0), color);
    p.text(left + egui::vec2(0.0, 10.0), align, words, FontId::proportional(12.0), TEXT);
}

fn signals_card(ui: &mut Ui, intel: Option<&IpIntel>, have_ip: bool) {
    let get = |f: fn(&IpIntel) -> Option<bool>| intel.and_then(f);
    card(ui, |ui| {
        let off = intel.is_none() && have_ip;
        heading(ui, if off { "Signals: turned off or still loading" } else { "Signals" });
        ui.spacing_mut().item_spacing.y = 0.0;
        signal(ui, "Anonymous", "Tor, a proxy or a VPN", get(IpIntel::anonymous), MASKED);
        signal(ui, "Threat", "On a list of attackers or abusers", get(IpIntel::threat), BAD);
        signal(ui, "Proxy or VPN", "Detected by ip-api.com", get(|i| i.proxy), MASKED);
        signal(ui, "Tor exit node", "In the Tor Project's exit list", get(|i| i.tor), MASKED);
        signal(ui, "Data center", "Belongs to a hosting or cloud provider", get(|i| i.hosting), MASKED);
        signal(ui, "Mobile network", "Belongs to a mobile carrier", get(|i| i.mobile), TEXT);
        let hint = "blocklist.de: attacks reported in the last 48 hours";
        signal(ui, "Known attacker", hint, get(|i| i.attacker), BAD);
        let hint = "FireHOL level 1 (Spamhaus DROP, DShield, Feodo…)";
        signal(ui, "Known abuser", hint, get(|i| i.abuser), BAD);
    });
}

fn details_card(ui: &mut Ui, intel: Option<&IpIntel>) {
    let i = intel.cloned().unwrap_or_default();
    let coords = match (i.latitude, i.longitude) {
        (Some(lat), Some(lon)) => Some(format!("{lat:.4}, {lon:.4}")),
        _ => None,
    };
    card(ui, |ui| {
        heading(ui, "Network");
        ui.spacing_mut().item_spacing.y = 0.0;
        detail(ui, "Location", i.place().as_deref());
        detail(ui, "Provider", i.isp.as_deref());
        detail(ui, "Organization", i.org.as_deref());
        detail(ui, "ASN", i.asn.as_deref());
        detail(ui, "Reverse DNS", i.reverse_dns.as_deref());
        detail(ui, "Time zone", i.timezone.as_deref());
        detail(ui, "Coordinates", coords.as_deref());
        detail(ui, "Source", (!i.source.is_empty()).then_some(i.source.as_str()));
    });
}

/// As many of the latest changes as there is room for below the rest.
fn latest_card(ui: &mut Ui, s: &State, wishes: &mut Wishes) {
    let entries = s.history.entries();
    let room = ui.available_height() - 48.0;
    let fit = (room / ROW).max(0.0) as usize;
    if fit == 0 {
        return;
    }
    let area = ui.available_rect_before_wrap();
    ui.painter().rect_filled(area, theme::R_CARD, theme::SURFACE);
    ui.scope_builder(egui::UiBuilder::new().max_rect(area.shrink2(egui::vec2(8.0, 5.0))), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            heading(ui, "Latest changes");
            if entries.len() > fit {
                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                    wishes.show_all = button(ui, Kind::Plain, "Show all").clicked();
                });
            }
        });
        for (i, entry) in entries.iter().rev().take(fit).enumerate() {
            history_row(ui, entry, i == 0, &mut wishes.copy);
        }
        if entries.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                ui.label(small("Every change of your address will appear here.", DIM));
            });
        }
    });
}

/// The bottom line: a problem if there is one, else where the address came from.
fn status_line(ui: &mut Ui, s: &State) {
    if let Some(e) = &s.last_error {
        one_line(ui, small(e, BAD));
    } else if let Some(w) = s.warnings.first() {
        one_line(ui, small(w, WARN)).on_hover_text(s.warnings.join("\n"));
    } else {
        ui.label(small(s.provider.map(|p| format!("Address from {p}")).unwrap_or_default(), DIM));
    }
}

/// The columns of a line of the history: address, time, place, provider, signals.
fn cells(row: egui::Rect) -> [Option<egui::Rect>; 5] {
    let row = row.shrink2(egui::vec2(8.0, 0.0));
    let wide = row.width() > 740.0;
    let (address, time, signals, gap) = (135.0, 150.0, 165.0, 10.0);
    let shared = row.width() - address - time - signals - gap * if wide { 4.0 } else { 3.0 };
    let place = if wide { shared / 2.0 } else { shared };
    let mut x = row.left();
    [Some(address), Some(time), Some(place), wide.then_some(place), Some(signals)].map(|width| {
        width.map(|width| {
            let cell = egui::Rect::from_x_y_ranges(x..=x + width, row.y_range());
            x += width + gap;
            cell
        })
    })
}

fn history_row(ui: &mut Ui, e: &Entry, latest: bool, copy: &mut Option<String>) {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW), egui::Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, theme::R_ROW, theme::tint(theme::RAISED, 0.6));
    }
    let intel = e.intel.as_ref();
    let mut put = |cell: Option<egui::Rect>, add: &mut dyn FnMut(&mut Ui)| {
        if let Some(cell) = cell {
            let layout = Layout::left_to_right(egui::Align::Center);
            add(&mut ui.new_child(egui::UiBuilder::new().max_rect(cell).layout(layout)));
        }
    };
    let text = |words: String, color: Color32| {
        move |ui: &mut Ui| {
            one_line(ui, RichText::new(words.clone()).size(13.0).color(color));
        }
    };
    let [address, time, place, provider, signals] = cells(rect);
    put(address, &mut |ui| {
        let (dot, _) = ui.allocate_exact_size(egui::vec2(7.0, 7.0), egui::Sense::hover());
        ui.painter().circle_filled(dot.center(), 3.5, if latest { ACCENT } else { theme::RAISED });
        ui.label(RichText::new(e.ip.to_string()).font(bold(13.0)));
    });
    put(time, &mut text(e.at.format("%b %-d %Y, %H:%M:%S").to_string(), DIM));
    put(place, &mut text(intel.and_then(IpIntel::place).unwrap_or_default(), TEXT));
    put(provider, &mut text(intel.and_then(|i| i.isp.clone()).unwrap_or_default(), DIM));
    put(signals, &mut |ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        if e.previous.is_none() {
            tag(ui, "first seen", DIM);
        }
        for flag in intel.map(|i| i.flag_labels()).unwrap_or_default() {
            tag(ui, flag, if matches!(flag, "attacker" | "abuser") { BAD } else { MASKED });
        }
    });
    if resp.double_clicked() {
        *copy = Some(e.ip.to_string());
    }
    resp.on_hover_text(e.log_line() + "\n\nDouble-click to copy");
}

// ---------------------------------------------------------------------------
// Helpers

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
