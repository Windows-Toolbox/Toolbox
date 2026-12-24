//! What a window of ours is built from besides egui's own widgets: switches, buttons by rank, status lines, notices,
//! the ⋯ menu, folding sections, tabs, switches with several positions. Each tells a screen reader its name, what
//! it is and whether it is on.

use egui::accesskit::Action;
use egui::text_selection::LabelSelectionState;
use egui::{Color32, FontId, Key, Popup, Pos2, Rect, RichText, Role, Sense, Stroke, TextStyle, WidgetInfo, WidgetText, pos2, vec2};

use super::{
    accent, bad, danger_border, danger_fill, danger_hover_fill, field_edge, good, muted, notice_bad_fill, notice_info_fill, notice_warn_fill, primary_fill, primary_hover_fill, switch_off_fill, switch_on_fill, warn,
};
use crate::t;

/// A switch with its label: on or off, at once. The label belongs to it, a click there counts too.
pub fn toggle(ui: &mut egui::Ui, on: &mut bool, label: &str) -> egui::Response {
    const TRACK: egui::Vec2 = vec2(30.0, 16.0);
    const GAP: f32 = 8.0;
    let galley = WidgetText::from(label).into_galley(ui, None, ui.available_width() - TRACK.x - GAP, TextStyle::Button);
    let width = TRACK.x + if label.is_empty() { 0.0 } else { GAP + galley.size().x };
    let height = galley.size().y.max(TRACK.y).max(ui.spacing().interact_size.y);
    let (rect, mut response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response.widget_info(|| WidgetInfo::selected(Role::Switch, ui.is_enabled(), *on, label));

    if ui.is_rect_visible(rect) {
        let at = ui.ctx().animate_bool_responsive(response.id, *on);
        let track = Rect::from_min_size(pos2(rect.min.x, rect.center().y - TRACK.y / 2.0), TRACK);
        let ground = if *on { switch_on_fill(ui) } else { switch_off_fill(ui) };
        ui.painter().rect_filled(track, TRACK.y / 2.0, ground);
        let r = TRACK.y / 2.0;
        let knob = pos2(egui::lerp(track.min.x + r..=track.max.x - r, at), track.center().y);
        ui.painter().circle_filled(knob, r - 2.0, Color32::WHITE);
        let text = pos2(track.max.x + GAP, rect.center().y - galley.size().y / 2.0);
        ui.painter().galley(text, galley, ui.style().interact(&response).text_color());
    }
    response
}

/// What a button is for. At most one `Primary` per page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rank {
    Plain,
    /// The main thing to do here: blue.
    Primary,
    /// Takes something away: red.
    Danger,
    /// Leads somewhere: text only.
    Link,
}

pub fn button(ui: &mut egui::Ui, label: &str, rank: Rank) -> egui::Response {
    let (ground, hover, border) = match rank {
        Rank::Plain => return ui.button(label),
        Rank::Link => return ui.link(label),
        Rank::Primary => (primary_fill(ui), primary_hover_fill(ui), Stroke::NONE),
        Rank::Danger => (danger_fill(ui), danger_hover_fill(ui), Stroke::new(1.0, danger_border(ui))),
    };
    // `Button::fill` would be the same colour under the mouse too.
    let before = ui.style().clone();
    let visuals = ui.visuals_mut();
    visuals.override_text_color = None;
    let states = &mut visuals.widgets;
    for (state, ground) in [(&mut states.inactive, ground), (&mut states.hovered, hover), (&mut states.active, hover), (&mut states.open, hover)] {
        state.weak_bg_fill = ground;
        state.bg_stroke = border;
        state.fg_stroke.color = Color32::WHITE;
    }
    let response = ui.button(label);
    ui.set_style(before);
    response
}

/// A field to type in. On a light page it has a thin edge: its ground is hardly another white than the page's, and an
/// empty field could not be seen.
pub(super) fn text_field(ui: &mut egui::Ui, edit: egui::TextEdit) -> egui::Response {
    // Only here: egui draws every button with the same stroke.
    let before = ui.style().clone();
    ui.visuals_mut().widgets.inactive.bg_stroke = field_edge(ui);
    let response = ui.add(edit);
    ui.set_style(before);
    response
}

/// What a status is told by besides its colour. Painted, not letters: every font has them, and a screen reader does
/// not read "black circle".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// Running.
    Dot,
    /// Stopped, or not looked at yet.
    Ring,
    /// Bad: crashed, gave up, the start file is missing.
    Triangle,
    /// An update.
    Square,
    /// Running, but something needs a look.
    Diamond,
}

