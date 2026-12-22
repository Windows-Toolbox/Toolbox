//! The page renderer (DESIGN.md 4.4): draws a program's page and hands back what the user did as commands. The
//! larger blocks have a file of their own: `list`, and `figures` for what shows rather than sets.

use std::time::{Duration, Instant};

use egui::{Color32, RichText, TextStyle};

use super::{health_color, muted, section_folded, warn};
use crate::page::{Block, Page};
use crate::proto::{Command, Health};
use crate::t;

mod figures;
mod list;

/// What the renderer remembers between frames: the slider the user is holding (4.3, the slider rule).
#[derive(Default)]
pub struct PageView {
    held: Option<Held>,
    /// The text field the user is typing in: its key and what it holds now. The program hears of it when the
    /// field is left – until then pushed pages must not overwrite what is being typed.
    typing: Option<Typing>,
}

struct Typing {
    key: String,
    text: String,
    /// Set when the field was left and the text was sent.
    left: Option<Instant>,
}

struct Held {
    key: String,
    value: f64,
    /// Set when the mouse was released: the program's page may still show an older value for a moment.
    released: Option<Instant>,
}

impl PageView {
    /// Draws `page`; returns the commands the user's input caused (`set`, `action`) – the caller sends them to
    /// the program.
    pub fn show(&mut self, ui: &mut egui::Ui, page: &Page) -> Vec<Command> {
        let mut out = vec![];
        // A released slider waits for the program's page to show its value (or half a second) before pushed values
        // count again – otherwise the handle jumps back for one frame.
        if let Some(h) = &self.held {
            if let Some(t) = h.released {
                let echoed = find_slider(&page.blocks, &h.key).is_some_and(|v| (v - h.value).abs() < 1e-9);
                if echoed || t.elapsed() > Duration::from_millis(500) {
                    self.held = None;
                } else {
                    ui.ctx().request_repaint_after(Duration::from_millis(50));
                }
            }
        }
        self.blocks(ui, &page.blocks, &mut out);
        out
    }

    fn blocks(&mut self, ui: &mut egui::Ui, blocks: &[Block], out: &mut Vec<Command>) {
        for (i, b) in blocks.iter().enumerate() {
            self.block(ui, b, i, out);
        }
    }

    /// `i`: the block's place among its siblings – tells two sections with the same title apart.
    fn block(&mut self, ui: &mut egui::Ui, b: &Block, i: usize, out: &mut Vec<Command>) {
        match b {
            Block::Section { title, blocks, open, .. } => {
                section_folded(ui, title, (title, i), *open, |ui| self.blocks(ui, blocks, out));
            }
            Block::List(list) => self.list(ui, list, out),
            Block::Tiles { tiles } => figures::tiles(ui, tiles),
            Block::Screen(screen) => figures::screen(ui, screen, list::focus(ui.ctx(), &screen.list)),
            Block::Text { text } => {
                ui.label(RichText::new(text).color(muted(ui)));
            }
            Block::Status { text, state } => {
                ui.label(RichText::new(format!("● {text}")).color(health_color(ui, *state)));
            }
            Block::Switch { label, key, value } => {
                let mut v = *value;
                if ui.checkbox(&mut v, label).changed() {
                    out.push(Command::Set { key: key.clone(), value: v.into() });
                }
            }
            Block::Slider { label, key, value, min, max, step, unit } => {
                let held = self.held.as_ref().filter(|h| &h.key == key).map(|h| h.value);
                let mut v = held.unwrap_or(*value);
                // In a narrow column (the view Detail of a list) the label goes above the slider – side by side
                // they would make the page wider than the window.
                let beside = fits_beside(ui, label, ui.spacing().slider_width + 80.0);
                if !beside {
                    ui.label(label);
                }
                ui.horizontal(|ui| {
                    if beside {
                        ui.label(label);
                    }
                    let suffix = if unit.is_empty() { String::new() } else { format!(" {unit}") };
                    let r = ui.add(egui::Slider::new(&mut v, *min..=*max).step_by(*step).suffix(suffix));
                    if r.changed() {
                        out.push(Command::Set { key: key.clone(), value: v.into() });
                    }
                    if r.dragged() || r.changed() {
                        self.held = Some(Held { key: key.clone(), value: v, released: None });
                    }
                    if !r.dragged() {
                        if let Some(h) = self.held.as_mut().filter(|h| &h.key == key && h.released.is_none()) {
                            h.released = Some(Instant::now());
                        }
                    }
                });
            }
            Block::Choice { label, key, value, options } if options.iter().any(|o| o.picture.is_some()) => {
                self.picture_choice(ui, label, key, value, options, out);
            }
            Block::Choice { label, key, value, options } => {
                ui.horizontal_wrapped(|ui| {
                    if !label.is_empty() {
                        ui.label(label);
                    }
                    for o in options {
                        let r = ui.selectable_label(&o.value == value, &o.label);
                        // A marked option (15.2): a thin frame in its colour.
                        if let Some(state @ (Health::Warn | Health::Bad)) = o.state {
                            let radius = ui.visuals().widgets.inactive.corner_radius;
                            ui.painter().rect_stroke(r.rect, radius, egui::Stroke::new(1.0, health_color(ui, state)), egui::StrokeKind::Inside);
                        }
                        if r.clicked() && &o.value != value {
                            out.push(Command::Set { key: key.clone(), value: o.value.clone() });
                        }
                    }
                });
            }
            Block::Entry { label, key, value, secret } => {
                let beside = fits_beside(ui, label, 280.0);
                if !beside {
                    ui.label(label);
                }
                ui.horizontal(|ui| {
                    if beside {
                        ui.label(label);
                    }
                    let width = 280.0_f32.min(ui.available_width());
                    self.line(ui, key, value, |t| egui::TextEdit::singleline(t).password(*secret).desired_width(width), out);
                });
            }
            Block::Buttons { buttons } => {
                ui.horizontal_wrapped(|ui| {
                    for btn in buttons {
                        if ui.button(&btn.label).clicked() {
                            out.push(Command::Action { name: btn.action.clone(), confirmed: false });
                        }
                    }
                });
            }
            Block::Unknown => {
                ui.label(RichText::new(format!("⚠ {}", t!("kit.page.newer_toolbox"))).color(warn(ui)));
            }
        }
    }
}

