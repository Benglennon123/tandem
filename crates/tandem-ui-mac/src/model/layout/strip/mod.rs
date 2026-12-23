//! Geometry of the tab strip: the sidebar laid across the top of the window,
//! for the `Top` sidebar setting.
//!
//! The strip has two rows, each with one job.
//!
//! - The tab row is where you are and what is open: the traffic lights, the
//!   space button, then the space's tabs. It is `row`.
//! - The toolbar row is what you do with the page: the sidebar toggle, back,
//!   forward and reload, the address bar, then the sidebar shelf's tools. It
//!   is `bar`, with the space button.
//!
//! Your tabs scroll along the row once they run out of room, see `list`.
//!
//! The space button names the space. A space is its own profile, so it needs
//! no second name. Its menu switches spaces, makes one and renames the space,
//! so the sidebar's space dots, "+" and space name have no place here.
//!
//! A space's tabs lay out as a [`SpaceLayout`], as in the sidebar, so rows,
//! hits, drags and fills work the same way. Only the axis turns: drop gaps aim
//! and draw along `x`.

mod bar;
mod list;
mod row;

pub use self::bar::{StripBar, StripParts, strip_bar};
pub use self::row::{layout_strip, strip_page_frame};

use super::{ADDRESS_HEIGHT, TRAFFIC_LIGHT_ZONE};
use crate::tokens::space;

/// `strip-height`: the tab row, the address row and a gap under it.
pub const STRIP_HEIGHT: f64 = TRAFFIC_LIGHT_ZONE + ADDRESS_HEIGHT + space::S8;
/// `strip-tab`: height of a tab in the strip, and the side of an Essentials tile.
pub const STRIP_TAB_HEIGHT: f64 = 32.0;
/// `strip-tab-min`: the narrowest a tab gets before the row runs out of room.
pub const STRIP_TAB_MIN: f64 = 96.0;
/// `strip-tab-max`: the widest a tab gets when there is room to spare.
pub const STRIP_TAB_MAX: f64 = 220.0;
/// `strip-folder-min`: the narrowest a folder header gets.
pub const STRIP_FOLDER_MIN: f64 = 72.0;
/// `strip-folder-max`: the widest a folder header gets. Longer names truncate.
pub const STRIP_FOLDER_MAX: f64 = 160.0;
/// Where a folder's name starts in its header, after the chevron.
pub const STRIP_FOLDER_NAME: f64 = 28.0;
/// Room at the end of a folder header for its count.
pub const STRIP_FOLDER_COUNT: f64 = 28.0;
/// `strip-icon`: a pinned tab or the new tab button, the row favicon with 8 pt
/// either side.
pub const STRIP_ICON: f64 = 34.0;

/// True for a row so narrow that it shows its icon alone: a pinned tab in the
/// strip, or an agent tab there once the row is crowded.
#[must_use]
pub fn is_icon_row(width: f64) -> bool {
    width <= STRIP_ICON
}

/// `strip-space-max`: the widest the space button gets. Longer names truncate.
pub const STRIP_SPACE_MAX: f64 = 200.0;
/// Room between the space button and the tabs, and between pinned tabs and yours.
const PART: f64 = space::S12;
