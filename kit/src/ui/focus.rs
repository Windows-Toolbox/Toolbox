//! Use by keyboard: the frame around the focused widget, and a page that scrolls along with the focus.

use std::sync::Arc;

use egui::{Id, Key, Rect, Stroke, StrokeKind};

use super::accent;

/// The focus frame: this thick, this far outside the widget (points).
const FRAME: f32 = 2.0;
const GAP: f32 = 2.0;

/// How the focus came to where it is.
#[derive(Clone, Copy, Default)]
struct Keys {
    focus: Option<Id>,
    /// The pass in which Tab or an arrow was last pressed; `None` after a click.
    pressed: Option<u64>,
    /// The last thing that moved the focus was such a key – not a click.
    used: bool,
}

/// Follows keys and focus. Called from several places, at least once per pass; a second call changes nothing.
/// Returns whether the focus is being moved by keyboard, and whether the frame is to be seen.
fn watch(ctx: &egui::Context) -> (bool, bool) {
    const NAVIGATION: [Key; 5] = [Key::Tab, Key::ArrowUp, Key::ArrowDown, Key::ArrowLeft, Key::ArrowRight];
    let slot = Id::unique("kit.focus.keys");
    let now = ctx.cumulative_pass_nr();
    let focus = ctx.memory(|m| m.focused());
    let (key, press) = ctx.input(|i| (NAVIGATION.iter().any(|&k| i.key_pressed(k)), i.pointer.any_pressed()));
    ctx.data_mut(|d| {
        let keys = d.get_temp_mut_or_default::<Keys>(slot);
        if press {
            (keys.pressed, keys.used) = (None, false);
        } else if key {
            keys.pressed = Some(now);
        }
        // egui moves the focus up to two passes after the key. Only a key that moves it counts: an arrow inside a
        // text field is typing.
        let moving = keys.pressed.is_some_and(|p| now <= p + 2);
        if keys.focus != focus {
            keys.focus = focus;
            keys.used |= moving;
        }
        (moving, keys.used)
    })
}

/// Shows where the focus is while the window is used by keyboard: a frame in the accent around the focused widget,
/// gone with the next click. Call it whenever it suits, it registers itself once per context.
pub fn focus_frame(ctx: &egui::Context) {
    let slot = Id::unique("kit.focus.frame");
    if !ctx.data_mut(|d| std::mem::replace(d.get_temp_mut_or_default::<bool>(slot), true)) {
        ctx.on_end_pass("kit.focus_frame", Arc::new(|ui| draw_frame(ui)));
    }
}

fn draw_frame(ui: &egui::Ui) {
    let ctx = ui.ctx();
    let (_, used) = watch(ctx);
    let Some(widget) = ctx.memory(|m| m.focused()).filter(|_| used).and_then(|id| ctx.read_response(id)) else { return };
    // `interact_rect` is what is left of the widget inside its scroll area.
    let (rect, seen) = (widget.rect, widget.interact_rect);
    if !(rect.is_finite() && seen.is_positive()) {
        return;
    }
    // Where the scroll area cuts the widget off, it cuts the frame off too; elsewhere the frame may stand over.
    let over = |whole: f32, cut: f32, out: f32| if (whole - cut).abs() < 0.5 { whole + out } else { cut };
    let out = GAP + FRAME + 1.0;
    let clip = Rect::from_min_max(
        egui::pos2(over(rect.min.x, seen.min.x, -out), over(rect.min.y, seen.min.y, -out)),
        egui::pos2(over(rect.max.x, seen.max.x, out), over(rect.max.y, seen.max.y, out)),
    );
    // On the widget's own layer: a dialog over it hides the frame as well.
    let painter = ctx.layer_painter(widget.layer_id).with_clip_rect(clip);
    painter.rect_stroke(rect.expand(GAP), 5.0 + GAP, Stroke::new(FRAME, accent(ui)), StrokeKind::Outside);
}

/// `page_scroll` on its way to the focused widget.
#[derive(Clone, Copy, Default)]
struct Follow {
    focus: Option<Id>,
    /// 0: nothing to do; else the passes since the focus moved, as long as the widget is hidden.
    step: u8,
}

impl Follow {
    /// First the page scrolls to the widget, and that is usually all. If it is still hidden, a scroll area of its
    /// own on the page hides it: that one scrolls next, then the page again – it knows the way only while the
    /// inner area is in sight. One round takes four passes, because egui scrolls one pass later.
    const ROUND: u8 = 4;
    const PAGE: u8 = 1;
    const INNER: u8 = 3;
    const ROUNDS: u8 = 3;

    /// Before the page is drawn: the request a screen reader makes. The widget answers it while it is drawn, so
    /// the innermost scroll area around it scrolls; from outside only the page itself could be moved.
    fn before(self, ctx: &egui::Context) {
        use egui::accesskit::{Action, ActionRequest, TreeId};
        if let Some(id) = self.focus.filter(|_| self.step % Self::ROUND == Self::INNER) {
            let request = ActionRequest { action: Action::ScrollIntoView, target_tree: TreeId::ROOT, target_node: id.accesskit_id(), data: None };
            ctx.input_mut(|i| i.events.push(egui::Event::AccessKitActionRequest(request)));
        }
    }

