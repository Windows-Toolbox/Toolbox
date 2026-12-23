//! The blocks that show rather than set (DESIGN.md 15.2): `tiles`, `screen`, and the pictures of a `choice` and of
//! a list's rows.

use egui::{Color32, RichText, Role, Sense, Stroke, StrokeKind, TextStyle, TextWrapMode, WidgetInfo, WidgetText};

use super::PageView;
use crate::page::{Area, ChoiceOption, Look, Picture, Screen, Tile};
use crate::proto::Command;
use crate::ui::{accent, caption, card_fill, chosen_fill, muted, notice_info_fill};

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
    let edge = ui.visuals().widgets.noninteractive.bg_stroke;
    let gap = ui.spacing().item_spacing.x;
    let fit = (((ui.available_width() + gap) / (TILE_WIDTH + gap)).floor() as usize).clamp(1, tiles.len());
    let rows = tiles.len().div_ceil(fit);
    let per_row = tiles.len().div_ceil(rows);
    for row in tiles.chunks(per_row) {
        ui.columns(per_row, |columns| {
            for (ui, tile) in columns.iter_mut().zip(row) {
                let frame = egui::Frame::new().fill(card_fill(ui)).stroke(edge).corner_radius(5.0).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(caption(ui, &tile.caption));
                    ui.add(egui::Label::new(RichText::new(&tile.value).heading().strong()).truncate());
                    let text = if tile.text.is_empty() { " " } else { &tile.text };
                    ui.add(egui::Label::new(RichText::new(text).small().color(muted(ui))).truncate());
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
    let shown = |a: &&Area| match a.look {
        Look::Plain | Look::Unknown => true,
        Look::Active | Look::Chosen => a.item.is_empty() || focus.as_ref() == Some(&a.item),
    };
    // What is written in the picture reaches the screen reader as one text.
    response.widget_info(|| WidgetInfo::labeled(Role::Image, ui.is_enabled(), &s.caption));
    let words: Vec<&str> = s.areas.iter().filter(shown).flat_map(|a| [a.label.as_str(), a.text.as_str()]).filter(|t| !t.is_empty()).collect();
    if !words.is_empty() {
        ui.ctx().accesskit_node_builder(response.id, |node| node.set_description(words.join(", ")));
    }
    let visuals = ui.visuals().clone();
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 5.0, visuals.extreme_bg_color);
    let taskbar = s.taskbar as f32 * sy;
    let small = TextStyle::Small.resolve(ui.style());

    for a in s.areas.iter().filter(|a| matches!(a.look, Look::Plain | Look::Unknown)) {
        let r = at(a.rect);
        painter.rect_filled(r, 0.0, notice_info_fill(ui));
        painter.rect_stroke(r, 0.0, Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color), StrokeKind::Inside);
        let label = painter.layout(a.label.clone(), small.clone(), muted(ui), (r.width() - 16.0).max(10.0));
        let y = (r.max.y - taskbar - 8.0 - label.size().y).max(r.min.y + 4.0);
        painter.galley(egui::pos2(r.min.x + 8.0, y), label, muted(ui));
    }
    if taskbar > 0.0 {
        let bar = egui::Rect::from_min_max(egui::pos2(rect.min.x, rect.max.y - taskbar.max(2.0)), rect.max);
        painter.rect_filled(bar, 0.0, visuals.widgets.inactive.weak_bg_fill);
    }
    for a in s.areas.iter().filter(shown).filter(|a| a.look == Look::Active) {
        active(ui, &painter, at(a.rect), a);
    }
    for a in s.areas.iter().filter(shown).filter(|a| a.look == Look::Chosen) {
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
    painter.rect_filled(r, 0.0, chosen_fill(ui));
    painter.rect_stroke(r, 0.0, Stroke::new(2.0, accent), StrokeKind::Inside);
    let wrap = (r.width() - 16.0).max(10.0);
    let label = painter.layout(a.label.clone(), TextStyle::Body.resolve(ui.style()), ui.visuals().strong_text_color(), wrap);
    let text = painter.layout(a.text.clone(), TextStyle::Small.resolve(ui.style()), muted(ui), wrap);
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
        let pad = 7.0;
        // One line each; what is wider than the page ends in "…".
        let most = (ui.available_width() - pad * 2.0).max(84.0);
        let line = |text: &str, style| WidgetText::from(text).into_galley(ui, Some(TextWrapMode::Truncate), most, style);
        let texts: Vec<_> = options.iter().map(|o| (line(&o.label, TextStyle::Body), line(&o.text, TextStyle::Small))).collect();
        let largest = |of: fn(egui::Vec2) -> f32| texts.iter().fold((0.0_f32, 0.0_f32), |(a, b), (name, text)| (a.max(of(name.size())), b.max(of(text.size()))));
        let (name_width, text_width) = largest(|s| s.x);
        let (name_height, text_height) = largest(|s| s.y);
        let inner = name_width.max(text_width).max(84.0);
        // The picture is as wide as the button; its height follows the frame's proportion.
        let pic = |p: &Picture| {
            let [w, h] = p.frame;
            if w > 0 && h > 0 { egui::vec2(inner, (inner * h as f32 / w as f32).clamp(10.0, 60.0)) } else { egui::vec2(inner, 20.0) }
        };
        let pic_h = options.iter().filter_map(|o| o.picture.as_ref().map(|p| pic(p).y)).fold(0.0_f32, f32::max);
        let size = egui::vec2(inner + pad * 2.0, pad + pic_h + 4.0 + name_height + text_height + pad);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
            for (o, (name, text)) in options.iter().zip(texts) {
                let chosen = &o.value == value;
                let (rect, r) = ui.allocate_exact_size(size, Sense::click());
                r.widget_info(|| WidgetInfo::selected(Role::RadioButton, ui.is_enabled(), chosen, &o.label));
                if !o.text.is_empty() {
                    ui.ctx().accesskit_node_builder(r.id, |node| node.set_description(o.text.as_str()));
                }
                let v = ui.visuals();
                let fill = if chosen {
                    chosen_fill(ui)
                } else if r.hovered() {
                    v.widgets.hovered.weak_bg_fill
                } else {
                    v.widgets.inactive.weak_bg_fill
                };
                ui.painter().rect_filled(rect, 5.0, fill);
                if chosen || r.hovered() {
                    ui.painter().rect_stroke(rect, 5.0, Stroke::new(1.0, accent(ui)), StrokeKind::Inside);
                }
                let mut y = rect.min.y + pad;
                if let Some(p) = &o.picture {
                    let s = pic(p);
                    picture(ui, egui::Rect::from_min_size(egui::pos2(rect.min.x + pad, y), s), p, if chosen { accent(ui) } else { muted(ui) });
                }
                y += pic_h + 4.0;
                let color = ui.visuals().text_color();
                ui.painter().galley(egui::pos2(rect.min.x + pad, y), name, color);
                y += name_height;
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

#[cfg(test)]
mod tests {
    use egui::Key;
    use egui::accesskit::Toggled;

    use super::*;
    use crate::page::{Block, Page};
    use crate::ui::widgets::testing::{Screen as Drawn, key};

    fn choice(value: &str) -> Page {
        let option = |v: &str, x| ChoiceOption {
            value: v.into(),
            label: v.into(),
            state: None,
            picture: Some(Picture { frame: [5120, 1440], rect: [x, 0, 2560, 1440] }),
            text: format!("2560×1440 at {x}"),
        };
        Page { blocks: vec![Block::Choice { label: "Zone".into(), key: "zone".into(), value: value.into(), options: vec![option("Left", 0), option("Right", 2560)] }], ..Page::default() }
    }

    /// Each picture says its name, what it is and whether it is the chosen one; Enter and Space choose it.
    #[test]
    fn a_picture_is_chosen_with_the_keyboard() {
        for press in [Key::Enter, Key::Space] {
            let (mut screen, mut view, mut page) = (Drawn::default(), PageView::default(), choice("Left"));
            let mut draw = |screen: &mut Drawn, page: &Page, events| {
                let mut out = vec![];
                screen.draw(events, |ui| out = view.show(ui, page));
                out
            };
            draw(&mut screen, &page, vec![]);
            let state = |screen: &Drawn| ["Left", "Right"].map(|n| (screen.named(n).role(), screen.named(n).toggled()));
            assert_eq!(state(&screen), [(Role::RadioButton, Some(Toggled::True)), (Role::RadioButton, Some(Toggled::False))]);
            assert_eq!(screen.named("Right").description(), Some("2560×1440 at 2560"));

            for _ in 0..2 {
                draw(&mut screen, &page, key(Key::Tab));
                draw(&mut screen, &page, vec![]);
            }
            assert_eq!(screen.focused_name(), "Right");
            assert_eq!(draw(&mut screen, &page, key(press)), [Command::Set { key: "zone".into(), value: "Right".into() }]);
            page = choice("Right");
            assert!(draw(&mut screen, &page, key(press)).is_empty(), "chosen already");
            assert_eq!(state(&screen).map(|s| s.1), [Some(Toggled::False), Some(Toggled::True)]);
        }
    }

    /// Text in the boxes and pictures is as big as text elsewhere, and none is dimmed.
    #[test]
    fn figures_use_the_sizes_of_the_theme() {
        let area = |look, label: &str| Area { rect: [0, 0, 2560, 1440], label: label.into(), text: "held".into(), look, item: String::new() };
        let mut page = choice("Left");
        page.blocks.extend([
            Block::Tiles { tiles: vec![Tile { caption: "Games".into(), value: "12".into(), text: "3 active".into(), hint: String::new() }] },
            Block::Screen(Screen { caption: "Screen".into(), size: [5120, 1440], taskbar: 60, areas: vec![area(Look::Plain, "Plain"), area(Look::Active, "Active"), area(Look::Chosen, "Chosen")], ..Screen::default() }),
        ]);
        let (mut screen, mut allowed) = (Drawn::default(), vec![]);
        screen.draw(vec![], |ui| {
            PageView::default().show(ui, &page);
            let v = ui.visuals();
            allowed = vec![muted(ui), accent(ui), v.text_color(), v.strong_text_color()];
        });
        for (text, color) in screen.texts() {
            assert!(allowed.contains(&color), "{text:?} in {color:?}");
        }
        let sizes: Vec<f32> = screen.shapes().iter().filter_map(|s| if let egui::Shape::Text(t) = s { t.galley.job.sections.first().map(|s| s.format.font_id.size) } else { None }).collect();
        assert!(sizes.len() > 10 && sizes.iter().all(|s| [11.0, 13.0, 17.0].contains(s)), "{sizes:?}");
        let picture = screen.node(Role::Image);
        assert_eq!((picture.label(), picture.description()), (Some("Screen"), Some("Plain, held, Active, held, Chosen, held")));
    }
}
