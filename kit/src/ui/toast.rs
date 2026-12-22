//! Short messages: the toast that disappears by itself, and what the link under the mouse opens.

use std::time::{Duration, Instant};

use egui::RichText;

use super::{bad, good};

/// A short message that disappears by itself – the result of an action, why something was refused.
#[derive(Default)]
pub struct Toast {
    current: Option<(String, bool, Instant)>,
}

impl Toast {
    const SHOWN: Duration = Duration::from_secs(4);

    pub fn show(&mut self, text: impl Into<String>, error: bool) {
        self.current = Some((text.into(), error, Instant::now()));
    }

    /// Draws the message while it is fresh; asks for the repaint that removes it.
    pub fn ui(&mut self, ui: &mut egui::Ui) {
        match &self.current {
            Some((text, error, at)) if at.elapsed() < Self::SHOWN => {
                let color = if *error { bad(ui) } else { good(ui) };
                ui.label(RichText::new(text).color(color));
                ui.ctx().request_repaint_after(Self::SHOWN - at.elapsed());
            }
            _ => self.current = None,
        }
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
