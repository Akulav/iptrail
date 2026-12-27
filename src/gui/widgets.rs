//! The pieces the pages are made of, in the look of Fast Apps: flat cards without a border, buttons
//! that get a little lighter under the mouse, a switch the whole card answers for.

use gpui::{
    div, point, prelude::*, px, AnyView, App, BoxShadow, Context, Div, ElementId, FontWeight, Hsla,
    IntoElement, SharedString, Stateful, Window,
};

use super::theme::{alpha, mix, Theme, FONT, FONT_SYMBOLS, R_BUTTON, R_CARD, R_ROW};

/// Symbols of Segoe MDL2 Assets, which every Windows 10 and 11 has.
pub mod sym {
    pub const ADD: &str = "\u{E710}";
    pub const COPY: &str = "\u{E8C8}";
    pub const GLOBE: &str = "\u{E774}";
    pub const HEART: &str = "\u{EB52}";
    pub const HIDDEN: &str = "\u{ED1A}";
    pub const HISTORY: &str = "\u{E81C}";
    pub const REMOVE: &str = "\u{E738}";
    pub const SETTINGS: &str = "\u{E713}";
    pub const SHIELD: &str = "\u{EA18}";
    pub const UNKNOWN: &str = "\u{E9CE}";
    pub const WARNING: &str = "\u{E7BA}";
    // the window's own buttons
    pub const MINIMIZE: &str = "\u{E921}";
    pub const MAXIMIZE: &str = "\u{E922}";
    pub const RESTORE: &str = "\u{E923}";
    pub const CLOSE: &str = "\u{E8BB}";
}

pub fn symbol(glyph: &'static str, size: f32, color: Hsla) -> Div {
    div()
        .font_family(FONT_SYMBOLS)
        .text_size(px(size))
        .line_height(px(size))
        .text_color(color)
        .flex_none()
        .child(glyph)
}

/// Around what has the focus, once Tab was used.
pub fn ring(t: &Theme) -> Vec<BoxShadow> {
    if !t.keys {
        return Vec::new();
    }
    vec![BoxShadow {
        color: t.dim,
        offset: point(px(0.), px(0.)),
        blur_radius: px(1.), // with 0 nothing is drawn
        spread_radius: px(2.),
    }]
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Accent,
    Plain,
    Danger,
}

pub fn button(
    id: impl Into<ElementId>,
    t: &Theme,
    kind: Kind,
    label: impl Into<SharedString>,
) -> Stateful<Div> {
    let (bg, ink) = match kind {
        Kind::Accent => (t.accent, t.on_accent),
        Kind::Plain => (t.raised, t.text),
        Kind::Danger => (t.bad, t.surface),
    };
    let hover = mix(bg, ink, 0.09);
    let ring = ring(t);
    div()
        .id(id)
        .tab_index(0)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .h(px(34.))
        .px(px(18.))
        .rounded(px(R_BUTTON))
        .bg(bg)
        .text_color(ink)
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .hover(move |s| s.bg(hover))
        .focus(move |s| s.shadow(ring))
        .child(label.into())
}

/// A symbol that can be pressed, without a box until the mouse is on it.
pub fn symbol_button(
    id: impl Into<ElementId>,
    t: &Theme,
    glyph: &'static str,
    size: f32,
    tip: &'static str,
) -> Stateful<Div> {
    let hover = t.raised;
    let ring = ring(t);
    div()
        .id(id)
        .tab_index(0)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(size))
        .rounded(px(R_BUTTON))
        .hover(move |s| s.bg(hover))
        .focus(move |s| s.shadow(ring))
        .child(symbol(glyph, (size * 0.42).round(), t.dim))
        .tooltip(tooltip(tip))
}

/// A small word with a tint behind it, for lists.
pub fn tag(text: impl Into<SharedString>, color: Hsla) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(px(20.))
        .px(px(7.))
        .rounded(px(R_ROW))
        .bg(alpha(color, 0.13))
        .text_size(px(12.))
        .text_color(color)
        .child(text.into())
}

pub fn card(t: &Theme) -> Div {
    div().flex().flex_col().px(px(16.)).py(px(13.)).rounded(px(R_CARD)).bg(t.surface)
}

pub fn heading(t: &Theme, title: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(14.))
        .line_height(px(20.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(t.text)
        .child(title.into())
}

/// A card with a title, an explanation, and something at its right edge.
pub fn setting(
    t: &Theme,
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    control: impl IntoElement,
) -> Div {
    let detail: SharedString = detail.into();
    div()
        .w_full()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(16.))
        .px(px(16.))
        .py(px(12.))
        .rounded(px(R_CARD))
        .bg(t.surface)
        .child(div().flex().flex_col().flex_1().min_w(px(0.)).gap(px(2.)).child(heading(t, title)).when(
            !detail.is_empty(),
            |d| {
                d.child(div().text_size(px(13.)).line_height(px(18.)).text_color(t.dim).child(detail.clone()))
            },
        ))
        .child(control)
}

/// A card with a switch. All of it can be pressed, so all of it answers.
pub fn switch_card(
    id: impl Into<ElementId>,
    t: &Theme,
    title: &'static str,
    detail: impl Into<SharedString>,
    on: bool,
) -> Stateful<Div> {
    let hover = mix(t.surface, t.text, 0.035);
    let ring = ring(t);
    let knob = div()
        .flex()
        .flex_none()
        .items_center()
        .w(px(44.))
        .h(px(24.))
        .p(px(4.))
        .rounded_full()
        .bg(if on { t.accent } else { t.raised })
        .when(on, |d| d.justify_end())
        .child(div().size(px(16.)).rounded_full().bg(if on { t.on_accent } else { t.dim }));
    setting(t, title, detail, knob)
        .id(id)
        .tab_index(0)
        .hover(move |s| s.bg(hover))
        .focus(move |s| s.shadow(ring))
}

/// A thin line at the right edge that says where in a list one is; nothing if all of it fits.
/// `shown`: the height of what can be seen, `all`: of everything, `at`: how far it is scrolled.
pub fn scroll_line(t: &Theme, shown: f32, all: f32, at: f32) -> Option<Div> {
    if shown <= 0.0 || all <= shown + 1.0 {
        return None;
    }
    let height = (shown * shown / all).max(28.0);
    let top = (shown - height) * (at / (all - shown)).clamp(0.0, 1.0);
    Some(
        div()
            .absolute()
            .top(px(top))
            .right(px(0.))
            .w(px(3.))
            .h(px(height))
            .rounded_full()
            .bg(alpha(t.dim, 0.6)),
    )
}

struct Tip(SharedString);

impl Render for Tip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.global::<super::CurrentTheme>().0;
        div()
            .max_w(px(420.))
            .px(px(10.))
            .py(px(6.))
            .rounded(px(R_ROW))
            .bg(t.raised)
            .shadow_md()
            .text_size(px(12.))
            .line_height(px(17.))
            .text_color(t.text)
            .font_family(FONT)
            .child(self.0.clone())
    }
}

pub fn tooltip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text: SharedString = text.into();
    move |_, cx| cx.new(|_| Tip(text.clone())).into()
}
