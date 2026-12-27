//! Small reusable pieces of the IPTrail look, the same as in the GPUI window: flat cards without a border,
//! buttons that get lighter under the mouse, a switch the whole card answers for.

use super::theme::{self, ACCENT, DIM, HEART, LINE, RAISED, SURFACE, TEXT};
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, FontId, Frame, Margin, Painter, Pos2, Rect, Response,
    RichText, Sense, Shape, Stroke, Ui,
};

pub fn bold(size: f32) -> FontId {
    FontId::new(size, theme::strong())
}

pub fn small(text: impl Into<String>, color: Color32) -> RichText {
    RichText::new(text).size(12.0).color(color)
}

/// One line of text that ends in "…" where there is no more room.
pub fn one_line(ui: &mut Ui, text: RichText) -> Response {
    ui.add(egui::Label::new(text).truncate())
}

pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::new()
        .fill(SURFACE)
        .corner_radius(CornerRadius::same(theme::R_CARD))
        .inner_margin(Margin::symmetric(16, 13))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

pub fn heading(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(bold(14.0)).color(TEXT));
}

/// Symbols drawn as lines, so that they look the same with every font (egui draws emoji in color).
#[derive(Clone, Copy, PartialEq)]
pub enum Glyph {
    Globe,
    Clock,
    Sliders,
    Heart,
    Copy,
    Check,
    Shield,
    Alert,
    Question,
}

/// Draws `kind` in the middle of `c`, `size` high.
pub fn glyph(p: &Painter, kind: Glyph, c: Pos2, size: f32, color: Color32) {
    let r = size / 2.0;
    let s = Stroke::new((size * 0.08).max(1.2), color);
    let at = |x: f32, y: f32| c + vec2(x * r, y * r);
    let path = |points: &[(f32, f32)]| p.line(points.iter().map(|&(x, y)| at(x, y)).collect(), s);
    match kind {
        Glyph::Globe => {
            p.circle_stroke(c, r, s);
            p.add(Shape::ellipse_stroke(c, vec2(r * 0.45, r), s));
            path(&[(-0.95, -0.3), (0.95, -0.3)]);
            path(&[(-0.95, 0.3), (0.95, 0.3)]);
        }
        Glyph::Clock => {
            p.circle_stroke(c, r, s);
            path(&[(0.0, -0.55), (0.0, 0.05), (0.4, 0.3)]);
        }
        Glyph::Sliders => {
            for (y, knob) in [(-0.65, 0.35), (0.0, -0.4), (0.65, 0.1)] {
                path(&[(-1.0, y), (1.0, y)]);
                p.circle_filled(at(knob, y), r * 0.26, color);
            }
        }
        Glyph::Heart => {
            for x in [-0.45, 0.45] {
                p.circle_filled(at(x, -0.32), r * 0.52, color);
            }
            let tip = vec![at(-0.93, -0.12), at(0.0, -0.32), at(0.93, -0.12), at(0.0, 0.9)];
            p.add(Shape::convex_polygon(tip, color, Stroke::NONE));
        }
        Glyph::Copy => {
            let sheet = |x: f32, y: f32| Rect::from_min_size(at(x, y), vec2(r * 1.2, r * 1.5));
            p.rect_stroke(sheet(-0.8, -1.0), 2, s, egui::StrokeKind::Middle);
            p.rect(sheet(-0.3, -0.5), 2, SURFACE, s, egui::StrokeKind::Middle);
        }
        Glyph::Check => {
            path(&[(-0.8, 0.0), (-0.25, 0.55), (0.8, -0.55)]);
        }
        Glyph::Shield => {
            path(&[
                (0.0, -1.0),
                (0.8, -0.68),
                (0.72, 0.16),
                (0.0, 1.0),
                (-0.72, 0.16),
                (-0.8, -0.68),
                (0.0, -1.0),
            ]);
        }
        Glyph::Alert => {
            path(&[(0.0, -0.9), (0.95, 0.8), (-0.95, 0.8), (0.0, -0.9)]);
            path(&[(0.0, -0.3), (0.0, 0.25)]);
            p.circle_filled(at(0.0, 0.52), s.width * 0.7, color);
        }
        Glyph::Question => {
            p.circle_stroke(c, r, s);
            p.text(c, Align2::CENTER_CENTER, "?", bold(size * 0.65), color);
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Accent,
    Plain,
    Danger,
}

pub fn button(ui: &mut Ui, kind: Kind, text: &str) -> Response {
    let ink = if kind == Kind::Danger { SURFACE } else { TEXT };
    let b = egui::Button::new(RichText::new(text).font(bold(13.0)).color(ink)).min_size(vec2(0.0, 34.0));
    ui.add(match kind {
        Kind::Accent => b.fill(ACCENT),
        Kind::Danger => b.fill(theme::BAD),
        Kind::Plain => b,
    })
}

/// A symbol that can be pressed, without a box until the mouse is on it.
pub fn symbol_button(ui: &mut Ui, kind: Glyph, size: f32, name: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    if resp.hovered() || resp.has_focus() {
        ui.painter().rect_filled(rect, CornerRadius::same(theme::R_BUTTON), RAISED);
    }
    glyph(ui.painter(), kind, rect.center(), size * 0.42, DIM);
    resp
}

/// The name of a page in the side bar.
pub fn side_item(ui: &mut Ui, kind: Glyph, name: &str, open: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, open, name));
    let hot = ui.ctx().animate_bool_with_time(resp.id, resp.hovered() || resp.has_focus(), 0.08);
    let p = ui.painter();
    let shown = if open { 1.0 } else { hot * 0.5 };
    p.rect_filled(rect, CornerRadius::same(theme::R_ITEM), theme::tint(RAISED, shown));
    let ink = if open { TEXT } else { DIM };
    glyph(p, kind, rect.left_center() + vec2(21.0, 0.0), 14.0, if open { ACCENT } else { DIM });
    let font = if open { bold(14.0) } else { FontId::proportional(14.0) };
    p.text(rect.left_center() + vec2(42.0, 0.0), Align2::LEFT_CENTER, name, font, ink);
    resp
}