impl PageView {
    /// A text field for the setting `key` (now `value`), drawn as `look` says (its text is replaced). The program
    /// hears of it when the field is left – a click elsewhere, Tab, Enter –, once, and only if the text changed.
    fn line(&mut self, ui: &mut egui::Ui, key: &str, value: &str, look: impl for<'t> FnOnce(&'t mut String) -> egui::TextEdit<'t>, out: &mut Vec<Command>) -> egui::Response {
        // Handed over a moment ago: until the program's page shows it (or half a second), the typed text stays –
        // otherwise the old value would flash up.
        if self.typing.as_ref().is_some_and(|t| t.key == key && t.left.is_some_and(|at| t.text == value || at.elapsed() > Duration::from_millis(500))) {
            self.typing = None;
        }
        let mut text = self.typing.as_ref().filter(|t| t.key == key).map(|t| t.text.clone()).unwrap_or_else(|| value.to_string());
        let r = ui.add(look(&mut text));
        if r.has_focus() || r.changed() {
            self.typing = Some(Typing { key: key.to_string(), text: text.clone(), left: None });
        }
        if r.lost_focus() {
            if text != value {
                out.push(Command::Set { key: key.to_string(), value: text.clone().into() });
                self.typing = Some(Typing { key: key.to_string(), text, left: Some(Instant::now()) });
                ui.ctx().request_repaint_after(Duration::from_millis(550));
            } else {
                self.typing = None;
            }
        }
        r
    }
}

/// Does `label` fit on one line with a control `control` wide next to it?
fn fits_beside(ui: &egui::Ui, label: &str, control: f32) -> bool {
    let font = TextStyle::Body.resolve(ui.style());
    let text = ui.painter().layout_no_wrap(label.to_string(), font, Color32::WHITE).size().x;
    text + ui.spacing().item_spacing.x + control <= ui.available_width()
}

fn find_slider(blocks: &[Block], key: &str) -> Option<f64> {
    blocks.iter().find_map(|b| match b {
        Block::Slider { key: k, value, .. } if k == key => Some(*value),
        Block::Section { blocks, .. } => find_slider(blocks, key),
        Block::List(list) => list.items.iter().find_map(|i| find_slider(&i.blocks, key)),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    /// DESIGN.md 7, 13: the symbols our pages use must be there – in egui's fonts or, through eframe's
    /// `system_fonts`, in the Windows fonts.
    #[test]
    fn symbols_in_font() {
        let ctx = egui::Context::default();
        ctx.add_font_provider(std::sync::Arc::new(egui_system_font_provider::SystemFontProvider::new()));
        ctx.run_ui(Default::default(), |_| {}).textures_delta.clear();
        let font = egui::FontId::proportional(15.0);
        let missing: String = ctx.fonts_mut(|f| "●○⚠⚒⚙✓▸°·…".chars().filter(|&c| !f.has_glyph(&font, c)).collect());
        assert!(missing.is_empty(), "missing in egui's fonts: {missing}");
    }

    /// The renderer needs no window: a page is drawn into an egui context, and what the user did comes back as
    /// commands.
    #[test]
    fn a_page_is_drawn_without_a_window() {
        use crate::page::{Area, Block, ChoiceOption, Look, Page, Picture, Screen, Tile};
        let page = Page {
            blocks: vec![Block::Section {
                open: true,
                tab: String::new(),
                title: "S".into(),
                blocks: vec![
                    Block::Switch { label: "On".into(), key: "on".into(), value: false },
                    Block::Entry { label: "Name".into(), key: "name".into(), value: "x".into(), secret: true },
                    Block::Unknown,
                    Block::Text { text: "t".into() },
                ],
            }],
        };
        let mut page = page;
        let half = Picture { frame: [5120, 1440], rect: [0, 0, 2560, 1440] };
        let option = |v: &str| ChoiceOption { value: v.into(), label: v.into(), state: None, picture: Some(half), text: "2560×1440".into() };
        let area = |look| Area { rect: [0, 0, 2560, 1440], label: "Left".into(), text: "held".into(), look, item: String::new() };
        page.blocks.extend([
            Block::Tiles { tiles: vec![Tile { caption: "A".into(), value: "1".into(), ..Tile::default() }; 5] },
            Block::Screen(Screen { size: [5120, 1440], taskbar: 60, areas: vec![area(Look::Plain), area(Look::Active), area(Look::Chosen)], ..Screen::default() }),
            Block::Choice { label: "Zone".into(), key: "zone".into(), value: "a".into(), options: vec![option("a"), option("b")] },
        ]);
        let ctx = egui::Context::default();
        crate::ui::theme(&ctx, "light", 1.25);
        let mut view = super::PageView::default();
        let mut commands = vec![];
        ctx.run_ui(Default::default(), |ui| commands = view.show(ui, &page)).textures_delta.clear();
        assert!(commands.is_empty(), "nothing was clicked");
    }
}
