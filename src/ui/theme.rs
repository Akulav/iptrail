//! Colors, fonts and widget styling for the egui window (Linux, `--legacy-ui`): the dark set of Fast Apps,
//! the same one the GPUI window uses on Windows.

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Rect, Stroke,
    TextStyle,
};
use std::sync::Arc;

/// Behind everything.
pub const BG: Color32 = Color32::from_rgb(0x0A, 0x0C, 0x11);
/// Cards and the side bar.
pub const SURFACE: Color32 = Color32::from_rgb(0x13, 0x16, 0x1D);
/// Buttons, what the mouse is over, the open page.
pub const RAISED: Color32 = Color32::from_rgb(0x26, 0x2B, 0x36);
/// `RAISED` under the mouse.
pub const RAISED_HOT: Color32 = Color32::from_rgb(0x38, 0x3D, 0x47);
pub const LINE: Color32 = Color32::from_rgb(0x1F, 0x24, 0x2E);
pub const TEXT: Color32 = Color32::from_rgb(0xF2, 0xF4, 0xF8);
pub const DIM: Color32 = Color32::from_rgb(0x95, 0x9C, 0xAB);
pub const ACCENT: Color32 = Color32::from_rgb(0x2D, 0x6F, 0xE8);
pub const GOOD: Color32 = Color32::from_rgb(0x3E, 0xCF, 0x8E);
pub const WARN: Color32 = Color32::from_rgb(0xFF, 0xB3, 0x40);
pub const BAD: Color32 = Color32::from_rgb(0xFF, 0x6B, 0x6B);
/// VPN, proxy, Tor, data center: not bad, but not plain either.
pub const MASKED: Color32 = Color32::from_rgb(0xA9, 0x9C, 0xFF);
pub const HEART: Color32 = Color32::from_rgb(0xFF, 0x5C, 0x7A);

/// Corners: cards, buttons, things in the side bar, and small ones.
pub const R_CARD: u8 = 12;
pub const R_BUTTON: u8 = 10;
pub const R_ITEM: u8 = 9;
pub const R_ROW: u8 = 6;

/// The window background in `rect`.
pub fn paint_backdrop(painter: &egui::Painter, rect: Rect) {
    painter.rect_filled(rect, CornerRadius::ZERO, BG);
}

/// Semi-bold UI font (falls back to the regular one when unavailable).
pub fn strong() -> FontFamily {
    FontFamily::Name("strong".into())
}

pub fn tint(c: Color32, alpha: f32) -> Color32 {
    c.gamma_multiply(alpha)
}

pub fn apply(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    ctx.set_theme(egui::Theme::Dark);
    ctx.global_style_mut(|style| {
        style.text_styles = [
            (TextStyle::Small, FontId::proportional(11.5)),
            (TextStyle::Body, FontId::proportional(14.0)),
            (TextStyle::Button, FontId::proportional(14.0)),
            (TextStyle::Heading, FontId::new(20.0, strong())),
            (TextStyle::Monospace, FontId::monospace(13.5)),
        ]
        .into();
        style.spacing.item_spacing = egui::vec2(10.0, 8.0);
        style.spacing.button_padding = egui::vec2(18.0, 7.0);
        style.spacing.interact_size.y = 34.0;
        style.spacing.window_margin = Margin::same(20);
        style.spacing.scroll = egui::style::ScrollStyle::thin();

        let v = &mut style.visuals;
        v.dark_mode = true;
        v.panel_fill = BG;
        v.window_fill = SURFACE;
        v.extreme_bg_color = BG; // text fields
        v.faint_bg_color = SURFACE;
        v.window_stroke = Stroke::NONE;
        v.window_corner_radius = CornerRadius::same(R_CARD);
        v.menu_corner_radius = CornerRadius::same(R_ROW);
        v.override_text_color = Some(TEXT);
        v.hyperlink_color = ACCENT;
        v.selection.bg_fill = ACCENT;
        v.selection.stroke = Stroke::new(1.0, ACCENT);
        v.warn_fg_color = WARN;
        v.error_fg_color = BAD;

        // flat: no borders, a step lighter under the mouse
        for (w, fill, stroke) in [
            (&mut v.widgets.noninteractive, SURFACE, LINE),
            (&mut v.widgets.inactive, RAISED, Color32::TRANSPARENT),
            (&mut v.widgets.hovered, RAISED_HOT, Color32::TRANSPARENT),
            (&mut v.widgets.active, RAISED_HOT, Color32::TRANSPARENT),
            (&mut v.widgets.open, RAISED, Color32::TRANSPARENT),
        ] {
            w.bg_fill = fill;
            w.weak_bg_fill = fill;
            w.bg_stroke = Stroke::new(1.0, stroke);
            w.corner_radius = CornerRadius::same(R_BUTTON);
            w.expansion = 0.0;
            w.fg_stroke = Stroke::new(1.0, TEXT);
        }
    });
}

