//! The `list` block (DESIGN.md 15.2): many entries of one kind. Two switches decide how it looks – **Groups** (one
//! folding heading per group, or one flat list) and **Detail** (an entry's settings beside the list, or opening
//! under its row) – so there are four ways, all from the same entries. Filter, chips, sort and the switches are the
//! renderer's own business – nothing of it goes to the program, so typing costs no round trip. What the user chose
//! is kept in egui's memory under the program and the list's `key`, so it survives leaving the page (for as long as the
//! window runs; nothing of it goes to the disk).

use std::collections::HashMap;
use std::time::{Duration, Instant};

use egui::{Align, Color32, Id, Key, Layout, Modifiers, RichText, Role, Sense, TextStyle, UiBuilder, WidgetInfo};

use super::{PageView, health_mark};
use crate::page::{Button, Item, List, Picture};
use crate::proto::{Command, Health};
use crate::t;
use crate::ui::{Shape, Tone, accent, answer_folding, card_fill, chosen_fill, fold_asked, health_color, muted, says_folding, status_line, text_field};

/// The sort every list has: by group (in the list's order of groups), then A–Z. Without groups: A–Z.
const ACTIVE_FIRST: &str = "";
const A_TO_Z: &str = "az";
/// How long a new entry, or one that changed its group (a game started), is marked.
const FLASH: Duration = Duration::from_millis(1500);
/// Below this width Detail puts the entry under the list instead of beside it.
const SIDE_BY_SIDE: f32 = 560.0;
/// A title may be cut off, but not below this width: rather the tags and the button go under it.
const TITLE: f32 = 160.0;
/// Between the text of a tag and its frame, left and right.
const TAG_MARGIN: i8 = 5;
/// The arrow at the right end of a row.
const ARROW: f32 = 12.0;

#[derive(Clone, Default)]
struct State {
    /// The switch Groups: one folding heading per group.
    grouped: bool,
    /// The switch Detail: the chosen entry beside the list instead of opening under its row.
    side: bool,
    filter: String,
    /// The chip: a group's id, or none for "All".
    chip: Option<String>,
    sort: String,
    /// The entry open under its row …
    open: Option<String>,
    /// … and the one chosen with Detail.
    chosen: Option<String>,
    adding: bool,
    /// The order shown last – kept while the mouse is over the list (rows must not jump under it).
    shown: Vec<String>,
    /// What decided that order; a change by the user applies at once.
    asked: (String, Option<String>, String),
    /// Where the rows were last frame.
    rect: Option<egui::Rect>,
    /// Each entry's group as seen last frame – to notice a change.
    groups: HashMap<String, String>,
    flash: HashMap<String, Instant>,
    seen: bool,
    /// The row under the mouse – a `screen` block of the page shows that entry's place.
    hovered: Option<String>,
    /// The open entry whose name field is shown (without Detail, after "Rename").
    renaming: Option<String>,
}

/// What a list's state is kept under, and the id scope it is drawn in. `scope` is the page's (`PageView::scope`), not
/// that of the `Ui` around the list: a section's id has its place on the page in it, so a block added above would
/// change it, and a `screen` block reads the state from another place on the page.
fn list_id(scope: Option<Id>, key: &str) -> Id {
    Id::unique(("kit.list", scope, key))
}

/// The entry a `screen` block shows the place of (DESIGN.md 15.2): the row under the mouse, else the chosen entry
/// (Detail) or the open one – as of the last frame the list `key` was drawn on the page with this `scope`.
pub(super) fn focus(ctx: &egui::Context, scope: Option<Id>, key: &str) -> Option<String> {
    if key.is_empty() {
        return None;
    }
    let st: State = ctx.data(|d| d.get_temp(list_id(scope, key)))?;
    st.hovered.or(if st.side { st.chosen } else { st.open })
}

/// Every word of the filter is in the title, the subtitle or a tag (upper and lower case alike).
pub(crate) fn matches(item: &Item, filter: &str) -> bool {
    let hay = format!("{} {} {}", item.title, item.subtitle, item.tags.join(" ")).to_lowercase();
    filter.split_whitespace().all(|word| hay.contains(&word.to_lowercase()))
}

/// The entries to show, in their order: those matching the filter and the chip, sorted.
pub(crate) fn arrange(list: &List, filter: &str, chip: Option<&str>, sort: &str) -> Vec<usize> {
    let rank = |item: &Item| list.groups.iter().position(|g| g.id == item.group).unwrap_or(usize::MAX);
    let title = |item: &Item| item.title.to_lowercase();
    let mut shown: Vec<usize> = (0..list.items.len()).filter(|&i| matches(&list.items[i], filter) && chip.is_none_or(|c| list.items[i].group == c)).collect();
    shown.sort_by(|&a, &b| {
        let (a, b) = (&list.items[a], &list.items[b]);
        let first = match sort {
            ACTIVE_FIRST => rank(a).cmp(&rank(b)),
            A_TO_Z => std::cmp::Ordering::Equal,
            id => {
                let place = |i: &Item| i.order.get(id).copied().unwrap_or(f64::INFINITY);
                place(a).total_cmp(&place(b))
            }
        };
        first.then_with(|| title(a).cmp(&title(b)))
    });
    shown
}

/// The order to show while the rows must not move: the old order for the entries still there, new ones after them.
pub(crate) fn steady(shown: &[String], wanted: &[String]) -> Vec<String> {
    let mut order: Vec<String> = shown.iter().filter(|id| wanted.contains(id)).cloned().collect();
    order.extend(wanted.iter().filter(|id| !shown.contains(id)).cloned());
    order
}

/// A button that stays down while something is on; the screen reader hears which it is.
fn toggle_button(ui: &mut egui::Ui, on: bool, label: &str) -> egui::Response {
    ui.add(egui::Button::new(label).selected(on))
}

/// The shape and colour that say an entry's state – as everywhere, but for one: unknown in a list with groups means that
/// the program told it is not active, without groups only that nothing is known.
fn status(item: &Item) -> (Shape, Tone) {
    if item.state == Health::Unknown && !item.group.is_empty() { (Shape::Ring, Tone::Muted) } else { health_mark(item.state) }
}

/// The row as a whole says it already: the screen reader leaves this part of it out.
fn part_of_row(r: egui::Response) -> egui::Response {
    r.ctx.accesskit_node_builder(r.id, |node| node.set_hidden());
    r
}

/// What the row says besides its title, for the screen reader.
fn spoken(item: &Item) -> String {
    let parts = [&item.text, &item.subtitle].into_iter().chain(&item.tags).chain([&item.note]);
    parts.filter(|s| !s.is_empty()).map(String::as_str).collect::<Vec<_>>().join(", ")
}

fn text_width(ui: &egui::Ui, text: &str, style: TextStyle) -> f32 {
    ui.painter().layout_no_wrap(text.to_string(), style.resolve(ui.style()), Color32::WHITE).size().x
}

