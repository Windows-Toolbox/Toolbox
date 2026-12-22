//! The look every window of ours shares, and the page renderer (DESIGN.md 7, 4.4) – used by the Toolbox and by a
//! program's own settings window: one description, one renderer, two places.

// Everything is reached as `kit::ui::…`; which file it lives in is nobody else's business.
mod ask;
mod focus;
mod fonts;
mod icons;
mod page;
mod text;
mod theme;
mod toast;
mod viewport;
mod widgets;

pub use ask::*;
pub use focus::*;
pub use icons::*;
pub use page::*;
pub use text::*;
pub use theme::*;
pub use toast::*;
pub use viewport::*;
pub use widgets::*;

pub mod frame;