/// What a colour says; `good`, `warn` … give the colour itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Muted,
    Accent,
    Good,
    Warn,
    Bad,
}

impl Tone {
    fn color(self, ui: &egui::Ui) -> Color32 {
        match self {
            Tone::Muted => muted(ui),
            Tone::Accent => accent(ui),
            Tone::Good => good(ui),
            Tone::Warn => warn(ui),
            Tone::Bad => bad(ui),
        }
    }
}

/// A status: a shape and the words for it, both in `tone`. As small as the text style that is set (`override_text_style`).
/// The words can be marked with the mouse and copied, like egui's labels – and like them not where
/// `interaction.selectable_labels` is off, for a row that answers a click itself.
pub fn status_line(ui: &mut egui::Ui, shape: Shape, tone: Tone, text: &str) -> egui::Response {
    const GAP: f32 = 5.0;
    let color = tone.color(ui);
    let style = ui.style().override_text_style.clone().unwrap_or(TextStyle::Body);
    let side = (style.resolve(ui.style()).size * 0.7).round();
    let galley = WidgetText::from(RichText::new(text).color(color)).into_galley(ui, None, ui.available_width() - side - GAP, style);
    let select = !text.is_empty() && ui.style().interaction.selectable_labels;
    // Tab passes it by, as it does egui's labels.
    let sense = if select { Sense::click_and_drag() - Sense::FOCUSABLE } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(vec2(side + GAP + galley.size().x, galley.size().y), sense);
    response.widget_info(|| WidgetInfo::labeled(Role::Label, ui.is_enabled(), text));
    if ui.is_rect_visible(rect) {
        // Beside the first line, also when the text has several.
        let line = galley.rows.first().map_or(rect.height(), |row| row.rect().height());
        paint_shape(ui.painter(), Rect::from_center_size(rect.min + vec2(side, line) / 2.0, vec2(side, side)), shape, color);
        let at = rect.min + vec2(side + GAP, 0.0);
        if select {
            LabelSelectionState::label_text_selection(ui, &response, at, galley, color, Stroke::NONE);
        } else {
            ui.painter().galley(at, galley, color);
        }
    }
    response
}

/// All shapes look about equally big in the same square.
fn paint_shape(painter: &egui::Painter, square: Rect, shape: Shape, color: Color32) {
    let (c, r) = (square.center(), square.width() / 2.0);
    let polygon = |points: Vec<Pos2>| egui::Shape::convex_polygon(points, color, Stroke::NONE);
    painter.add(match shape {
        Shape::Dot => egui::Shape::circle_filled(c, r * 0.9, color),
        Shape::Ring => egui::Shape::circle_stroke(c, r * 0.9 - 0.75, Stroke::new(1.5, color)),
        Shape::Square => egui::Shape::rect_filled(square.shrink(r * 0.15), 0.0, color),
        Shape::Diamond => polygon(vec![pos2(c.x, c.y - r), pos2(c.x + r, c.y), pos2(c.x, c.y + r), pos2(c.x - r, c.y)]),
        Shape::Triangle => polygon(vec![pos2(c.x, c.y - r * 0.9), pos2(c.x + r, c.y + r * 0.85), pos2(c.x - r, c.y + r * 0.85)]),
    });
}

/// A coloured box that says something about what stands below it; `add`: what can be done about it (buttons, a link),
/// under the text. Red for `Tone::Bad`, yellow for `Warn`, blue for the others.
pub fn notice(ui: &mut egui::Ui, tone: Tone, text: &str, add: impl FnOnce(&mut egui::Ui)) {
    notice_with(ui, tone, text, |_| {}, add);
}

/// `notice` with more between the text and what can be done about it; `details` draws it, across the whole width.
pub fn notice_with(ui: &mut egui::Ui, tone: Tone, text: &str, details: impl FnOnce(&mut egui::Ui), add: impl FnOnce(&mut egui::Ui)) {
    let ground = match tone {
        Tone::Bad => notice_bad_fill(ui),
        Tone::Warn => notice_warn_fill(ui),
        Tone::Muted | Tone::Accent | Tone::Good => notice_info_fill(ui),
    };
    egui::Frame::new().fill(ground).corner_radius(5.0).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(text);
        details(ui);
        // Like `horizontal_wrapped`, but without an empty row when there is nothing to add.
        let place = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), ui.spacing().interact_size.y));
        let layout = egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true);
        let mut row = ui.new_child(egui::UiBuilder::new().max_rect(place).layout(layout));
        add(&mut row);
        if row.min_rect().width() > 0.0 {
            ui.advance_cursor_after_rect(row.min_rect());
        }
    });
}

