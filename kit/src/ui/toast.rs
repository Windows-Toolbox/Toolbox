//! Short messages: the toast that disappears by itself, and what the link under the mouse opens.

use std::time::Duration;

use egui::RichText;

use super::bad;

/// A short message that disappears by itself – the result of an action, why something was refused.
#[derive(Default)]
pub struct Toast {
    current: Option<Message>,
}

struct Message {
    text: String,
    error: bool,
    /// When it was first drawn, in egui's time – a message that came while nothing was drawn is not lost.
    since: Option<f64>,
}

impl Message {
    /// How long it stays (seconds): long enough to read it, an error at least twice as long as a short notice.
    fn shown(&self) -> f64 {
        const SHORT: f64 = 60.0;
        const PER_CHAR: f64 = 0.05;
        let length = self.text.chars().count() as f64;
        let least = if self.error { 8.0 } else { 4.0 };
        (4.0 + (length - SHORT).max(0.0) * PER_CHAR).clamp(least, 12.0)
    }
}

impl Toast {
    pub fn show(&mut self, text: impl Into<String>, error: bool) {
        self.current = Some(Message { text: text.into(), error, since: None });
    }

    /// Draws the message while it is fresh; asks for the repaint that removes it.
    pub fn ui(&mut self, ui: &mut egui::Ui) {
        let Some(message) = &mut self.current else { return };
        let now = ui.input(|i| i.time);
        let left = *message.since.get_or_insert(now) + message.shown() - now;
        if left <= 0.0 {
            self.current = None;
            return;
        }
        let text = RichText::new(&message.text);
        ui.label(if message.error { text.color(bad(ui)) } else { text });
        ui.ctx().request_repaint_after(Duration::from_secs_f64(left));
    }
}

/// Like a browser's status bar: while the mouse is over `response`, `hovered_target` returns `target` – what the
/// button opens (a folder, an address).
pub fn link_target(response: &egui::Response, target: impl Into<String>) {
    if response.hovered() {
        let ctx = &response.ctx;
        let frame = ctx.cumulative_frame_nr();
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("kit.link_target"), (frame, target.into())));
    }
}

/// The target under the mouse, if any (as of the previous frame – the bar is usually drawn before the page).
pub fn hovered_target(ctx: &egui::Context) -> Option<String> {
    let frame = ctx.cumulative_frame_nr();
    let (at, target) = ctx.data(|d| d.get_temp::<(u64, String)>(egui::Id::unique("kit.link_target")))?;
    (frame <= at + 1).then_some(target)
}

#[cfg(test)]
mod tests {
    use super::super::widgets::testing::Screen;
    use super::*;

    /// How long a message is to be seen, to a tenth of a second.
    fn seconds(text: &str, error: bool) -> f64 {
        let (mut screen, mut toast) = (Screen::default(), Toast::default());
        screen.time = 100.0;
        toast.show(text, error);
        let mut tenths = 0;
        loop {
            screen.time = 100.0 + tenths as f64 / 10.0;
            screen.draw(vec![], |ui| toast.ui(ui));
            if screen.texts().is_empty() {
                return tenths as f64 / 10.0;
            }
            tenths += 1;
            assert!(tenths < 200, "it never goes");
        }
    }

    #[test]
    fn a_long_text_stays_longer_and_an_error_too() {
        assert_eq!(seconds("Saved", false), 4.0);
        assert_eq!(seconds(&"x".repeat(100), false), 6.0);
        assert_eq!(seconds(&"x".repeat(1000), false), 12.0);
        assert_eq!(seconds("Refused", true), 8.0);
        assert_eq!(seconds(&"x".repeat(1000), true), 12.0);
    }

    #[test]
    fn only_an_error_is_red() {
        let mut screen = Screen::default();
        let mut toast = Toast::default();
        for error in [false, true] {
            toast.show("Text", error);
            let mut colors = None;
            screen.draw(vec![], |ui| {
                colors = Some((ui.visuals().text_color(), bad(ui)));
                toast.ui(ui);
            });
            let (normal, red) = colors.unwrap();
            assert_eq!(screen.texts(), [("Text".to_string(), if error { red } else { normal })]);
        }
    }
}
