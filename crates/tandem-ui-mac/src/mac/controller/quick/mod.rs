//! Quick windows: links from other apps, each in a small window of its own.
//!
//! The model is [`crate::model::quick`]. This module owns the windows, keeps their
//! bars in step with their pages, and routes what the human does in them:
//!
//! - `window`: one quick window's views, its delegate and its buttons.
//! - `rule`: the menu that makes a link rule from it.
//!
//! A quick window's page is a real page with its own [`TabId`], asked from the
//! content source like any tab's, in the profile of the space it will move to. The
//! window's [`crate::model::PageViews`] holds it, so it is counted with the rest.
//! Closing the quick window drops the page. "Open in" moves the same view into the
//! space as a tab, so the page does not load again. They share the Glance's page
//! reports, [`crate::model::side_page`], and its Command-Return key monitor.

mod rule;
mod window;

use std::collections::HashMap;

use objc2::MainThreadMarker;
use objc2::rc::{Retained, Weak};
use objc2_app_kit::{
    NSAnimatablePropertyContainer, NSAppearanceCustomization, NSApplication, NSEvent, NSScreen,
    NSWindow,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use tandem_core::TabId;

use super::glance::keys::{ENTER, KeyMonitor, RETURN, monitor};
use super::{ChromeController, ROWS_DURATION, State};
use crate::mac::style::{FADE_DURATION, animate, reduce_motion};
use crate::model::Command;
use crate::model::layout::Rect;
use crate::model::quick::{QuickLinks, open_label, window_frame};
use crate::model::side_page::PageReport;

/// The window's quick windows: their model, their windows and their key monitor.
pub(super) struct QuickWindows {
    links: QuickLinks,
    windows: HashMap<TabId, window::QuickWindow>,
    controller: Weak<ChromeController>,
    /// Watches Command-Return while a quick window is open.
    keys: Option<KeyMonitor>,
    /// Closed quick windows, kept until the next one opens. A window and its
    /// delegate must not be released while AppKit is still inside their close,
    /// or while the delegate's own button action runs.
    closing: Vec<window::QuickWindow>,
}

impl QuickWindows {
    /// No quick windows yet, for the window `controller` runs.
    pub(super) fn new(controller: &ChromeController) -> Self {
        Self {
            links: QuickLinks::default(),
            windows: HashMap::new(),
            controller: Weak::from(controller),
            keys: None,
            closing: Vec::new(),
        }
    }

    /// Every quick window's page.
    pub(super) fn tabs(&self) -> impl Iterator<Item = TabId> + '_ {
        self.links.tabs()
    }
}

/// Where a command goes while a quick window may be key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuickRoute {
    /// No quick window of this window is key. The command is not for one.
    NotQuick,
    /// The quick window took the command.
    Done,
    /// The command is for the main window, such as a new tab. Show it, then
    /// run the command there.
    Main,
}

impl State {
    /// Opens `url` in a new quick window, its page loading in the active space's
    /// profile. Returns the window, not yet on screen.
    pub(crate) fn open_quick_link(&mut self, url: &str) -> Option<Retained<NSWindow>> {
        let controller = self.quick.controller.load()?;
        let space = self.browser.active_space();
        let (space_id, profile) = (space.id(), space.profile());
        let label = open_label(space.name());
        // With one space there is nothing to choose, so no rule to make.
        let rules = self.browser.spaces().len() > 1;
        self.quick.closing.clear();
        let frame = quick_frame(self.mtm, self.quick.links.len());
        let tab = self.quick.links.open(url, space_id, profile);
        crate::mac::usage::feature_via(
            tandem_telemetry::Feature::QuickWindowOpened,
            tandem_telemetry::Via::Other,
        );
        let link = self.quick.links.get(tab)?.clone();

        let quick = window::QuickWindow::new(self.mtm, &controller, tab, frame, &label, rules);
        // Light or dark like the window it belongs to.
        quick
            .window
            .setAppearance(self.ui.window.appearance().as_deref());
        let view = self.content.view_for_tab(&link.tab, profile, self.mtm);
        quick.show_page(&view);
        self.tab_views.hold_quick(tab, view);
        quick.set_header(&link.host(), &link.title(), &link.tab.url);
        self.content.tab_shown(tab);
        let window = quick.window.clone();
        self.quick.windows.insert(tab, quick);
        if self.quick.keys.is_none() {
            self.quick.keys = watch(&self.quick.controller);
        }
        tracing::info!(%tab, open = self.quick.links.len(), "link from another app in a quick window");
        Some(window)
    }