/// What a screen reader asks of the widget `id` that folds: to open (`Some(true)`) or to shut. egui itself answers only
/// a click, so whatever says that it folds (`says_folding`) has to ask this too.
pub fn fold_asked(ui: &egui::Ui, id: egui::Id) -> Option<bool> {
    let asked = |action| ui.input(|i| i.has_accesskit_action_request(id, action));
    if asked(Action::Expand) {
        Some(true)
    } else if asked(Action::Collapse) {
        Some(false)
    } else {
        None
    }
}

/// Tells a screen reader that the widget `id` folds and whether it is open. Its name comes from `widget_info`.
pub fn says_folding(ui: &egui::Ui, id: egui::Id, open: bool) {
    ui.ctx().accesskit_node_builder(id, |node| {
        node.set_expanded(open);
        node.add_action(if open { Action::Collapse } else { Action::Expand });
    });
}

/// egui's folding heading, just drawn, opens or shuts when a screen reader asks for it.
pub(crate) fn answer_folding<R>(ui: &egui::Ui, drawn: &egui::CollapsingResponse<R>) {
    let id = drawn.header_response.id;
    if let Some(open) = fold_asked(ui, id)
        && let Some(mut state) = egui::collapsing_header::CollapsingState::load(ui.ctx(), id)
        && state.is_open() != open
    {
        state.toggle(ui);
        state.store(ui.ctx());
    }
}

/// The ⋯ button with everything that is needed less often; `add` draws the menu.
pub fn more_menu(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) -> egui::Response {
    // As high as the buttons beside it.
    let padding = ui.spacing().button_padding;
    let line = ui.text_style_height(&TextStyle::Button);
    let size = vec2(16.0 + 2.0 * padding.x, (line + 2.0 * padding.y).max(ui.spacing().interact_size.y));
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let popup = Popup::default_response_id(&response);
    match fold_asked(ui, response.id) {
        Some(true) => Popup::open_id(ui.ctx(), popup),
        Some(false) => Popup::close_id(ui.ctx(), popup),
        None => {}
    }
    let was_open = Popup::is_id_open(ui.ctx(), popup);
    let menu = Popup::menu(&response).show(add);
    // egui closes the menu after a click with the mouse; what was chosen by keyboard closes it as well, and the
    // focus goes back to where it came from.
    if let Some(menu) = &menu
        && was_open
        && ui.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Space))
        && let Some(chosen) = ui.memory(|m| m.focused()).and_then(|id| ui.ctx().read_response(id))
        && chosen.layer_id == menu.response.layer_id
    {
        Popup::close_id(ui.ctx(), popup);
        response.request_focus();
    }
    let open = Popup::is_id_open(ui.ctx(), popup);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), t!("kit.more")));
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_has_popup(egui::accesskit::HasPopup::Menu);
    });
    says_folding(ui, response.id, open);
    if ui.is_rect_visible(rect) {
        let look = if open { ui.visuals().widgets.open } else { *ui.style().interact(&response) };
        ui.painter().rect(rect.expand(look.expansion), look.corner_radius, look.weak_bg_fill, look.bg_stroke, egui::StrokeKind::Inside);
        for x in [-5.0, 0.0, 5.0] {
            ui.painter().circle_filled(rect.center() + vec2(x, 0.0), 1.4, look.text_color());
        }
    }
    response
}

/// A section as in the Last Bastion editor: a blue heading that folds shut with a click (egui remembers it by
/// `salt` – usually the title; anything that tells two sections of one page apart), its content indented under it.
/// egui tells the screen reader its title and whether it is unfolded.
pub fn section<R>(ui: &mut egui::Ui, title: &str, salt: impl std::hash::Hash + std::fmt::Debug, add: impl FnOnce(&mut egui::Ui) -> R) -> Option<R> {
    section_folded(ui, title, salt, true, add)
}

/// Like `section`; `open`: how it starts out, before the user folds it either way.
pub fn section_folded<R>(ui: &mut egui::Ui, title: &str, salt: impl std::hash::Hash + std::fmt::Debug, open: bool, add: impl FnOnce(&mut egui::Ui) -> R) -> Option<R> {
    let title = RichText::new(title).color(accent(ui));
    let drawn = egui::CollapsingHeader::new(title).id_salt(salt).default_open(open).show(ui, add);
    answer_folding(ui, &drawn);
    drawn.body_returned
}

