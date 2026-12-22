//! A question the user answers before something happens: a dialog with Cancel and one other button.

use egui::{Id, RichText};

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
}

/// Draws the question over the window; call it in every frame until it answers. `None`: still open. Cancel has the
/// focus at first; Esc and a click outside mean no. Until the answer nothing behind it can be clicked or reached
/// with Tab.
pub fn ask(ctx: &egui::Context, q: &Question) -> Option<bool> {
    let slot = Id::unique("kit.ask");
    let question = Id::unique(("kit.ask", &q.title, &q.text));
    let pass = ctx.cumulative_pass_nr();
    let before = ctx.data(|d| d.get_temp::<Option<Open>>(slot)).flatten().filter(|o| o.question == question && o.pass + 1 >= pass);
    let mut open = before.unwrap_or(Open { question, pass, focused: false });
    open.pass = pass;

    let area = egui::Modal::default_area(question).accessible_name(&q.title);
    let frame = egui::Frame::popup(&ctx.global_style()).inner_margin(16.0);
    let shown = egui::Modal::new(question).area(area).frame(frame).show(ctx, |ui| {
        ui.set_width(WIDTH.min(ctx.content_rect().width() - 64.0));
        ui.label(RichText::new(&q.title).heading());
        ui.add_space(4.0);
        ui.label(&q.text);
        ui.add_space(10.0);
        // From right to left, so that both stand at the right edge: the button that does it is the outer one.
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let yes = button(ui, &q.yes, if q.danger { Rank::Danger } else { Rank::Primary });
            let cancel = button(ui, &t!("kit.cancel"), Rank::Plain);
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
    ctx.data_mut(|d| d.insert_temp(slot, answer.is_none().then_some(open)));
    answer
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
