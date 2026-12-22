//! Kinds of text: a page's title, the small line that explains, the heading of a column.

use egui::{FontId, RichText};

use super::{accent, muted};

/// A page's title: big and blue.
pub fn heading(ui: &mut egui::Ui, text: impl Into<String>) -> egui::Response {
    let color = accent(ui);
    ui.label(RichText::new(text).heading().color(color))
}

/// A small grey line that explains what stands above or below it.
pub fn hint(ui: &mut egui::Ui, text: impl Into<String>) -> egui::Response {
    ui.label(RichText::new(text).small().weak())
}

/// A column heading over a list or table: small capitals, a little spaced, muted.
pub fn caption(ui: &egui::Ui, text: &str) -> RichText {
    RichText::new(text.to_uppercase()).size(11.0).extra_letter_spacing(0.6).color(muted(ui))
}

/// `caption` laid out for a painter (a list drawn by hand).
pub fn caption_galley(ui: &egui::Ui, text: &str) -> std::sync::Arc<egui::Galley> {
    let format = egui::TextFormat { font_id: FontId::proportional(11.0), color: muted(ui), extra_letter_spacing: 0.6, ..Default::default() };
    ui.painter().layout_job(egui::text::LayoutJob::single_section(text.to_uppercase(), format))
}