/// A button of a bar at the top of a window, as the editor's module bar was: bigger than the others, blue while chosen.
/// Nothing uses it any more (2026-12-22) – the Toolbox has a bar at the left instead. It stays only because every name in
/// `kit::ui` does; a new window takes `tab_bar` or `button`.
pub fn bar_button(ui: &mut egui::Ui, text: impl Into<String>, chosen: bool) -> egui::Response {
    ui.add(egui::Button::new(RichText::new(text).size(16.0)).selected(chosen).min_size(egui::vec2(0.0, 32.0)))
}

/// Tabs as text in a row, the chosen one with an accent line under it, a thin line under the whole row – quieter
/// than a row of buttons. Wraps when the window is narrow. Returns the tab clicked, if it is not the chosen one.
pub fn tab_bar(ui: &mut egui::Ui, labels: &[String], chosen: usize) -> Option<usize> {
    let mut clicked = None;
    let accent = accent(ui);
    let line = ui.visuals().widgets.noninteractive.bg_stroke.color;
    let row = ui
        .horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(2.0, 0.0);
            for (i, label) in labels.iter().enumerate() {
                let on = i == chosen;
                let font = TextStyle::Button.resolve(ui.style());
                let galley = ui.painter().layout_no_wrap(label.clone(), font, Color32::PLACEHOLDER);
                let size = galley.size() + egui::vec2(20.0, 14.0);
                let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
                resp.widget_info(|| WidgetInfo::selected(Role::Tab, ui.is_enabled(), on, label));
                // For a tab Windows asks for "selected", not for "on".
                ui.ctx().accesskit_node_builder(resp.id, |node| node.set_selected(on));
                let color = if on || resp.hovered() { ui.visuals().strong_text_color() } else { muted(ui) };
                let at = rect.center() - galley.size() / 2.0 - egui::vec2(0.0, 1.0);
                ui.painter().galley(at, galley, color);
                if on {
                    let y = rect.max.y - 1.0;
                    ui.painter().line_segment([egui::pos2(rect.min.x + 4.0, y), egui::pos2(rect.max.x - 4.0, y)], egui::Stroke::new(2.0, accent));
                }
                if resp.hovered() && !on {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if resp.clicked() && !on {
                    clicked = Some(i);
                }
            }
        })
        .response
        .rect;
    let full = ui.max_rect();
    ui.painter().line_segment([egui::pos2(full.min.x, row.max.y), egui::pos2(full.max.x, row.max.y)], egui::Stroke::new(1.0, line));
    clicked
}

