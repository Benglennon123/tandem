//! What one window's controller does for the multi-window layer.
//!
//! The controller knows nothing about other windows. It queues [`WindowRequest`]s,
//! such as "open a new window" or "this tab was dropped outside me", and hands them
//! to its [`Hook`] once its state is no longer borrowed. The coordinator in
//! `mac::windows` acts on them and calls back in through the methods here.

use objc2::rc::Retained;
use objc2_app_kit::{NSEvent, NSView};
use objc2_foundation::NSString;
use tandem_core::TabId;

use super::super::style::{color, label, place_label, set_text};
use super::super::views::{Fill, Outline};
use super::super::windows::{Hook, WindowRequest};
use super::{ChromeController, ROWS_DURATION, State};
use crate::model::{Command, Tab, WindowKind, layout};
use crate::tokens::{Color, Face, text};

/// Ties a window's controller to the coordinator.
pub(crate) struct WindowLink {
    /// Normal or private.
    pub(crate) kind: WindowKind,
    /// Receives this window's requests.
    pub(crate) hook: Hook,
}

/// Shown in an empty private window.
const PRIVATE_EMPTY: &str = "Private window. Nothing here is saved, and agents can't see it.";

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

    /// A private window sits on a deeper paper and says so after the gear.
    /// No accent: color means agent, and agents never see this window.
    fn style_private(&mut self) {
        self.ui
            .window
            .setBackgroundColor(Some(&color(Color::PrivatePaper)));
        self.ui.backdrop.set_fill(Fill::PrivatePaper);
        self.ui.sidebar_bg.set_fill(Fill::PrivatePaper);
        self.ui.downloads_card.set_fill(Fill::PrivatePaper);
        self.closed_on_private_paper();
        self.ui.corners.set_outline(Some(Outline {
            color: Color::PrivatePaper,
            width: layout::CORNER_BAND,
        }));
        set_text(&self.ui.empty, PRIVATE_EMPTY);

        for old in self.ui.bar_tag.subviews().iter() {
            old.removeFromSuperview();
        }
        let tag = label(self.mtm, "Private", text::SMALL, Face::Ui, Color::Ink2);
        place_label(&tag, 0.0, 64.0, layout::BAR_TAG_HEIGHT);
        tag.setToolTip(Some(&NSString::from_str(
            "Nothing in this window is saved. Agents can't see it.",
        )));
        self.ui.bar_tag.addSubview(&tag);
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

    /// A dragged tab was let go. Outside this window, it moves to another one,
    /// and this returns true.
    pub(super) fn drag_released(&mut self, tab: TabId) -> bool {
        let at = NSEvent::mouseLocation();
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
    pub(crate) fn detach_tab(&mut self, tab: TabId) -> Option<(Tab, Option<Retained<NSView>>)> {
        let data = self.browser.detach(tab).ok()?;
        self.pip_forget(tab);
        let view = self.tab_views.release(tab);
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
        Some((data, view))
    }

    /// Adds a tab moved in from another window and shows it, reusing its page view.
    pub(crate) fn adopt_tab(&mut self, tab: Tab, view: Option<Retained<NSView>>) {
        let id = tab.id;
        if let Some(view) = view {
            self.tab_views.adopt(id, view);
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
