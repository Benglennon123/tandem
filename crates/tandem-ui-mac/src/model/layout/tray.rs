//! Geometry of the agent tray: a recessed panel below your tabs that holds
//! every agent tab, one group per agent, each under a header naming it.

use tandem_core::TabId;

use super::page::Gap;
use super::{ROW_GAP, ROW_HEIGHT, Rect, SIDEBAR_PAD, SidebarItem};
use crate::model::agents::runs;
use crate::model::browser::Section;
use crate::tokens::space;

/// Padding inside the tray, between its edge and the rows.
pub const TRAY_PAD: f64 = space::S4;
/// Height of an agent's group header in the tray.
pub const AGENT_HEADER_HEIGHT: f64 = space::S24;
/// Room above every group header but the first.
const GROUP_SPACE: f64 = space::S4;

/// Lays out the tray from `y` down. Pushes its headers, rows and drop gaps, and
/// returns the tray's frame. Its `max_y` is where the next thing goes.
pub(super) fn lay_out<'n>(
    tabs: &[TabId],
    agent_of: impl Fn(TabId) -> Option<&'n str>,
    top: f64,
    inner: f64,
    items: &mut Vec<(SidebarItem, Rect)>,
    gaps: &mut Vec<Gap>,
) -> Rect {
    let x = SIDEBAR_PAD + TRAY_PAD;
    let width = (inner - 2.0 * TRAY_PAD).max(0.0);
    let mut y = top + TRAY_PAD;
    let mut index = 0;
    for (n, run) in runs(tabs, agent_of).into_iter().enumerate() {
        if n > 0 {
            y += GROUP_SPACE;
        }
        let head = Rect::new(x, y, width, AGENT_HEADER_HEIGHT);
        items.push((SidebarItem::AgentGroup(run[0]), head));
        if index == 0 {
            // The first header takes a drop at the top of the tray.
            gaps.push(Gap::plain(
                Section::Agents,
                0,
                head.center().1,
                head.max_y(),
            ));
        }
        y += AGENT_HEADER_HEIGHT;
        for id in run {
            let row = Rect::new(x, y, width, ROW_HEIGHT);
            items.push((SidebarItem::Tab(*id), row));
            if index > 0 {
                let above = row.y - ROW_GAP / 2.0;
                gaps.push(Gap::plain(Section::Agents, index, above, above));
            }
            y += ROW_HEIGHT + ROW_GAP;
            index += 1;
        }
    }
    let below = y - ROW_GAP / 2.0;
    gaps.push(Gap::plain(Section::Agents, index, below, below));
    let bottom = y - ROW_GAP + TRAY_PAD;
    Rect::new(SIDEBAR_PAD, top, inner, bottom - top)
}