/// Choices in one frame side by side, the chosen one filled – a switch with several positions ("Graphics card |
/// Motherboard | CPU"). Each choice: its name and an optional small number after it. `salt` tells two of them on
/// one page apart. Returns (the choice clicked if it is not the chosen one, the choice under the mouse).
pub fn segmented(ui: &mut egui::Ui, salt: impl std::hash::Hash + std::fmt::Debug, choices: &[(String, Option<String>)], chosen: usize) -> (Option<usize>, Option<usize>) {
    let font = TextStyle::Button.resolve(ui.style());
    let small = FontId::proportional((font.size - 2.0).max(9.0));
    let galleys: Vec<_> = choices
        .iter()
        .map(|(name, badge)| {
            let spoken = badge.as_ref().map_or_else(|| name.clone(), |b| format!("{name} {b}"));
            let name = ui.painter().layout_no_wrap(name.clone(), font.clone(), Color32::PLACEHOLDER);
            let badge = badge.as_ref().map(|b| ui.painter().layout_no_wrap(b.clone(), small.clone(), Color32::PLACEHOLDER));
            let width = name.size().x + badge.as_ref().map_or(0.0, |b| b.size().x + 6.0) + 24.0;
            (name, badge, width, spoken)
        })
        .collect();
    let (pad, height) = (2.0, font.size + 12.0);
    let total = galleys.iter().map(|g| g.2).sum::<f32>() + pad * 2.0;
    let (frame, _) = ui.allocate_exact_size(egui::vec2(total, height + pad * 2.0), egui::Sense::hover());
    let visuals = ui.visuals().clone();
    ui.painter().rect_filled(frame, 5.0, visuals.widgets.inactive.weak_bg_fill);
    let id = ui.make_persistent_id(salt);
    let (mut clicked, mut hovered) = (None, None);
    let mut x = frame.min.x + pad;
    for (i, (name, badge, width, spoken)) in galleys.into_iter().enumerate() {
        let rect = egui::Rect::from_min_size(egui::pos2(x, frame.min.y + pad), egui::vec2(width, height));
        x += width;
        let resp = ui.interact(rect, id.with(i), egui::Sense::click());
        let on = i == chosen;
        resp.widget_info(|| WidgetInfo::selected(Role::RadioButton, ui.is_enabled(), on, &spoken));
        if on {
            ui.painter().rect_filled(rect, 4.0, visuals.selection.bg_fill);
        } else if resp.hovered() {
            ui.painter().rect_filled(rect, 4.0, visuals.widgets.hovered.weak_bg_fill);
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let color = if on { visuals.selection.stroke.color } else { visuals.text_color() };
        let badge_width = badge.as_ref().map_or(0.0, |b| b.size().x + 6.0);
        let left = rect.center().x - (name.size().x + badge_width) / 2.0;
        let name_size = name.size();
        ui.painter().galley(egui::pos2(left, rect.center().y - name_size.y / 2.0), name, color);
        if let Some(b) = badge {
            let at = egui::pos2(left + name_size.x + 6.0, rect.center().y - b.size().y / 2.0 + 1.0);
            ui.painter().galley(at, b, color);
        }
        if resp.hovered() {
            hovered = Some(i);
        }
        if resp.clicked() && !on {
            clicked = Some(i);
        }
    }
    (clicked, hovered)
}

/// Draws widgets without a window and looks at what came out – for the tests of the kit (it has no egui_kittest).
#[cfg(test)]
pub(crate) mod testing {
    use egui::accesskit::Node;
    use egui::{Color32, Event, FullOutput, Key, Modifiers, PointerButton, Pos2, Rect, Role, Shape};

    pub struct Screen {
        pub ctx: egui::Context,
        /// Seconds, as egui's input gives them; every `draw` moves on by a tenth.
        pub time: f64,
        /// 800×600 points if nobody says otherwise.
        pub size: egui::Vec2,
        out: FullOutput,
    }

    impl Default for Screen {
        fn default() -> Self {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            crate::ui::theme(&ctx, "dark", 1.0);
            Self { ctx, time: 0.0, size: egui::vec2(800.0, 600.0), out: FullOutput::default() }
        }
    }

    impl Screen {
        /// A window this wide.
        pub fn wide(width: f32) -> Self {
            Self { size: egui::vec2(width, 600.0), ..Self::default() }
        }

        /// One frame.
        pub fn draw(&mut self, events: Vec<Event>, ui: impl FnMut(&mut egui::Ui)) {
            let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, self.size));
            let input = egui::RawInput { screen_rect, time: Some(self.time), events, ..Default::default() };
            self.out = self.ctx.run_ui(input, ui);
            self.out.textures_delta.clear();
            self.time += 0.1;
        }

        pub fn nodes(&self) -> impl Iterator<Item = &(egui::accesskit::NodeId, Node)> {
            self.out.platform_output.accesskit_update.iter().flat_map(|u| &u.nodes)
        }

        /// What a screen reader gets of the first widget with this role.
        pub fn node(&self, role: Role) -> &Node {
            self.nodes().map(|(_, n)| n).find(|n| n.role() == role).unwrap_or_else(|| panic!("no {role:?}"))
        }

        /// What a screen reader gets of the widget with this name.
        pub fn named(&self, name: &str) -> &Node {
            self.nodes().map(|(_, n)| n).find(|n| name_of(n) == name).unwrap_or_else(|| panic!("no {name:?}"))
        }

        /// Every word a screen reader gets.
        pub fn spoken(&self) -> Vec<String> {
            self.nodes().map(|(_, n)| name_of(n).to_string()).filter(|n| !n.is_empty()).collect()
        }

        /// Where the widget with this name is. A dialog is named after its heading and has no place of its own; which of the
        /// two comes first is by chance.
        pub fn place(&self, name: &str) -> Rect {
            bounds(self.nodes().map(|(_, n)| n).find(|n| name_of(n) == name && n.bounds().is_some()).unwrap_or_else(|| panic!("no {name:?}")))
        }

        pub fn place_of(&self, role: Role) -> Rect {
            bounds(self.node(role))
        }

        /// Where the widgets with this role are, from top to bottom.
        pub fn places_of(&self, role: Role) -> Vec<Rect> {
            let mut places: Vec<Rect> = self.nodes().filter(|(_, n)| n.role() == role).map(|(_, n)| bounds(n)).collect();
            places.sort_by(|a, b| a.min.y.total_cmp(&b.min.y));
            places
        }

        /// What this frame put on the clipboard.
        pub fn copied(&self) -> Option<&str> {
            self.out.platform_output.commands.iter().find_map(|c| if let egui::OutputCommand::CopyText(t) = c { Some(t.as_str()) } else { None })
        }

        /// The name of the widget with the focus, "" if there is none.
        pub fn focused_name(&self) -> String {
            let Some(focus) = self.ctx.memory(|m| m.focused()) else { return String::new() };
            self.nodes().find(|(id, _)| *id == focus.accesskit_id()).map(|(_, n)| name_of(n).to_string()).unwrap_or_default()
        }

        /// Everything painted, groups taken apart.
        pub fn shapes(&self) -> Vec<Shape> {
            fn flat(shape: &Shape, out: &mut Vec<Shape>) {
                match shape {
                    Shape::Vec(more) => more.iter().for_each(|s| flat(s, out)),
                    Shape::Noop => {}
                    one => out.push(one.clone()),
                }
            }
            let mut out = vec![];
            self.out.shapes.iter().for_each(|s| flat(&s.shape, &mut out));
            out
        }

        /// The texts painted, with their colour.
        pub fn texts(&self) -> Vec<(String, Color32)> {
            let color = |t: &egui::epaint::TextShape| {
                let own = t.galley.job.sections.first().map_or(Color32::PLACEHOLDER, |s| s.format.color);
                t.override_text_color.unwrap_or(if own == Color32::PLACEHOLDER { t.fallback_color } else { own })
            };
            self.shapes().iter().filter_map(|s| if let Shape::Text(t) = s { Some((t.galley.text().to_string(), color(t))) } else { None }).collect()
        }
    }

    /// A label carries its text as value, everything else as label.
    fn name_of(node: &Node) -> &str {
        node.label().or(if node.role() == Role::Label { node.value() } else { None }).unwrap_or_default()
    }

    fn bounds(node: &Node) -> Rect {
        let b = node.bounds().expect("a place");
        Rect::from_min_max(egui::pos2(b.x0 as f32, b.y0 as f32), egui::pos2(b.x1 as f32, b.y1 as f32))
    }

    fn press(key: Key, modifiers: Modifiers) -> Vec<Event> {
        [true, false].map(|pressed| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers }).into()
    }

    pub fn key(key: Key) -> Vec<Event> {
        press(key, Modifiers::NONE)
    }

    pub fn shift_tab() -> Vec<Event> {
        press(Key::Tab, Modifiers::SHIFT)
    }

    /// What a screen reader asks of the widget with this name, frame by frame.
    pub fn asks(screen: &Screen, name: &str, action: egui::accesskit::Action) -> [Vec<Event>; 2] {
        let target_node = screen.nodes().find(|(_, n)| n.label() == Some(name)).unwrap_or_else(|| panic!("no {name:?}")).0;
        let request = egui::accesskit::ActionRequest { action, target_tree: egui::accesskit::TreeId::ROOT, target_node, data: None };
        [vec![Event::AccessKitActionRequest(request)], vec![]]
    }

    /// A click, frame by frame: there, down, up, and one to look at the result.
    pub fn click(pos: Pos2) -> [Vec<Event>; 4] {
        let button = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        [vec![Event::PointerMoved(pos)], vec![button(true)], vec![button(false)], vec![]]
    }
}

