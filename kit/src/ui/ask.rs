//! A question the user answers before something happens: a dialog with Cancel and one other button.

use std::sync::Arc;

use egui::{Align, Color32, Id, Layout, RichText, TextStyle};

use super::{Rank, button};
use crate::t;

/// How wide the dialog is (points), if the window is not narrower.
const WIDTH: f32 = 400.0;

/// What `ask` asks. `yes` names the button that does it ("Remove"), not just "Yes"; `danger` makes it red.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub title: String,
    pub text: String,
    pub yes: String,
    pub danger: bool,
}

/// The open question, remembered between two passes.
#[derive(Clone, Copy)]
struct Open {
    question: Id,
    /// The last pass it was drawn in: a gap means it was closed in between.
    pass: u64,
    /// Cancel has been given the focus.
    focused: bool,
    /// What had the focus before – the button that asks, if it was pressed by keyboard. It gets it back.
    back: Option<Id>,
}

/// Draws the question over the window; call it in every frame until it answers. `None`: still open. Cancel has the
/// focus at first; Esc and a click outside mean no. Until the answer nothing behind it can be clicked or reached
/// with Tab; after it the focus is where it was before.
pub fn ask(ctx: &egui::Context, q: &Question) -> Option<bool> {
    let slot = Id::unique("kit.ask");
    let question = Id::unique(("kit.ask", &q.title, &q.text));
    let pass = ctx.cumulative_pass_nr();
    let before = ctx.data(|d| d.get_temp::<Option<Open>>(slot)).flatten().filter(|o| o.question == question && o.pass + 1 >= pass);
    let mut open = before.unwrap_or_else(|| Open { question, pass, focused: false, back: ctx.memory(|m| m.focused()) });
    open.pass = pass;

    let area = egui::Modal::default_area(question).accessible_name(&q.title);
    let frame = egui::Frame::popup(&ctx.global_style()).inner_margin(16.0);
    let shown = egui::Modal::new(question).area(area).frame(frame).show(ctx, |ui| {
        ui.set_width(WIDTH.min(ctx.content_rect().width() - 64.0));
        ui.label(RichText::new(&q.title).heading());
        ui.add_space(4.0);
        ui.label(&q.text);
        ui.add_space(10.0);
        // From right to left, so that both stand at the right edge: the button that does it is the outer one. In a
        // window too narrow for that, one below the other.
        let no = t!("kit.cancel");
        let beside = button_width(ui, &q.yes) + ui.spacing().item_spacing.x + button_width(ui, &no) <= ui.available_width();
        let layout = if beside { Layout::right_to_left(Align::Center) } else { Layout::top_down(Align::Max) };
        ui.with_layout(layout, |ui| {
            let yes = button(ui, &q.yes, if q.danger { Rank::Danger } else { Rank::Primary });
            let cancel = button(ui, &no, Rank::Plain);
            if !open.focused && cancel.enabled() {
                cancel.request_focus();
                open.focused = true;
            } else if !open.focused {
                // egui measures a new dialog in a first pass, unseen and without a focus. Draw this frame again,
                // so that there is none in which the window still reacts.
                ctx.request_discard("kit.ask: a new dialog");
            }
            if yes.clicked() { Some(true) } else { cancel.clicked().then_some(false) }
        })
        .inner
    });

    let mut answer = shown.inner;
    if answer.is_none() && shown.should_close() {
        answer = Some(false);
    }
    // The click or the key that brought the question up is not its answer.
    if before.is_none() {
        answer = None;
    }
    if let Some(back) = open.back.filter(|_| answer.is_some()) {
        give_back(ctx, back);
    }
    ctx.data_mut(|d| d.insert_temp(slot, answer.is_none().then_some(open)));
    answer
}

/// Gives the focus back to `widget`. For one more pass egui takes it away from everything that was behind the dialog, so
/// that is done at the end of the next one.
fn give_back(ctx: &egui::Context, widget: Id) {
    let (slot, registered) = (Id::unique("kit.ask.back"), Id::unique("kit.ask.back.registered"));
    let next = ctx.cumulative_pass_nr() + 1;
    ctx.data_mut(|d| d.insert_temp(slot, Some((widget, next))));
    // The dialog's button is gone, but would keep it for that pass.
    ctx.memory_mut(|m| m.focused().into_iter().for_each(|id| m.surrender_focus(id)));
    ctx.request_repaint();
    if !ctx.data_mut(|d| std::mem::replace(d.get_temp_mut_or_default::<bool>(registered), true)) {
        ctx.on_end_pass("kit.ask", Arc::new(move |ui| {
            let ctx = ui.ctx();
            let Some((widget, pass)) = ctx.data(|d| d.get_temp::<Option<(Id, u64)>>(slot)).flatten() else { return };
            if ctx.cumulative_pass_nr() < pass {
                return;
            }
            ctx.data_mut(|d| d.insert_temp(slot, None::<(Id, u64)>));
            // Something else may have asked for it meanwhile.
            if ctx.memory(|m| m.focused()).is_none() {
                ctx.memory_mut(|m| m.request_focus(widget));
                ctx.request_repaint();
            }
        }));
    }
}

/// How much room `button` takes with its label on one line.
fn button_width(ui: &egui::Ui, label: &str) -> f32 {
    let font = TextStyle::Button.resolve(ui.style());
    ui.painter().layout_no_wrap(label.to_string(), font, Color32::WHITE).size().x + 2.0 * ui.spacing().button_padding.x
}