    /// True when `tab` is a quick window's page.
    pub(crate) fn holds_quick(&self, tab: TabId) -> bool {
        self.quick.links.holds(tab)
    }

    /// The quick window showing `tab`, if one does.
    pub(super) fn quick_window(&self, tab: TabId) -> Option<Retained<NSWindow>> {
        self.quick.windows.get(&tab).map(|q| q.window.clone())
    }

    /// Takes a page report for a quick window's page. Returns false if `tab` is
    /// not one.
    pub(super) fn quick_report(&mut self, tab: TabId, report: PageReport<'_>) -> bool {
        if !self.quick.links.holds(tab) {
            return false;
        }
        if self.quick.links.report(tab, report)
            && let (Some(link), Some(window)) =
                (self.quick.links.get(tab), self.quick.windows.get(&tab))
        {
            window.set_header(&link.host(), &link.title(), &link.tab.url);
        }
        true
    }

    /// The human closed a quick window. Its page goes with it.
    pub(super) fn quick_window_closed(&mut self, tab: TabId) {
        if self.quick.links.close(tab).is_none() {
            return;
        }
        if let Some(window) = self.quick.windows.remove(&tab) {
            // AppKit is closing it already.
            window.window.setDelegate(None);
            self.quick.closing.push(window);
        }
        self.drop_quick_page(tab);
    }

    /// Closes a quick window and drops its page, as Command W in it does.
    fn close_quick(&mut self, tab: TabId) {
        if let Some(window) = self.quick.windows.remove(&tab) {
            window.close();
            self.quick.closing.push(window);
        }
        if self.quick.links.close(tab).is_some() {
            self.drop_quick_page(tab);
        }
    }

    /// Moves a quick window's page into its space as a tab and shows it there.
    /// The page keeps running. Returns false if `tab` is not a quick window's.
    pub(super) fn quick_to_space(&mut self, tab: TabId) -> bool {
        let Some(link) = self.quick.links.take(tab) else {
            return false;
        };
        if let Some(view) = self.tab_views.promote_quick(tab) {
            view.removeFromSuperview();
            // If its space went, or changed profile, the page loads again.
            self.view_profiles.insert(tab, link.profile);
        }
        if let Some(window) = self.quick.windows.remove(&tab) {
            window.close();
            self.quick.closing.push(window);
        }
        let index = self
            .browser
            .spaces()
            .iter()
            .position(|s| s.id() == link.space);
        if let Some(index) = index {
            self.browser.switch_space(index);
        }
        self.browser.attach(link.tab);
        self.history_url_committed(tab);
        self.follow_quick_keys();
        tracing::info!(%tab, "quick window moved into a space");
        self.render(ROWS_DURATION);
        true
    }

    /// Runs `command` for this window's quick window if one is key.
    pub(crate) fn quick_command(&mut self, command: Command) -> QuickRoute {
        let Some(tab) = self.key_quick() else {
            return QuickRoute::NotQuick;
        };
        match command {
            Command::CloseTab => self.close_quick(tab),
            Command::CopyUrl => {
                if let Some(link) = self.quick.links.get(tab) {
                    let url = link.tab.url.clone();
                    super::toast::copy_to_clipboard(&url);
                }
            }
            // A quick window has no find bar.
            Command::Find | Command::FindNext | Command::FindPrevious | Command::CloseFind => {}
            page if page.is_page_command() => self.content.page_command(tab, page),
            _ => return QuickRoute::Main,
        }
        QuickRoute::Done
    }

    /// True when one of this window's quick windows is key.
    pub(crate) fn quick_is_key(&self) -> bool {
        self.key_quick().is_some()
    }