#[cfg(test)]
mod tests {
    use egui::accesskit::Toggled;
    use egui::{Event, Shape as Painted};

    use super::testing::{Screen, asks, click, key};
    use super::*;

    /// A colour of the theme the tests draw in.
    fn in_theme(color: impl Fn(&egui::Ui) -> Color32) -> Color32 {
        let mut found = Color32::PLACEHOLDER;
        Screen::default().draw(vec![], |ui| found = color(ui));
        found
    }

    #[test]
    fn a_switch_changes_with_click_and_space() {
        let (mut screen, mut on, mut changes) = (Screen::default(), false, 0);
        let mut draw = |screen: &mut Screen, events: Vec<Event>| {
            screen.draw(events, |ui| changes += toggle(ui, &mut on, "Start with Windows").changed() as usize);
            (on, changes)
        };
        draw(&mut screen, vec![]);
        let node = screen.node(Role::Switch);
        assert_eq!((node.label(), node.toggled()), (Some("Start with Windows"), Some(Toggled::False)));

        // On the label, not on the track.
        let label = screen.place("Start with Windows").right_center() - vec2(5.0, 0.0);
        let results = click(label).map(|events| draw(&mut screen, events));
        assert_eq!(results[3], (true, 1));
        assert_eq!(screen.node(Role::Switch).toggled(), Some(Toggled::True));

        draw(&mut screen, key(Key::Tab));
        draw(&mut screen, key(Key::Space));
        assert_eq!(draw(&mut screen, vec![]), (false, 2));
        assert_eq!(screen.node(Role::Switch).toggled(), Some(Toggled::False));
    }

