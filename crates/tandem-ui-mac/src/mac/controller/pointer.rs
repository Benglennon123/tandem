//! Asks the model what a click lands on: a piece of chrome or a tab's page.
//!
//! The decision lives in [`crate::model::pointer`]. This module only describes
//! the window as it shows now: the chrome layout, what the sheet holds and the
//! frames of the overlays that are not hidden.

use objc2_app_kit::{NSEvent, NSView};
use tandem_core::TabId;

use super::State;
use crate::model::layout::{self, Rect};
use crate::model::pointer::{GlanceLayer, Overlays, PointerTarget, Sheet, WindowScene};

/// `view`'s frame in `root`'s coordinates, unless it or a parent is hidden.
fn shown_in(view: &NSView, root: &NSView) -> Option<Rect> {
    if view.isHiddenOrHasHiddenAncestor() {
        return None;
    }
    let r = view.convertRect_toView(view.bounds(), Some(root));
    Some(Rect::new(
        r.origin.x,
        r.origin.y,
        r.size.width,
        r.size.height,
    ))
}

impl State {
    /// The window as the pointer sees it now.
    pub(super) fn pointer_scene(&self) -> WindowScene {
        let root: &NSView = &self.ui.root;
        let size = root.bounds().size;
        let chrome = self.docked(layout::chrome_layout(
            size.width,
            size.height,
            &self.sidebar,
            self.window_fullscreen(),
        ));
        let mounted = self.ui.mounted.as_ref().map(|m| m.0);
        let split = self
            .browser
            .active_split()
            .filter(|_| self.ui.split.mate.is_some() && self.fullscreen_tab().is_none());
        let sheet = match (split, mounted) {
            (Some(pair), _) => Sheet::Split(pair),
            (None, Some(tab)) => Sheet::Tab(tab),
            (None, None) => Sheet::Empty,
        };
        let command = shown_in(&self.ui.command.scrim, root)
            .and_then(|_| shown_in(&self.ui.command.host, root));
        let overlays = Overlays {
            downloads: shown_in(self.downloads.host(), root),
            panel: self.panel_layer(root),
            pill: shown_in(&self.ui.pill.host, root),
            trail: shown_in(&self.ui.trail.host, root),
            replay: shown_in(&self.ui.replay.host, root),
            find: shown_in(self.find.host(), root),
            comments: self
                .comments
                .hosts()
                .into_iter()
                .filter_map(|host| shown_in(host, root))
                .collect(),
            glance: self.tab_views.glance().and_then(|tab| {
                shown_in(self.glance.host(), root).map(|card| GlanceLayer { tab, card })
            }),
            command,
            prompts: crate::mac::prompt::prompts_in(&self.ui.clip, root),
            page_cover: self.cover_in_page(),
            window_cover: self.cover_open() && !self.cover_in_page(),
            fullscreen: self.fullscreen_tab(),
            // Decorations only paint, so they never change the answer.
            decorations: Vec::new(),
        };
        WindowScene {
            width: size.width,
            height: size.height,
            chrome,
            sheet,
            overlays,
        }
    }

    /// True when `event` landed on `tab`'s page, shown in `page`. The pill, the
    /// command bar and the sidebar peek sit above the page and do not count.
    pub(super) fn pointer_on_page(&self, event: &NSEvent, tab: TabId, page: &NSView) -> bool {
        let at = self
            .ui
            .root
            .convertPoint_fromView(event.locationInWindow(), None);
        let target = self.pointer_scene().target_at(at.x, at.y);
        let on_page = target == PointerTarget::Page(tab);
        #[cfg(debug_assertions)]
        self.check_pointer(event, page, on_page, target);
        #[cfg(not(debug_assertions))]
        let _ = page;
        on_page
    }

    /// Debug builds: warns when AppKit's own hit test disagrees with the model,
    /// which means the model no longer matches the view tree.
    #[cfg(debug_assertions)]
    fn check_pointer(&self, event: &NSEvent, page: &NSView, on_page: bool, target: PointerTarget) {
        let Some(content) = self.ui.window.contentView() else {
            return;
        };
        let at = event.locationInWindow();
        // `hitTest:` takes a point in the receiver's superview.
        // SAFETY: reading the view hierarchy on the main thread.
        let at = match unsafe { content.superview() } {
            Some(frame) => frame.convertPoint_fromView(at, None),
            None => at,
        };
        let appkit = content
            .hitTest(at)
            .is_some_and(|hit| hit.isDescendantOf(page));
        if appkit != on_page {
            tracing::warn!(
                ?target,
                appkit,
                model = on_page,
                "pointer target disagrees with AppKit"
            );
        }
    }
}