/// Uses the platform's UI font when one is installed, keeping egui's bundled
/// fonts (and their emoji/symbol coverage) as fallbacks.
fn fonts() -> FontDefinitions {
    let mut defs = FontDefinitions::default();

    let regular = first_existing(REGULAR_CANDIDATES);
    let strong = first_existing(STRONG_CANDIDATES);
    let mono = first_existing(MONO_CANDIDATES);

    let mut prepend = |family: FontFamily, name: &str, bytes: Option<Vec<u8>>| {
        if let Some(bytes) = bytes {
            defs.font_data.insert(name.to_owned(), Arc::new(FontData::from_owned(bytes)));
            defs.families.entry(family).or_default().insert(0, name.to_owned());
        }
    };

    prepend(FontFamily::Proportional, "ui-regular", regular);
    prepend(FontFamily::Monospace, "ui-mono", mono);

    // "strong" = semibold UI font → regular UI font → egui defaults.
    let mut strong_chain = defs.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    if let Some(bytes) = strong {
        defs.font_data.insert("ui-strong".into(), Arc::new(FontData::from_owned(bytes)));
        strong_chain.insert(0, "ui-strong".into());
    }
    defs.families.insert(self::strong(), strong_chain);
    defs
}

fn first_existing(candidates: &[&str]) -> Option<Vec<u8>> {
    candidates.iter().find_map(|p| std::fs::read(p).ok())
}

#[cfg(windows)]
const REGULAR_CANDIDATES: &[&str] = &[r"C:\Windows\Fonts\segoeui.ttf"];
#[cfg(windows)]
const STRONG_CANDIDATES: &[&str] = &[r"C:\Windows\Fonts\seguisb.ttf", r"C:\Windows\Fonts\segoeuib.ttf"];
#[cfg(windows)]
const MONO_CANDIDATES: &[&str] = &[r"C:\Windows\Fonts\CascadiaMono.ttf", r"C:\Windows\Fonts\consola.ttf"];

#[cfg(not(windows))]
const REGULAR_CANDIDATES: &[&str] = &[
    "/usr/share/fonts/truetype/inter/Inter-Regular.ttf",
    "/usr/share/fonts/inter/Inter-Regular.ttf",
    "/usr/share/fonts/opentype/inter/Inter-Regular.otf",
    "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
    "/usr/share/fonts/noto/NotoSans-Regular.ttf",
    "/usr/share/fonts/google-noto/NotoSans-Regular.ttf",
    "/usr/share/fonts/truetype/cantarell/Cantarell-Regular.ttf",
];
#[cfg(not(windows))]
const STRONG_CANDIDATES: &[&str] = &[
    "/usr/share/fonts/truetype/inter/Inter-SemiBold.ttf",
    "/usr/share/fonts/inter/Inter-SemiBold.ttf",
    "/usr/share/fonts/opentype/inter/Inter-SemiBold.otf",
    "/usr/share/fonts/truetype/noto/NotoSans-SemiBold.ttf",
    "/usr/share/fonts/noto/NotoSans-SemiBold.ttf",
    "/usr/share/fonts/google-noto/NotoSans-SemiBold.ttf",
    "/usr/share/fonts/truetype/noto/NotoSans-Bold.ttf",
];
#[cfg(not(windows))]
const MONO_CANDIDATES: &[&str] = &[
    "/usr/share/fonts/truetype/jetbrains-mono/JetBrainsMono-Regular.ttf",
    "/usr/share/fonts/truetype/noto/NotoSansMono-Regular.ttf",
    "/usr/share/fonts/noto/NotoSansMono-Regular.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
];