    /// The ground of the button and the colour of its text, without and with the mouse over it.
    #[test]
    fn a_button_shows_its_rank() {
        let look = |rank, hover: bool| {
            let mut screen = Screen::default();
            let events = if hover { vec![Event::PointerMoved(pos2(20.0, 15.0))] } else { vec![] };
            for events in [events, vec![], vec![]] {
                screen.draw(events, |ui| {
                    let before = ui.visuals().clone();
                    button(ui, "Remove", rank);
                    assert_eq!(ui.visuals(), &before, "the next widget looks as always");
                });
            }
            assert_eq!(screen.named("Remove").role(), if rank == Rank::Link { Role::Link } else { Role::Button });
            let ground = screen.shapes().iter().find_map(|s| if let Painted::Rect(r) = s { Some(r.fill) } else { None });
            (ground, screen.texts()[0].1)
        };
        assert_eq!(look(Rank::Primary, false), (Some(in_theme(primary_fill)), Color32::WHITE));
        assert_eq!(look(Rank::Primary, true), (Some(in_theme(primary_hover_fill)), Color32::WHITE));
        assert_eq!(look(Rank::Danger, false), (Some(in_theme(danger_fill)), Color32::WHITE));
        assert_eq!(look(Rank::Danger, true), (Some(in_theme(danger_hover_fill)), Color32::WHITE));
        let plain = look(Rank::Plain, false).0;
        assert!(plain.is_some() && plain != Some(in_theme(primary_fill)) && plain != Some(in_theme(danger_fill)));
        assert_eq!(look(Rank::Link, false).0, None);
    }

    /// Every shape is painted in the colour of its tone, and only the words reach the screen reader.
    #[test]
    fn a_status_is_painted_and_only_its_words_are_read() {
        for (shape, tone) in [(Shape::Dot, Tone::Good), (Shape::Ring, Tone::Muted), (Shape::Triangle, Tone::Bad), (Shape::Square, Tone::Accent), (Shape::Diamond, Tone::Warn)] {
            let mut screen = Screen::default();
            let mut color = Color32::PLACEHOLDER;
            screen.draw(vec![], |ui| {
                color = tone.color(ui);
                status_line(ui, shape, tone, "Running");
            });
            assert_eq!(screen.spoken(), ["Running"]);
            assert_eq!(screen.texts(), [("Running".to_string(), color)], "no sign among the letters");
            let painted = screen.shapes().iter().any(|s| match (shape, s) {
                (Shape::Dot, Painted::Circle(c)) => c.fill == color,
                (Shape::Ring, Painted::Circle(c)) => c.fill == Color32::TRANSPARENT && c.stroke.color == color,
                (Shape::Triangle, Painted::Path(p)) => p.points.len() == 3 && p.fill == color,
                (Shape::Diamond, Painted::Path(p)) => p.points.len() == 4 && p.fill == color,
                (Shape::Square, Painted::Rect(r)) => r.fill == color,
                _ => false,
            });
            assert!(painted, "{shape:?} is missing");
        }
    }

    /// An error a program shows as its status can be marked and copied – but not where the row is what is clicked.
    #[test]
    fn a_status_can_be_copied() {
        for selectable in [true, false] {
            let mut screen = Screen::default();
            let mut draw = |events: Vec<Event>| {
                screen.draw(events, |ui| {
                    ui.style_mut().interaction.selectable_labels = selectable;
                    status_line(ui, Shape::Triangle, Tone::Bad, "Error 4004");
                });
                (screen.place("Error 4004"), screen.copied().map(String::from))
            };
            let (place, _) = draw(vec![]);
            let (from, to) = (place.left_center(), place.right_center() + vec2(20.0, 0.0));
            let button = |pos, pressed| Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
            for events in [vec![Event::PointerMoved(from)], vec![button(from, true)], vec![Event::PointerMoved(to)], vec![button(to, false)]] {
                draw(events);
            }
            assert_eq!(draw(vec![Event::Copy]).1.as_deref(), selectable.then_some("Error 4004"));
        }
    }

    #[test]
    fn a_notice_has_its_ground_and_its_buttons() {
        for (tone, ground) in [(Tone::Bad, in_theme(notice_bad_fill)), (Tone::Warn, in_theme(notice_warn_fill)), (Tone::Accent, in_theme(notice_info_fill))] {
            let mut screen = Screen::default();
            screen.draw(vec![], |ui| notice(ui, tone, "The program crashed.", |ui| { button(ui, "Open log", Rank::Plain); }));
            assert_eq!(screen.named("The program crashed.").role(), Role::Label);
            assert_eq!(screen.named("Open log").role(), Role::Button);
            let height = |screen: &Screen| screen.shapes().iter().find_map(|s| match s {
                Painted::Rect(r) if r.fill == ground => Some(r.rect.height()),
                _ => None,
            }).expect("the ground");
            let with_button = height(&screen);
            screen.draw(vec![], |ui| notice(ui, tone, "The program crashed.", |_| ()));
            assert!(height(&screen) < with_button - 15.0, "no empty row without a button");
        }
    }

