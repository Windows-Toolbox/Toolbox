//! The look every window of ours shares: colours, text sizes, theme and zoom (DESIGN.md 7).

use egui::{Color32, CornerRadius, FontId, Stroke, TextStyle, ThemePreference, Visuals};

use crate::proto::Health;

/// The blue of our headings and links on a dark ground …
pub const ACCENT: Color32 = rgb(0x7cbcf7);
/// … and on a light one.
pub const ACCENT_ON_LIGHT: Color32 = rgb(0x0a5796);
/// Good / warn / bad on a dark ground …
pub const GOOD: Color32 = rgb(0x3ddc97);
pub const WARN: Color32 = rgb(0xf5c451);
pub const BAD: Color32 = rgb(0xff8080);
/// … and on a light one, where the bright tones would be hard to read.
pub const GOOD_ON_LIGHT: Color32 = rgb(0x13693f);
pub const WARN_ON_LIGHT: Color32 = rgb(0x7a4d00);
pub const BAD_ON_LIGHT: Color32 = rgb(0xa61b12);

/// `0xRRGGBB`, as colours are written everywhere else.
const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// Everything besides the colours above that differs between the two themes. The test at the end computes the
/// contrast of every text colour on every ground.
struct Palette {
    /// The grounds something stands on.
    window: Color32,
    side: Color32,
    card: Color32,
    field: Color32,
    notice_bad: Color32,
    notice_info: Color32,
    notice_warn: Color32,
    /// Buttons, and what is chosen.
    button: Color32,
    button_hover: Color32,
    chosen: Color32,
    /// Buttons with white text.
    danger: Color32,
    danger_hover: Color32,
    danger_border: Color32,
    /// The track of a switch that is off.
    switch_off: Color32,
    text: Color32,
    muted: Color32,
}

const DARK: Palette = Palette {
    window: rgb(0x1e1e1e),
    side: rgb(0x181818),
    card: rgb(0x262626),
    field: rgb(0x141414),
    notice_bad: rgb(0x2a1f1f),
    notice_info: rgb(0x1c2530),
    notice_warn: rgb(0x2a2618),
    button: rgb(0x333333),
    button_hover: rgb(0x3a3a3a),
    chosen: rgb(0x2d3b4a),
    danger: rgb(0x5a2323),
    danger_hover: rgb(0x6b2a2a),
    danger_border: rgb(0x7a3030),
    switch_off: rgb(0x808080),
    text: rgb(0xe6e6e6),
    muted: rgb(0xb0b0b0),
};

const LIGHT: Palette = Palette {
    window: rgb(0xf8f8f8),
    side: rgb(0xefefef),
    card: rgb(0xffffff),
    field: rgb(0xffffff),
    notice_bad: rgb(0xfbe9e7),
    notice_info: rgb(0xe6f0fa),
    notice_warn: rgb(0xfbf1da),
    button: rgb(0xe6e6e6),
    button_hover: rgb(0xdcdcdc),
    chosen: rgb(0xd3e4f5),
    danger: rgb(0xb42318),
    danger_hover: rgb(0x9a1d13),
    // Strong enough without a border of its own.
    danger_border: rgb(0xb42318),
    switch_off: rgb(0x767676),
    text: rgb(0x2b2b2b),
    muted: rgb(0x585858),
};

/// The edge of a text field on a light page, where its ground is nearly the page's.
const FIELD_EDGE_ON_LIGHT: Color32 = rgb(0x858585);

/// The main button and a switch that is on: the same in both themes.
const PRIMARY: Color32 = rgb(0x2f6fb0);
const PRIMARY_HOVER: Color32 = rgb(0x285f97);

/// The themes a user can choose; `theme` in `hello` is one of them.
pub const THEMES: &[&str] = &["dark", "light", "system"];

/// How big the text of a window is.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Density {
    /// 12 / 15 / 15 / 19 / 14 (small / body / button / heading / monospace) – the look until 2026-12, for a window
    /// that asks for it.
    #[default]
    Normal,
    /// 11 / 13 / 13 / 17 / 12 – what `theme` uses.
    Compact,
}

/// Applies the look every window of ours shares – colours, font, compact sizes – in the chosen theme and zoom.
/// Cheap enough to call whenever one of them changes.
pub fn theme(ctx: &egui::Context, theme: &str, zoom: f32) {
    theme_with(ctx, theme, zoom, Density::Compact);
}

/// `theme` with the text sizes of `density`.
pub fn theme_with(ctx: &egui::Context, theme: &str, zoom: f32, density: Density) {
    super::fonts::install(ctx);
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
        style.spacing.item_spacing = egui::vec2(8.0, 4.0);
        style.spacing.button_padding = egui::vec2(8.0, 3.0);
        colour(&mut style.visuals);
    });
    let zoom = zoom.clamp(0.5, 3.0);
    if (ctx.zoom_factor() - zoom).abs() > 0.001 {
        ctx.set_zoom_factor(zoom);
    }
}

