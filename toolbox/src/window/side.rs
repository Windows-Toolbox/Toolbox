//! The bar at the left: the Overview, the programs in their groups, "Get programs" and the settings.

use egui::{Align, Color32, Layout, Pos2, Rect, Role, Sense, TextStyle, UiBuilder, WidgetInfo, pos2, vec2};
use kit::ui::frame::{Host, Status, describe};

use super::*;

/// How wide the bar is (points).
const WIDTH: f32 = 228.0;
/// In a window narrower than this – with the text enlarged – the bar gets narrower too, down to `NARROW`: the page needs
/// the room more.
const FULL: f32 = 640.0;
const NARROW: f32 = 96.0;

const ICON: f32 = 22.0;
/// Around the content of a row, and between the icon and the words.
const PAD: egui::Vec2 = vec2(6.0, 4.0);
const GAP: f32 = 8.0;
/// What `ui::status_line` puts before small words: the shape and the space after it.
const MARK: f32 = 13.0;

fn width(window: f32) -> f32 {
    (window * WIDTH / FULL).clamp(NARROW, WIDTH).round()
}

/// What a row stands for, and what a click on it opens.
struct Row<'a> {
    name: &'a str,
    /// Under the name.
    status: Option<Status>,
    chosen: bool,
    /// Something new waits there: a dot at the right, and what it means.
    news: Option<String>,
}

/// The dot of `Row::news`, 8 points wide, and the room before it.
const DOT: f32 = 4.0;

impl Row<'_> {
    /// How high a row is.
    fn height(ui: &egui::Ui, status: bool) -> f32 {
        let words = ui.text_style_height(&TextStyle::Body) + if status { ui.text_style_height(&TextStyle::Small) } else { 0.0 };
        words.max(ICON).ceil() + 2.0 * PAD.y
    }

    /// Draws it, `picture` in the square at the left; `true`: it was clicked. What does not fit is cut with … and shown in
    /// full while the mouse is over the row.
    fn show(self, ui: &mut egui::Ui, picture: impl FnOnce(&mut egui::Ui, Rect)) -> bool {
        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), Self::height(ui, self.status.is_some())), Sense::click());
        let line = self.status.as_ref().map(Status::line).unwrap_or_default();
        response.widget_info(|| WidgetInfo::selected(Role::Tab, ui.is_enabled(), self.chosen, self.name));
        ui.ctx().accesskit_node_builder(response.id, |node| {
            // One of several: Windows asks for "selected", not for "on".
            node.set_selected(self.chosen);
            let said: Vec<&str> = [line.as_str()].into_iter().chain(self.news.as_deref()).filter(|s| !s.is_empty()).collect();
            if !said.is_empty() {
                node.set_description(said.join(" · "));
            }
        });
        if !ui.is_rect_visible(rect) {
            return response.clicked();
        }
        let ground = if self.chosen {
            ui::chosen_fill(ui)
        } else if response.hovered() {
            ui.visuals().widgets.hovered.weak_bg_fill
        } else {
            Color32::TRANSPARENT
        };
        ui.painter().rect_filled(rect, 5.0, ground);

        let mut inside = rect.shrink2(PAD);
        if self.news.is_some() {
            ui.painter().circle_filled(pos2(inside.max.x - DOT, inside.center().y), DOT, ui::accent(ui));
            inside.max.x -= 2.0 * DOT + GAP;
        }
        picture(ui, Rect::from_min_size(pos2(inside.min.x, inside.center().y - ICON / 2.0), vec2(ICON, ICON)));

        let words = Rect::from_min_max(pos2((inside.min.x + ICON + GAP).min(inside.max.x), inside.min.y), inside.max);
        let font = TextStyle::Body.resolve(ui.style());
        let color = ui.visuals().text_color();
        let mut job = egui::text::LayoutJob::simple_singleline(self.name.to_string(), font, color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(words.width());
        let name = ui.painter().layout_job(job);
        let mut cut = name.elided;
        let y = if self.status.is_some() { words.min.y } else { words.center().y - name.size().y / 2.0 };
        let below = y + name.size().y;
        ui.painter().galley(pos2(words.min.x, y), name, color);

        if let Some(status) = &self.status {
            let small = TextStyle::Small.resolve(ui.style());
            let place = Rect::from_min_max(pos2(words.min.x, below), words.max);
            let mut ui = ui.new_child(UiBuilder::new().max_rect(place).layout(Layout::top_down(Align::Min)));
            let style = ui.style_mut();
            style.override_text_style = Some(TextStyle::Small);
            style.wrap_mode = Some(egui::TextWrapMode::Truncate);
            style.interaction.selectable_labels = false;
            let shown = ui::status_line(&mut ui, status.shape, status.tone, &line);
            cut |= ui.painter().layout_no_wrap(line.clone(), small, color).size().x + 1.0 > place.max.x - shown.rect.min.x - MARK;
        }
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let clicked = response.clicked();
        let full = if line.is_empty() { self.name.to_string() } else { format!("{}\n{line}", self.name) };
        let hint: Vec<String> = cut.then_some(full).into_iter().chain(self.news).collect();
        if !hint.is_empty() {
            response.on_hover_text(hint.join("\n"));
        }
        clicked
    }
}

