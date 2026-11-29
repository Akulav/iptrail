//! Building blocks shared by the pages: icons, buttons, switches, chips, cards and tooltips, in the
//! design language Akulav's apps share (16 px cards, 10 px controls, a visible focus ring).

use gpui::{
    div, point, prelude::*, px, AnyView, App, BoxShadow, Context, Div, ElementId, FontWeight, Hsla,
    IntoElement, SharedString, Stateful, Window,
};

use super::theme::{alpha, Theme, R_LG, R_SM};

/// Phosphor icon code points (regular weight; the font is `assets/fonts/Phosphor.ttf`, MIT).
#[allow(dead_code)]
pub mod ph {
    pub const ARROW_CIRCLE_UP: &str = "\u{E030}";
    pub const ARROW_CLOCKWISE: &str = "\u{E036}";
    pub const BROADCAST: &str = "\u{E0F2}";
    pub const BUILDINGS: &str = "\u{E102}";
    pub const CHECK_CIRCLE: &str = "\u{E184}";
    pub const CLOCK: &str = "\u{E19A}";
    pub const COPY: &str = "\u{E1CA}";
    pub const DETECTIVE: &str = "\u{E83E}";
    pub const DEVICE_MOBILE: &str = "\u{E1E0}";
    pub const DOWNLOAD_SIMPLE: &str = "\u{E20C}";
    pub const FILE_TEXT: &str = "\u{E23A}";
    pub const FOLDER_OPEN: &str = "\u{E256}";
    pub const GEAR_SIX: &str = "\u{E272}";
    pub const GITHUB_LOGO: &str = "\u{E576}";
    pub const GLOBE: &str = "\u{E28C}";
    pub const HARD_DRIVES: &str = "\u{E2A0}";
    pub const INFO: &str = "\u{E2CE}";
    pub const KEYBOARD: &str = "\u{E2D8}";
    pub const LIST: &str = "\u{E2F0}";
    pub const MAP_PIN: &str = "\u{E316}";
    pub const MINUS: &str = "\u{E32A}";
    pub const PAUSE: &str = "\u{E39E}";
    pub const PLAY: &str = "\u{E3D0}";
    pub const PLUS: &str = "\u{E3D4}";
    pub const PULSE: &str = "\u{E000}";
    pub const QUESTION: &str = "\u{E3E8}";
    pub const SHIELD_CHECK: &str = "\u{E40C}";
    pub const SHIELD_WARNING: &str = "\u{E412}";
    pub const SIDEBAR: &str = "\u{EAB6}";
    pub const SKULL: &str = "\u{E916}";
    pub const SLIDERS: &str = "\u{E434}";
    pub const TIMER: &str = "\u{E492}";
    pub const TRASH: &str = "\u{E4A6}";
    pub const WARNING_CIRCLE: &str = "\u{E4E2}";
    pub const WIFI: &str = "\u{E4EA}";
    pub const X: &str = "\u{E4F6}";
}

pub fn icon(glyph: &'static str, size: f32, color: Hsla) -> Div {
    div()
        .font_family(super::theme::FONT_ICONS)
        .text_size(px(size))
        .line_height(px(size))
        .text_color(color)
        .flex_none()
        .child(glyph)
}

/// The focus ring: an accent outline drawn outside the control.
pub fn ring(t: &Theme) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: alpha(t.accent, 0.55),
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(2.),
    }]
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Primary,
    Ghost,
    Danger,
    Subtle,
}

pub fn button(
    id: impl Into<ElementId>,
    t: &Theme,
    kind: Kind,
    glyph: &'static str,
    label: impl Into<SharedString>,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    let (bg, hover, fg, border) = match kind {
        Kind::Primary => (t.accent, t.accent_hover, t.on_accent, t.accent),
        Kind::Ghost => (t.surface_2, t.surface_3, t.text, t.border_strong),
        Kind::Danger => (t.bad_soft, alpha(t.bad, 0.25), t.bad, alpha(t.bad, 0.4)),
        Kind::Subtle => (alpha(t.surface_2, 0.0), t.surface_2, t.text_2, alpha(t.border, 0.0)),
    };
    let t2 = *t;
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .h(px(34.))
        .px(px(14.))
        .rounded(px(R_SM))
        .bg(bg)
        .border_1()
        .border_color(border)
        .text_color(fg)
        .text_size(px(13.5))
        .font_weight(FontWeight::SEMIBOLD)
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .focus(move |s| s.shadow(ring(&t2)))
        .when(!glyph.is_empty(), |d| d.child(icon(glyph, 16., fg)))
        .when(!label.is_empty(), |d| d.child(label))
}

