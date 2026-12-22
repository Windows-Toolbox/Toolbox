//! The blocks that show rather than set (DESIGN.md 15.2): `tiles`, `screen`, and the pictures of a `choice` and of
//! a list's rows.

use egui::{Color32, FontId, RichText, Sense, Stroke, StrokeKind, TextStyle};

use super::PageView;
use crate::page::{Area, ChoiceOption, Look, Picture, Screen, Tile};
use crate::proto::Command;
use crate::ui::{accent, caption, muted};

/// Below this a tile goes to the next row.
const TILE_WIDTH: f32 = 190.0;
/// The screen picture is never taller than this – a very narrow screen would fill the page.
const SCREEN_HEIGHT: f32 = 340.0;

/// The tiles: as many in a row as fit, the rows as even as possible (four tiles where three fit: two and two, not
/// three and one), all rows with the same widths.
pub(super) fn tiles(ui: &mut egui::Ui, tiles: &[Tile]) {
    if tiles.is_empty() {
        return;
    }
    let gap = ui.spacing().item_spacing.x;
    let fit = (((ui.available_width() + gap) / (TILE_WIDTH + gap)).floor() as usize).clamp(1, tiles.len());
    let rows = tiles.len().div_ceil(fit);
    let per_row = tiles.len().div_ceil(rows);
    for row in tiles.chunks(per_row) {
        ui.columns(per_row, |columns| {
            for (ui, tile) in columns.iter_mut().zip(row) {
                let frame = egui::Frame::new().fill(ui.visuals().faint_bg_color).corner_radius(6.0).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(caption(ui, &tile.caption));
                    ui.add(egui::Label::new(RichText::new(&tile.value).size(18.0).strong()).truncate());
                    let text = if tile.text.is_empty() { " " } else { &tile.text };
                    ui.add(egui::Label::new(RichText::new(text).size(12.0).color(muted(ui))).truncate());
                });
                if !tile.hint.is_empty() {
                    frame.response.on_hover_text(&tile.hint);
                }
            }
        });
    }
}

/// A small frame with the picture's part filled in `fill`.
pub(super) fn picture(ui: &egui::Ui, rect: egui::Rect, p: &Picture, fill: Color32) {
    let painter = ui.painter();
    painter.rect_stroke(rect, 2.0, Stroke::new(1.0, muted(ui)), StrokeKind::Inside);
    let [w, h] = p.frame;
    if w <= 0 || h <= 0 {
        return;
    }
    let inner = rect.shrink(1.0);
    let (sx, sy) = (inner.width() / w as f32, inner.height() / h as f32);
    let [x, y, pw, ph] = p.rect.map(|v| v as f32);
    let part = egui::Rect::from_min_size(inner.min + egui::vec2(x * sx, y * sy), egui::vec2(pw * sx, ph * sy)).intersect(inner);
    if part.is_positive() {
        painter.rect_filled(part, 1.0, fill);
    }
}

/// The size of a picture `height` high: as wide as its frame's proportion, within `min`..`max`.
pub(super) fn picture_size(p: &Picture, height: f32, min: f32, max: f32) -> egui::Vec2 {
    let [w, h] = p.frame;
    let width = if w > 0 && h > 0 { height * w as f32 / h as f32 } else { height };
    egui::vec2(width.clamp(min, max), height)
}

/// What a dashed `look: chosen` area belongs to: the entry chosen, open or under the mouse in the list `key`.
pub(super) type Focus = Option<String>;

/// The block `screen`: the screen to scale – the quiet areas, the taskbar, the active ones over them, then the
/// chosen entry's (`focus`) dashed.
pub(super) fn screen(ui: &mut egui::Ui, s: &Screen, focus: Focus) {
    let [w, h] = s.size;
    if w <= 0 || h <= 0 {
        return;
    }
    if !s.caption.is_empty() {
        ui.label(caption(ui, &s.caption));
    }
    let width = ui.available_width();
    let height = (width * h as f32 / w as f32).min(SCREEN_HEIGHT);
    let width = height * w as f32 / h as f32;
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), Sense::hover());
    let (sx, sy) = (width / w as f32, height / h as f32);
    let at = |r: [i32; 4]| egui::Rect::from_min_size(rect.min + egui::vec2(r[0] as f32 * sx, r[1] as f32 * sy), egui::vec2(r[2] as f32 * sx, r[3] as f32 * sy)).intersect(rect);
    let visuals = ui.visuals().clone();
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 6.0, visuals.extreme_bg_color);
    let taskbar = s.taskbar as f32 * sy;
    let small = FontId::proportional(12.0);

    for a in s.areas.iter().filter(|a| matches!(a.look, Look::Plain | Look::Unknown)) {
        let r = at(a.rect);
        painter.rect_filled(r, 0.0, accent(ui).gamma_multiply(0.10));
        painter.rect_stroke(r, 0.0, Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color), StrokeKind::Inside);
        let label = painter.layout(a.label.clone(), small.clone(), muted(ui), (r.width() - 16.0).max(10.0));
        let y = (r.max.y - taskbar - 8.0 - label.size().y).max(r.min.y + 4.0);
        painter.galley(egui::pos2(r.min.x + 8.0, y), label, muted(ui));
    }
    if taskbar > 0.0 {
        let bar = egui::Rect::from_min_max(egui::pos2(rect.min.x, rect.max.y - taskbar.max(2.0)), rect.max);
        painter.rect_filled(bar, 0.0, visuals.widgets.inactive.bg_fill);
    }
    for a in s.areas.iter().filter(|a| a.look == Look::Active && (a.item.is_empty() || focus.as_ref() == Some(&a.item))) {
        active(ui, &painter, at(a.rect), a);
    }
    for a in s.areas.iter().filter(|a| a.look == Look::Chosen && (a.item.is_empty() || focus.as_ref() == Some(&a.item))) {
        let r = at(a.rect).shrink(1.0);
        let stroke = Stroke::new(1.5, visuals.strong_text_color());
        let c = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
        for side in c.windows(2) {
            painter.extend(egui::Shape::dashed_line(side, stroke, 6.0, 4.0));
        }
        if !a.label.is_empty() {
            let label = painter.layout_no_wrap(a.label.clone(), small.clone(), visuals.text_color());
            let box_ = egui::Rect::from_min_size(r.min + egui::vec2(7.0, 7.0), label.size() + egui::vec2(12.0, 4.0));
            painter.rect_filled(box_, 3.0, visuals.window_fill);
            painter.galley(box_.min + egui::vec2(6.0, 2.0), label, visuals.text_color());
        }
    }
    if !s.hint.is_empty() {
        response.on_hover_text(&s.hint);
    }
}