/// What the dot says where a newer version of `id` is known.
pub(super) fn badge(library: &Library, id: &str) -> Option<String> {
    library.newer.get(id).map(|v| t!("updates.badge", version = v.version))
}

/// A symbol as a row's picture. Painted: the row's name says it already.
fn symbol(text: &'static str) -> impl FnOnce(&mut egui::Ui, Rect) {
    move |ui, square| {
        let color = ui::muted(ui);
        let galley = ui.painter().layout_no_wrap(text.to_string(), egui::FontId::proportional(16.0), color);
        let at: Pos2 = square.center() - galley.mesh_bounds.center().to_vec2();
        ui.painter().galley(at, galley, color);
    }
}

/// What the bar was last drawn for: the chosen program and how high the room of the programs was.
#[derive(Default)]
pub(super) struct State {
    shown: Option<(String, f32)>,
}

impl App {
    pub(super) fn side_bar(&mut self, ui: &mut egui::Ui, library: &Library) {
        let ground = egui::Frame::new().fill(ui::side_fill(ui)).inner_margin(egui::Margin::symmetric(6, 6));
        egui::Panel::left("side").resizable(false).exact_size(width(ui.available_width())).frame(ground).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            let overview = t!("place.overview");
            if (Row { name: &overview, status: None, chosen: self.place == Place::Overview, news: None }).show(ui, symbol("⌂")) {
                self.place = Place::Overview;
            }

            // The programs get what the two rows at the bottom and the line above them leave.
            const LINE: f32 = 7.0;
            let bottom = 2.0 * Row::height(ui, false) + LINE + 3.0 * ui.spacing().item_spacing.y;
            let room = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), (ui.available_height() - bottom).max(0.0)));
            // Exactly this much, whatever is in it.
            let mut list = ui.new_child(UiBuilder::new().id_salt("programs").max_rect(room));
            ui::page_scroll(&mut list, |ui| self.side_programs(ui, library, room.height()));
            ui.advance_cursor_after_rect(room);

            let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), LINE), Sense::hover());
            ui.painter().hline(line.x_range(), line.center().y, ui.visuals().widgets.noninteractive.bg_stroke);
            let get = t!("place.get");
            if (Row { name: &get, status: None, chosen: self.place == Place::Get, news: None }).show(ui, symbol("+")) {
                self.open_catalog();
            }
            let settings = t!("place.settings");
            if (Row { name: &settings, status: None, chosen: self.place == Place::Settings, news: badge(library, library::OWN_ID) }).show(ui, symbol("⚙")) {
                self.place = Place::Settings;
            }
        });
    }

    /// `room`: how much of them is in sight. The chosen one is brought there when it was chosen – maybe not in the bar, but
    /// in the tray menu or on a card – and when the room changes, as it does with the size of the text.
    fn side_programs(&mut self, ui: &mut egui::Ui, library: &Library, room: f32) {
        let now = if let Place::Program(id) = &self.place { Some((id.clone(), room)) } else { None };
        let bring = self.side.shown != now;
        self.side.shown = now;
        let language = i18n::language();
        let bar = ui.scope_id();
        for group in groups::programs(&library.programs) {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.add_space(PAD.x);
                let heading = ui::caption(ui, &group.heading(&language));
                ui.add(egui::Label::new(heading).truncate());
            });
            ui.add_space(2.0);
            for entry in group.items {
                let known = self.known(entry, library);
                let facts = known.facts();
                let mut status = describe(&facts, Host::Toolbox).status;
                if let Some(step) = facts.step {
                    (status.word, status.text) = (step.to_string(), String::new());
                }
                let chosen = matches!(&self.place, Place::Program(id) if id == entry.id());
                let picture = |ui: &mut egui::Ui, square: Rect| {
                    let mut ui = ui.new_child(UiBuilder::new().max_rect(square));
                    ui::program_icon_tile(&mut ui, facts.id, facts.name, facts.exe, facts.stamp, ICON);
                };
                // An id of its own, whatever stands above it: the focus stays on the program when another one comes or goes
                // there. (`push_id` would count the ones before.)
                let own = UiBuilder::new().scope_id(bar.with(("program", entry.id())));
                let row = ui.scope_builder(own, |ui| Row { name: facts.name, status: Some(status), chosen, news: badge(library, entry.id()) }.show(ui, picture));
                if chosen && bring {
                    ui.scroll_to_rect_animation(row.response.rect, None, egui::style::ScrollAnimation::none());
                    ui.ctx().request_repaint();
                }
                if row.inner {
                    self.place = Place::Program(entry.id().to_string());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_gives_way_in_a_narrow_window() {
        assert_eq!([1600.0, 1000.0, 640.0].map(width), [228.0; 3]);
        assert_eq!([320.0, 100.0].map(width), [114.0, 96.0]);
    }
}
