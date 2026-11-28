//! Glance: a Shift-clicked link previewed in a floating card over the active tab.
//!
//! The model is [`crate::model::glance`]. This module owns the card's views and the
//! preview's page view, and keeps them in step with the model on every render:
//!
//! - `card`: the scrim, the sheet, the header and its buttons.
//! - `keys`: Escape dismisses and Command-Return promotes, while a Glance is open.
//!
//! The preview's page is a real page with its own [`TabId`], asked from the content
//! source like any tab's. Dismissing drops it. "Open as tab" moves the same view into
//! the sidebar below the opener, so the page does not load again.

mod card;
mod keys;

use objc2::MainThreadMarker;
use objc2::rc::{Retained, Weak};
use objc2_app_kit::NSView;
use tandem_core::TabId;

use super::{ChromeController, ROWS_DURATION, State, fill_mask};
use crate::mac::style::{FADE_DURATION, animate, reduce_motion};
use crate::model::NavState;
use crate::model::glance::{Glances, card_frame};
use crate::model::layout::ChromeLayout;

/// The window's Glance: its model, its card and the preview's page.
pub(super) struct GlanceCard {
    pub(super) glances: Glances,
    card: card::Card,
    /// The preview's page view, while one is shown.
    page: Option<(TabId, Retained<NSView>)>,
    controller: Weak<ChromeController>,
    /// Watches Escape and Command-Return while a Glance is open.
    keys: Option<keys::KeyMonitor>,
}

impl GlanceCard {
    /// The preview's tab and the card's view, while a Glance shows.
    pub(super) fn shown(&self) -> Option<(TabId, &NSView)> {
        let (tab, _) = self.page.as_ref()?;
        Some((*tab, &self.card.host))
    }

    /// Builds the hidden card inside `root`, below `above` so the command bar covers it.
    pub(super) fn new(
        mtm: MainThreadMarker,
        controller: &ChromeController,
        root: &NSView,
        above: &NSView,
    ) -> Self {
        Self {
            glances: Glances::default(),
            card: card::Card::new(mtm, controller, root, above),
            page: None,
            controller: Weak::from(controller),
            keys: None,
        }
    }
}

impl State {
    /// Previews `url` in a Glance over `opener`, as a Shift-clicked link asks. A link
    /// from a tab that is not on screen opens as a tab instead.
    pub(crate) fn open_glance(&mut self, opener: TabId, url: &str) {
        let active = self.browser.active_tab().map(|t| t.id);
        if active != Some(opener) && !self.glance.glances.holds(opener) {
            self.open_tab(url);
            return;
        }
        let opened = self.glance.glances.open(opener, url);
        if let Some(old) = opened.replaced {
            self.drop_glance_page(old);
        }
        self.render(0.0);
    }

    /// Closes the Glance and gives focus back to the page under it.
    pub(crate) fn dismiss_glance(&mut self) {
        if let Some(tab) = self.glance.glances.dismiss() {
            self.drop_glance_page(tab);
            if let Some(active) = self.browser.active_tab().map(|t| t.id) {
                self.content.focus_page(active);
            }
            self.render(0.0);
        }
    }

    /// Turns the Glance into a real tab just below its opener, keeping its page.
    pub(crate) fn promote_glance(&mut self) {
        let Some(promotion) = self.glance.glances.promote() else {
            return;
        };
        let id = promotion.tab.id;
        if let Some((tab, view)) = self.glance.page.take() {
            view.removeFromSuperview();
            if tab == id {
                self.tab_views.insert(id, view);
            } else {
                self.content.tab_closed(tab);
            }
        }
        self.browser.insert_below(promotion.tab, promotion.opener);
        self.history_url_committed(id);
        self.render(ROWS_DURATION);
    }

    /// True when `tab` is the open Glance's page.
    pub(crate) fn holds_glance(&self, tab: TabId) -> bool {
        self.glance.glances.holds(tab)
    }

    /// Takes a page report for the Glance's page. Returns false if `tab` is not it.
    pub(super) fn glance_report(&mut self, tab: TabId, report: GlanceReport<'_>) -> bool {
        let glances = &mut self.glance.glances;
        if !glances.holds(tab) {
            return false;
        }
        let changed = match report {
            GlanceReport::Title(title) => glances.set_title(tab, title),
            GlanceReport::Url(url) => glances.set_url(tab, url),
            GlanceReport::Nav(nav) => glances.set_nav(tab, nav),
            GlanceReport::Favicon(png) => glances.set_favicon(tab, png),
        };
        if changed && let Some(g) = glances.current() {
            self.glance.card.set_header(&g.host(), &g.title());
        }
        true
    }

    /// Shows the card over the active tab while its Glance is open, and hides it
    /// otherwise. A Glance whose opener left the screen is dismissed here.
    pub(super) fn sync_glance(&mut self, chrome: &ChromeLayout) {
        let active = self.browser.active_tab().map(|t| t.id);
        if let Some(gone) = self.glance.glances.follow_active(active) {
            self.drop_glance_page(gone);
        }
        let Some(glance) = self.glance.glances.current().cloned() else {
            self.glance.card.set_hidden(true);
            self.glance.keys = None;
            return;
        };

        let card = card_frame(chrome.content);
        self.glance
            .card
            .layout(chrome.content, chrome.content_radius, card);
        self.glance.card.set_header(&glance.host(), &glance.title());

        if self.glance.page.as_ref().map(|p| p.0) != Some(glance.tab.id) {
            let mtm = self.mtm;
            let profile = self.browser.profile_of(glance.tab.id);
            let view = self.content.view_for_tab(&glance.tab, profile, mtm);
            view.setFrame(self.glance.card.page.bounds());
            view.setAutoresizingMask(fill_mask());
            self.glance.card.page.addSubview(&view);
            self.glance.page = Some((glance.tab.id, view));
            self.content.tab_shown(glance.tab.id);
            tracing::debug!(tab = %glance.tab.id, host = %glance.host(), "glance shown");
        }

        if self.glance.card.host.isHidden() {
            self.glance.card.set_hidden(false);
            if !reduce_motion() {
                let (scrim, host) = (
                    self.glance.card.scrim.clone(),
                    self.glance.card.host.clone(),
                );
                scrim.setAlphaValue(0.0);
                host.setAlphaValue(0.0);
                animate(FADE_DURATION, || {
                    scrim.setAlphaValue(1.0);
                    host.setAlphaValue(1.0);
                });
            }
        }
        if self.glance.keys.is_none() {
            self.glance.keys = keys::watch(&self.glance.controller);
        }
    }

    /// Drops the Glance without a render, as the window closes.
    pub(super) fn drop_glance(&mut self) {
        self.glance.keys = None;
        if let Some(tab) = self.glance.glances.dismiss() {
            self.drop_glance_page(tab);
        }
    }

    /// Removes the Glance page view for `tab` and tells the content source.
    fn drop_glance_page(&mut self, tab: TabId) {
        if let Some((shown, view)) = self.glance.page.take_if(|p| p.0 == tab) {
            view.removeFromSuperview();
            debug_assert_eq!(shown, tab);
        }
        self.content.tab_closed(tab);
    }
}

/// A page report routed to the Glance instead of a sidebar tab.
pub(super) enum GlanceReport<'a> {
    /// The page title changed.
    Title(&'a str),
    /// The main frame moved to a new URL.
    Url(&'a str),
    /// Loading or history changed.
    Nav(NavState),
    /// The page's favicon, as PNG bytes.
    Favicon(Vec<u8>),
}
