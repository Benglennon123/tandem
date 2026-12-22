//! Making a link rule from a quick window: the menu beside its "Open in" button.
//!
//! Picking a space opens every later link to that site there, and moves this page
//! there now. The settings keep the rule, so it goes to them through the window
//! coordinator.

use tandem_core::{SpaceKey, TabId};
use tandem_settings::LinkSite;

use super::super::{ChromeController, State};
use crate::mac::windows::WindowRequest;
use crate::mac::{MenuLine, pop_up_at_pointer};
use crate::model::link_rules::{LinkSpace, RuleLine, rule_menu};

impl State {
    /// This window's spaces, for a link rule to name.
    pub(crate) fn link_spaces(&self) -> Vec<LinkSpace> {
        self.browser
            .spaces()
            .iter()
            .map(|s| LinkSpace {
                key: s.key(),
                name: s.name().to_owned(),
            })
            .collect()
    }

    /// Opens a link from another app as a tab in the space `key` names, and shows
    /// that space. `None` when this window does not have it.
    pub(crate) fn open_in_space(&mut self, key: SpaceKey, url: &str) -> Option<TabId> {
        let index = self.browser.space_with_key(key)?;
        self.browser.switch_space(index);
        Some(self.open_tab(url))
    }

    /// Asks the settings to keep a rule, and points the quick window for `tab` at
    /// the rule's space. False when the window or the space is gone.
    fn make_quick_rule(&mut self, tab: TabId, site: LinkSite, key: SpaceKey) -> bool {
        let Some(index) = self.browser.space_with_key(key) else {
            return false;
        };
        let space = &self.browser.spaces()[index];
        if !self.quick.links.send_to(tab, space.id(), space.profile()) {
            return false;
        }
        self.request(WindowRequest::LinkRule { site, space: key });
        tracing::info!(%tab, "link rule made from a quick window");
        true
    }
}

impl ChromeController {
    /// Lists the spaces under the pointer and makes the rule picked. The menu runs
    /// its own event loop, so the state is not held while it is open.
    pub(super) fn choose_quick_rule(&self, tab: TabId) {
        let lines = self
            .with_state(|s| {
                let asked = s.quick.links.get(tab)?.asked.clone();
                Some(rule_menu(&asked, &s.link_spaces()))
            })
            .flatten()
            .unwrap_or_default();
        if lines.is_empty() {
            return;
        }
        let shown: Vec<MenuLine> = lines.iter().map(menu_line).collect();
        let picked = pop_up_at_pointer(&shown).and_then(|i| lines.into_iter().nth(i));
        let Some(RuleLine::Pick { site, space }) = picked else {
            return;
        };
        if self.with_state(|s| s.make_quick_rule(tab, site, space.key)) == Some(true) {
            self.move_quick_to_space(tab);
        }
    }
}

fn menu_line(line: &RuleLine) -> MenuLine {
    let (title, enabled) = match line {
        RuleLine::Separator => return MenuLine::Separator,
        RuleLine::Heading(words) => (words, false),
        RuleLine::Pick { space, .. } => (&space.name, true),
    };
    MenuLine::Choice {
        title: title.clone(),
        checked: false,
        enabled,
    }
}