    /// After the page was drawn (`ui`: its content).
    fn after(&mut self, ui: &egui::Ui) {
        let ctx = ui.ctx();
        let (moving, _) = watch(ctx);
        let focus = ctx.memory(|m| m.focused());
        if focus != self.focus {
            let ours = moving && focus.is_some_and(|id| stands_in(ui, id));
            *self = Self { focus, step: ours as u8 };
        }
        if self.step == 0 {
            return;
        }
        let Some(rect) = focus.and_then(|id| cut_off(ctx, id)).filter(|_| self.step <= Self::ROUND * Self::ROUNDS) else {
            self.step = 0;
            return;
        };
        if self.step % Self::ROUND == Self::PAGE {
            ui.scroll_to_rect_animation(rect, None, egui::style::ScrollAnimation::none());
        }
        self.step += 1;
        ctx.request_repaint();
    }
}

/// The vertical scroll area around a page. When Tab or an arrow moves the focus to a widget that is not (fully) in
/// sight, the page scrolls there – also inside a scroll area of its own on the page. It stays where it is when
/// the focus does not move, and after a click.
pub fn page_scroll<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let slot = ui.make_persistent_id("kit.page_scroll");
    egui::ScrollArea::vertical()
        .auto_shrink(false)
        .show(ui, |ui| {
            let ctx = ui.ctx().clone();
            let mut follow = ctx.data(|d| d.get_temp::<Follow>(slot)).unwrap_or_default();
            follow.before(&ctx);
            let inner = add(ui);
            follow.after(ui);
            ctx.data_mut(|d| d.insert_temp(slot, follow));
            inner
        })
        .inner
}

/// Is the widget part of what was drawn in `ui` – and not beside it, or in a menu over it?
fn stands_in(ui: &egui::Ui, id: Id) -> bool {
    let ctx = ui.ctx();
    let same_layer = ctx.read_response(id).is_some_and(|w| w.layer_id == ui.layer_id());
    let parents = std::iter::successors(Some(id), |&id| ctx.read_response(id).map(|w| w.parent_id()));
    same_layer && parents.take(100).any(|id| id == ui.unique_id())
}

/// The widget's place if a scroll area hides it or a part of it (above or below).
fn cut_off(ctx: &egui::Context, id: Id) -> Option<Rect> {
    let widget = ctx.read_response(id).filter(|w| w.rect.is_finite())?;
    (widget.interact_rect.height() < widget.rect.height() - 0.5).then_some(widget.rect)
}

#[cfg(test)]
mod tests {
    use egui::{Event, Shape};

    use super::super::widgets::testing::{Screen, click, key, shift_tab};
    use super::*;

    /// The focus frame among what was painted.
    fn frame_of(screen: &Screen) -> Option<Rect> {
        let frames: Vec<_> = screen.shapes().into_iter().filter_map(|s| match s {
            Shape::Rect(r) if r.stroke.width == FRAME && r.stroke_kind == StrokeKind::Outside => Some(r.rect),
            _ => None,
        }).collect();
        assert!(frames.len() <= 1, "registered once, drawn once");
        frames.first().copied()
    }

    #[test]
    fn the_frame_comes_with_tab_and_goes_with_a_click() {
        let mut screen = Screen::default();
        let mut text = String::from("text");
        let mut draw = |screen: &mut Screen, events: Vec<Event>| {
            screen.draw(events, |ui| {
                focus_frame(ui.ctx());
                let _ = ui.button("One");
                let _ = ui.button("Two");
                ui.text_edit_singleline(&mut text);
            });
        };
        draw(&mut screen, vec![]);
        assert_eq!(frame_of(&screen), None);
        draw(&mut screen, key(Key::Tab));
        draw(&mut screen, vec![]);
        assert_eq!(screen.focused_name(), "One");
        assert_eq!(frame_of(&screen), Some(screen.place("One").expand(GAP)));
        // An arrow moves it too.
        draw(&mut screen, key(Key::ArrowDown));
        draw(&mut screen, vec![]);
        assert_eq!(screen.focused_name(), "Two");
        assert_eq!(frame_of(&screen), Some(screen.place("Two").expand(GAP)));

        // A click into the text field gives it the focus, without a frame; an arrow in the text brings none.
        let field = screen.place_of(egui::Role::TextInput);
        for events in click(field.center()) {
            draw(&mut screen, events);
        }
        draw(&mut screen, key(Key::ArrowLeft));
        draw(&mut screen, vec![]);
        assert!(screen.ctx.memory(|m| m.focused()).is_some(), "the field has the focus");
        assert_eq!(frame_of(&screen), None);

        // Back to the keyboard.
        draw(&mut screen, shift_tab());
        draw(&mut screen, vec![]);
        draw(&mut screen, vec![]);
        assert_eq!(screen.focused_name(), "Two");
        assert!(frame_of(&screen).is_some());
    }

