//! Where a mouse event goes: to a piece of chrome or to a tab's page.
//!
//! AppKit sends a click to the topmost view whose frame holds the point and
//! that does not opt out in `hitTest:`. A view at alpha zero still counts. So
//! does a rounded view in its square corners. These rules are easy to break
//! without noticing: a pill that faded out but kept its frame once ate every
//! click at the bottom left of the page.
//!
//! This module holds those decisions as plain data:
//!
//! - `view`: what one view's `hitTest:` answers, from the rule it follows.
//! - `scene`: a stack of layers, each one catching clicks or only painting,
//!   and the target under a point.
//! - `window`: the browser window's stack in every mode, built from the
//!   chrome layout and the overlays that show.
//!
//! The AppKit views call into `view` from their `hitTest:` overrides, and the
//! controller asks `window` whether a click landed in a page.

mod scene;
mod view;
mod window;

pub use self::scene::{Catch, Layer, PointerScene, PointerTarget};
pub use self::view::{HitRule, HitStep};
pub use self::window::{
    ChromePart, GlanceLayer, Overlays, PanelLayer, Sheet, WindowScene, window_scene,
};
