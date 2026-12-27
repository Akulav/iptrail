//! The root view: the side bar, the window's own buttons, dialogs and the tray. The pages are in
//! `pages.rs`.

use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt;
use gpui::{
    actions, div, prelude::*, px, App, ClickEvent, ClipboardItem, Context, Entity, FocusHandle, Focusable,
    FontWeight, Image, ImageFormat, KeyBinding, ScrollHandle, SharedString, Subscription, Task,
    UniformListScrollHandle, Window, WindowControlArea,
};

use super::glow::Glow;
use super::input::{InputEvent, TextInput};
use super::theme::{alpha, Theme, FONT, R_BUTTON, R_CARD, R_ITEM};
use super::widgets::*;
use super::{native, CurrentTheme};
use crate::config::{Paths, Settings};
use crate::install::gui::{UpdateStatus, Updater};
use crate::install::StartupInfo;
use crate::monitor::{Command, Monitor};

pub const AUTHOR_URL: &str = "https://github.com/Akulav";
pub const REPO_URL: &str = "https://github.com/Akulav/iptrail";

/// The strip at the top that moves the window and has its buttons.
pub const TITLE: f32 = 40.0;
/// The side bar.
pub const SIDE: f32 = 196.0;
/// One of the window's own buttons.
const CAPTION: f32 = 46.0;
/// From one page's name in the side bar to the next.
const PITCH: f32 = 42.0;

actions!(
    iptrail,
    [
        CheckNow,
        ToggleMonitoring,
        ToggleSettings,
        Dismiss,
        CopyIp,
        NextPage,
        PreviousPage,
        FocusNext,
        FocusBack
    ]
);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("f5", CheckNow, None),
        KeyBinding::new("ctrl-r", CheckNow, None),
        KeyBinding::new("ctrl-p", ToggleMonitoring, None),
        KeyBinding::new("ctrl-,", ToggleSettings, None),
        KeyBinding::new("escape", Dismiss, None),
        KeyBinding::new("ctrl-shift-c", CopyIp, None),
        KeyBinding::new("ctrl-tab", NextPage, None),
        KeyBinding::new("ctrl-shift-tab", PreviousPage, None),
        KeyBinding::new("tab", FocusNext, None),
        KeyBinding::new("shift-tab", FocusBack, None),
    ]);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Overview,
    History,
    Settings,
    About,
}

/// The pages in the order of the side bar.
const PAGES: [(Page, &str, &str); 4] = [
    (Page::Overview, sym::GLOBE, "Overview"),
    (Page::History, sym::HISTORY, "History"),
    (Page::Settings, sym::SETTINGS, "Settings"),
    (Page::About, sym::HEART, "About"),
];

impl Page {
    /// The page `by` places further down the side bar, around the ends.
    fn along(self, by: usize) -> Page {
        let at = PAGES.iter().position(|p| p.0 == self).unwrap_or(0);
        PAGES[(at + by) % PAGES.len()].0
    }
}

