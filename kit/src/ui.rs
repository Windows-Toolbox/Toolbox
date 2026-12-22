//! The look every window of ours shares, and the page renderer (DESIGN.md 7, 4.4) – used by the Toolbox and by a
//! program's own settings window: one description, one renderer, two places.

// Everything is reached as `kit::ui::…`; which file it lives in is nobody else's business.
mod page;
mod text;
mod theme;
mod toast;
mod viewport;
mod widgets;

pub use page::*;
pub use text::*;
pub use theme::*;
pub use toast::*;
pub use viewport::*;
pub use widgets::*;

// Still empty: the rebuild fills them. The `allow` goes with the first public name in each.
mod ask;
mod focus;
mod fonts;
mod icons;

#[allow(unused_imports)]
pub use ask::*;
#[allow(unused_imports)]
pub use focus::*;
#[allow(unused_imports)]
pub use fonts::*;
#[allow(unused_imports)]
pub use icons::*;

pub mod frame;