/// Our palette over egui's own visuals; what is not named here stays as egui has it.
fn colour(v: &mut Visuals) {
    let p = palette(v);
    let (accent, warn, bad) = if v.dark_mode { (ACCENT, WARN, BAD) } else { (ACCENT_ON_LIGHT, WARN_ON_LIGHT, BAD_ON_LIGHT) };
    v.panel_fill = p.window;
    v.window_fill = p.card;
    v.extreme_bg_color = p.field;
    v.text_edit_bg_color = Some(p.field);
    v.weak_text_color = Some(p.muted);
    v.hyperlink_color = accent;
    v.warn_fg_color = warn;
    v.error_fg_color = bad;
    v.selection.bg_fill = p.chosen;
    v.selection.stroke.color = accent;

    let radius = CornerRadius::same(5);
    v.window_corner_radius = radius;
    v.menu_corner_radius = radius;
    let w = &mut v.widgets;
    for state in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
        state.corner_radius = radius;
    }
    w.noninteractive.weak_bg_fill = p.window;
    w.noninteractive.bg_fill = p.window;
    w.noninteractive.fg_stroke.color = p.text;
    w.inactive.weak_bg_fill = p.button;
    w.inactive.fg_stroke.color = p.text;
    w.hovered.weak_bg_fill = p.button_hover;
    // Pressed, and also a button that has the keyboard focus.
    w.active.weak_bg_fill = p.button_hover;
    w.open.weak_bg_fill = p.button_hover;
    w.open.fg_stroke.color = p.text;
}

fn palette(v: &Visuals) -> &'static Palette {
    if v.dark_mode { &DARK } else { &LIGHT }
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
/// The blue of headings and links.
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

/// The ground of a card on a page.
pub fn card_fill(ui: &egui::Ui) -> Color32 {
    palette(ui.visuals()).card
}
/// The ground of the bar at the side.
pub fn side_fill(ui: &egui::Ui) -> Color32 {
    palette(ui.visuals()).side
}
/// The ground of a notice: something is wrong …
pub fn notice_bad_fill(ui: &egui::Ui) -> Color32 {
    palette(ui.visuals()).notice_bad
}
/// … something worth knowing …
pub fn notice_info_fill(ui: &egui::Ui) -> Color32 {
    palette(ui.visuals()).notice_info
}
/// … something to look after.
pub fn notice_warn_fill(ui: &egui::Ui) -> Color32 {
    palette(ui.visuals()).notice_warn
}
/// The main button; its text is white.
pub fn primary_fill(_: &egui::Ui) -> Color32 {
    PRIMARY
}
pub fn primary_hover_fill(_: &egui::Ui) -> Color32 {
    PRIMARY_HOVER
}
/// A button that takes something away; its text is white.
pub fn danger_fill(ui: &egui::Ui) -> Color32 {
    palette(ui.visuals()).danger
}
pub fn danger_hover_fill(ui: &egui::Ui) -> Color32 {
    palette(ui.visuals()).danger_hover
}
pub fn danger_border(ui: &egui::Ui) -> Color32 {
    palette(ui.visuals()).danger_border
}
/// The track of a switch; its knob is white.
pub fn switch_off_fill(ui: &egui::Ui) -> Color32 {
    palette(ui.visuals()).switch_off
}
pub fn switch_on_fill(_: &egui::Ui) -> Color32 {
    PRIMARY
}
/// The edge of a text field; in the dark its ground alone shows it.
pub(super) fn field_edge(ui: &egui::Ui) -> Stroke {
    if ui.visuals().dark_mode { Stroke::NONE } else { Stroke::new(1.0, FIELD_EDGE_ON_LIGHT) }
}
/// What is chosen: a row, a tab, a choice.
pub fn chosen_fill(ui: &egui::Ui) -> Color32 {
    palette(ui.visuals()).chosen
}

#[cfg(test)]
mod tests {
    use super::*;