pub struct IpTrail {
    pub monitor: Monitor,
    pub paths: Paths,
    pub settings: Settings,
    pub updater: Updater,
    pub theme: Theme,
    pub logo: Arc<Image>,
    focus: FocusHandle,
    page: Page,
    /// Of the settings and the about page.
    pub scroll: ScrollHandle,
    pub list: UniformListScrollHandle,
    /// What can be seen of the open page, and all of it (`IpTrail::measure`).
    pub measured: Option<(f32, f32)>,
    /// The page's name under the mouse, and the highlight that follows it.
    hot_page: Option<usize>,
    page_glow: Glow,
    /// The same for the rows of the history.
    pub hot_row: Option<usize>,
    pub row_glow: Glow,
    confirm_clear: bool,
    toast: Option<(SharedString, u64)>,
    toast_seq: u64,
    pub log_input: Entity<TextInput>,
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
                this.set_log_path(text, cx);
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
                include_bytes!("../../assets/icon-256.png").to_vec(),
            )),
            focus: cx.focus_handle(),
            page: Page::Overview,
            scroll: ScrollHandle::new(),
            list: UniformListScrollHandle::new(),
            measured: None,
            hot_page: None,
            page_glow: Glow::default(),
            hot_row: None,
            row_glow: Glow::default(),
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

    pub fn toggle_monitoring(&self) {
        let running = self.monitor.state().running;
        self.monitor.send(if running { Command::Pause } else { Command::Start });
    }

    pub fn apply_settings(&mut self, cx: &mut Context<Self>) {
        self.settings = self.settings.clone().sanitized();
        if let Err(e) = self.settings.save(&self.paths) {
            self.show_toast(format!("Could not save settings: {e}"), cx);
        }
        self.monitor.send(Command::UpdateSettings(self.settings.clone()));
        cx.notify();
    }

    pub fn show_toast(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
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

    pub fn copy(&mut self, text: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
        self.show_toast(format!("Copied {text}"), cx);
    }

    /// Where the change log goes; empty: the default place.
    pub fn set_log_path(&mut self, text: String, cx: &mut Context<Self>) {
        self.settings.log_path = (!text.is_empty()).then(|| text.into());
        self.apply_settings(cx);
        self.show_toast("Log file saved", cx);
    }

    pub fn has_tray(&self) -> bool {
        self.tray.is_some()
    }

    pub fn ask_clear(&mut self, cx: &mut Context<Self>) {
        self.confirm_clear = true;
        cx.notify();
    }

    /// Is a dialog in front of the pages?
    pub fn covered(&self) -> bool {
        self.confirm_clear
    }

    /// Opens a page from somewhere that is gone then: the focus goes back to the window, so the
    /// keys keep working.
    pub fn go(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.open(page, cx);
        window.focus(&self.focus);
    }

    fn open(&mut self, page: Page, cx: &mut Context<Self>) {
        if self.page != page {
            self.page = page;
            self.scroll.set_offset(Default::default());
            self.hot_row = None;
            self.measured = None;
        }
        cx.notify();
    }

    /// Rings around what has the focus: from the first Tab until the mouse is used again.
    fn show_focus(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.theme.keys != on {
            self.theme.keys = on;
            cx.notify();
        }
    }

    fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.confirm_clear {
            self.confirm_clear = false;
        } else {
            self.open(Page::Overview, cx);
        }
        window.focus(&self.focus);
        cx.notify();
    }

    // ---------------------------------------------------------------------------------------------

    fn side_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let hot = self.hot_page.filter(|_| window.is_window_hovered() && !self.confirm_clear);
        let glow = self.page_glow.follow(hot.map(|i| i as f32 * PITCH), window);
        let pages = PAGES.iter().enumerate().map(|(i, &(page, glyph, name))| {
            let open = self.page == page;
            let ring = ring(&t);
            div()
                .id(("page", i))
                .tab_index(0)
                .absolute()
                .top(px(i as f32 * PITCH))
                .left(px(0.))
                .right(px(0.))
                .h(px(38.))
                .rounded(px(R_ITEM))
                .flex()
                .items_center()
                .when(open, |d| d.bg(t.raised).font_weight(FontWeight::SEMIBOLD))
                .text_size(px(14.))
                .text_color(if open { t.text } else { t.dim })
                .focus(move |s| s.shadow(ring))
                .child(div().w(px(40.)).pl(px(4.)).flex().justify_center().child(symbol(
                    glyph,
                    15.,
                    if open { t.accent } else { t.dim },
                )))
                .child(name)
                .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                    if *over {
                        this.hot_page = Some(i);
                    } else if this.hot_page == Some(i) {
                        this.hot_page = None;
                    }
                    cx.notify();
                }))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.open(page, cx)))
        });
        let hover = alpha(t.raised, 0.5);
        let ring = ring(&t);
        div()
            .w(px(SIDE))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .bg(t.surface)
            .px(px(10.))
            .pt(px(TITLE + 16.))
            .pb(px(12.))
            .child(
                div()
                    .h(px(52.))
                    .flex_none()
                    .px(px(10.))
                    .text_size(px(20.))
                    .line_height(px(32.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("IPTrail"),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .children(glow.map(|(top, shown)| {
                        div()
                            .absolute()
                            .top(px(top))
                            .left(px(0.))
                            .right(px(0.))
                            .h(px(38.))
                            .rounded(px(R_ITEM))
                            .bg(alpha(t.raised, 0.5 * shown))
                    }))
                    .children(pages),
            )
            .children(self.update_offer(cx))
            .child(
                div()
                    .id("author")
                    .tab_index(0)
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(5.))
                    .h(px(34.))
                    .px(px(10.))
                    .rounded(px(R_ITEM))
                    .hover(move |s| s.bg(hover))
                    .focus(move |s| s.shadow(ring))
                    .child(signature(&t, 13.))
                    .on_click(|_, _, cx| cx.open_url(AUTHOR_URL)),
            )
    }

    /// Above the signature, only while there is something to do about an update. The rest is on the
    /// about page.
    fn update_offer(&mut self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        matches!(
            self.updater.status(),
            UpdateStatus::Available(_) | UpdateStatus::Downloading { .. } | UpdateStatus::Ready(..)
        )
        .then(|| self.update_button("side-update", cx))
        .flatten()
        .map(|b| div().flex().flex_col().flex_none().pb(px(8.)).child(b).into_any_element())
    }

    /// What can be done about updates right now.
    pub fn update_button(&mut self, id: &'static str, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let t = self.theme;
        let words = |text: String| {
            let line = div().h(px(34.)).flex().flex_none().items_center().px(px(10.));
            line.text_size(px(13.)).text_color(t.dim).child(text).into_any_element()
        };
        Some(match self.updater.status() {
            UpdateStatus::Available(info) => {
                button(id, &t, Kind::Accent, format!("Update to {}", info.version))
                    .tooltip(tooltip("Download the new version from GitHub (verified with SHA-256)"))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.updater.download(info.clone());
                        cx.notify();
                    }))
                    .into_any_element()
            }
            UpdateStatus::Downloading { done, total } => {
                words(format!("Downloading… {} %", (done * 100).checked_div(total).unwrap_or(0)))
            }
            UpdateStatus::Ready(..) => button(id, &t, Kind::Accent, "Restart and update")
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    if this.updater.apply() {
                        this.quit(cx);
                    }
                }))
                .into_any_element(),
            UpdateStatus::Checking => words("Checking…".into()),
            UpdateStatus::Idle | UpdateStatus::UpToDate | UpdateStatus::Error(_) => {
                if !Updater::enabled() {
                    return None;
                }
                button(id, &t, Kind::Plain, "Check now")
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.updater.check_now();
                        cx.notify();
                    }))
                    .into_any_element()
            }
        })
    }

    /// Minimise, maximise and close. Windows is told which is which (`WindowControlArea`), presses them
    /// itself and shows its snap layouts.
    fn caption(&self, window: &Window) -> impl IntoElement {
        let t = self.theme;
        let zoomed = window.is_maximized();
        let one = |id: &'static str, area: WindowControlArea, glyph: &'static str| {
            let close = area == WindowControlArea::Close;
            let (bg, ink) = if close {
                (gpui::rgb(0xc42b1c).into(), gpui::white())
            } else {
                (alpha(t.raised, 0.7), t.text)
            };
            div()
                .id(id)
                .group(id)
                .occlude()
                .window_control_area(area)
                .w(px(CAPTION))
                .h(px(TITLE - 6.))
                .flex()
                .items_center()
                .justify_center()
                .hover(move |s| s.bg(bg))
                .child(symbol(glyph, 10., t.text).group_hover(id, move |s| s.text_color(ink)))
        };
        div()
            .absolute()
            .top(px(0.))
            .right(px(0.))
            .flex()
            .child(one("minimize", WindowControlArea::Min, sym::MINIMIZE))
            .child(one("maximize", WindowControlArea::Max, if zoomed { sym::RESTORE } else { sym::MAXIMIZE }))
            .child(one("close", WindowControlArea::Close, sym::CLOSE))
    }

    fn confirm_view(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        if !self.confirm_clear {
            return None;
        }
        let t = self.theme;
        let words = "Removes every recorded change from IPTrail. The plain-text log file is kept.";
        Some(
            div()
                .id("confirm")
                .occlude()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(gpui::rgba(0x0000008c))
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.dismiss(window, cx)))
                .child(
                    div()
                        .id("confirm-box")
                        .w(px(400.))
                        .p(px(20.))
                        .rounded(px(R_CARD))
                        .bg(t.surface)
                        .shadow_lg()
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .child(
                            div()
                                .text_size(px(18.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("Clear the history?"),
                        )
                        .child(div().text_size(px(13.)).line_height(px(18.)).text_color(t.dim).child(words))
                        .child(
                            div()
                                .mt(px(10.))
                                .flex()
                                .justify_end()
                                .gap(px(10.))
                                .child(button("no", &t, Kind::Plain, "Cancel").on_click(
                                    cx.listener(|this, _: &ClickEvent, window, cx| this.dismiss(window, cx)),
                                ))
                                .child(button("yes", &t, Kind::Danger, "Clear").on_click(cx.listener(
                                    |this, _: &ClickEvent, window, cx| {
                                        this.monitor.send(Command::ClearHistory);
                                        this.dismiss(window, cx);
                                    },
                                ))),
                        ),
                ),
        )
    }
}

