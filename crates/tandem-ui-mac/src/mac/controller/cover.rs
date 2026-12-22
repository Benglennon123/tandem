//! A page the chrome shows in place of the web: the welcome, settings or agents.
//!
//! The views are built by `mac::settings` and `agent_center`. This module hosts one
//! at a time on the page sheet, where a web page would be. The sidebar and the
//! command bar keep working. Showing another tab or space leaves the page, and
//! Cmd+W closes it instead of the tab under it.
//!
//! The welcome brings the sidebar out, so what the human picks shows there as they
//! pick it. When it closes with no page open, the command bar opens.

use super::site_icons::{IconWatcher, watch_site_icons};
use super::*;
use crate::mac::main_queue::ticket;

/// Which page covers the sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CoverPage {
    /// The first-run welcome.
    Welcome,
    /// Settings.
    Settings,
    /// The agents page.
    Agents,
}

impl CoverPage {
    /// What the address bar reads while it shows: its words and SF Symbol.
    pub(super) fn title(self) -> (&'static str, &'static str) {
        match self {
            Self::Welcome => ("Welcome", "macwindow"),
            Self::Settings => ("Settings", "gearshape"),
            Self::Agents => ("Agents", "brain"),
        }
    }
}

/// Runs once a covering page has left the sheet.
type OnGone = Box<dyn FnOnce()>;

/// The covering page, while it shows.
#[derive(Default)]
pub(super) struct Cover {
    view: Option<Retained<NSView>>,
    page: Option<CoverPage>,
    /// The active tab and space when the page opened. Leaving either closes it.
    under: (Option<TabId>, usize),
    /// Tells the page it is gone, however it left.
    gone: Option<OnGone>,
}

impl State {
    /// The page on the sheet in place of the web, if one shows.
    pub(super) fn cover_page(&self) -> Option<CoverPage> {
        self.cover.page
    }

    /// True while a page sits on the page sheet in place of the web.
    pub(super) fn cover_open(&self) -> bool {
        self.cover.page.is_some()
    }

    /// Closes the page instead of running `command`, if it should. True if it did.
    pub(super) fn cover_takes(&mut self, command: Command) -> bool {
        if self.cover_open() && command == Command::CloseTab {
            self.leave_cover();
            return true;
        }
        false
    }

    /// Runs on every render. The page leaves when another tab or space shows, and
    /// stays above the tab views mounted under it.
    pub(super) fn cover_follow(&mut self) {
        if !self.cover_open() {
            return;
        }
        if self.cover_under() != self.cover.under {
            tracing::info!("left a page for a tab");
            self.drop_cover();
            return;
        }
        let Some(view) = self.cover.view.clone() else {
            return;
        };
        let clip = &self.ui.clip;
        let on_top = clip
            .subviews()
            .lastObject()
            .is_some_and(|last| std::ptr::eq(&*last, &*view));
        if !on_top {
            view.removeFromSuperview();
            view.setFrame(clip.bounds());
            clip.addSubview(&view);
        }
    }

    fn cover_under(&self) -> (Option<TabId>, usize) {
        (
            self.browser.active_tab().map(|t| t.id),
            self.browser.active_space_index(),
        )
    }

    /// Shows `view` as `page`, replacing any page already there. `gone` runs once
    /// it has left.
    fn show_cover(&mut self, view: &NSView, page: CoverPage, gone: OnGone) {
        if let Some(old) = self.cover.view.take() {
            old.removeFromSuperview();
        }
        if let Some(gone) = self.cover.gone.take() {
            tell_gone(gone);
        }
        if page == CoverPage::Welcome {
            // A fresh profile opens the command bar at launch. It waits until the end.
            self.command.close();
            if self.sidebar.is_compact() {
                self.sidebar.toggle_compact();
            }
        }
        let clip = &self.ui.clip;
        view.setFrame(clip.bounds());
        view.setAutoresizingMask(fill_mask());
        view.setAlphaValue(0.0);
        clip.addSubview(view);
        self.cover.view = Some(objc2::Message::retain(view));
        self.cover.page = Some(page);
        self.cover.gone = Some(gone);
        self.cover.under = self.cover_under();
        // Return, Escape and the arrows go to the page.
        self.ui.window.makeFirstResponder(Some(view));
        self.render(0.0);
        animate(FADE_DURATION, || view.setAlphaValue(1.0));
        tracing::info!(?page, "cover shown");
    }

    /// True while `view` is the page showing.
    fn cover_is(&self, view: &NSView) -> bool {
        self.cover
            .view
            .as_deref()
            .is_some_and(|v| std::ptr::eq(v, view))
    }

