//! The look every window of ours shares: colours, text sizes, theme and zoom (DESIGN.md 7).

use egui::{Color32, FontId, TextStyle, ThemePreference};

use crate::proto::Health;

/// The blue of our headings on a dark ground – a lighter tone of egui's own selection blue, which marks what is
/// chosen (tabs, the program on the left) …
pub const ACCENT: Color32 = Color32::from_rgb(0x6c, 0xb4, 0xf5);
/// … and on a light one.
pub const ACCENT_ON_LIGHT: Color32 = Color32::from_rgb(0x0b, 0x5f, 0xa5);
/// Good / warn / bad on a dark ground …
pub const GOOD: Color32 = Color32::from_rgb(0x3d, 0xdc, 0x97);
pub const WARN: Color32 = Color32::from_rgb(0xf5, 0xc4, 0x51);
pub const BAD: Color32 = Color32::from_rgb(0xff, 0x64, 0x64);
/// … and on a light one, where the bright tones would be hard to read.
pub const GOOD_ON_LIGHT: Color32 = Color32::from_rgb(0x1f, 0x9e, 0x6a);
pub const WARN_ON_LIGHT: Color32 = Color32::from_rgb(0xb7, 0x79, 0x1f);
pub const BAD_ON_LIGHT: Color32 = Color32::from_rgb(0xd6, 0x45, 0x45);

/// The themes a user can choose; `theme` in `hello` is one of them.
pub const THEMES: &[&str] = &["dark", "light", "system"];

/// How big the text of a window is.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Density {
    /// 12 / 15 / 15 / 19 / 14 (small / body / button / heading / monospace) – the Toolbox, the editors.
    #[default]
    Normal,
    /// 11 / 13 / 13 / 17 / 12 – a window full of values (the Hardware Monitor's detail window). Goes with
    /// `tab_bar`, `segmented` and `caption`.
    Compact,
}

/// Applies the look: the Last Bastion editor's style – egui's own visuals (blue for what is chosen), text sizes
/// 12 / 15 / 15 / 19 / 14 – in the chosen theme and zoom. Cheap enough to call whenever one of them changes.
pub fn theme(ctx: &egui::Context, theme: &str, zoom: f32) {
    theme_with(ctx, theme, zoom, Density::Normal);
}

/// `theme` with the text sizes of `density`.
pub fn theme_with(ctx: &egui::Context, theme: &str, zoom: f32, density: Density) {
    ctx.set_theme(match theme {
        "light" => ThemePreference::Light,
        "system" => ThemePreference::System,
        _ => ThemePreference::Dark,
    });
    let [small, body, heading, mono] = match density {
        Density::Normal => [12.0, 15.0, 19.0, 14.0],
        Density::Compact => [11.0, 13.0, 17.0, 12.0],
    };
    ctx.all_styles_mut(|style| {
        style.text_styles = [
            (TextStyle::Small, FontId::proportional(small)),
            (TextStyle::Body, FontId::proportional(body)),
            (TextStyle::Button, FontId::proportional(body)),
            (TextStyle::Heading, FontId::proportional(heading)),
            (TextStyle::Monospace, FontId::monospace(mono)),
        ]
        .into();
    });
    let zoom = zoom.clamp(0.5, 3.0);
    if (ctx.zoom_factor() - zoom).abs() > 0.001 {
        ctx.set_zoom_factor(zoom);
    }
}

pub fn good(ui: &egui::Ui) -> Color32 {
    if ui.visuals().dark_mode { GOOD } else { GOOD_ON_LIGHT }
}
pub fn warn(ui: &egui::Ui) -> Color32 {
    if ui.visuals().dark_mode { WARN } else { WARN_ON_LIGHT }
}
pub fn bad(ui: &egui::Ui) -> Color32 {
    if ui.visuals().dark_mode { BAD } else { BAD_ON_LIGHT }
}
/// For what explains rather than states.
pub fn muted(ui: &egui::Ui) -> Color32 {
    ui.visuals().weak_text_color()
}
/// The blue of headings.
pub fn accent(ui: &egui::Ui) -> Color32 {
    if ui.visuals().dark_mode { ACCENT } else { ACCENT_ON_LIGHT }
}

pub fn health_color(ui: &egui::Ui, h: Health) -> Color32 {
    match h {
        Health::Ok => good(ui),
        Health::Warn => warn(ui),
        Health::Bad => bad(ui),
        Health::Unknown => muted(ui),
    }
}