#[cfg(test)]
mod tests {
    use egui::{Event, Key, Role, pos2};

    use super::super::widgets::testing::{Screen, click, key};
    use super::*;

    /// A window with one button behind the question.
    #[derive(Default)]
    struct App {
        screen: Screen,
        open: bool,
        answer: Option<bool>,
        behind: usize,
    }

    impl App {
        fn new() -> Self {
            let mut app = Self { open: true, ..Self::default() };
            app.draw(vec![]);
            assert_eq!(app.focused(), t!("kit.cancel"), "in the first frame already");
            app
        }

        fn draw(&mut self, events: Vec<Event>) {
            let Self { screen, open, answer, behind } = self;
            screen.draw(events, |ui| {
                if ui.button("Behind").clicked() {
                    *behind += 1;
                }
                if *open {
                    let q = Question { title: "Remove Demo?".into(), text: "Its folder stays.".into(), yes: "Remove".into(), danger: true };
                    if let Some(a) = ask(ui.ctx(), &q) {
                        (*answer, *open) = (Some(a), false);
                    }
                }
            });
        }

        fn focused(&self) -> String {
            self.screen.focused_name()
        }

        fn click(&mut self, at: egui::Pos2) {
            for e in click(at) {
                self.draw(e);
            }
        }
    }

    #[test]
    fn cancel_has_the_focus_and_enter_means_no() {
        let mut app = App::new();
        assert_eq!(app.focused(), t!("kit.cancel"));
        assert_eq!(app.answer, None);
        assert_eq!(app.screen.node(Role::Dialog).label(), Some("Remove Demo?"));
        app.draw(key(Key::Enter));
        assert_eq!(app.answer, Some(false));
    }

    #[test]
    fn esc_and_a_click_outside_mean_no() {
        let mut app = App::new();
        app.draw(key(Key::Escape));
        assert_eq!(app.answer, Some(false));

        let mut app = App::new();
        app.click(pos2(5.0, 500.0));
        assert_eq!(app.answer, Some(false));
    }

    #[test]
    fn the_button_means_yes() {
        let mut app = App::new();
        app.click(app.screen.place("Remove").center());
        assert_eq!(app.answer, Some(true));
    }

    /// A click on the dialog itself is no answer either.
    #[test]
    fn a_click_on_the_text_leaves_it_open() {
        let mut app = App::new();
        app.click(app.screen.place("Its folder stays.").center());
        assert_eq!((app.answer, app.open), (None, true));
    }

    #[test]
    fn the_background_does_not_react() {
        let mut app = App::new();
        for _ in 0..5 {
            app.draw(key(Key::Tab));
            app.draw(vec![]);
            assert!([t!("kit.cancel"), "Remove".to_string()].contains(&app.focused()), "Tab reached: {:?}", app.focused());
        }
        app.draw(key(Key::ArrowUp));
        app.draw(vec![]);
        assert_ne!(app.focused(), "Behind");
        let behind = app.screen.place("Behind").center();
        app.click(behind);
        assert_eq!((app.behind, app.answer), (0, Some(false)), "the click only closed the question");
        // Closed: the button works again.
        app.draw(vec![]);
        app.click(behind);
        assert_eq!(app.behind, 1);
    }

    /// A program's own window at 200 %: long labels stand one below the other, and all of the dialog is in the window.
    #[test]
    fn it_fits_into_a_narrow_window() {
        let (short, long) = ("Remove", "Gespeicherte Messwerte löschen");
        for (yes, width, beside) in [(short, 800.0, true), (long, 800.0, true), (short, 280.0, true), (long, 280.0, false), (&*[long; 3].join(" "), 280.0, false)] {
            let mut screen = Screen::wide(width);
            let q = Question { title: yes.into(), text: "Sie lassen sich nicht zurückholen.".into(), yes: yes.into(), danger: true };
            for _ in 0..3 {
                screen.draw(vec![], |ui| assert_eq!(ask(ui.ctx(), &q), None));
            }
            let [yes_at, no_at] = [yes.to_string(), t!("kit.cancel")].map(|name| {
                let node = screen.nodes().map(|(_, n)| n).find(|n| n.role() == Role::Button && n.label() == Some(&name)).expect("a button");
                let b = node.bounds().unwrap();
                egui::Rect::from_min_max(pos2(b.x0 as f32, b.y0 as f32), pos2(b.x1 as f32, b.y1 as f32))
            });
            let window = egui::Rect::from_min_size(egui::Pos2::ZERO, screen.size).shrink(16.0);
            assert!(window.contains_rect(yes_at) && window.contains_rect(no_at), "{yes} in {width}: {yes_at:?} {no_at:?}");
            assert!(!yes_at.intersects(no_at), "{yes} in {width}");
            assert_eq!((yes_at.center().y - no_at.center().y).abs() < 1.0, beside, "{yes} in {width}: {yes_at:?} {no_at:?}");
        }
    }

    /// The same question a second time starts from the beginning: the focus is on Cancel again.
    #[test]
    fn asked_again_it_starts_anew() {
        let mut app = App::new();
        app.draw(key(Key::Tab));
        app.draw(vec![]);
        assert_eq!(app.focused(), "Remove");
        app.draw(key(Key::Escape));
        (app.open, app.answer) = (true, None);
        // The Enter that opened it does not answer it.
        app.draw(key(Key::Enter));
        app.draw(vec![]);
        assert_eq!((app.focused(), app.answer), (t!("kit.cancel"), None));
    }
}
