//! The page a pinned tab was pinned on, and unloading pinned tabs.
//!
//! Pinned tabs are the bookmarks (ADR 0009). Each remembers the URL it was
//! pinned on. When it wanders off, the sidebar offers the way back, or to make
//! the current page the pinned one. Closing a pinned tab unloads it: the row
//! stays, back on its pinned page, and the page loads again when shown.
//! Essentials keep their page the same way, see [`Section::keeps_tabs`].
//!
//! [`Section::keeps_tabs`]: super::Section::keeps_tabs

use tandem_core::TabId;

use super::super::tab::{NavState, TabAudio, host_of};
use super::Browser;
use crate::UiMacError;

impl Browser {
    /// Points a pinned tab back at the page it was pinned on. Returns true when
    /// the URL changed, so the caller loads it. Tabs with no pinned page return false.
    pub fn back_to_pinned(&mut self, tab: TabId) -> Result<bool, UiMacError> {
        let t = self.tab_mut(tab)?;
        let Some(pinned) = t.pinned_url.clone() else {
            return Ok(false);
        };
        if !t.left_pinned_page() {
            return Ok(false);
        }
        if host_of(&t.url) != host_of(&pinned) {
            t.favicon = None;
        }
        t.url = pinned;
        t.title.clear();
        tracing::debug!(%tab, "back to pinned page");
        Ok(true)
    }

    /// Makes a pinned tab's current page its pinned page. Returns true when it changed.
    pub fn replace_pinned(&mut self, tab: TabId) -> Result<bool, UiMacError> {
        let t = self.tab_mut(tab)?;
        if t.pinned_url.is_none() || !t.left_pinned_page() {
            return Ok(false);
        }
        t.pinned_url = Some(t.url.clone());
        tracing::debug!(%tab, "pinned page replaced");
        Ok(true)
    }

    /// Sets a pinned tab's pinned page, as session restore does. Ignored for
    /// tabs outside a keeping section.
    pub fn set_pinned_url(&mut self, tab: TabId, url: impl Into<String>) -> Result<(), UiMacError> {
        let keeps = self.position(tab).is_some_and(|(s, _)| s.keeps_tabs());
        let t = self.tab_mut(tab)?;
        if keeps {
            t.pinned_url = Some(url.into());
        }
        Ok(())
    }

    /// Unloads a tab: it stays where it is, back on its pinned page if it has one,
    /// with no page state. If it was showing, the next tab shows instead, as on
    /// close. The caller drops its page view.
    pub fn unload(&mut self, tab: TabId) -> Result<(), UiMacError> {
        self.back_to_pinned(tab)?;
        let t = self.tab_mut(tab)?;
        t.nav = NavState::default();
        t.audio = TabAudio {
            playing: false,
            ..t.audio
        };
        let index = self
            .space_index_of(tab)
            .ok_or(UiMacError::UnknownTab(tab))?;
        let mate = self.spaces[index].split_of(tab).and_then(|s| s.other(tab));
        self.spaces[index].unsplit(tab);
        if self.spaces[index].active == Some(tab) {
            let next = mate.or_else(|| self.successor(index, tab));
            self.spaces[index].set_active(next);
        }
        tracing::debug!(%tab, "tab unloaded");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pinned_mail() -> (Browser, TabId) {
        let mut b = Browser::default();
        let mail = b.open_tab("https://mail.test/inbox", "Inbox");
        b.set_pinned(mail, true).unwrap();
        (b, mail)
    }

    #[test]
    fn back_to_pinned_returns_to_the_pinned_url() {
        let (mut b, mail) = pinned_mail();
        assert_eq!(b.back_to_pinned(mail), Ok(false), "already there");
        b.set_url(mail, "https://other.test/").unwrap();
        assert!(b.tab(mail).unwrap().left_pinned_page());
        assert_eq!(b.back_to_pinned(mail), Ok(true));
        let t = b.tab(mail).unwrap();
        assert_eq!(t.url, "https://mail.test/inbox");
        assert!(t.title.is_empty());
        assert!(!t.left_pinned_page());
    }

    #[test]
    fn replace_pinned_keeps_the_current_page() {
        let (mut b, mail) = pinned_mail();
        assert_eq!(b.replace_pinned(mail), Ok(false));
        b.set_url(mail, "https://mail.test/starred").unwrap();
        assert_eq!(b.replace_pinned(mail), Ok(true));
        let t = b.tab(mail).unwrap();
        assert_eq!(t.pinned_url.as_deref(), Some("https://mail.test/starred"));
        assert!(!t.left_pinned_page());
    }

    #[test]
    fn plain_tabs_have_no_pinned_page() {
        let mut b = Browser::default();
        let t = b.open_tab("https://a.test/", "A");
        b.set_url(t, "https://b.test/").unwrap();
        assert_eq!(b.back_to_pinned(t), Ok(false));
        assert_eq!(b.replace_pinned(t), Ok(false));
        b.set_pinned_url(t, "https://c.test/").unwrap();
        assert_eq!(b.tab(t).unwrap().pinned_url, None);
    }

    #[test]
    fn unload_of_the_only_tab_shows_nothing() {
        let (mut b, mail) = pinned_mail();
        b.set_audio_playing(mail, true).unwrap();
        b.unload(mail).unwrap();
        assert_eq!(b.active_tab(), None);
        assert_eq!(b.active_space().pinned(), &[mail]);
        assert!(!b.tab(mail).unwrap().audio.playing);
    }
}
