//! Placing an existing tab just below another, as a promoted Glance lands.

use tandem_core::TabId;

use super::{Browser, Section, Tab};

impl Browser {
    /// Adds `tab` to the tab group just below `opener` and shows it. An opener
    /// outside the tab group puts it at the top of its space's group. An opener
    /// that is gone puts it in the active space, like a moved-in tab. An opener in
    /// a folder of the tab list takes the tab into its folder.
    pub fn insert_below(&mut self, tab: Tab, opener: TabId) -> TabId {
        let Some(index) = self.space_index_of(opener) else {
            return self.attach(tab);
        };
        let id = tab.id;
        let at = match self.spaces[index].position(opener) {
            Some((Section::Tabs, i)) => i + 1,
            _ => 0,
        };
        self.list_mut(index, Section::Tabs).insert(at, id);
        let space = &mut self.spaces[index];
        space.set_collapsed(Section::Tabs, false);
        space.set_active(Some(id));
        self.active_space = index;
        self.tabs.insert(id, tab);
        self.placed(id, Section::Tabs);
        self.join_folder_of(id, opener);
        tracing::debug!(%opener, %id, "tab placed below its opener");
        id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lands_right_below_the_opener_and_shows() {
        let mut b = Browser::default();
        let first = b.open_tab("https://a.test", "");
        let last = b.open_tab("https://c.test", "");
        b.activate(first).expect("activate");
        let tab = Tab::new("https://b.test", "B");
        let id = b.insert_below(tab, first);
        assert_eq!(b.active_space().tabs(), &[first, id, last][..]);
        assert_eq!(b.active_tab().map(|t| t.id), Some(id));
        assert_eq!(b.tab(id).map(|t| t.title.as_str()), Some("B"));
    }

    #[test]
    fn a_pinned_opener_puts_it_at_the_top_of_the_tabs() {
        let mut b = Browser::default();
        let pinned = b.open_tab("https://p.test", "");
        let other = b.open_tab("https://o.test", "");
        b.set_pinned(pinned, true).expect("pin");
        let id = b.insert_below(Tab::new("https://n.test", ""), pinned);
        assert_eq!(b.active_space().tabs(), &[id, other][..]);
    }

    #[test]
    fn a_missing_opener_still_adds_the_tab() {
        let mut b = Browser::default();
        let id = b.insert_below(Tab::new("https://n.test", ""), TabId::new());
        assert_eq!(b.active_tab().map(|t| t.id), Some(id));
    }
}
