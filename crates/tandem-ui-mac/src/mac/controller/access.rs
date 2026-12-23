//! VoiceOver for the sidebar and the toolbar: tells every row, tile, dot and
//! tool what it is, and says out loud when an agent needs the human or is done.
//! The words come from `model::access`.

use super::*;
use crate::mac::access;
use crate::mac::views::PressAt;
use crate::model::access::{shelf, sidebar as said};

/// Where the "Clear" on the tabs hairline sits, in from the row's right edge.
const CLEAR_SPOT: f64 = space::S8 + (layout::CLEAR_WIDTH - space::S8) / 2.0;

impl State {
    /// Tells VoiceOver about the sidebar and toolbar as they are now, and says
    /// what agents need. Runs on every render. Unchanged views cost a compare.
    pub(super) fn update_access(&mut self) {
        self.access_rows();
        self.access_tools();
        self.announce_agents();
    }

    /// Rows, tiles and space dots.
    fn access_rows(&self) {
        let active_space = self.browser.active_space().id();
        for space in self.browser.spaces() {
            let Some(page) = self.ui.pages.get(&space.id()) else {
                continue;
            };
            // Only the space on screen speaks. The others slide in with a swipe.
            let shown = space.id() == active_space;
            page.view.set_quiet(!shown);
            if !shown {
                continue;
            }
            let pinned = space.section(Section::Pinned);
            for (item, row) in &page.rows {
                let described = match item {
                    SidebarItem::Header(section) => (section.clearable()
                        && !space.section(*section).is_empty())
                    .then(|| (said::clear(), PressAt::FromRight(CLEAR_SPOT))),
                    SidebarItem::Folder(f) => space.folder(*f).map(|f| {
                        (
                            said::folder(f.name(), f.tabs().len(), f.is_collapsed()),
                            PressAt::Middle,
                        )
                    }),
                    SidebarItem::NewTab => Some((said::new_tab(), PressAt::Middle)),
                    SidebarItem::Tab(t) | SidebarItem::Essential(t) => {
                        self.browser.tab(*t).map(|tab| {
                            let state = said::RowState {
                                selected: space.active() == Some(*t),
                                pinned: pinned.contains(t),
                                loading: tab.nav.loading,
                                split: space.split_of(*t).is_some(),
                            };
                            (said::tab_row(tab, state), PressAt::Middle)
                        })
                    }
                };
                match described {
                    Some((a, at)) => access::apply(&row.root, &a, at),
                    None => access::clear(&row.root),
                }
            }
        }
        for (id, tile) in &self.ui.tiles {
            if let Some(tab) = self.browser.tab(*id) {
                let selected = self.browser.active_space().active() == Some(*id);
                access::apply(&tile.root, &said::essential(tab, selected), PressAt::Middle);
            }
        }
        let active = self.browser.active_space_index();
        for (i, (dot, space)) in self.ui.dots.iter().zip(self.browser.spaces()).enumerate() {
            access::apply(
                dot,
                &said::space_dot(space.name(), i == active),
                PressAt::Middle,
            );
        }
        access::apply(&self.ui.new_space, &said::new_space(), PressAt::Middle);
    }

    /// The toolbar, the address bar and the shelf's own tools.
    fn access_tools(&self) {
        let compact = self.sidebar.is_compact();
        let active = self.browser.active_tab();
        let loading = active.is_some_and(|t| t.nav.loading);
        for (button, views) in &self.ui.tools {
            access::apply(
                &views.root,
                &shelf::toolbar(*button, compact, loading),
                PressAt::Middle,
            );
        }
        let shown = active
            .map(crate::model::Tab::address_label)
            .unwrap_or_default();
        access::apply(
            &self.ui.address.root,
            &shelf::address(&shown),
            PressAt::Middle,
        );
        if active.is_some_and(|t| !t.url.is_empty()) {
            access::apply(&self.ui.address.copy, &shelf::copy_url(), PressAt::Middle);
        } else {
            access::clear(&self.ui.address.copy);
        }
        access::apply(&self.ui.settings, &shelf::settings(), PressAt::Middle);
        self.access_strip();
        let needs_you = !self.ui.agents_dot.isHidden();
        access::apply(&self.ui.agents, &shelf::agents(needs_you), PressAt::Middle);
    }

    /// Says when an agent tab in this window starts to need the human, or is
    /// done. Nothing else: no steps, no take overs.
    fn announce_agents(&mut self) {
        let agents: Vec<_> = self
            .browser
            .tabs()
            .filter_map(|tab| tab.agent.as_ref().map(|a| (tab.id, tab.display_title(), a)))
            .collect();
        let said = self.announcer.update(
            agents
                .iter()
                .map(|(id, title, agent)| (*id, title.as_str(), *agent)),
        );
        for a in said {
            tracing::debug!(urgency = ?a.urgency, "agent announced");
            access::announce(&self.ui.root, &a.text, Some(a.urgency));
        }
    }
}
