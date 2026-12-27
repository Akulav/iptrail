//! Colours and sizes: the ones of Fast Apps (`crates/common/src/theme.rs` there), in a dark and a
//! light set that follow Windows.

use gpui::{rgb, Hsla, WindowAppearance};

#[derive(Clone, Copy, Debug)]
pub struct Theme {
    /// Behind everything.
    pub background: Hsla,
    /// Cards and the side bar.
    pub surface: Hsla,
    /// Buttons, what the mouse is over, the open page.
    pub raised: Hsla,
    pub line: Hsla,
    pub text: Hsla,
    pub dim: Hsla,
    pub accent: Hsla,
    /// Text and symbols on the accent colour.
    pub on_accent: Hsla,
    pub good: Hsla,
    pub warn: Hsla,
    pub bad: Hsla,
    /// VPN, proxy, Tor, data center: not bad, but not plain either.
    pub masked: Hsla,
    pub heart: Hsla,
    /// Tab was pressed last, not the mouse: show what has the focus.
    pub keys: bool,
}

/// Colours as 0xRRGGBB, before they become GPUI's.
struct Set {
    background: u32,
    surface: u32,
    raised: u32,
    line: u32,
    text: u32,
    dim: u32,
    accent: u32,
    on_accent: u32,
    good: u32,
    warn: u32,
    bad: u32,
    masked: u32,
    heart: u32,
}

const DARK: Set = Set {
    background: 0x0a0c11,
    surface: 0x13161d,
    raised: 0x262b36,
    line: 0x1f242e,
    text: 0xf2f4f8,
    dim: 0x959cab,
    accent: 0x2d6fe8,
    on_accent: 0xffffff,
    good: 0x3ecf8e,
    warn: 0xffb340,
    bad: 0xff6b6b,
    masked: 0xa99cff,
    heart: 0xff5c7a,
};

const LIGHT: Set = Set {
    background: 0xf3f5f9,
    surface: 0xffffff,
    raised: 0xe2e7f0,
    line: 0xdce1ea,
    text: 0x14171f,
    dim: 0x586072,
    accent: 0x2563d9,
    on_accent: 0xffffff,
    good: 0x0f7f50,
    warn: 0x955000,
    bad: 0xc42b2b,
    masked: 0x5a48d0,
    heart: 0xe0345a,
};

impl Theme {
    pub fn light() -> Self {
        Self::of(&LIGHT)
    }

    pub fn dark() -> Self {
        Self::of(&DARK)
    }

    fn of(s: &Set) -> Self {
        let c = |v: u32| rgb(v).into();
        Self {
            background: c(s.background),
            surface: c(s.surface),
            raised: c(s.raised),
            line: c(s.line),
            text: c(s.text),
            dim: c(s.dim),
            accent: c(s.accent),
            on_accent: c(s.on_accent),
            good: c(s.good),
            warn: c(s.warn),
            bad: c(s.bad),
            masked: c(s.masked),
            heart: c(s.heart),
            keys: false,
        }
    }

    pub fn for_appearance(a: WindowAppearance) -> Self {
        // to look at the window in both without changing Windows' setting
        #[cfg(debug_assertions)]
        match std::env::var("IPTRAIL_THEME").as_deref() {
            Ok("light") => return Self::light(),
            Ok("dark") => return Self::dark(),
            _ => {}
        }
        match a {
            WindowAppearance::Light | WindowAppearance::VibrantLight => Self::light(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Self::dark(),
        }
    }
}

/// `color` at `alpha` (0–1) of its own opacity.
pub fn alpha(color: Hsla, alpha: f32) -> Hsla {
    Hsla { a: color.a * alpha, ..color }
}

/// `under` with a layer of `over` on it: a button under the mouse gets a little lighter, or darker
/// in the light theme.
pub fn mix(under: Hsla, over: Hsla, part: f32) -> Hsla {
    under.blend(alpha(over, part))
}

// Windows' own fonts, so nothing is bundled.
pub const FONT: &str = "Segoe UI";
pub const FONT_SYMBOLS: &str = "Segoe MDL2 Assets";

/// Corners: cards, buttons, things in a side bar, and small ones.
pub const R_CARD: f32 = 12.0;
pub const R_BUTTON: f32 = 10.0;
pub const R_ITEM: f32 = 9.0;
pub const R_ROW: f32 = 6.0;

#[cfg(test)]
mod tests {
    use super::*;

    fn contrast(a: u32, b: u32) -> f32 {
        let light = |rgb: u32| {
            let c = |shift: u32| {
                let v = (rgb >> shift & 255) as f32 / 255.0;
                if v <= 0.04045 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * c(16) + 0.7152 * c(8) + 0.0722 * c(0) + 0.05
        };
        let (a, b) = (light(a), light(b));
        a.max(b) / a.min(b)
    }

    /// The contrast WCAG asks for in normal text.
    #[test]
    fn readable() {
        for s in [DARK, LIGHT] {
            for behind in [s.background, s.surface, s.raised] {
                assert!(contrast(s.text, behind) >= 7.0);
                assert!(contrast(s.dim, behind) >= 4.5);
            }
            assert!(contrast(s.on_accent, s.accent) >= 4.5);
            for ink in [s.good, s.warn, s.bad, s.masked] {
                assert!(contrast(ink, s.surface) >= 4.5, "{ink:x}");
                assert!(contrast(ink, s.background) >= 4.5, "{ink:x}");
            }
        }
    }
}
