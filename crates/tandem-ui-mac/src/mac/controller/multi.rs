//! What one window's controller does for the multi-window layer.
//!
//! The controller knows nothing about other windows. It queues [`WindowRequest`]s,
//! such as "open a new window" or "this tab was dropped outside me", and hands them
//! to its [`Hook`] once its state is no longer borrowed. The coordinator in
//! `mac::windows` acts on them and calls back in through the methods here.

use objc2_foundation::{NSPoint, NSString};
use tandem_core::TabId;

use super::super::windows::{Hook, WindowRequest};
use super::profiles::MovedPage;
use super::{ChromeController, ROWS_DURATION, State};
use crate::model::{Command, Tab, WindowKind};

/// Ties a window's controller to the coordinator.
pub(crate) struct WindowLink {
    /// Normal or private.
    pub(crate) kind: WindowKind,
    /// Receives this window's requests.
    pub(crate) hook: Hook,
}

impl State {
    /// Joins this window to the coordinator and styles it for its kind.
    pub(crate) fn link_window(&mut self, kind: WindowKind, hook: Hook) {
        self.link = Some(WindowLink { kind, hook });
        self.ui.window.setTitle(&NSString::from_str(kind.title()));
        self.command.set_private(kind.is_private());
        if kind.is_private() {
            self.style_private();
        }
    }

    /// The window's kind. Unlinked windows are normal.
    pub(crate) fn kind(&self) -> WindowKind {
        self.link.as_ref().map_or(WindowKind::Normal, |l| l.kind)
    }

    /// The human asked for a new window from inside this one.
    pub(super) fn request_window(&mut self, command: Command) {
        let kind = if command == Command::NewPrivateWindow {
            WindowKind::Private
        } else {
            WindowKind::Normal
        };
        self.requests.push(WindowRequest::Open(kind));
    }

    /// Queues a request for the coordinator.
    pub(super) fn request(&mut self, request: WindowRequest) {
        self.requests.push(request);
    }

    /// A dragged tab was let go at `x`, `y` in this window. Outside it, the tab
    /// moves to another one, and this returns true.
    pub(super) fn drag_released(&mut self, tab: TabId, x: f64, y: f64) -> bool {
        let at = self.ui.root.convertPoint_toView(NSPoint::new(x, y), None);
        let at = self.ui.window.convertPointToScreen(at);
        let frame = self.ui.window.frame();
        let inside = at.x >= frame.origin.x
            && at.x <= frame.origin.x + frame.size.width
            && at.y >= frame.origin.y
            && at.y <= frame.origin.y + frame.size.height;
        if !inside {
            tracing::debug!(%tab, x = at.x, y = at.y, "tab dropped outside its window");
            self.requests.push(WindowRequest::MoveTab {
                tab,
                at: (at.x, at.y),
            });
        }
        !inside
    }

    /// True if this window holds `tab`.
    pub(crate) fn has_tab(&self, tab: TabId) -> bool {
        self.browser.tab(tab).is_some()
            || self.holds_glance(tab)
            || self.holds_quick(tab)
            || self.holds_panel(tab)
            || self.holds_ahead(tab)
    }

    /// Number of tabs in this window, across spaces.
    pub(crate) fn tab_count(&self) -> usize {
        self.browser.tabs().count()
    }

    /// Takes a tab out of this window, with its page view, to move it to another.
    /// The page keeps running: nothing tells the content source it closed.
    pub(crate) fn detach_tab(&mut self, tab: TabId) -> Option<(Tab, Option<MovedPage>)> {
        // Read before the tab goes, while this window still knows its space.
        let now_in = self.browser.profile_of(tab);
        let data = self.browser.detach(tab).ok()?;
        self.pip_forget(tab);
        let made_in = self.view_profiles.remove(&tab).unwrap_or(now_in);
        let page = self
            .tab_views
            .release(tab)
            .map(|view| MovedPage { view, made_in });
        self.idle.forget(tab);
        if self.ui.mounted.as_ref().is_some_and(|(id, _)| *id == tab)
            && let Some((_, mounted)) = self.ui.mounted.take()
        {
            mounted.removeFromSuperview();
        }
        if self.hover.is_some() {
            self.hover = None;
        }
        self.render(ROWS_DURATION);
        Some((data, page))
    }

    /// Adds a tab moved in from another window and shows it. It reuses the page
    /// unless that was made in another profile. Then the page loads again here.
    pub(crate) fn adopt_tab(&mut self, tab: Tab, page: Option<MovedPage>) {
        let id = tab.id;
        if let Some(MovedPage { view, made_in }) = page {
            self.tab_views.adopt(id, view);
            self.view_profiles.insert(id, made_in);
        }
        self.browser.attach(tab);
        self.render(ROWS_DURATION);
    }

    /// The window closed: drop every page and the content source with it.
    pub(crate) fn shut_down(&mut self) {
        // First, so nothing the shut down changes reaches the session file.
        self.detach_session();
        self.drop_glance();
        self.pip_window_closing();
        self.drop_quick_windows();
        self.drop_web_panels();
        self.ahead_closed();
        let tabs: Vec<TabId> = self.browser.tabs().map(|t| t.id).collect();
        for tab in tabs {
            self.content.tab_closed(tab);
        }
        let released = self.tab_views.release_all();
        tracing::debug!(
            target: "tandem::perf",
            what = "page views",
            released = released.len(),
            live = crate::model::live_page_views(),
            "window closed"
        );
        drop(released);
        // The closed window outlives this call, so take the page out of it. A page
        // only reports closed once its view is gone. See `EmbeddedBrowser`.
        if let Some((_, mounted)) = self.ui.mounted.take() {
            mounted.removeFromSuperview();
        }
        self.drop_split_mate();
        // Releases anything the source holds for the window, such as a private context.
        self.content = Box::new(super::super::PlaceholderContent::new());
    }
}

impl ChromeController {
    /// Does the work queued while the state was borrowed: hands requests to the
    /// coordinator, runs commands chosen in the command bar, and starts the
    /// command bar's background lookups. Call only when the state is not
    /// borrowed, since the coordinator calls straight back into this window.
    pub(crate) fn flush_requests(&self) {
        self.send_requests();
        let commands = self.with_state(|s| std::mem::take(&mut s.deferred));
        for (command, via) in commands.unwrap_or_default() {
            self.perform_via(command, via);
        }
        self.feed_command();
        self.show_rename_prompt();
    }

    fn send_requests(&self) {
        let Some((hook, requests)) = self.with_state(|s| {
            (
                s.link.as_ref().map(|l| l.hook.clone()),
                std::mem::take(&mut s.requests),
            )
        }) else {
            return;
        };
        if let Some(hook) = hook {
            for request in requests {
                hook(request);
            }
        }
    }
}