/// A part of a row beside its title – at its right end, or under it when there is no room.
enum Part<'a> {
    Picture(&'a Picture),
    Tag(&'a str),
    Button(&'a Button),
    Note(&'a str),
}

impl<'a> Part<'a> {
    /// From left to right. Compact rows have only the picture.
    fn of(item: &'a Item, compact: bool) -> Vec<Part<'a>> {
        let mut parts: Vec<Part> = item.picture.iter().map(Part::Picture).collect();
        if !compact {
            parts.extend(item.tags.iter().map(|t| Part::Tag(t)));
            parts.extend(item.button.iter().map(Part::Button));
            parts.extend((!item.note.is_empty()).then_some(Part::Note(&item.note)));
        }
        parts
    }

    fn picture_size(picture: &Picture) -> egui::Vec2 {
        super::figures::picture_size(picture, 12.0, 16.0, 48.0)
    }

    fn width(&self, ui: &egui::Ui) -> f32 {
        match self {
            Part::Picture(p) => Self::picture_size(p).x,
            Part::Tag(text) => text_width(ui, text, TextStyle::Small) + 2.0 * (TAG_MARGIN as f32 + 1.0),
            Part::Button(b) => text_width(ui, &b.label, TextStyle::Button) + 2.0 * ui.spacing().button_padding.x,
            Part::Note(text) => text_width(ui, text, TextStyle::Small),
        }
    }

    fn show(&self, ui: &mut egui::Ui, item: &Item, out: &mut Vec<Command>) {
        let small = |ui: &egui::Ui, text: &str| egui::Label::new(RichText::new(text).small().color(muted(ui))).truncate().selectable(false);
        match self {
            Part::Picture(p) => {
                let (rect, _) = ui.allocate_exact_size(Self::picture_size(p), Sense::hover());
                let fill = if item.state == Health::Ok { health_color(ui, Health::Ok) } else { accent(ui) };
                super::figures::picture(ui, rect, p, fill);
            }
            Part::Tag(text) => {
                egui::Frame::new()
                    .stroke(egui::Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color))
                    .corner_radius(3)
                    .inner_margin(egui::Margin::symmetric(TAG_MARGIN, 0))
                    .show(ui, |ui| part_of_row(ui.add(small(ui, text))));
            }
            Part::Button(b) => {
                let r = ui.small_button(&b.label);
                // Every row has the same button: the screen reader also hears whose it is.
                ui.ctx().accesskit_node_builder(r.id, |node| node.set_description(item.title.as_str()));
                if r.clicked() {
                    out.push(Command::Action { name: b.action.clone(), confirmed: false });
                }
            }
            Part::Note(text) => {
                part_of_row(ui.add(small(ui, text)));
            }
        }
    }
}

impl PageView {
    pub(super) fn list(&mut self, ui: &mut egui::Ui, list: &List, out: &mut Vec<Command>) {
        let id = list_id(self.scope, &list.key);
        // Everything in it hangs on this id: folded groups, scrolling and the focus, too, are the program's own and stay
        // when the page gets another block above the list.
        ui.scope_builder(UiBuilder::new().scope_id(id), |ui| self.bar_and_rows(ui, id, list, out));
        if !list.items.is_empty() {
            ui.add_space(8.0);
        }
    }

    fn bar_and_rows(&mut self, ui: &mut egui::Ui, id: Id, list: &List, out: &mut Vec<Command>) {
        let mut st: State = ui.data(|d| d.get_temp(id)).unwrap_or_default();
        // Without groups there is nothing to group by.
        let grouped = st.grouped && !list.groups.is_empty();
        if grouped || st.chip.as_ref().is_some_and(|c| !list.groups.iter().any(|g| &g.id == c)) {
            st.chip = None;
        }
        if st.sort != ACTIVE_FIRST && st.sort != A_TO_Z && !list.sorts.iter().any(|s| s.id == st.sort) {
            st.sort = ACTIVE_FIRST.into();
        }

        // Marks: new entries (not on the first look) and entries that changed their group.
        let now = Instant::now();
        for item in &list.items {
            let before = st.groups.insert(item.id.clone(), item.group.clone());
            if st.seen && before.as_ref() != Some(&item.group) {
                st.flash.insert(item.id.clone(), now);
            }
        }
        st.groups.retain(|k, _| list.items.iter().any(|i| &i.id == k));
        st.flash.retain(|_, at| at.elapsed() < FLASH);
        st.seen = true;
        st.hovered = None;

        self.list_bar(ui, list, &mut st, grouped, id);
        if st.adding
            && let Some(add) = &list.add
        {
            egui::Frame::group(ui.style()).fill(card_fill(ui)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                self.blocks(ui, &add.blocks, out);
            });
        }

        if list.items.is_empty() {
            ui.label(RichText::new(&list.empty).color(muted(ui)));
            ui.data_mut(|d| d.insert_temp(id, st));
            return;
        }

        // The order: what the filter, chip and sort give – unless only the program changed something while the
        // mouse is over the rows.
        let wanted: Vec<String> = arrange(list, &st.filter, st.chip.as_deref(), &st.sort).into_iter().map(|i| list.items[i].id.clone()).collect();
        let asked = (st.filter.clone(), st.chip.clone(), st.sort.clone());
        let pointer_over = st.rect.zip(ui.ctx().pointer_hover_pos()).is_some_and(|(r, p)| r.contains(p));
        st.shown = if asked == st.asked && pointer_over { steady(&st.shown, &wanted) } else { wanted };
        st.asked = asked;
        let rows: Vec<&Item> = st.shown.iter().filter_map(|id| list.items.iter().find(|i| &i.id == id)).collect();

        let top = ui.cursor().min;
        if rows.is_empty() {
            ui.label(RichText::new(t!("kit.list.none", filter = st.filter.trim())).color(muted(ui)));
        } else {
            let side = st.side;
            let entries = |this: &mut Self, ui: &mut egui::Ui, st: &mut State, out: &mut Vec<Command>| {
                if grouped { this.groups(ui, list, &rows, st, side, out) } else { this.rows(ui, list, &rows, st, side, out) }
            };
            if side { self.detail(ui, &rows, &mut st, out, entries) } else { entries(self, ui, &mut st, out) }
        }
        st.rect = Some(egui::Rect::from_min_max(top, egui::pos2(ui.max_rect().right(), ui.cursor().min.y)));
        if !st.flash.is_empty() {
            ui.ctx().request_repaint_after(Duration::from_millis(40));
        }
        ui.data_mut(|d| d.insert_temp(id, st));
    }

    /// The switches Groups and Detail, filter field, sort, the add button; the chips under them.
    fn list_bar(&mut self, ui: &mut egui::Ui, list: &List, st: &mut State, grouped: bool, id: Id) {
        let filter_id = id.with("filter");
        if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F)) {
            ui.memory_mut(|m| m.request_focus(filter_id));
        }
        ui.horizontal_wrapped(|ui| {
            if !list.groups.is_empty() && toggle_button(ui, grouped, &t!("kit.list.groups")).on_hover_text(t!("kit.list.groups.tip")).clicked() {
                st.grouped = !grouped;
            }
            if toggle_button(ui, st.side, &t!("kit.list.detail")).on_hover_text(t!("kit.list.detail.tip")).clicked() {
                st.side = !st.side;
            }
            ui.add_space(8.0);
            let r = text_field(ui, egui::TextEdit::singleline(&mut st.filter).id(filter_id).hint_text(t!("kit.list.filter")).desired_width(220.0)).accessible_name(t!("kit.list.filter"));
            if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                st.filter.clear();
            }
            let mut sorts: Vec<(String, String)> = vec![];
            if !list.groups.is_empty() && !grouped {
                sorts.push((ACTIVE_FIRST.into(), t!("kit.list.sort.active")));
            }
            sorts.extend(list.sorts.iter().map(|s| (s.id.clone(), s.label.clone())));
            sorts.push((A_TO_Z.into(), t!("kit.list.sort.az")));
            // In groups "active first" is A–Z anyway; shown as such.
            let shown_sort = if st.sort == ACTIVE_FIRST && (grouped || list.groups.is_empty()) { A_TO_Z.to_string() } else { st.sort.clone() };
            let current = sorts.iter().find(|(k, _)| *k == shown_sort).map(|(_, l)| l.clone()).unwrap_or_default();
            let sort = egui::ComboBox::from_id_salt(id.with("sort")).selected_text(current).show_ui(ui, |ui| {
                for (k, l) in &sorts {
                    ui.selectable_value(&mut st.sort, k.clone(), l);
                }
            });
            sort.response.accessible_name(t!("kit.list.sort"));
            if let Some(add) = &list.add
                && toggle_button(ui, st.adding, &add.label).clicked()
            {
                st.adding = !st.adding;
            }
        });
        if !grouped && !list.groups.is_empty() {
            let counted: Vec<&Item> = list.items.iter().filter(|i| matches(i, &st.filter)).collect();
            ui.horizontal_wrapped(|ui| {
                if ui.selectable_label(st.chip.is_none(), format!("{} {}", t!("kit.list.all"), counted.len())).clicked() {
                    st.chip = None;
                }
                for g in &list.groups {
                    let n = counted.iter().filter(|i| i.group == g.id).count();
                    let chosen = st.chip.as_deref() == Some(g.id.as_str());
                    if (n > 0 || chosen) && ui.selectable_label(chosen, format!("{} {n}", g.label)).clicked() {
                        st.chip = if chosen { None } else { Some(g.id.clone()) };
                    }
                }
            });
        }
        ui.add_space(2.0);
    }

    /// The rows. Without Detail an entry opens under its row (only one at a time); with Detail a click chooses it
    /// and the rows are compact.
    fn rows(&mut self, ui: &mut egui::Ui, list: &List, rows: &[&Item], st: &mut State, side: bool, out: &mut Vec<Command>) {
        for (n, item) in rows.iter().enumerate() {
            // By the entry, not by its place: the keyboard's focus stays on it when the order changes.
            let id = list_id(self.scope, &list.key).with(("row", &item.id));
            if side {
                let chosen = st.chosen.as_deref() == Some(item.id.as_str());
                let r = self.row(ui, id, item, st, chosen, true, out);
                if r.hovered() {
                    st.hovered = Some(item.id.clone());
                }
                if r.clicked() {
                    st.chosen = Some(item.id.clone());
                }
                continue;
            }
            if n > 0 {
                ui.separator();
            }
            let open = st.open.as_deref() == Some(item.id.as_str());
            let r = self.row(ui, id, item, st, open, false, out);
            if r.hovered() {
                st.hovered = Some(item.id.clone());
            }
            if r.clicked() || fold_asked(ui, r.id) == Some(!open) {
                st.open = if open { None } else { Some(item.id.clone()) };
            }
            if open {
                ui.scope_builder(UiBuilder::new().scope_id(id.with("open")), |ui| ui.indent("blocks", |ui| self.opened(ui, item, st, out)));
            }
        }
    }

    /// What stands under the row of the open entry: its blocks, and the way to rename it.
    fn opened(&mut self, ui: &mut egui::Ui, item: &Item, st: &mut State, out: &mut Vec<Command>) {
        ui.add_space(4.0);
        self.blocks(ui, &item.blocks, out);
        if let Some(rename) = &item.rename {
            let renaming = st.renaming.as_deref() == Some(item.id.as_str());
            if toggle_button(ui, renaming, &t!("kit.list.rename")).clicked() {
                st.renaming = if renaming { None } else { Some(item.id.clone()) };
            }
            if renaming {
                if !rename.hint.is_empty() {
                    ui.add(egui::Label::new(RichText::new(&rename.hint).small().color(muted(ui))).wrap());
                }
                let width = 280.0_f32.min(ui.available_width());
                let r = self.line(ui, &rename.key, &item.title, |t| egui::TextEdit::singleline(t).desired_width(width), out);
                r.accessible_name(t!("kit.list.rename"));
            }
        }
        ui.add_space(4.0);
    }

    /// `entries` (the rows, flat or in groups) on the left, the chosen entry beside them – or under them in a narrow
    /// window.
    fn detail(&mut self, ui: &mut egui::Ui, rows: &[&Item], st: &mut State, out: &mut Vec<Command>, entries: impl Fn(&mut Self, &mut egui::Ui, &mut State, &mut Vec<Command>)) {
        if !rows.iter().any(|i| Some(&i.id) == st.chosen.as_ref()) {
            st.chosen = rows.first().map(|i| i.id.clone());
        }
        let chosen = rows.iter().find(|i| Some(&i.id) == st.chosen.as_ref()).copied();
        let right = |this: &mut Self, ui: &mut egui::Ui, out: &mut Vec<Command>| match chosen {
            Some(item) => {
                match &item.rename {
                    // The title is the name field itself: it looks like the title until the mouse is over it.
                    Some(rename) => {
                        let width = ui.available_width();
                        let r = this.line(ui, &rename.key, &item.title, |t| egui::TextEdit::singleline(t).font(TextStyle::Heading).frame(egui::Frame::NONE).desired_width(width), out);
                        if r.hovered() || r.has_focus() {
                            let stroke = egui::Stroke::new(1.0, ui.visuals().widgets.hovered.bg_stroke.color);
                            ui.painter().rect_stroke(r.rect.expand(2.0), 3.0, stroke, egui::StrokeKind::Outside);
                        }
                        let tip = if rename.hint.is_empty() { t!("kit.list.rename.tip") } else { format!("{} – {}", t!("kit.list.rename.tip"), rename.hint) };
                        r.on_hover_text(tip).accessible_name(t!("kit.list.rename"));
                    }
                    None => {
                        ui.label(RichText::new(&item.title).heading().strong());
                    }
                }
                this.blocks(ui, &item.blocks, out);
            }
            None => {
                ui.label(RichText::new(t!("kit.list.choose")).color(muted(ui)));
            }
        };
        if ui.available_width() < SIDE_BY_SIDE {
            egui::ScrollArea::vertical().id_salt("kit.list.detail.rows").min_scrolled_height(260.0).max_height(260.0).show(ui, |ui| entries(self, ui, st, out));
            ui.separator();
            right(self, ui, out);
            return;
        }
        let width = (ui.available_width() * 0.36).clamp(220.0, 320.0);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(width);
                egui::ScrollArea::vertical().id_salt("kit.list.detail.rows").min_scrolled_height(520.0).max_height(520.0).show(ui, |ui| entries(self, ui, st, out));
            });
            ui.separator();
            // What is left of the width, so that long texts wrap instead of running out of the window.
            let rest = ui.available_width();
            ui.vertical(|ui| {
                ui.set_max_width(rest);
                right(self, ui, out);
            });
        });
    }

    /// One folding heading per group with its count – groups without an entry are left out. While filtering, every
    /// group with a match is open.
    fn groups(&mut self, ui: &mut egui::Ui, list: &List, rows: &[&Item], st: &mut State, side: bool, out: &mut Vec<Command>) {
        let filtering = !st.filter.trim().is_empty();
        for g in &list.groups {
            let mine: Vec<&Item> = rows.iter().filter(|i| i.group == g.id).copied().collect();
            if mine.is_empty() {
                continue;
            }
            let title = RichText::new(format!("{}  {}", g.label, mine.len())).color(accent(ui));
            let header = egui::CollapsingHeader::new(title).id_salt(("kit.list.group", &list.key, &g.id)).default_open(g.open);
            let header = if filtering { header.open(Some(true)) } else { header };
            let drawn = header.show(ui, |ui| self.rows(ui, list, &mine, st, side, out));
            answer_folding(ui, &drawn);
        }
        // Entries of no known group come last, under no heading.
        let rest: Vec<&Item> = rows.iter().filter(|i| !list.groups.iter().any(|g| g.id == i.group)).copied().collect();
        if !rest.is_empty() {
            self.rows(ui, list, &rest, st, side, out);
        }
    }

    /// One row: the state's shape, title and subtitle (compact: the state's text instead), tags, the row's button,
    /// the arrow – what does not fit beside the title stands under it. The whole row answers a click, Enter and Space; the button inside it gets its own.
    fn row(&mut self, ui: &mut egui::Ui, id: Id, item: &Item, st: &State, marked: bool, compact: bool, out: &mut Vec<Command>) -> egui::Response {
        let background = ui.painter().add(egui::Shape::Noop);
        let inner = ui.scope_builder(UiBuilder::new().scope_id(id).sense(Sense::click()), |ui| {
            ui.set_width(ui.available_width());
            let parts = Part::of(item, compact);
            let gap = ui.spacing().item_spacing.x;
            let taken = parts.iter().map(|p| p.width(ui) + gap).sum::<f32>();
            let mut left = 0.0;
            let mut beside = true;
            ui.horizontal(|ui| {
                let (shape, tone) = status(item);
                let r = part_of_row(status_line(ui, shape, tone, ""));
                left = r.rect.width() + gap;
                if !item.text.is_empty() {
                    r.on_hover_text(&item.text);
                }
                let below = if compact { &item.text } else { &item.subtitle };
                let title = text_width(ui, &item.title, TextStyle::Body).max(text_width(ui, below, TextStyle::Small)).min(TITLE);
                // A compact row has little beside its title, and the whole title stands in the entry next to it.
                beside = compact || title + taken + ARROW + gap <= ui.available_width();
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if !compact {
                        let (_, r) = ui.allocate_exact_size(egui::Vec2::splat(ARROW), Sense::hover());
                        egui::collapsing_header::paint_default_icon(ui, if marked { 1.0 } else { 0.0 }, &r);
                    }
                    if beside {
                        parts.iter().rev().for_each(|p| p.show(ui, item, out));
                    }
                    ui.with_layout(Layout::top_down(Align::Min), |ui| {
                        part_of_row(ui.add(egui::Label::new(RichText::new(&item.title).strong()).truncate().selectable(false)));
                        if !below.is_empty() {
                            part_of_row(ui.add(egui::Label::new(RichText::new(below).small().color(muted(ui))).truncate().selectable(false)));
                        }
                    });
                });
            });
            if !beside {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.add_space(left);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for p in &parts {
                            // egui wraps a button by itself, but no frame.
                            if ui.cursor().min.x > ui.max_rect().min.x + 1.0 && p.width(ui) > ui.available_size_before_wrap().x {
                                ui.end_row();
                            }
                            p.show(ui, item, out);
                        }
                    });
                });
            }
        });
        let r = inner.response;
        // With Detail one of several is chosen; without, the row folds its settings out.
        let role = if compact { Role::ListBoxOption } else { Role::DisclosureTriangle };
        r.widget_info(|| match compact {
            true => WidgetInfo::selected(role, ui.is_enabled(), marked, &item.title),
            false => WidgetInfo::labeled(role, ui.is_enabled(), &item.title),
        });
        if !compact {
            says_folding(ui, r.id, marked);
        }
        ui.ctx().accesskit_node_builder(r.id, |node| {
            if compact {
                node.set_selected(marked);
            }
            let more = spoken(item);
            if !more.is_empty() {
                node.set_description(more);
            }
        });
        let flash = st.flash.get(&item.id).map(|at| 1.0 - at.elapsed().as_secs_f32() / FLASH.as_secs_f32()).unwrap_or(0.0).max(0.0);
        let v = ui.visuals();
        let fill = if marked {
            chosen_fill(ui)
        } else if r.hovered() {
            v.widgets.hovered.weak_bg_fill
        } else {
            Color32::TRANSPARENT
        };
        // The mark is a frame that fades: on a tinted ground the grey text would be hard to read.
        let frame = egui::Stroke::new(1.5, accent(ui).gamma_multiply(flash));
        let radius = v.widgets.inactive.corner_radius;
        ui.painter().set(background, egui::epaint::RectShape::new(r.rect.expand2(egui::vec2(4.0, 2.0)), radius, fill, frame, egui::StrokeKind::Inside));
        if r.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        r
    }
}

