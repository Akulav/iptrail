//! The window on Windows, in GPUI (Zed's UI framework): a normal window with the system's own
//! title bar, so the caption buttons are Windows' full-size ones with snap layouts. Linux and
//! macOS (and `--legacy-ui` on Windows) use the egui window in `ui/`.
//!
//! It is drawn only when something changes: the monitor and the tray wake it through a channel,
//! and a timer once a minute keeps the relative times current. Hidden in the tray, it does nothing.

mod app;
mod input;
mod theme;
mod widgets;

use std::borrow::Cow;
use std::sync::OnceLock;

use gpui::{
    prelude::*, px, size, App, Application, Bounds, Global, Point, TitlebarOptions, Window, WindowBounds,
    WindowOptions,
};
use serde::{Deserialize, Serialize};

use crate::config::{Paths, Settings};
use crate::install::StartupInfo;
pub use theme::Theme;

/// The window's theme, for views drawn without access to the root (text fields, tooltips).
pub struct CurrentTheme(pub Theme);
impl Global for CurrentTheme {}

pub struct Fonts {
    pub ui: &'static str,
    pub display: &'static str,
    pub mono: &'static str,
}

static FONTS: OnceLock<Fonts> = OnceLock::new();

pub fn fonts() -> &'static Fonts {
    FONTS.get_or_init(|| Fonts { ui: "Segoe UI", display: "Segoe UI", mono: "Consolas" })
}

/// Segoe UI Variable and Cascadia Mono are Windows 11 fonts; Windows 10 gets Segoe UI and Consolas.
fn pick_fonts(cx: &App) {
    let names = cx.text_system().all_font_names();
    let first = |options: &[&'static str], fallback: &'static str| {
        options.iter().copied().find(|n| names.iter().any(|f| f == n)).unwrap_or(fallback)
    };
    let _ = FONTS.set(Fonts {
        ui: first(&[theme::FONT, "Segoe UI"], "Segoe UI"),
        display: first(&[theme::FONT_DISPLAY, "Segoe UI Semibold", "Segoe UI"], "Segoe UI"),
        mono: first(&[theme::FONT_MONO, "Consolas"], "Consolas"),
    });
}

/// Where the window was, kept in the data folder like everything else.
#[derive(Serialize, Deserialize)]
struct WindowState {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    maximized: bool,
}

fn window_file(paths: &Paths) -> std::path::PathBuf {
    paths.data_dir().join("window.json")
}

fn load_window_state(paths: &Paths) -> Option<WindowState> {
    let s: WindowState = serde_json::from_slice(&std::fs::read(window_file(paths)).ok()?).ok()?;
    (s.width >= 400.0 && s.height >= 300.0).then_some(s)
}

pub(crate) fn save_window_state(paths: &Paths, bounds: WindowBounds) {
    let (b, maximized) = match bounds {
        WindowBounds::Windowed(b) => (b, false),
        WindowBounds::Maximized(b) | WindowBounds::Fullscreen(b) => (b, true),
    };
    let s = WindowState {
        x: b.origin.x.into(),
        y: b.origin.y.into(),
        width: b.size.width.into(),
        height: b.size.height.into(),
        maximized,
    };
    if let Ok(bytes) = serde_json::to_vec(&s) {
        let _ = crate::history::write_private(&window_file(paths), &bytes);
    }
}

// --- the native window, for the tray (GPUI can't hide a window) ---------------------------------

/// The Win32 handle of `window`.
pub(crate) fn hwnd(window: &Window) -> Option<isize> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
}

pub(crate) mod native {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IsIconic, IsWindowVisible, SetForegroundWindow, ShowWindow, SW_HIDE, SW_RESTORE, SW_SHOW,
    };

    fn h(hwnd: isize) -> windows_sys::Win32::Foundation::HWND {
        hwnd as _
    }

    pub fn hide(hwnd: isize) {
        // SAFETY: plain Win32 calls on a handle owned by this process's window.
        unsafe {
            ShowWindow(h(hwnd), SW_HIDE);
        }
    }

    pub fn show(hwnd: isize) {
        // SAFETY: as above.
        unsafe {
            ShowWindow(h(hwnd), SW_SHOW);
            if IsIconic(h(hwnd)) != 0 {
                ShowWindow(h(hwnd), SW_RESTORE);
            }
            SetForegroundWindow(h(hwnd));
        }
    }

    pub fn minimized(hwnd: isize) -> bool {
        // SAFETY: as above.
        unsafe { IsIconic(h(hwnd)) != 0 }
    }

    pub fn visible(hwnd: isize) -> bool {
        // SAFETY: as above.
        unsafe { IsWindowVisible(h(hwnd)) != 0 && IsIconic(h(hwnd)) == 0 }
    }
}

/// Open the window and run until it closes. `false`: the window couldn't be opened (no usable
/// graphics), so the caller can show the egui window instead.
pub fn run(paths: Paths, settings: Settings, startup: StartupInfo) -> bool {
    let saved = load_window_state(&paths);
    let opened_ok = std::rc::Rc::new(std::cell::Cell::new(false));
    let ok = opened_ok.clone();
    Application::new().run(move |cx: &mut App| {
        let _ = cx
            .text_system()
            .add_fonts(vec![Cow::Borrowed(include_bytes!("../../assets/fonts/Phosphor.ttf").as_slice())]);
        pick_fonts(cx);
        input::bind_keys(cx);
        app::bind_keys(cx);

        let default = Bounds::centered(None, size(px(1080.), px(760.)), cx);
        let bounds = match &saved {
            Some(s) => {
                let b = Bounds {
                    origin: Point { x: px(s.x), y: px(s.y) },
                    size: size(px(s.width), px(s.height)),
                };
                // a spot on a monitor that's gone would open the window off screen
                match (cx.displays().iter().any(|d| d.bounds().intersects(&b)), s.maximized) {
                    (false, _) => WindowBounds::Windowed(default),
                    (true, true) => WindowBounds::Maximized(b),
                    (true, false) => WindowBounds::Windowed(b),
                }
            }
            None => WindowBounds::Windowed(default),
        };
        let options = WindowOptions {
            window_bounds: Some(bounds),
            // The system title bar: Windows draws the full-size caption buttons with snap layouts.
            titlebar: Some(TitlebarOptions {
                title: Some("IPTrail".into()),
                appears_transparent: false,
                traffic_light_position: None,
            }),
            window_min_size: Some(size(px(820.), px(580.))),
            app_id: Some("iptrail".into()),
            focus: true,
            show: true,
            ..Default::default()
        };
        let opened = cx.open_window(options, |window, cx| {
            cx.set_global(CurrentTheme(Theme::for_appearance(window.appearance())));
            cx.new(|cx| app::IpTrail::new(window, cx, paths.clone(), settings.clone(), startup.clone()))
        });
        match opened {
            Ok(_) => ok.set(true),
            Err(e) => {
                eprintln!("iptrail: could not open the GPUI window: {e:#}");
                cx.quit();
            }
        }
        cx.activate(true);
    });
    opened_ok.get()
}