pub fn icon_button(
    id: impl Into<ElementId>,
    t: &Theme,
    glyph: &'static str,
    size: f32,
    tip: &'static str,
) -> Stateful<Div> {
    let hover = t.surface_3;
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(size))
        .rounded(px(R_SM))
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .child(icon(glyph, (size * 0.5).max(14.), t.text_2))
        .when(!tip.is_empty(), |d| d.tooltip(tooltip(tip)))
}

pub fn switch(
    id: impl Into<ElementId>,
    t: &Theme,
    on: bool,
    on_toggle: impl Fn(bool, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let t2 = *t;
    div()
        .id(id)
        .flex_none()
        .w(px(40.))
        .h(px(22.))
        .rounded_full()
        .border_1()
        .border_color(if on { t.accent } else { t.border_strong })
        .bg(if on { t.accent } else { t.surface_3 })
        .p(px(2.))
        .flex()
        .when(on, |d| d.justify_end())
        .child(div().size(px(16.)).rounded_full().bg(if on { t.on_accent } else { t.text_2 }))
        .cursor_pointer()
        .focus(move |s| s.shadow(ring(&t2)))
        .on_click(move |_, w, cx| on_toggle(!on, w, cx))
}

pub fn chip(_t: &Theme, glyph: &'static str, text: impl Into<SharedString>, color: Hsla) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .h(px(24.))
        .px(px(9.))
        .rounded_full()
        .bg(alpha(color, 0.12))
        .border_1()
        .border_color(alpha(color, 0.3))
        .text_size(px(12.))
        .text_color(color)
        .when(!glyph.is_empty(), |d| d.child(icon(glyph, 13., color)))
        .child(text.into())
}

/// A card: surface, hairline border, 16 px corners.
pub fn card(t: &Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .p(px(18.))
        .rounded(px(R_LG))
        .bg(t.surface)
        .border_1()
        .border_color(t.border)
        .shadow_sm()
}

pub fn card_title(t: &Theme, glyph: &'static str, title: &'static str) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .child(icon(glyph, 18., t.accent))
        .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).text_color(t.text).child(title))
}

/// A settings row: title and description on the left, a control on the right.
pub fn setting_row(
    t: &Theme,
    title: impl Into<SharedString>,
    desc: impl Into<SharedString>,
    control: impl IntoElement,
) -> Div {
    let desc: SharedString = desc.into();
    div()
        .flex()
        .items_center()
        .gap(px(16.))
        .py(px(6.))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.))
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(t.text)
                        .child(title.into()),
                )
                .when(!desc.is_empty(), |d| {
                    d.child(div().text_size(px(12.5)).text_color(t.text_3).child(desc))
                }),
        )
        .child(control)
}

pub fn separator(t: &Theme) -> Div {
    div().w_full().h(px(1.)).bg(t.border)
}

pub fn kicker(t: &Theme, text: impl Into<SharedString>) -> Div {
    let text: SharedString = text.into();
    div()
        .text_size(px(11.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(t.text_3)
        .child(SharedString::from(text.to_uppercase()))
}

struct Tip(SharedString);

impl Render for Tip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.global::<super::CurrentTheme>().0;
        div()
            .max_w(px(420.))
            .px(px(10.))
            .py(px(6.))
            .rounded(px(8.))
            .bg(t.surface_3)
            .border_1()
            .border_color(t.border_strong)
            .shadow_md()
            .text_size(px(12.5))
            .text_color(t.text)
            .font_family(super::fonts().ui)
            .child(self.0.clone())
    }
}

pub fn tooltip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text: SharedString = text.into();
    move |_, cx| cx.new(|_| Tip(text.clone())).into()
}