#[cfg(test)]
mod tests {
    use egui::accesskit::Toggled;

    use super::*;
    use crate::page::{Block, Group, Page};
    use crate::ui::widgets::testing::{Screen, asks, click, key};
    use crate::ui::{bad, good, warn};

    fn item(id: &str, title: &str, group: &str, last: Option<f64>) -> Item {
        let order = last.map(|l| [("last".to_string(), l)].into()).unwrap_or_default();
        Item { id: id.into(), title: title.into(), subtitle: format!("{id}.exe"), group: group.into(), tags: vec!["16:9 left".into()], order, ..Item::default() }
    }

    fn list() -> List {
        List {
            key: "t".into(),
            groups: vec![Group { id: "active".into(), label: "Active".into(), open: true }, Group { id: "other".into(), label: "Others".into(), open: false }],
            items: vec![item("c", "Celeste", "other", Some(2.0)), item("r", "rayman", "active", None), item("a", "Anno", "other", Some(1.0)), item("b", "Balatro", "active", Some(3.0))],
            ..List::default()
        }
    }

    #[test]
    fn filter_and_sort() {
        let l = list();
        let titles = |v: Vec<usize>| v.into_iter().map(|i| l.items[i].title.clone()).collect::<Vec<_>>();
        assert_eq!(titles(arrange(&l, "", None, ACTIVE_FIRST)), ["Balatro", "rayman", "Anno", "Celeste"], "groups in order, then A–Z ignoring case");
        assert_eq!(titles(arrange(&l, "", None, A_TO_Z)), ["Anno", "Balatro", "Celeste", "rayman"]);
        assert_eq!(titles(arrange(&l, "", None, "last")), ["Anno", "Celeste", "Balatro", "rayman"], "smaller first, missing last");
        assert_eq!(titles(arrange(&l, "", Some("active"), A_TO_Z)), ["Balatro", "rayman"]);
        assert_eq!(titles(arrange(&l, "  CEL ", None, A_TO_Z)), ["Celeste"], "case and spaces do not matter");
        assert_eq!(titles(arrange(&l, "r.exe", None, A_TO_Z)), ["rayman"], "the subtitle counts");
        assert_eq!(titles(arrange(&l, "left nno", None, A_TO_Z)), ["Anno"], "every word, tags too");
        assert!(arrange(&l, "zzz", None, A_TO_Z).is_empty());
    }