/// "Made by Akulav" and a red heart, as in all of Akulav's apps.
pub fn signature(t: &Theme, size: f32) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(px(size * 0.4))
        .text_size(px(size))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(t.text)
        .child("Made by Akulav")
        .child(symbol(sym::HEART, size * 0.8, t.heart))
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
            eprintln!("render {:?}", std::time::Instant::now());
        }
        let t = self.theme;
        let side = self.side_bar(window, cx);
        let page = match self.page {
            Page::Overview => self.overview(window, cx).into_any_element(),
            Page::History => self.history(window, cx).into_any_element(),
            Page::Settings => self.settings_page(window, cx).into_any_element(),
            Page::About => self.about(window, cx).into_any_element(),
        };
        let confirm = self.confirm_view(cx);
        let toast = self.toast.as_ref().map(|(text, _)| {
            div().absolute().bottom(px(24.)).left(px(SIDE)).right(px(0.)).flex().justify_center().child(
                div()
                    .px(px(16.))
                    .py(px(8.))
                    .rounded(px(R_BUTTON))
                    .bg(t.raised)
                    .shadow_lg()
                    .text_size(px(13.))
                    .child(text.clone()),
            )
        });
        // The strip that moves the window. The topmost pixels stay free, there it is resized.
        let edge = if window.is_maximized() { 0. } else { 5. };
        let strip = div()
            .absolute()
            .top(px(edge))
            .left(px(0.))
            .right(px(CAPTION * 3.))
            .h(px(TITLE - 4. - edge))
            .window_control_area(WindowControlArea::Drag);
        div()
            .id("root")
            .key_context("IpTrail")
            .track_focus(&self.focus)
            .capture_any_mouse_down(cx.listener(|this, _, _, cx| this.show_focus(false, cx)))
            .on_action(cx.listener(|this, _: &CheckNow, _, _| this.monitor.send(Command::CheckNow)))
            .on_action(cx.listener(|this, _: &ToggleMonitoring, _, _| this.toggle_monitoring()))
            .on_action(cx.listener(|this, _: &ToggleSettings, window, cx| {
                let open = this.page == Page::Settings;
                this.go(if open { Page::Overview } else { Page::Settings }, window, cx);
            }))
            .on_action(cx.listener(|this, _: &NextPage, window, cx| this.go(this.page.along(1), window, cx)))
            .on_action(cx.listener(|this, _: &PreviousPage, window, cx| {
                this.go(this.page.along(PAGES.len() - 1), window, cx);
            }))
            .on_action(cx.listener(|this, _: &FocusNext, window, cx| {
                window.focus_next();
                this.show_focus(true, cx);
            }))
            .on_action(cx.listener(|this, _: &FocusBack, window, cx| {
                window.focus_prev();
                this.show_focus(true, cx);
            }))
            .on_action(cx.listener(|this, _: &Dismiss, window, cx| this.dismiss(window, cx)))
            .on_action(cx.listener(|this, _: &CopyIp, _, cx| {
                let ip = this.monitor.state().current;
                if let Some(ip) = ip {
                    this.copy(ip.to_string(), cx);
                }
            }))
            .size_full()
            .relative()
            .flex()
            .bg(t.background)
            .text_color(t.text)
            .font_family(FONT)
            .text_size(px(14.))
            .child(strip)
            .child(side)
            .child(div().flex_1().min_w(px(0.)).h_full().child(page))
            .children(toast)
            .children(confirm)
            .child(self.caption(window))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_go_around() {
        assert_eq!(Page::Overview.along(1), Page::History);
        assert_eq!(Page::About.along(1), Page::Overview);
        assert_eq!(Page::Overview.along(PAGES.len() - 1), Page::About);
    }
}