    /// Fades `view` out, if it still shows.
    fn close_cover(&mut self, view: &NSView) {
        if self.cover_is(view) {
            self.leave_cover();
        }
    }

    /// Fades the page out. After the welcome, with no page open, the command bar
    /// opens, so the first thing to do is type.
    fn leave_cover(&mut self) {
        let page = self.drop_cover();
        if page == Some(CoverPage::Welcome) && self.browser.active_tab().is_none() {
            self.open_command(CommandMode::NewTab);
        }
        self.render(FADE_DURATION);
    }

    /// Fades the page out with no render. Returns which it was.
    fn drop_cover(&mut self) -> Option<CoverPage> {
        let view = self.cover.view.take()?;
        let fading = view.clone();
        animate_then(
            ROWS_DURATION,
            Ease::In,
            || fading.setAlphaValue(0.0),
            move || view.removeFromSuperview(),
        );
        if let Some(gone) = self.cover.gone.take() {
            tell_gone(gone);
        }
        tracing::info!("cover closed");
        self.cover.page.take()
    }
}

/// Runs `gone` on the next turn of the main queue, since the page may reach back
/// into the window that is letting it go.
fn tell_gone(gone: OnGone) {
    ticket(move |()| gone()).complete(());
}

/// How the welcome and settings reach the browser window they show in. Get one
/// from [`crate::mac::BrowserChrome::cover_host`]. It does not keep the window alive.
#[derive(Clone)]
pub struct CoverHost {
    controller: Weak<ChromeController>,
}

impl CoverHost {
    pub(crate) fn new(controller: &ChromeController) -> Self {
        Self {
            controller: Weak::from(controller),
        }
    }

    fn with_state<R>(&self, f: impl FnOnce(&mut State) -> R) -> Option<R> {
        self.controller.load()?.with_state(f)
    }

    /// True if both reach the same window.
    pub(crate) fn same_window(&self, other: &Self) -> bool {
        match (self.controller.load(), other.controller.load()) {
            (Some(a), Some(b)) => std::ptr::eq(&*a, &*b),
            _ => false,
        }
    }

    /// Shows `view` on the page sheet as `page`. False if the window is gone.
    pub(crate) fn show(&self, view: &NSView, page: CoverPage) -> bool {
        self.show_until(view, page, || {})
    }

    /// Shows `view` as [`Self::show`] does, then runs `gone` once it has left,
    /// whether it closed itself or the human went to a tab.
    pub(crate) fn show_until(
        &self,
        view: &NSView,
        page: CoverPage,
        gone: impl FnOnce() + 'static,
    ) -> bool {
        self.with_state(|s| s.show_cover(view, page, Box::new(gone)))
            .is_some()
    }

    /// True while `view` shows in the window.
    pub(crate) fn showing(&self, view: &NSView) -> bool {
        self.with_state(|s| s.cover_is(view)).unwrap_or(false)
    }

    /// Takes `view` out of the window, if it still shows.
    pub(crate) fn close(&self, view: &NSView) {
        self.with_state(|s| s.close_cover(view));
    }

    /// The URLs of the Essentials shown now, so the welcome does not suggest them.
    pub(crate) fn essential_urls(&self) -> Vec<String> {
        self.with_state(|s| {
            let browser = s.browser();
            browser
                .essentials()
                .iter()
                .filter_map(|id| browser.tab(*id).map(|t| t.url.clone()))
                .collect()
        })
        .unwrap_or_default()
    }

    /// Asks for the site icons of `pages` before any visit, ahead of icons
    /// asked for the sidebar. Calls `watcher` each time one arrives, while the
    /// caller holds it.
    pub(crate) fn request_site_icons(&self, pages: &[String], watcher: &IconWatcher) {
        watch_site_icons(watcher);
        self.with_state(|s| s.request_icons_first(pages));
    }

    /// The icon a tile for `url` shows in this window's appearance, or `None`
    /// for the letter.
    pub(crate) fn site_icon(&self, url: &str) -> Option<Arc<[u8]>> {
        self.with_state(|s| s.page_icon(url)).flatten()
    }

    /// Adds a page to the end of the Essentials shown now, without opening it.
    /// Returns its tab, or `None` when the grid is full.
    pub(crate) fn add_essential_page(&self, url: &str, title: &str) -> Option<TabId> {
        self.with_state(|s| s.add_essential_page(url, title))
            .flatten()
    }

    /// Takes back a page [`Self::add_essential_page`] added.
    pub(crate) fn drop_essential_page(&self, tab: TabId) {
        self.with_state(|s| s.drop_essential_page(tab));
    }
}