/// "Made by Akulav" and a red heart, as in all of Akulav's apps.
pub fn signature(ui: &mut Ui, size: f32) -> Response {
    let words = ui.painter().layout_no_wrap("Made by Akulav".into(), bold(size), TEXT);
    let (rect, resp) = ui.allocate_exact_size(words.size() + vec2(size * 1.5, 0.0), Sense::click());
    let heart = pos2(rect.left() + words.size().x + size * 0.85, rect.center().y);
    ui.painter().galley(rect.min, words, TEXT);
    glyph(ui.painter(), Glyph::Heart, heart, size * 0.72, HEART);
    resp
}

/// A small word with a tint behind it, for lists.
pub fn tag(ui: &mut Ui, text: &str, color: Color32) {
    let galley = ui.painter().layout_no_wrap(text.to_owned(), FontId::proportional(12.0), color);
    let (rect, _) = ui.allocate_exact_size(vec2(galley.size().x + 14.0, 20.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(theme::R_ROW), theme::tint(color, 0.13));
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, color);
}

/// A card with a title, an explanation, and something at its right edge, `room` wide.
pub fn setting(ui: &mut Ui, title: &str, detail: &str, room: f32, control: impl FnOnce(&mut Ui)) -> Rect {
    let r = Frame::new()
        .fill(SURFACE)
        .corner_radius(CornerRadius::same(theme::R_CARD))
        .inner_margin(Margin::symmetric(16, 12))
        .show(ui, |ui| {
            let width = ui.available_width();
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(width - room - 16.0);
                    ui.spacing_mut().item_spacing.y = 3.0;
                    heading(ui, title);
                    if !detail.is_empty() {
                        ui.label(RichText::new(detail).size(13.0).color(DIM));
                    }
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), control);
            });
        });
    r.response.rect
}

/// A card with a switch. All of it can be pressed. Returns true when it was flipped.
pub fn switch_card(ui: &mut Ui, title: &str, detail: &str, on: &mut bool) -> bool {
    let mut knob = Rect::NOTHING;
    let rect = setting(ui, title, detail, 44.0, |ui| {
        knob = ui.allocate_exact_size(vec2(44.0, 24.0), Sense::hover()).0;
    });
    let resp = ui.interact(rect, ui.scope_id().with(title), Sense::click());
    let clicked = resp.clicked();
    if clicked {
        *on = !*on;
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, true, *on, title));
    let hot = resp.hovered() || resp.has_focus();
    let p = ui.painter();
    if hot {
        // over the card, but it only gets a little lighter
        p.rect_filled(rect, CornerRadius::same(theme::R_CARD), theme::tint(TEXT, 0.035));
    }
    let way = ui.ctx().animate_bool_with_time(resp.id, *on, 0.1);
    p.rect_filled(knob, CornerRadius::same(12), RAISED);
    p.rect_filled(knob, CornerRadius::same(12), theme::tint(ACCENT, way));
    let x = egui::lerp((knob.left() + 12.0)..=(knob.right() - 12.0), way);
    p.circle_filled(pos2(x, knob.center().y), 8.0, if *on { TEXT } else { DIM });
    clicked
}

/// A line of a card: 26 px high.
fn line(ui: &mut Ui, add: impl FnOnce(&mut Ui)) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    add(&mut ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(layout)));
    resp
}

/// A name and what it is.
pub fn detail(ui: &mut Ui, name: &str, value: Option<&str>) {
    line(ui, |ui| {
        let left = ui.max_rect().left();
        ui.label(RichText::new(name).size(13.0).color(DIM));
        ui.add_space((left + 106.0 - ui.cursor().left()).max(0.0));
        let ink = if value.is_some() { TEXT } else { DIM };
        one_line(ui, RichText::new(value.unwrap_or("–")).size(13.0).color(ink));
    });
}

/// A yes/no/unknown signal, with what it means.
pub fn signal(ui: &mut Ui, name: &str, hint: &str, value: Option<bool>, yes: Color32) {
    let (words, ink) = match value {
        Some(true) => ("Yes", yes),
        Some(false) => ("No", theme::GOOD),
        None => ("Unknown", DIM),
    };
    line(ui, |ui| {
        ui.label(RichText::new(name).size(13.0));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(words).font(bold(13.0)).color(ink));
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                one_line(ui, small(hint, DIM));
            });
        });
    })
    .on_hover_text(hint);
}

/// A number with its name above and a remark behind it.
pub fn fact(ui: &mut Ui, name: &str, value: &str, more: &str) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.spacing_mut().interact_size.y = 20.0;
        ui.label(small(name, DIM));
        ui.horizontal(|ui| {
            ui.label(RichText::new(value).font(bold(15.0)));
            one_line(ui, small(more, DIM));
        });
    });
}

pub fn separator(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0, LINE);
}

/// Lays `add` out in a column at most `max_w` wide, centred in the space left, so pages don't stretch
/// across a maximized window.
pub fn centered(ui: &mut Ui, max_w: f32, add: impl FnOnce(&mut Ui)) {
    let side = ((ui.available_width() - max_w) / 2.0).max(8.0).round();
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(side);
        ui.vertical(|ui| {
            ui.set_width(ui.available_width() - side);
            ui.spacing_mut().item_spacing = vec2(10.0, 8.0);
            add(ui);
        });
    });
}
