//! Agent tab rows and the joined tab.
//!
//! Agent tabs sit under one hairline below your tabs. Each row shows its title,
//! then the agent's status line in mono, the agent's voice, with a dot at the
//! right that breathes while the agent works. No panel and no outline: the
//! words and the dot carry it. The joined tab is the active row drawn in
//! `sheet` and carried to the sidebar's edge by a bridge, so it runs into the
//! page it shows.

use super::*;
use crate::model::AgentTab;
use crate::model::Space;
use crate::model::Tone;
use crate::model::agents::{GroupState, status_line};
use crate::model::layout::{AGENT_RULE_BAND, SpaceLayout};

/// X of a tab row's title: after the favicon.
pub(super) const TITLE_X: f64 = space::S8 + ROW_BADGE + space::S8;

impl State {
    /// How an agent tab's state shows, after the agent activity setting.
    pub(super) fn agent_tone(&self, agent: &AgentTab) -> Tone {
        self.appearance.tone(GroupState::of([&agent.control]))
    }

    /// Fills in a tab row's status line and stacks the title over it. A tab
    /// with no agent hides the line and centres its title.
    pub(super) fn update_agent_line(&self, agent: Option<&AgentTab>, row: &RowViews) {
        let (Some(title), Some(line)) = (&row.title, &row.status) else {
            return;
        };
        let size = row.root.bounds().size;
        let width = (size.width - TITLE_X - CLOSE_BUTTON - space::S8).max(0.0);
        let Some(agent) = agent else {
            line.setHidden(true);
            place_label(title, TITLE_X, width, size.height);
            return;
        };
        set_text(line, &status_line(agent));
        let tint = match self.agent_tone(agent) {
            Tone::Alert => Color::NeedsYou,
            Tone::Live => Color::Accent,
            Tone::Quiet => Color::Ink3,
        };
        line.setTextColor(Some(&color(tint)));
        line.setHidden(false);
        let title_h = title.intrinsicContentSize().height.ceil();
        let line_h = line.intrinsicContentSize().height.ceil();
        let top = ((size.height - title_h - line_h) / 2.0).round();
        title.setFrame(ns_rect(Rect::new(TITLE_X, top, width, title_h)));
        line.setFrame(ns_rect(Rect::new(TITLE_X, top + title_h, width, line_h)));
    }

    /// Shows an agent tab's dot: the accent, breathing, while the agent works,
    /// or still in `needs-you` while it waits. It sits where the close button
    /// does, and gives way to it on hover.
    pub(super) fn update_agent_dot(&self, agent: Option<&AgentTab>, row: &RowViews, hovered: bool) {
        let Some(dot) = &row.pulse else {
            return;
        };
        let tone = agent.map(|a| self.agent_tone(a));
        let fill = match tone {
            Some(Tone::Live) => Some(Color::Accent),
            Some(Tone::Alert) => Some(Color::NeedsYou),
            Some(Tone::Quiet) | None => None,
        };
        let show = fill.is_some() && !hovered;
        dot.setHidden(!show);
        if let Some(fill) = fill {
            dot.set_fill(Fill::Status(fill));
            let size = row.root.bounds().size;
            let x = size.width - space::S8 - (CLOSE_BUTTON + STATUS_DOT) / 2.0;
            let y = (size.height - STATUS_DOT) / 2.0;
            dot.setFrame(ns_rect(Rect::new(
                x.round(),
                y.round(),
                STATUS_DOT,
                STATUS_DOT,
            )));
        }
        breathe(dot, show && tone == Some(Tone::Live));
        // A kept tab shows a lock there instead, in `ink-3`.
        if let Some(lock) = &row.lock {
            let kept = agent.is_some_and(|a| a.control == Control::Kept && !a.done);
            lock.setHidden(!kept || hovered);
            if kept {
                let size = row.root.bounds().size;
                let x = size.width - space::S8 - (CLOSE_BUTTON + STATUS_LOCK) / 2.0;
                let y = (size.height - STATUS_LOCK) / 2.0;
                lock.setFrame(ns_rect(Rect::new(
                    x.round(),
                    y.round(),
                    STATUS_LOCK,
                    STATUS_LOCK,
                )));
            }
        }
    }

    /// Frames the hairline over the agent tabs and the joined tab's bridge on
    /// one page. The bridge only shows while the sidebar sits beside the page,
    /// not while it floats over it.
    pub(super) fn apply_agent_frames(
        &self,
        page: &PageViews,
        space: &Space,
        layout: &SpaceLayout,
        chrome: &ChromeLayout,
        dragged: Option<SidebarItem>,
    ) {
        match layout.agents {
            // In the strip the hairline stands upright before the agent tabs.
            Some(rect) if layout.is_across() => {
                let line = Rect::new(
                    rect.x + (AGENT_RULE_BAND / 2.0).round(),
                    rect.y + space::S4,
                    HAIRLINE,
                    (rect.height - 2.0 * space::S4).max(0.0),
                );
                page.agent_rule.setFrame(ns_rect(line));
                page.agent_rule.setHidden(false);
            }
            Some(rect) => {
                // Inset like the hairline over your tabs.
                let line = Rect::new(
                    rect.x + space::S8,
                    rect.y + (AGENT_RULE_BAND / 2.0).round(),
                    (rect.width - 2.0 * space::S8).max(0.0),
                    HAIRLINE,
                );
                page.agent_rule.setFrame(ns_rect(line));
                page.agent_rule.setHidden(false);
            }
            None => page.agent_rule.setHidden(true),
        }
        let active = space.active().map(SidebarItem::Tab);
        // The bridge sits behind the active row, in the page or the list with it.
        let in_list = active
            .and_then(|a| layout.items.iter().position(|(i, _)| *i == a))
            .is_some_and(|n| n >= layout.fixed);
        let parent = if in_list { &page.list } else { &page.view };
        super::sidebar::hang(&page.bridge, parent, true);
        let row = active
            // In the strip the address bar sits between the tabs and the page,
            // so no row joins it.
            .filter(|item| {
                Some(*item) != dragged && !chrome.sidebar_floats && !layout.is_across()
            })
            .and_then(|item| layout.rect_of(item));
        match row {
            Some(r) => {
                // Starts under the row's rounded end nearest the page and runs to
                // the sidebar's edge, where the page sheet begins.
                let bridge = match self.sidebar.side() {
                    SidebarSide::Left => {
                        let x = r.max_x() - radius::ROW;
                        Rect::new(x, r.y, (chrome.sidebar.width - x).max(0.0), r.height)
                    }
                    SidebarSide::Right => Rect::new(0.0, r.y, r.x + radius::ROW, r.height),
                    SidebarSide::Top => Rect::default(),
                };
                page.bridge.setFrame(ns_rect(bridge));
                page.bridge.setHidden(false);
            }
            None => page.bridge.setHidden(true),
        }
    }
}