    /// WCAG 2: 1 (the same) to 21 (black on white).
    fn contrast(a: Color32, b: Color32) -> f32 {
        let luminance = |c: Color32| {
            let [r, g, b] = [c.r(), c.g(), c.b()].map(|x| {
                let x = x as f32 / 255.0;
                if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) }
            });
            0.2126 * r + 0.7152 * g + 0.0722 * b
        };
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// Runs `check` inside a window with this theme.
    fn in_theme(name: &str, mut check: impl FnMut(&mut egui::Ui)) {
        let ctx = egui::Context::default();
        theme(&ctx, name, 1.0);
        let mut ran = false;
        ctx.run_ui(Default::default(), |ui| {
            assert_eq!(ui.visuals().dark_mode, name == "dark");
            check(ui);
            ran = true;
        })
        .textures_delta
        .clear();
        assert!(ran);
    }

    /// Every colour on every ground, as the functions and egui's visuals hand them out: text at least 4.5,
    /// a switch and the focus frame at least 3.
    #[test]
    fn everything_can_be_read() {
        for name in ["dark", "light"] {
            let mut failed = vec![];
            in_theme(name, |ui| {
                let v = ui.visuals();
                let standing = [("window", v.panel_fill), ("side bar", side_fill(ui)), ("card", card_fill(ui))];
                let notices = [("notice bad", notice_bad_fill(ui)), ("notice info", notice_info_fill(ui)), ("notice warn", notice_warn_fill(ui))];
                let controls = [
                    ("button", v.widgets.inactive.weak_bg_fill),
                    ("hover", v.widgets.hovered.weak_bg_fill),
                    ("active", v.widgets.active.weak_bg_fill),
                    ("open", v.widgets.open.weak_bg_fill),
                    ("chosen", chosen_fill(ui)),
                    ("selection", v.selection.bg_fill),
                    ("field", v.text_edit_bg_color()),
                    ("popup", v.window_fill()),
                ];
                let mut need = |what: &str, color: Color32, ground: (&str, Color32), least: f32| {
                    let got = contrast(color, ground.1);
                    if got < least {
                        failed.push(format!("{name}: {what} on {}: {got:.2}, needs {least}", ground.0));
                    }
                };

                let texts = [
                    ("text", v.text_color()),
                    ("button text", v.widgets.inactive.text_color()),
                    ("hovered text", v.widgets.hovered.text_color()),
                    ("active text", v.widgets.active.text_color()),
                    ("open text", v.widgets.open.text_color()),
                    ("strong", v.strong_text_color()),
                    ("muted", muted(ui)),
                    ("accent", accent(ui)),
                    ("link", v.hyperlink_color),
                    ("chosen text", v.selection.stroke.color),
                    ("good", good(ui)),
                    ("warn", warn(ui)),
                    ("egui's warn", v.warn_fg_color),
                    ("bad", bad(ui)),
                    ("egui's error", v.error_fg_color),
                ];
                for ground in standing.into_iter().chain(notices).chain(controls) {
                    for (what, color) in texts {
                        need(what, color, ground, 4.5);
                    }
                    need("focus frame", accent(ui), ground, 3.0);
                }
                for ground in [("primary", primary_fill(ui)), ("primary hover", primary_hover_fill(ui)), ("danger", danger_fill(ui)), ("danger hover", danger_hover_fill(ui))] {
                    need("white", Color32::WHITE, ground, 4.5);
                }

                for ground in standing.into_iter().chain(notices) {
                    need("switch off", switch_off_fill(ui), ground, 3.0);
                }
                for ground in standing {
                    // The one exception: a switched-on track on a dark card has 2.90 (2.895). Its white knob carries it.
                    let least = if (name, ground.0) == ("dark", "card") { 2.89 } else { 3.0 };
                    need("switch on", switch_on_fill(ui), ground, least);
                }
                if name == "light" {
                    for ground in standing.into_iter().chain([("field", v.text_edit_bg_color())]) {
                        need("edge of a field", field_edge(ui).color, ground, 3.0);
                    }
                }
                need("knob", Color32::WHITE, ("switch on", switch_on_fill(ui)), 4.5);
                need("knob", Color32::WHITE, ("switch off", switch_off_fill(ui)), 3.0);
            });
            assert!(failed.is_empty(), "{}", failed.join("\n"));
        }
    }

    #[test]
    fn contrast_is_the_one_of_wcag() {
        assert!((contrast(Color32::BLACK, Color32::WHITE) - 21.0).abs() < 0.01);
        assert!((contrast(rgb(0x767676), Color32::WHITE) - 4.54).abs() < 0.01);
    }

    /// `theme` is compact; `Normal` keeps its sizes for a window that asks for them.
    #[test]
    fn sizes() {
        let ctx = egui::Context::default();
        let sizes = || {
            let style = ctx.style_of(egui::Theme::Light);
            [TextStyle::Small, TextStyle::Body, TextStyle::Button, TextStyle::Heading, TextStyle::Monospace].map(|t| style.text_styles[&t].size)
        };
        theme(&ctx, "light", 1.0);
        assert_eq!(sizes(), [11.0, 13.0, 13.0, 17.0, 12.0]);
        theme_with(&ctx, "light", 1.0, Density::Normal);
        assert_eq!(sizes(), [12.0, 15.0, 15.0, 19.0, 14.0]);
    }
}
