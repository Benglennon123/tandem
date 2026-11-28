//! Geometry of the agent tabs: a run of two-line rows below your tabs, under
//! one hairline. Each row shows its title, then the agent's status line.

use tandem_core::TabId;

use super::page::Gap;
use super::{ROW_GAP, Rect, SIDEBAR_PAD, SidebarItem};
use crate::model::browser::Section;
use crate::tokens::space;

/// Height of an agent tab's row: its title, then the agent's line in mono.
pub const AGENT_ROW_HEIGHT: f64 = 40.0;
/// The band above the agent tabs. The hairline that parts them from yours sits
/// in its middle.
pub const AGENT_RULE_BAND: f64 = space::S8;

/// Lays out the agent tabs from `top` down. Pushes their rows and drop gaps,
/// and returns the frame of the whole run, hairline band included. Its `max_y`
/// is where the next thing goes.
pub(super) fn lay_out(
    tabs: &[TabId],
    top: f64,
    inner: f64,
    items: &mut Vec<(SidebarItem, Rect)>,
    gaps: &mut Vec<Gap>,
) -> Rect {
    let mut y = top + AGENT_RULE_BAND;
    // Just under the hairline, a dragged tab lands first.
    gaps.push(Gap::plain(Section::Agents, 0, top, y - ROW_GAP / 2.0));
    for (index, id) in tabs.iter().enumerate() {
        let row = Rect::new(SIDEBAR_PAD, y, inner, AGENT_ROW_HEIGHT);
        items.push((SidebarItem::Tab(*id), row));
        if index > 0 {
            let above = row.y - ROW_GAP / 2.0;
            gaps.push(Gap::plain(Section::Agents, index, above, above));
        }
        y += AGENT_ROW_HEIGHT + ROW_GAP;
    }
    let below = y - ROW_GAP / 2.0;
    gaps.push(Gap::plain(Section::Agents, tabs.len(), below, below));
    Rect::new(SIDEBAR_PAD, top, inner, y - ROW_GAP - top)
}
