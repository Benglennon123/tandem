//! The sidebar's foot: two shelves under the tab list.
//!
//! The space row says where you are: the space's name on the row's text
//! column, then the space dots and the "+". Under it, the tool shelf holds what
//! you do: settings, downloads and agents on the left, from the favicon column.
//! While the tandem account is on, its button sits alone at the right end, under
//! the "+". Once a new version is ready to install, its button sits just before
//! the account button, or at the right end without it. Web panel icons, when there
//! are any, fill the room between agents and the right end. Every control in the shelf is a toolbar button, the same size
//! and step as the toolbar at the top.

use super::{DOT_TARGET, ROW_HEIGHT, Rect, SIDEBAR_PAD, TOOL_GAP, TOOL_SIZE};
use crate::model::web_panel::layout::{PanelBar, shelf_bar};
use crate::tokens::space;

/// Height of the tool shelf with one row of controls: a toolbar button with
/// 6 pt above and below.
pub const SHELF_HEIGHT: f64 = TOOL_SIZE + 2.0 * SHELF_PAD;
/// Room above and below the shelf's controls.
const SHELF_PAD: f64 = 6.0;
/// Where the shelf's controls start and end: the first one is centred on the
/// favicon column of the rows above, and the last mirrors it.
const SHELF_EDGE: f64 = FAVICON_CENTER - TOOL_SIZE / 2.0;
/// Centre of a row's favicon: the row inset, its padding and half the favicon.
const FAVICON_CENTER: f64 = SIDEBAR_PAD + space::S8 + 9.0;
/// Where text starts in a row with no favicon, such as the Closed row.
const TEXT_X: f64 = SIDEBAR_PAD + space::S8;
/// Height of the tag slot after the downloads button. It says "Alpha", and a
/// private window says "Private" there.
pub const BAR_TAG_HEIGHT: f64 = 20.0;
/// Width of the tag slot.
const BAR_TAG_WIDTH: f64 = 64.0;
/// Room the tag needs to show.
const BAR_TAG_MIN: f64 = 56.0;

/// Where everything in the sidebar's foot sits, in sidebar coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct Foot {
    /// Top of the foot. The tab list ends here.
    pub top: f64,
    /// The space row.
    pub space_row: Rect,
    /// Click targets of the space dots, left to right.
    pub dots: Vec<Rect>,
    /// The "New space" button at the space row's right end.
    pub new_space: Rect,
    /// The Settings button, first in the shelf.
    pub settings: Rect,
    /// The Downloads button, after Settings.
    pub downloads: Rect,
    /// The Agents button, after Downloads.
    pub agents: Rect,
    /// The account button, alone at the shelf's right end, while the account is on.
    pub account: Option<Rect>,
    /// The restart to update button, before the account button, once an update is
    /// ready to install. See ADR 0069.
    pub update: Option<Rect>,
    /// The tag slot after Agents.
    pub tag: Rect,
    /// The web panel icons' frame. The bar's rectangles are inside it.
    pub panels: Rect,
    /// The web panel icons, in `panels`' coordinates.
    pub panel_bar: PanelBar,
}

impl Foot {
    /// True if a point is in the foot.
    #[must_use]
    pub fn contains(&self, y: f64) -> bool {
        y >= self.top
    }

    /// Frame of the space's name, `text` points wide, on the row's text column
    /// and cut short before the dots.
    #[must_use]
    pub fn space_name(&self, text: f64) -> Rect {
        let end = self.dots.first().map_or(self.new_space.x, |d| d.x) - space::S4;
        let w = text.min(end - TEXT_X).max(0.0);
        let row = self.space_row;
        Rect::new(
            TEXT_X,
            row.y + (row.height - BAR_TAG_HEIGHT) / 2.0,
            w,
            BAR_TAG_HEIGHT,
        )
    }