    const VIEW: Rect = Rect { min: egui::pos2(0.0, 0.0), max: egui::pos2(300.0, 200.0) };

    /// A page of 40 buttons in a small view, a button below the view that is not part of the page.
    /// Returns the buttons' ids.
    fn page(screen: &mut Screen, events: Vec<Event>) -> Vec<Id> {
        let mut ids = vec![];
        screen.draw(events, |ui| {
            ui.scope_builder(egui::UiBuilder::new().max_rect(VIEW), |ui| {
                ids = page_scroll(ui, |ui| (0..40).map(|i| ui.button(format!("B{i}")).id).collect());
            });
            ui.put(Rect::from_min_size(egui::pos2(10.0, 300.0), egui::vec2(80.0, 20.0)), egui::Button::new("Foot"));
        });
        ids
    }

    fn settle(screen: &mut Screen) {
        for _ in 0..8 {
            page(screen, vec![]);
        }
    }

    #[test]
    fn tab_scrolls_the_focused_widget_into_view() {
        let mut screen = Screen::default();
        settle(&mut screen);
        let top = screen.place("B0").min.y;
        page(&mut screen, key(Key::Tab));
        settle(&mut screen);
        assert_eq!(screen.place("B0").min.y, top, "in sight already: nothing moves");
        for _ in 0..20 {
            page(&mut screen, key(Key::Tab));
        }
        settle(&mut screen);
        assert_eq!(screen.focused_name(), "B20");
        assert!(VIEW.contains_rect(screen.place("B20")), "{:?}", screen.place("B20"));

        // The focus stands still: the wheel moves the page away from it, and it stays there.
        page(&mut screen, vec![Event::PointerMoved(VIEW.center())]);
        page(&mut screen, vec![Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, 2000.0), modifiers: Default::default(), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel }]);
        for _ in 0..30 {
            page(&mut screen, vec![]);
        }
        assert_eq!((screen.focused_name().as_str(), screen.place("B0").min.y), ("B20", top));

        // Shift+Tab goes on from there, back into view.
        page(&mut screen, shift_tab());
        settle(&mut screen);
        assert_eq!(screen.focused_name(), "B19");
        assert!(VIEW.contains_rect(screen.place("B19")));
    }

    #[test]
    fn a_click_does_not_scroll() {
        let mut screen = Screen::default();
        settle(&mut screen);
        // The last button in sight, cut off by the edge: clicked, and given the focus as a text field would be.
        let cut = (0..40).find(|i| screen.place(&format!("B{i}")).max.y > VIEW.max.y).unwrap();
        let name = format!("B{cut}");
        let place = screen.place(&name);
        assert!(place.min.y < VIEW.max.y - 2.0, "the test needs a button that is half in sight: {place:?}");
        for events in click(egui::pos2(place.center().x, place.min.y + 1.0)) {
            page(&mut screen, events);
        }
        let id = page(&mut screen, vec![])[cut];
        screen.ctx.memory_mut(|m| m.request_focus(id));
        settle(&mut screen);
        assert_eq!(screen.focused_name(), name);
        assert_eq!(screen.place(&name), place);
    }

    /// The focus on something beside the page leaves the page alone.
    #[test]
    fn a_widget_beside_the_page_does_not_scroll_it() {
        let mut screen = Screen::default();
        settle(&mut screen);
        let top = screen.place("B0").min.y;
        page(&mut screen, shift_tab());
        settle(&mut screen);
        assert_eq!(screen.focused_name(), "Foot");
        assert_eq!(screen.place("B0").min.y, top);
    }

    /// A list with a scroll area of its own, itself below the edge of the page: both scroll.
    #[test]
    fn an_inner_scroll_area_scrolls_too() {
        let mut screen = Screen::default();
        let draw = |screen: &mut Screen, events: Vec<Event>| {
            screen.draw(events, |ui| {
                ui.scope_builder(egui::UiBuilder::new().max_rect(VIEW), |ui| {
                    page_scroll(ui, |ui| {
                        let _ = ui.button("Top");
                        ui.add_space(400.0);
                        egui::ScrollArea::vertical().id_salt("inner").max_height(100.0).min_scrolled_height(100.0).show(ui, |ui| {
                            (0..30).for_each(|i| { let _ = ui.button(format!("B{i}")); });
                        });
                        ui.add_space(400.0);
                    });
                });
            });
        };
        draw(&mut screen, vec![]);
        for _ in 0..21 {
            draw(&mut screen, key(Key::Tab));
        }
        for _ in 0..12 {
            draw(&mut screen, vec![]);
        }
        assert_eq!(screen.focused_name(), "B19");
        let seen = screen.ctx.memory(|m| m.focused()).and_then(|id| screen.ctx.read_response(id)).unwrap();
        assert!(VIEW.contains_rect(seen.rect), "{:?}", seen.rect);
        assert_eq!(seen.interact_rect.height(), seen.rect.height(), "nothing cuts it off");
    }
}