/// An area held right now: framed in the accent colour, its label and text in the middle.
fn active(ui: &egui::Ui, painter: &egui::Painter, r: egui::Rect, a: &Area) {
    let accent = accent(ui);
    painter.rect_filled(r, 0.0, ui.visuals().extreme_bg_color);
    painter.rect_filled(r, 0.0, accent.gamma_multiply(0.18));
    painter.rect_stroke(r, 0.0, Stroke::new(2.0, accent), StrokeKind::Inside);
    let wrap = (r.width() - 16.0).max(10.0);
    let label = painter.layout(a.label.clone(), FontId::proportional(15.0), ui.visuals().strong_text_color(), wrap);
    let text = painter.layout(a.text.clone(), FontId::proportional(12.0), muted(ui), wrap);
    let total = label.size().y + 2.0 + text.size().y;
    let top = r.center().y - total / 2.0;
    let text_top = top + label.size().y + 2.0;
    painter.galley(egui::pos2(r.center().x - label.size().x / 2.0, top), label, ui.visuals().strong_text_color());
    painter.galley(egui::pos2(r.center().x - text.size().x / 2.0, text_top), text, muted(ui));
}

impl PageView {
    /// A choice whose options have pictures: one button per option – the picture, its label, its text in grey –
    /// all of the same width, wrapping into more rows.
    pub(super) fn picture_choice(&mut self, ui: &mut egui::Ui, label: &str, key: &str, value: &serde_json::Value, options: &[ChoiceOption], out: &mut Vec<Command>) {
        if !label.is_empty() {
            ui.label(caption(ui, label));
        }
        let body = TextStyle::Body.resolve(ui.style());
        let font = FontId::proportional((body.size - 2.0).max(10.0));
        let small = FontId::proportional((body.size - 4.0).max(9.0));
        let widest = options.iter().map(|o| ui.painter().layout_no_wrap(o.label.clone(), font.clone(), Color32::WHITE).size().x).fold(0.0_f32, f32::max);
        let inner = widest.max(84.0);
        let pad = 7.0;
        // The picture is as wide as the button; its height follows the frame's proportion.
        let pic = |p: &Picture| {
            let [w, h] = p.frame;
            if w > 0 && h > 0 { egui::vec2(inner, (inner * h as f32 / w as f32).clamp(10.0, 60.0)) } else { egui::vec2(inner, 20.0) }
        };
        let pic_h = options.iter().filter_map(|o| o.picture.as_ref().map(|p| pic(p).y)).fold(0.0_f32, f32::max);
        let size = egui::vec2(inner + pad * 2.0, pad + pic_h + 4.0 + font.size + 3.0 + small.size + pad + 2.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
            for o in options {
                let chosen = &o.value == value;
                let (rect, r) = ui.allocate_exact_size(size, Sense::click());
                let v = ui.visuals();
                let fill = if chosen {
                    v.selection.bg_fill.gamma_multiply(0.35)
                } else if r.hovered() {
                    v.widgets.hovered.weak_bg_fill
                } else {
                    v.faint_bg_color
                };
                ui.painter().rect_filled(rect, 6.0, fill);
                if chosen || r.hovered() {
                    ui.painter().rect_stroke(rect, 6.0, Stroke::new(1.0, accent(ui)), StrokeKind::Inside);
                }
                let mut y = rect.min.y + pad;
                if let Some(p) = &o.picture {
                    let s = pic(p);
                    picture(ui, egui::Rect::from_min_size(egui::pos2(rect.min.x + pad, y), s), p, if chosen { accent(ui) } else { muted(ui) });
                }
                y += pic_h + 4.0;
                let color = ui.visuals().text_color();
                let name = ui.painter().layout_no_wrap(o.label.clone(), font.clone(), color);
                ui.painter().galley(egui::pos2(rect.min.x + pad, y), name, color);
                y += font.size + 3.0;
                let text = ui.painter().layout_no_wrap(o.text.clone(), small.clone(), muted(ui));
                ui.painter().galley(egui::pos2(rect.min.x + pad, y), text, muted(ui));
                if r.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if r.clicked() && !chosen {
                    out.push(Command::Set { key: key.to_string(), value: o.value.clone() });
                }
            }
        });
    }
}