    #[test]
    fn the_more_menu_opens_and_closes_by_mouse_and_keyboard() {
        let (mut screen, mut chosen) = (Screen::default(), 0);
        let mut draw = |screen: &mut Screen, events: Vec<Event>| {
            screen.draw(events, |ui| {
                more_menu(ui, |ui| chosen += ui.button("Restart").clicked() as usize);
            });
            chosen
        };
        let open = |screen: &Screen| screen.spoken().contains(&"Restart".to_string());
        draw(&mut screen, vec![]);
        let more = t!("kit.more");
        assert_eq!(screen.named(&more).role(), Role::Button);
        assert_eq!((open(&screen), screen.named(&more).is_expanded()), (false, Some(false)));

        for events in click(screen.place(&more).center()) {
            draw(&mut screen, events);
        }
        assert_eq!((open(&screen), screen.named(&more).is_expanded()), (true, Some(true)));
        let mut count = 0;
        for events in click(screen.place("Restart").center()) {
            count = draw(&mut screen, events);
        }
        assert_eq!((open(&screen), count), (false, 1));

        // The same with Tab and Enter; the focus comes back to the button.
        for k in [Key::Tab, Key::Enter, Key::Tab] {
            draw(&mut screen, key(k));
            draw(&mut screen, vec![]);
        }
        assert_eq!(screen.focused_name(), "Restart");
        draw(&mut screen, key(Key::Enter));
        let count = draw(&mut screen, vec![]);
        assert_eq!((open(&screen), count, screen.focused_name()), (false, 2, more.clone()));

        // A screen reader opens and closes it by name; asking twice changes nothing.
        for (action, want) in [(Action::Expand, true), (Action::Expand, true), (Action::Collapse, false), (Action::Collapse, false)] {
            for events in asks(&screen, &more, action) {
                draw(&mut screen, events);
            }
            assert_eq!((open(&screen), screen.named(&more).is_expanded()), (want, Some(want)), "{action:?}");
        }
    }

    #[test]
    fn tabs_choices_and_sections_say_what_they_are() {
        let mut screen = Screen::default();
        let tabs = ["Setup", "Fans"].map(String::from);
        let choices = [("Dark".to_string(), None), ("Light".to_string(), Some("2".to_string()))];
        let mut open = true;
        let mut draw = |screen: &mut Screen, events: Vec<Event>| {
            screen.draw(events, |ui| {
                tab_bar(ui, &tabs, 1);
                segmented(ui, "theme", &choices, 0);
                open = section(ui, "Fans of the case", "s", |_| ()).is_some();
            });
            open
        };
        draw(&mut screen, vec![]);
        let state = |name: &str| {
            let n = screen.named(name);
            (n.role(), n.is_selected(), n.toggled())
        };
        assert_eq!(state("Setup"), (Role::Tab, Some(false), Some(Toggled::False)));
        assert_eq!(state("Fans"), (Role::Tab, Some(true), Some(Toggled::True)));
        assert_eq!(state("Dark"), (Role::RadioButton, None, Some(Toggled::True)));
        assert_eq!(state("Light 2"), (Role::RadioButton, None, Some(Toggled::False)));
        let small = screen.texts().iter().find(|(t, _)| t == "2").unwrap().1;
        assert_eq!(small.a(), 255, "the small number is not dimmed");

        let title = "Fans of the case";
        assert_eq!((screen.named(title).role(), screen.named(title).is_expanded()), (Role::DisclosureTriangle, Some(true)));
        for events in click(screen.place(title).center()) {
            draw(&mut screen, events);
        }
        for _ in 0..5 {
            draw(&mut screen, vec![]);
        }
        assert_eq!(screen.named(title).is_expanded(), Some(false));

        // A screen reader opens and shuts it as well; asking twice changes nothing.
        for (action, want) in [(Action::Expand, true), (Action::Expand, true), (Action::Collapse, false), (Action::Collapse, false)] {
            for events in asks(&screen, title, action).into_iter().chain(vec![vec![]; 5]) {
                draw(&mut screen, events);
            }
            assert_eq!(screen.named(title).is_expanded(), Some(want), "{action:?}");
        }
    }
}