    #[test]
    fn rows_stay_while_the_mouse_is_over_them() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(steady(&s(&["a", "b", "c"]), &s(&["c", "a", "d", "b"])), s(&["a", "b", "c", "d"]));
        assert_eq!(steady(&s(&["a", "b", "c"]), &s(&["c", "a"])), s(&["a", "c"]), "gone ones go at once");
    }

    /// One frame of a page with this list; what the user's input caused.
    fn draw(screen: &mut Screen, view: &mut PageView, list: &List, events: Vec<egui::Event>) -> Vec<Command> {
        let page = Page { blocks: vec![Block::List(list.clone())], ..Page::default() };
        let mut out = vec![];
        screen.draw(events, |ui| out = view.show(ui, &page));
        out
    }

    /// Tab until the widget with this name has the focus.
    fn tab_to(screen: &mut Screen, view: &mut PageView, list: &List, name: &str) {
        for _ in 0..40 {
            draw(screen, view, list, key(Key::Tab));
            draw(screen, view, list, vec![]);
            if screen.focused_name() == name {
                return;
            }
        }
        panic!("Tab does not reach {name:?}");
    }

    /// What a screen reader gets of a row, not of the text in it (a label carries its text as value).
    fn row<'a>(screen: &'a Screen, title: &str) -> &'a egui::accesskit::Node {
        screen.nodes().map(|(_, n)| n).find(|n| n.label() == Some(title)).unwrap_or_else(|| panic!("no {title:?}"))
    }

    /// The state of the list `t` on a page that is drawn straight into the window.
    fn state_id() -> Id {
        let mut window = None;
        Screen::default().draw(vec![], |ui| window = Some(ui.scope_id()));
        list_id(window, "t")
    }

    fn state(screen: &Screen) -> State {
        screen.ctx.data(|d| d.get_temp(state_id())).unwrap()
    }

    /// Without Detail a row unfolds with Enter and folds with Space, the focus stays on it – also when the order
    /// changes –, and its button works by itself.
    #[test]
    fn a_row_opens_with_the_keyboard() {
        let (mut screen, mut view, mut l) = (Screen::default(), PageView::default(), list());
        for i in &mut l.items {
            i.blocks = vec![Block::Text { text: format!("inside {}", i.id) }];
        }
        l.items[2].button = Some(Button { label: "Play".into(), action: "play.a".into() });
        draw(&mut screen, &mut view, &l, vec![]);
        let expanded = |screen: &Screen| row(screen, "Anno").is_expanded();
        assert_eq!((row(&screen, "Anno").role(), expanded(&screen)), (Role::DisclosureTriangle, Some(false)));
        assert_eq!(row(&screen, "Anno").description(), Some("a.exe, 16:9 left"));
        let again = screen.nodes().find(|(_, n)| ["Anno", "a.exe", "16:9 left"].iter().any(|t| n.value() == Some(t)) && !n.is_hidden());
        assert!(again.is_none(), "the texts in the row are not read a second time");

        tab_to(&mut screen, &mut view, &l, "Anno");
        assert!(draw(&mut screen, &mut view, &l, key(Key::Enter)).is_empty());
        draw(&mut screen, &mut view, &l, vec![]);
        assert_eq!((expanded(&screen), state(&screen).open.as_deref()), (Some(true), Some("a")));
        assert!(screen.spoken().contains(&"inside a".to_string()));

        // It becomes active and moves up, past the others.
        let place = |screen: &Screen, title: &str| row(screen, title).bounds().unwrap().y0;
        assert!(place(&screen, "Anno") > place(&screen, "Balatro"));
        l.items[2].group = "active".into();
        draw(&mut screen, &mut view, &l, vec![]);
        draw(&mut screen, &mut view, &l, vec![]);
        assert!(place(&screen, "Anno") < place(&screen, "Balatro"), "it moved");
        assert_eq!(screen.focused_name(), "Anno");
        draw(&mut screen, &mut view, &l, key(Key::Space));
        draw(&mut screen, &mut view, &l, vec![]);
        assert_eq!((expanded(&screen), state(&screen).open), (Some(false), None));

        // A screen reader opens and shuts it as well; asking twice changes nothing.
        use egui::accesskit::Action;
        for (action, want) in [(Action::Expand, true), (Action::Expand, true), (Action::Collapse, false), (Action::Collapse, false)] {
            for events in asks(&screen, "Anno", action) {
                draw(&mut screen, &mut view, &l, events);
            }
            assert_eq!(expanded(&screen), Some(want), "{action:?}");
        }

        tab_to(&mut screen, &mut view, &l, "Play");
        assert_eq!(screen.named("Play").description(), Some("Anno"), "whose button it is");
        let sent = draw(&mut screen, &mut view, &l, key(Key::Enter));
        assert_eq!(sent, [Command::Action { name: "play.a".into(), confirmed: false }]);
        assert_eq!(state(&screen).open, None, "the row itself was not meant");
    }

    /// An entry that changed its group is framed for a moment; the others are not, and on the first look none is.
    #[test]
    fn a_change_is_marked() {
        let (mut screen, mut view, mut l) = (Screen::default(), PageView::default(), list());
        let marks = |screen: &Screen| screen.shapes().iter().filter(|s| matches!(s, egui::Shape::Rect(r) if r.stroke.width == 1.5 && r.stroke.color.a() > 0)).count();
        draw(&mut screen, &mut view, &l, vec![]);
        assert_eq!(marks(&screen), 0);
        l.items[2].group = "active".into();
        draw(&mut screen, &mut view, &l, vec![]);
        assert_eq!(marks(&screen), 1);
    }

    /// The mouse: a click anywhere on the row, also on a tag.
    #[test]
    fn a_click_on_a_tag_opens_the_row() {
        let (mut screen, mut view, mut l) = (Screen::default(), PageView::default(), list());
        l.items.truncate(1);
        draw(&mut screen, &mut view, &l, vec![]);
        for events in click(screen.place("16:9 left").center()) {
            draw(&mut screen, &mut view, &l, events);
        }
        assert_eq!(state(&screen).open.as_deref(), Some("c"));
    }

    /// With Detail the rows are options of which one is chosen; Groups and Detail are buttons that are down or not.
    #[test]
    fn switches_and_rows_say_what_is_chosen() {
        let (mut screen, mut view, l) = (Screen::default(), PageView::default(), list());
        let (groups, detail) = (t!("kit.list.groups"), t!("kit.list.detail"));
        draw(&mut screen, &mut view, &l, vec![]);
        for name in [&groups, &detail] {
            assert_eq!((screen.named(name).role(), screen.named(name).toggled()), (Role::Button, Some(Toggled::False)));
            tab_to(&mut screen, &mut view, &l, name);
            draw(&mut screen, &mut view, &l, key(Key::Space));
            draw(&mut screen, &mut view, &l, vec![]);
            assert_eq!(screen.named(name).toggled(), Some(Toggled::True));
        }
        assert_eq!((state(&screen).grouped, state(&screen).side), (true, true));

        let chosen = |screen: &Screen| ["Balatro", "rayman"].map(|n| (row(screen, n).role(), row(screen, n).is_selected()));
        assert_eq!(chosen(&screen), [(Role::ListBoxOption, Some(true)), (Role::ListBoxOption, Some(false))]);
        tab_to(&mut screen, &mut view, &l, "rayman");
        draw(&mut screen, &mut view, &l, key(Key::Enter));
        draw(&mut screen, &mut view, &l, vec![]);
        assert_eq!(chosen(&screen).map(|c| c.1), [Some(false), Some(true)]);
        assert_eq!(state(&screen).chosen.as_deref(), Some("r"));
    }

    /// Everything in the bar above the rows has a name.
    #[test]
    fn filter_sort_and_add_have_names() {
        let (mut screen, mut view, mut l) = (Screen::default(), PageView::default(), list());
        l.add = Some(crate::page::Add { label: "Add".into(), blocks: vec![] });
        draw(&mut screen, &mut view, &l, vec![]);
        let role = |name: &str| screen.named(name).role();
        assert_eq!(role(&t!("kit.list.filter")), Role::TextInput);
        assert_eq!(role(&t!("kit.list.sort")), Role::ComboBox);
        assert_eq!((role("Add"), screen.named("Add").toggled()), (Role::Button, Some(Toggled::False)));
        assert_eq!(screen.named(&format!("{} 4", t!("kit.list.all"))).toggled(), Some(Toggled::True));

        let find = egui::Event::Key { key: Key::F, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::COMMAND };
        draw(&mut screen, &mut view, &l, vec![find]);
        draw(&mut screen, &mut view, &l, vec![]);
        assert_eq!(screen.focused_name(), t!("kit.list.filter"));
    }

    /// 7.4: another shape for every state, in its colour, and no sign among the letters.
    #[test]
    fn a_state_is_told_by_its_shape() {
        use egui::Shape as Painted;
        let cases = [(Health::Ok, "g", 0), (Health::Warn, "g", 4), (Health::Bad, "g", 3), (Health::Unknown, "g", 0), (Health::Unknown, "", 0)];
        for (health, group, corners) in cases {
            let (mut screen, mut color) = (Screen::default(), Color32::PLACEHOLDER);
            let mut one = item("x", "X", group, None);
            one.state = health;
            draw(&mut screen, &mut PageView::default(), &List { key: "t".into(), items: vec![one], ..List::default() }, vec![]);
            let shapes = screen.shapes();
            assert!(!screen.texts().iter().any(|(t, _)| t.contains(['●', '○'])));
            screen.draw(vec![], |ui| {
                color = match health {
                    Health::Ok => good(ui),
                    Health::Warn => warn(ui),
                    Health::Bad => bad(ui),
                    Health::Unknown => muted(ui),
                }
            });
            let ring = health == Health::Unknown && !group.is_empty();
            let found = shapes.iter().any(|s| match s {
                Painted::Circle(c) if ring => c.fill == Color32::TRANSPARENT && c.stroke.color == color,
                Painted::Circle(c) => corners == 0 && c.fill == color,
                Painted::Path(p) => corners > 0 && p.points.len() == corners && p.fill == color,
                _ => false,
            });
            assert!(found, "{health:?} in group {group:?}");
        }
    }

    /// A row in a window at 200 % (a narrow one, for egui): the title can be read, nothing lies over something else or
    /// outside the row, and the button works. With enough room all of it is on one line.
    #[test]
    fn a_narrow_row_keeps_its_title() {
        let mut full = item("r", "Rayman Legends", "", None);
        full.tags = vec!["Desktop".into(), "Start menu".into()];
        full.button = Some(Button { label: "▶ Über Steam starten".into(), action: "play.r".into() });
        full.note = "vor 2 Tagen".into();
        full.picture = Some(Picture { frame: [16, 9], rect: [0, 0, 8, 9] });
        let mut shortcut = item("s", "Rayman Legends", "", None);
        shortcut.tags.truncate(1);
        shortcut.button = full.button.clone();
        let l = List { key: "t".into(), items: vec![full, shortcut], ..List::default() };
        for width in [170.0, 240.0, 300.0, 420.0, 900.0] {
            let (mut screen, mut view) = (Screen::wide(width), PageView::default());
            draw(&mut screen, &mut view, &l, vec![]);
            draw(&mut screen, &mut view, &l, vec![]);
            let rows: Vec<egui::Rect> = screen.places_of(Role::DisclosureTriangle);
            assert_eq!(rows.len(), 2);
            let texts: Vec<_> = screen.shapes().into_iter().filter_map(|s| if let egui::Shape::Text(t) = s { Some((t.galley.text().to_string(), t.galley.elided, t.visual_bounding_rect())) } else { None }).collect();
            for row in &rows {
                assert!(row.min.x >= 0.0 && row.max.x <= width, "{width}: {row:?}");
                let mine: Vec<_> = texts.iter().filter(|t| row.y_range().contains(t.2.center().y)).collect();
                let title = mine.iter().find(|t| t.0 == "Rayman Legends").expect("the title");
                assert!(!title.1, "{width}: the title is cut off");
                for (i, a) in mine.iter().enumerate() {
                    assert!(row.contains_rect(a.2), "{width}: {a:?} is outside {row:?}");
                    assert!(mine[i + 1..].iter().all(|b| !a.2.intersects(b.2)), "{width}: something lies over {a:?}");
                }
            }
            assert!(!rows[0].intersects(rows[1]), "{width}");
            let button = screen.places_of(Role::Button).into_iter().filter(|r| rows[0].contains_rect(*r)).next_back().expect("the button in the row");
            assert_eq!(rows[0].height() < 45.0, width == 900.0, "{width}: {rows:?}");
            let sent: Vec<Command> = click(button.center()).into_iter().flat_map(|events| draw(&mut screen, &mut view, &l, events)).collect();
            assert_eq!(sent, [Command::Action { name: "play.r".into(), confirmed: false }], "{width}");
        }
    }

    /// An empty field on a light page can be seen, also on the white ground under the add button.
    #[test]
    fn a_field_has_an_edge_on_a_light_page() {
        let mut l = list();
        l.add = Some(crate::page::Add { label: "Add".into(), blocks: vec![Block::Entry { label: "Name in Steam".into(), key: "name".into(), value: String::new(), secret: false }] });
        for (theme, edges) in [("light", 2), ("dark", 0)] {
            let (mut screen, mut view) = (Screen::default(), PageView::default());
            crate::ui::theme(&screen.ctx, theme, 1.0);
            screen.ctx.data_mut(|d| d.insert_temp(state_id(), State { adding: true, ..State::default() }));
            draw(&mut screen, &mut view, &l, vec![]);
            let fields = screen.places_of(Role::TextInput);
            assert_eq!(fields.len(), 2, "the filter and the one under Add");
            let edged = |field: &egui::Rect| screen.shapes().iter().any(|s| matches!(s, egui::Shape::Rect(r) if r.rect.center().distance(field.center()) < 2.0 && (r.rect.width() - field.width()).abs() < 3.0 && r.stroke.width == 1.0 && r.stroke.color.a() == 255));
            assert_eq!(fields.iter().filter(|f| edged(f)).count(), edges, "{theme}");
        }
    }

    /// One frame of a program's page, drawn as the windows do: under the program's id.
    fn draw_of(screen: &mut Screen, view: &mut PageView, program: &str, blocks: &[Block], events: Vec<egui::Event>) {
        let page = Page { blocks: blocks.to_vec(), ..Page::default() };
        screen.draw(events, |ui| assert_eq!(ui.push_id(program, |ui| view.show(ui, &page)).inner, []));
    }

    fn click_on(screen: &mut Screen, view: &mut PageView, program: &str, blocks: &[Block], name: &str) {
        let at = screen.nodes().map(|(_, n)| n).find(|n| n.label() == Some(name)).and_then(|n| n.bounds()).unwrap_or_else(|| panic!("no {name:?}"));
        for events in click(egui::pos2((at.x0 + at.x1) as f32 / 2.0, (at.y0 + at.y1) as f32 / 2.0)) {
            draw_of(screen, view, program, blocks, events);
        }
        draw_of(screen, view, program, blocks, vec![]);
    }

    fn filter_for(screen: &mut Screen, view: &mut PageView, program: &str, blocks: &[Block], text: &str) {
        let find = egui::Event::Key { key: Key::F, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::COMMAND };
        draw_of(screen, view, program, blocks, vec![find]);
        draw_of(screen, view, program, blocks, vec![egui::Event::Text(text.into())]);
        draw_of(screen, view, program, blocks, vec![]);
    }

    /// The list with something inside every entry.
    fn filled() -> List {
        let mut l = list();
        for i in &mut l.items {
            i.blocks = vec![Block::Text { text: format!("inside {}", i.id) }];
        }
        l
    }

    fn section(title: &str, tab: &str, blocks: Vec<Block>) -> Block {
        Block::Section { title: title.into(), blocks, open: true, tab: tab.into() }
    }

    fn says(screen: &Screen, text: &str) -> bool {
        screen.spoken().iter().any(|s| s == text)
    }

    fn tall() -> Screen {
        let mut screen = Screen::default();
        screen.size.y = 1200.0;
        screen
    }

    /// What the filter field holds.
    fn filter(screen: &Screen) -> String {
        screen.node(Role::TextInput).value().unwrap_or_default().to_string()
    }

    /// Two programs whose lists have the same key, shown in turn by one window: each keeps its own filter, open entry
    /// and place on its `screen` block, and the focus does not go over from one to the other.
    #[test]
    fn programs_with_the_same_key_share_nothing() {
        use crate::page::{Area, Look, Screen as Picture};
        let area = |item: &str| Area { rect: [0, 0, 100, 100], label: format!("place of {item}"), text: String::new(), look: Look::Chosen, item: item.into() };
        let picture = Picture { list: "t".into(), size: [200, 100], areas: vec![area("a"), area("r")], ..Picture::default() };
        let page = [section("Places", "", vec![Block::Screen(picture)]), section("Games", "", vec![Block::List(filled())])];
        let (mut screen, mut view) = (tall(), PageView::default());
        let shown = |screen: &Screen| (filter(screen), ["a", "r"].map(|i| says(screen, &format!("inside {i}"))), screen.node(Role::Image).description().map(str::to_string));

        draw_of(&mut screen, &mut view, "one", &page, vec![]);
        click_on(&mut screen, &mut view, "one", &page, "Anno");
        filter_for(&mut screen, &mut view, "one", &page, "ann");
        draw_of(&mut screen, &mut view, "one", &page, vec![egui::Event::PointerGone]);
        draw_of(&mut screen, &mut view, "one", &page, vec![]);
        let one = ("ann".to_string(), [true, false], Some("place of a".to_string()));
        assert_eq!(shown(&screen), one);

        view.leave();
        draw_of(&mut screen, &mut view, "two", &page, vec![]);
        draw_of(&mut screen, &mut view, "two", &page, vec![egui::Event::Text("x".into())]);
        draw_of(&mut screen, &mut view, "two", &page, vec![]);
        assert_eq!(shown(&screen), (String::new(), [false, false], None), "nothing came over, nor the typing");
        click_on(&mut screen, &mut view, "two", &page, "rayman");
        filter_for(&mut screen, &mut view, "two", &page, "ray");
        draw_of(&mut screen, &mut view, "two", &page, vec![egui::Event::PointerGone]);
        draw_of(&mut screen, &mut view, "two", &page, vec![]);
        let two = ("ray".to_string(), [false, true], Some("place of r".to_string()));
        assert_eq!(shown(&screen), two);

        for (program, want) in [("one", &one), ("two", &two)] {
            view.leave();
            draw_of(&mut screen, &mut view, program, &page, vec![]);
            draw_of(&mut screen, &mut view, program, &page, vec![]);
            assert_eq!(&shown(&screen), want, "{program}");
        }
    }

    /// The filter and its focus, the open entry and an unfolded group stay when a pushed page has another block above the
    /// list (its section then has another place), when the section is folded, in another tab, and with another program's
    /// page in between.
    #[test]
    fn the_state_stays_with_the_list() {
        let news = || Block::Text { text: "news".into() };
        let games = |above: Vec<Block>| section("Games", "", above.into_iter().chain([Block::List(filled())]).collect());
        let info = || section("Info", "info", vec![Block::Text { text: "in info".into() }]);
        let plain = [games(vec![])];
        let tabbed = [section("Home", "home", vec![games(vec![])]), info()];
        for (tabs, page, more) in [
            (false, &plain[..], &[news(), games(vec![news()])][..]),
            (true, &tabbed[..], &[news(), section("Home", "home", vec![news(), games(vec![news()])]), info()][..]),
        ] {
            let (mut screen, mut view) = (tall(), PageView::default());
            let (s, v) = (&mut screen, &mut view);
            draw_of(s, v, "one", page, vec![]);
            click_on(s, v, "one", page, &t!("kit.list.groups"));
            assert!(!says(s, "Anno"), "its group is folded at first");
            click_on(s, v, "one", page, "Others  2");
            click_on(s, v, "one", page, "Anno");
            // The group must be open by itself, not because of the filter: that comes after.
            let kept = |s: &Screen, text: &str, when: &str| {
                assert!(says(s, "Celeste") == text.is_empty() && says(s, "inside a"), "tabs {tabs}, {when}: {:?}", s.spoken());
                assert_eq!(filter(s), text, "tabs {tabs}, {when}");
            };
            for text in ["", "ann"] {
                if !text.is_empty() {
                    filter_for(s, v, "one", page, text);
                }
                kept(s, text, "at first");
                for (blocks, when) in [(more, "a block above"), (page, "gone again")] {
                    draw_of(s, v, "one", blocks, vec![]);
                    kept(s, text, when);
                    if !text.is_empty() {
                        assert_eq!(s.focused_name(), t!("kit.list.filter"), "tabs {tabs}, {when}");
                    }
                }
                let [hide, show] = if tabs { ["Info", "Home"] } else { ["Games", "Games"] };
                for (name, shown) in [(hide, false), (show, true)] {
                    click_on(s, v, "one", page, name);
                    // The section takes a moment to fold.
                    (0..10).for_each(|_| draw_of(s, v, "one", page, vec![]));
                    assert_eq!(says(s, "inside a"), shown, "tabs {tabs}, {name}");
                }
                kept(s, text, "hidden and shown");
                v.leave();
                draw_of(s, v, "two", page, vec![]);
                assert!(!says(s, "inside a") && filter(s).is_empty());
                v.leave();
                draw_of(s, v, "one", page, vec![]);
                kept(s, text, "another program in between");
            }
        }
    }

    /// All four ways (Groups and Detail on or off) draw, with and without entries, in a window that is wide and one
    /// that is narrow.
    #[test]
    fn every_way_is_drawn() {
        let ctx = egui::Context::default();
        let mut l = list();
        l.items[1].blocks = vec![crate::page::Block::Text { text: "inside".into() }];
        l.items[1].picture = Some(crate::page::Picture { frame: [16, 9], rect: [0, 0, 8, 9] });
        l.items[1].note = "yesterday".into();
        l.items[1].rename = Some(crate::page::Rename { key: "games.1.name".into(), hint: "Recognised by r.exe".into() });
        l.add = Some(crate::page::Add { label: "+".into(), blocks: vec![] });
        for (grouped, side) in [(false, false), (true, false), (false, true), (true, true)] {
            for width in [900.0, 400.0] {
                for items in [l.items.clone(), vec![]] {
                    let mut st = State { grouped, side, open: Some("r".into()), chosen: Some("r".into()), renaming: Some("r".into()), adding: true, ..State::default() };
                    let page = crate::page::Page { blocks: vec![crate::page::Block::List(List { items, ..l.clone() })], ..crate::page::Page::default() };
                    let mut pv = PageView::default();
                    let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 800.0))), ..Default::default() };
                    let mut commands = vec![];
                    ctx.run_ui(input, |ui| {
                        ui.data_mut(|d| d.insert_temp(state_id(), std::mem::take(&mut st)));
                        commands = pv.show(ui, &page);
                    })
                    .textures_delta
                    .clear();
                    assert!(commands.is_empty(), "{grouped} {side} {width}: nothing was clicked");
                }
            }
        }
    }

    /// With Detail on, the list keeps its height even when the page above it already fills the window – it used to
    /// shrink to what was left of the window (two rows), although the page itself scrolls.
    #[test]
    fn the_side_list_keeps_its_height_low_on_the_page() {
        let ctx = egui::Context::default();
        let mut l = list();
        l.items = (0..20).map(|i| item(&format!("g{i}"), &format!("Game {i:02}"), "active", None)).collect();
        let page = crate::page::Page { blocks: vec![crate::page::Block::List(l)], ..crate::page::Page::default() };
        for width in [900.0, 400.0] {
            let mut st = State { side: true, ..State::default() };
            let mut pv = PageView::default();
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 2000.0))), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| {
                // What a page low in a scrolling window has left: hardly any height, though all of it can be seen.
                ui.allocate_ui(egui::vec2(width, 40.0), |ui| {
                    ui.data_mut(|d| d.insert_temp(list_id(Some(ui.scope_id()), "t"), std::mem::take(&mut st)));
                    pv.show(ui, &page)
                });
            });
            out.textures_delta.clear();
            let clip = out
                .shapes
                .iter()
                .find(|c| matches!(&c.shape, egui::Shape::Text(t) if t.galley.text() == "Game 00"))
                .map(|c| c.clip_rect.height())
                .expect("the first row is drawn");
            let want = if width > 500.0 { 500.0 } else { 250.0 };
            assert!(clip >= want, "{width}: the rows are shown {clip} high");
        }
    }
}
