//! A page the chrome shows in place of the web: the welcome or settings.
//!
//! The views are built by `mac::settings`. This module hosts one at a time, in
//! one of two places:
//!
//! - [`CoverMode::Window`], the welcome: over the whole window, above the sidebar,
//!   the page and the command bar. The sidebar does not peek and chrome commands
//!   wait, but the traffic lights stay so the window can still close. When it
//!   closes with no page open, the command bar opens.
//! - [`CoverMode::Page`], settings: on the page sheet, where a web page would be.
//!   The sidebar and the command bar keep working. Showing another tab or space
//!   leaves the page, and Cmd+W closes it instead of the tab under it.

use super::site_icons::{IconWatcher, watch_site_icons};
use super::*;

/// Where a covering page sits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CoverMode {
    /// Over the whole window.
    Window,
    /// On the page sheet, with the sidebar beside it.
    Page,
}

/// The covering page, while it shows.
#[derive(Default)]
pub(super) struct Cover {
    view: Option<Retained<NSView>>,
    mode: Option<CoverMode>,
    /// The active tab and space when a page cover opened. Leaving either closes it.
    under: (Option<TabId>, usize),
    /// What the address bar reads while a page cover shows: its words and symbol.
    title: (&'static str, &'static str),
}

/// What the address bar reads over settings.
const SETTINGS_TITLE: (&str, &str) = ("Settings", "gearshape");
/// What the address bar reads over the agents page.
pub(super) const AGENTS_TITLE: (&str, &str) = ("Agents", "brain");

impl State {
    /// True while a page covers the whole window.
    pub(super) fn cover_open(&self) -> bool {
        self.cover.mode == Some(CoverMode::Window)
    }

    /// True while a page sits on the page sheet in place of the web.
    pub(super) fn cover_in_page(&self) -> bool {
        self.cover.mode == Some(CoverMode::Page)
    }

    /// True when a command should wait because a page covers the window.
    /// Opening another window still works.
    pub(super) fn cover_blocks(&self, command: Command) -> bool {
        self.cover_open() && !matches!(command, Command::NewWindow | Command::NewPrivateWindow)
    }

    /// Keeps the traffic lights while a page covers the window, even with the
    /// sidebar closed.
    pub(super) fn cover_lights(&self, chrome: &mut ChromeLayout) {
        if self.cover_open() && !self.window_fullscreen() {
            chrome.traffic_lights = true;
        }
    }

    /// Closes a page cover instead of running `command`, if it should. True if it did.
    pub(super) fn cover_takes(&mut self, command: Command) -> bool {
        if self.cover_in_page() && command == Command::CloseTab {
            self.drop_cover();
            self.render(FADE_DURATION);
            return true;
        }
        false
    }

    /// Runs on every render. A page cover leaves when another tab or space shows,
    /// and stays above the tab views mounted under it.
    pub(super) fn cover_follow(&mut self) {
        if !self.cover_in_page() {
            return;
        }
        if self.cover_under() != self.cover.under {
            tracing::info!("left settings for a tab");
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

    /// True while settings sit on the page sheet. Lights the sidebar's gear.
    pub(super) fn settings_in_page(&self) -> bool {
        self.cover_in_page() && self.cover_title() == SETTINGS_TITLE
    }

    /// True while the agents page sits on the page sheet. Lights its button.
    pub(super) fn agents_in_page(&self) -> bool {
        self.cover_in_page() && self.cover_title() == AGENTS_TITLE
    }

    /// The address bar's words and symbol while a page cover shows.
    pub(super) fn cover_title(&self) -> (&'static str, &'static str) {
        if self.cover.title.0.is_empty() {
            SETTINGS_TITLE
        } else {
            self.cover.title
        }
    }

    /// Shows `view` in `mode`, replacing any page already there.
    fn show_cover(&mut self, view: &NSView, mode: CoverMode, title: (&'static str, &'static str)) {
        if let Some(old) = self.cover.view.take() {
            old.removeFromSuperview();
        }
        let parent: &NSView = match mode {
            CoverMode::Window => {
                self.command.close();
                &self.ui.root
            }
            CoverMode::Page => &self.ui.clip,
        };
        view.setFrame(parent.bounds());
        view.setAutoresizingMask(fill_mask());
        view.setAlphaValue(0.0);
        // Above every other view in its parent: in the window, the command bar too.
        parent.addSubview(view);
        self.cover.view = Some(objc2::Message::retain(view));
        self.cover.mode = Some(mode);
        self.cover.title = title;
        self.cover.under = self.cover_under();
        // Return, Escape and the arrows go to the page.
        self.ui.window.makeFirstResponder(Some(view));
        self.render(0.0);
        animate(FADE_DURATION, || view.setAlphaValue(1.0));
        tracing::info!(?mode, "cover shown");
    }

    /// True while `view` is the page showing.
    fn cover_is(&self, view: &NSView) -> bool {
        self.cover
            .view
            .as_deref()
            .is_some_and(|v| std::ptr::eq(v, view))
    }

    /// Fades `view` out, if it still shows. When the welcome leaves, the window
    /// lands clean (see `model::welcome::Landing`): the sidebar comes out if the
    /// welcome added pages, and with no page open the command bar opens.
    fn close_cover(&mut self, view: &NSView) {
        if !self.cover_is(view) {
            return;
        }
        if self.drop_cover() == Some(CoverMode::Window) {
            let landing =
                crate::model::welcome::Landing::after_welcome(&self.browser, &self.sidebar);
            if landing.show_sidebar {
                self.sidebar.toggle_compact();
            }
            if landing.command_bar {
                self.open_command(CommandMode::NewTab);
            }
            tracing::info!(?landing, "welcome landed");
        }
        self.render(FADE_DURATION);
    }

    /// Fades the page out with no render. Returns where it was.
    fn drop_cover(&mut self) -> Option<CoverMode> {
        let view = self.cover.view.take()?;
        let gone = view.clone();
        animate_then(
            ROWS_DURATION,
            Ease::In,
            || view.setAlphaValue(0.0),
            move || gone.removeFromSuperview(),
        );
        tracing::info!("cover closed");
        self.cover.mode.take()
    }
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

    /// Shows `view` in the window, in `mode`. False if the window is gone.
    pub(crate) fn show(&self, view: &NSView, mode: CoverMode) -> bool {
        self.show_titled(view, mode, SETTINGS_TITLE)
    }

    /// Shows `view` in `mode`, with the address bar reading `title`: its words and
    /// SF Symbol. False if the window is gone.
    pub(crate) fn show_titled(
        &self,
        view: &NSView,
        mode: CoverMode,
        title: (&'static str, &'static str),
    ) -> bool {
        self.with_state(|s| s.show_cover(view, mode, title))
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

    /// Adds pages, as URL and title, to the Essentials shown now. Returns how many.
    pub(crate) fn add_essential_pages(&self, pages: &[(String, String)]) -> usize {
        self.with_state(|s| s.add_essential_pages(pages))
            .unwrap_or(0)
    }
}