    /// The quick window `event` happened in, if it is one of this window's.
    fn quick_for_event(&self, event: &NSEvent) -> Option<TabId> {
        let window = event.window(self.mtm)?;
        self.quick_for(&window)
    }

    /// The quick window that is key, if it is one of this window's.
    fn key_quick(&self) -> Option<TabId> {
        let key = NSApplication::sharedApplication(self.mtm).keyWindow()?;
        self.quick_for(&key)
    }

    fn quick_for(&self, window: &NSWindow) -> Option<TabId> {
        self.quick
            .windows
            .iter()
            .find(|(_, q)| q.is(window))
            .map(|(tab, _)| *tab)
    }

    /// Closes every quick window and drops their pages, as this window closes.
    pub(super) fn drop_quick_windows(&mut self) {
        for (_, window) in self.quick.windows.drain() {
            window.close();
            self.quick.closing.push(window);
        }
        for tab in self.quick.links.close_all() {
            if let Some(view) = self.tab_views.release_quick(tab) {
                view.removeFromSuperview();
            }
            self.content.tab_closed(tab);
        }
        self.quick.keys = None;
    }

    /// Removes a quick window's page view and tells the content source.
    fn drop_quick_page(&mut self, tab: TabId) {
        if let Some(view) = self.tab_views.release_quick(tab) {
            view.removeFromSuperview();
        }
        self.content.tab_closed(tab);
        self.follow_quick_keys();
    }

    /// Stops watching keys once no quick window is open.
    fn follow_quick_keys(&mut self) {
        if self.quick.links.is_empty() {
            self.quick.keys = None;
        }
    }
}

impl ChromeController {
    /// Moves a quick window into its space as a tab, then brings this window
    /// forward to show it. Runs outside the state's borrow, since showing the
    /// window tells this controller it became key.
    pub(crate) fn move_quick_to_space(&self, tab: TabId) {
        if self.with_state(|s| s.quick_to_space(tab)) != Some(true) {
            return;
        }
        if let Some(window) = self.with_state(|s| s.window()) {
            window.makeKeyAndOrderFront(None);
        }
        self.flush_requests();
    }
}

/// Shows a new quick window in front, over the app the link came from, and
/// fades it in unless Reduce Motion is on.
pub(crate) fn show_quick_window(mtm: MainThreadMarker, window: &NSWindow) {
    if reduce_motion() {
        window.makeKeyAndOrderFront(None);
    } else {
        window.setAlphaValue(0.0);
        window.makeKeyAndOrderFront(None);
        animate(FADE_DURATION, || window.animator().setAlphaValue(1.0));
    }
    NSApplication::sharedApplication(mtm).activate();
}

/// Where the next quick window goes: on the screen in use, with `open` already up.
fn quick_frame(mtm: MainThreadMarker, open: usize) -> NSRect {
    let visible = NSScreen::mainScreen(mtm).map_or(
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1440.0, 900.0)),
        |s| s.visibleFrame(),
    );
    // The model measures down from the top. AppKit measures up from the bottom.
    let area = Rect::new(
        visible.origin.x,
        0.0,
        visible.size.width,
        visible.size.height,
    );
    let r = window_frame(area, open);
    let top = visible.origin.y + visible.size.height;
    NSRect::new(
        NSPoint::new(r.x, top - r.y - r.height),
        NSSize::new(r.width, r.height),
    )
}

/// Watches Command-Return in quick windows, which moves one into its space.
/// Every other key goes on to the page.
fn watch(controller: &Weak<ChromeController>) -> Option<KeyMonitor> {
    let controller = controller.clone();
    let monitor = monitor(move |event, press| {
        let wanted = matches!(press.code, RETURN | ENTER) && press.command && !press.others;
        if !wanted {
            return false;
        }
        let Some(controller) = controller.load() else {
            return false;
        };
        let Some(tab) = controller
            .with_state(|s| s.quick_for_event(event))
            .flatten()
        else {
            return false;
        };
        controller.move_quick_to_space(tab);
        true
    });
    if monitor.is_none() {
        tracing::warn!("cannot watch keys for quick windows. use their buttons");
    }
    monitor
}