    /// True when the tag has room to show before the panel icons, or before
    /// the shelf's right end when there are none.
    #[must_use]
    pub fn tag_fits(&self) -> bool {
        let end = if self.panel_bar.icons.is_empty() {
            self.panels.max_x()
        } else {
            self.panels.x
        };
        end - self.tag.x >= BAR_TAG_MIN
    }
}

/// Lays out the foot of a sidebar `width` by `height` with `spaces` spaces and
/// `panels` web panel icons. `account` is true while the account button shows, and
/// `update` while an update is ready to install.
#[must_use]
pub fn foot(
    width: f64,
    height: f64,
    spaces: usize,
    panels: usize,
    account: bool,
    update: bool,
) -> Foot {
    // The shelf: your tools on the left, a toolbar step apart, and the account
    // button alone at the right end, mirroring the gear.
    let step = TOOL_SIZE + TOOL_GAP;
    let tools_end = SHELF_EDGE + 3.0 * step - TOOL_GAP;
    let right = width - SHELF_EDGE;
    // The tools sit level with the bottom row of panel icons.
    let tool_y = height - SHELF_PAD - TOOL_SIZE;
    let tool = |i: f64| Rect::new(SHELF_EDGE + i * step, tool_y, TOOL_SIZE, TOOL_SIZE);
    let account = account.then(|| Rect::new(right - TOOL_SIZE, tool_y, TOOL_SIZE, TOOL_SIZE));
    // The update button a toolbar step before the account button, or at the end.
    let update_end = account.map_or(right, |a| a.x - TOOL_GAP);
    let update = update.then(|| Rect::new(update_end - TOOL_SIZE, tool_y, TOOL_SIZE, TOOL_SIZE));
    // Web panel icons fill the room after agents, from the right: up to the
    // update or account button, or the shelf's end.
    let start = tools_end + space::S4;
    let end = update.or(account).map_or(right, |a| a.x - space::S4);
    let room = (end - start).max(0.0);
    let panel_bar = shelf_bar(panels, room);
    let shelf = SHELF_HEIGHT.max(panel_bar.height + 2.0 * SHELF_PAD);
    let panels_frame = Rect::new(
        start,
        height - SHELF_PAD - panel_bar.height,
        room,
        panel_bar.height,
    );
    // The space row, a tab row's height, over the shelf.
    let row_y = height - shelf - ROW_HEIGHT;
    let space_row = Rect::new(
        SIDEBAR_PAD,
        row_y,
        (width - 2.0 * SIDEBAR_PAD).max(0.0),
        ROW_HEIGHT,
    );
    let target_y = row_y + (ROW_HEIGHT - DOT_TARGET) / 2.0;
    // The "+" sits at the shelf's right end, over the account button, so the
    // two line up.
    let new_space = Rect::new(
        right - (TOOL_SIZE + DOT_TARGET) / 2.0,
        target_y,
        DOT_TARGET,
        DOT_TARGET,
    );
    #[allow(clippy::cast_precision_loss)]
    let x0 = new_space.x - space::S4 - spaces as f64 * DOT_TARGET;
    let dots = (0..spaces)
        .map(|i| {
            #[allow(clippy::cast_precision_loss)]
            let i = i as f64;
            Rect::new(x0 + i * DOT_TARGET, target_y, DOT_TARGET, DOT_TARGET)
        })
        .collect();
    Foot {
        top: row_y,
        space_row,
        dots,
        new_space,
        settings: tool(0.0),
        downloads: tool(1.0),
        agents: tool(2.0),
        account,
        update,
        tag: Rect::new(
            tool(2.0).max_x() + space::S8,
            tool_y + (TOOL_SIZE - BAR_TAG_HEIGHT) / 2.0,
            BAR_TAG_WIDTH,
            BAR_TAG_HEIGHT,
        ),
        panels: panels_frame,
        panel_bar,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::sidebar::MIN_WIDTH;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn two_shelves_fill_the_foot() {
        let f = foot(240.0, 800.0, 3, 0, true, false);
        assert!(close(f.top, 800.0 - SHELF_HEIGHT - ROW_HEIGHT));
        assert!(close(f.space_row.y, f.top));
        assert!(close(f.space_row.max_y(), 800.0 - SHELF_HEIGHT));
        for tool in [f.settings, f.downloads, f.agents, f.account.unwrap()] {
            assert!(tool.y >= f.space_row.max_y() && tool.max_y() <= 800.0);
            assert!(close(tool.width, TOOL_SIZE));
            assert!(close(tool.center().1, f.settings.center().1));
        }
        assert!(f.contains(f.top) && !f.contains(f.top - 1.0));
    }

    #[test]
    fn your_tools_start_on_the_favicon_column_a_toolbar_step_apart() {
        for account in [false, true] {
            let f = foot(240.0, 800.0, 3, 0, account, false);
            assert!(close(f.settings.center().0, FAVICON_CENTER));
            assert!(close(f.downloads.x - f.settings.max_x(), TOOL_GAP));
            assert!(close(f.agents.x - f.downloads.max_x(), TOOL_GAP));
            assert!(f.tag.x >= f.agents.max_x() + space::S8);
            assert!(f.tag_fits());
        }
    }

    #[test]
    fn the_account_ends_the_shelf_alone_under_the_plus() {
        for width in [MIN_WIDTH, 240.0, 400.0] {
            let f = foot(width, 800.0, 3, 0, true, false);
            let account = f.account.unwrap();
            assert!(
                close(account.center().0, width - FAVICON_CENTER),
                "mirrors the gear"
            );
            assert!(
                close(account.center().0, f.new_space.center().0),
                "lines up with the +"
            );
            assert!(
                account.x > f.agents.max_x() + space::S8,
                "alone at the right"
            );
        }
    }

    #[test]
    fn the_account_off_leaves_the_tools_where_they_are() {
        let on = foot(240.0, 800.0, 3, 0, true, false);
        let off = foot(240.0, 800.0, 3, 0, false, false);
        assert_eq!(off.account, None);
        assert_eq!(
            (on.settings, on.downloads, on.agents),
            (off.settings, off.downloads, off.agents)
        );
        assert!(close(off.new_space.center().0, 240.0 - FAVICON_CENTER));
    }

    #[test]
    fn the_needs_you_dot_has_room_beside_agents() {
        // The dot sits inside the agents button's top right, and the shelf's
        // next control is a gap away or far off.
        let f = foot(240.0, 800.0, 3, 0, true, false);
        assert!(f.agents.max_x() + space::S8 <= f.tag.x);
    }

    #[test]
    fn the_private_tag_fits_after_agents() {
        let f = foot(MIN_WIDTH, 800.0, 3, 0, false, false);
        assert!(f.tag_fits());
        let f = foot(240.0, 800.0, 3, 0, true, false);
        assert!(f.tag_fits());
        assert!(f.tag.x + BAR_TAG_MIN <= f.account.unwrap().x);
        // At the narrowest the tag gives way rather than run into the account.
        let narrow = foot(MIN_WIDTH, 800.0, 3, 0, true, false);
        assert!(!narrow.tag_fits() || narrow.tag.x + BAR_TAG_MIN <= narrow.account.unwrap().x);
    }

    #[test]
    fn the_space_row_reads_like_a_row() {
        let f = foot(240.0, 800.0, 4, 0, true, false);
        let plus = f.new_space;
        assert!(
            close(plus.center().0, 240.0 - FAVICON_CENTER),
            "mirrors the gear"
        );
        assert!(close(plus.x - f.dots[3].max_x(), space::S4));
        for dot in &f.dots {
            assert!(close(dot.center().1, f.space_row.center().1));
        }
        // "Personal" fits whole, on the text column.
        let name = f.space_name(56.0);
        assert!(close(name.x, TEXT_X));
        assert!(close(name.width, 56.0));
        assert!(close(name.center().1, f.space_row.center().1));
        // A long name stops short of the dots.
        let long = f.space_name(900.0);
        assert!(close(long.max_x() + space::S4, f.dots[0].x));
        // A sliver of a name never reaches the dots, even at the narrowest.
        let narrow = foot(MIN_WIDTH, 800.0, 6, 0, true, false);
        assert!(narrow.space_name(900.0).max_x() <= narrow.dots[0].x);
    }

    #[test]
    fn panels_sit_between_agents_and_the_account_and_wrap_upward() {
        let f = foot(240.0, 800.0, 3, 2, true, false);
        let account = f.account.unwrap();
        let add = f.panel_bar.add.unwrap().offset(f.panels.x, f.panels.y);
        assert!(
            close(add.max_x() + space::S4, account.x),
            "the panels' plus ends just before the account"
        );
        assert!(close(add.center().1, f.settings.center().1));
        assert!(f.panels.x >= f.agents.max_x());
        assert!(f.panels.max_x() <= account.x);
        assert!(
            close(f.top, 800.0 - SHELF_HEIGHT - ROW_HEIGHT),
            "one row, no growth"
        );
        let many = foot(240.0, 800.0, 3, 6, true, false);
        assert!(
            many.top < f.top,
            "a second row of icons lifts the space row"
        );
        assert!(
            close(many.settings.y, f.settings.y) && close(many.account.unwrap().y, account.y),
            "the tools stay on the bottom row"
        );
        let last = many
            .panel_bar
            .add
            .unwrap()
            .offset(many.panels.x, many.panels.y);
        assert!(close(last.center().1, many.settings.center().1));
        assert!(many.panels.y >= many.space_row.max_y());
        for icon in &many.panel_bar.icons {
            let icon = icon.offset(many.panels.x, many.panels.y);
            assert!(icon.x >= many.agents.max_x() && icon.max_x() <= account.x);
        }
        assert!(!many.tag_fits() || many.tag.max_x() <= many.panels.x);
    }

    #[test]
    fn panels_run_to_the_shelf_end_without_the_account() {
        let f = foot(240.0, 800.0, 3, 2, false, false);
        let add = f.panel_bar.add.unwrap().offset(f.panels.x, f.panels.y);
        assert!(close(add.max_x(), 240.0 - SHELF_EDGE));
    }

    #[test]
    fn the_narrowest_sidebar_still_fits_a_panel() {
        for account in [false, true] {
            let f = foot(MIN_WIDTH, 800.0, 3, 1, account, false);
            assert_eq!(f.panel_bar.icons.len(), 1);
            // Without the account the icon and its "+" share a row. With it,
            // they wrap upward, as more icons would.
            if !account {
                assert!(close(f.panel_bar.icons[0].y, f.panel_bar.add.unwrap().y));
            }
            assert!(f.panels.x >= f.agents.max_x());
            let end = f.account.map_or(MIN_WIDTH - SHELF_EDGE, |a| a.x);
            assert!(f.panels.max_x() <= end);
        }
    }

    #[test]
    fn the_update_button_sits_before_the_account_and_the_panels_give_way() {
        let f = foot(240.0, 800.0, 3, 2, true, true);
        let (update, account) = (f.update.unwrap(), f.account.unwrap());
        assert!(close(update.max_x() + TOOL_GAP, account.x));
        assert!(close(update.y, account.y));
        assert!(f.panels.max_x() <= update.x);
        // Without the account it takes the right end, under the "+".
        let alone = foot(240.0, 800.0, 3, 0, false, true);
        assert!(close(
            alone.update.unwrap().center().0,
            alone.new_space.center().0
        ));
        // No update, no button, and nothing else moves.
        let off = foot(240.0, 800.0, 3, 2, true, false);
        assert_eq!(off.update, None);
        assert_eq!(off.account, f.account);
        assert_eq!(off.settings, f.settings);
    }
}
