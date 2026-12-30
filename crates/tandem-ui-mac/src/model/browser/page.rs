//! What pages report back, and the URLs the human typed.

use std::sync::Arc;

use tandem_core::TabId;

use super::super::tab::host_of;
use super::{Browser, NavState};
use crate::UiMacError;
use crate::tokens::Rgb;

/// Most typed URLs kept for command bar suggestions.
const TYPED_LIMIT: usize = 256;

impl Browser {
    /// Points a tab at a new URL and remembers it as typed.
    pub fn navigate(&mut self, tab: TabId, url: impl Into<String>) -> Result<(), UiMacError> {
        let url = url.into();
        let t = self.tab_mut(tab)?;
        if host_of(&t.url) != host_of(&url) {
            t.favicon = None;
        }
        t.url.clone_from(&url);
        t.title.clear();
        self.used_by_human(tab);
        self.record_typed(url);
        Ok(())
    }

    /// Sets a tab's URL as the page reports it, after a link or redirect.
    /// Keeps the title and does not count as typed. Drops the favicon when the
    /// site changes, so another site's icon never shows.
    pub fn set_url(&mut self, tab: TabId, url: impl Into<String>) -> Result<(), UiMacError> {
        let t = self.tab_mut(tab)?;
        let url = url.into();
        if host_of(&t.url) != host_of(&url) {
            t.favicon = None;
        }
        t.url = url;
        Ok(())
    }

    /// Sets a tab's favicon as PNG bytes, or clears it with `None`.
    pub fn set_favicon(&mut self, tab: TabId, png: Option<Arc<[u8]>>) -> Result<(), UiMacError> {
        self.tab_mut(tab)?.favicon = png;
        Ok(())
    }

    /// Sets whether a tab plays sound, as the page reports it.
    pub fn set_audio_playing(&mut self, tab: TabId, playing: bool) -> Result<(), UiMacError> {
        self.tab_mut(tab)?.audio.playing = playing;
        Ok(())
    }

    /// Sets the color a tab's page shows beside its row, as the page reports it.
    pub fn set_page_color(&mut self, tab: TabId, color: Rgb) -> Result<(), UiMacError> {
        self.tab_mut(tab)?.page_color = Some(color);
        Ok(())
    }

    /// Mutes or unmutes a tab. Returns the new muted state.
    pub fn toggle_muted(&mut self, tab: TabId) -> Result<bool, UiMacError> {
        let t = self.tab_mut(tab)?;
        t.audio.muted = !t.audio.muted;
        Ok(t.audio.muted)
    }

    /// Sets a tab's title, as reported by the page.
    pub fn set_title(&mut self, tab: TabId, title: impl Into<String>) -> Result<(), UiMacError> {
        self.tab_mut(tab)?.title = title.into();
        Ok(())
    }

    /// Sets a tab's loading and history state, as the page reports it.
    pub fn set_nav(&mut self, tab: TabId, nav: NavState) -> Result<(), UiMacError> {
        self.tab_mut(tab)?.nav = nav;
        Ok(())
    }

    /// Remembers a typed URL, most recent first, without duplicates.
    pub fn record_typed(&mut self, url: impl Into<String>) {
        let url = url.into();
        self.typed.retain(|u| *u != url);
        self.typed.insert(0, url);
        self.typed.truncate(TYPED_LIMIT);
    }

    /// Typed URLs, most recent first.
    #[must_use]
    pub fn typed_urls(&self) -> &[String] {
        &self.typed
    }

    /// Forgets every typed URL, as clearing browsing data does.
    pub fn clear_typed(&mut self) {
        self.typed.clear();
    }
}
