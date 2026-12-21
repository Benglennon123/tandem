//! Split view in the page sheet: two tabs' pages side by side, a 1 px `rule`
//! between them, and focus that follows the human's clicks.
//!
//! The model is `model::split`. The focused pane is the space's active tab, so
//! it stays in `Ui::mounted` like any shown tab. The tab beside it, the mate,
//! is held here. When focus crosses the rule the two trade places without
//! leaving the sheet, so neither page reloads or flickers.
//!
//! An agent's pane keeps its outline in its state's color whether it has focus
//! or not. The sheet's own outline gives way to the panes' while split.

use objc2_app_kit::{NSEvent, NSEventType};

use super::*;
use crate::model::split::{SplitCommand, SplitLayout, SplitPair, SplitPane};
use crate::model::tab_menu::TabAction;

/// The views split view adds to the page sheet.
pub(super) struct SplitViews {
    /// The tab beside the focused one, and its page view.
    pub(super) mate: Option<(TabId, Retained<NSView>)>,
    /// The `rule` hairline between the panes.
    divider: Retained<Surface>,
    /// Outlines over the left and right panes, for an agent's tab.
    rings: [Retained<Surface>; 2],
    /// True while the panes are laid out side by side.
    shown: bool,
}

/// Builds the divider and pane outlines inside the sheet's clip. Hidden until split.
pub(super) fn build_split(mtm: MainThreadMarker, clip: &NSView) -> SplitViews {
    let divider = Surface::new(mtm, Fill::Separator, 0.0);
    let rings = [(); 2].map(|()| Surface::new(mtm, Fill::Clear, 0.0));
    for view in std::iter::once(&divider).chain(&rings) {
        view.set_passive(true);
        view.setHidden(true);
        clip.addSubview(view);
    }
    SplitViews {
        mate: None,
        divider,
        rings,
        shown: false,
    }
}

/// The outline color for a tab's pane: the accent while its agent works,
/// needs-you while it waits. Your own tabs, and tabs you took over, have none.
fn pane_tone(tab: Option<&crate::model::Tab>) -> Option<Color> {
    match &tab?.agent.as_ref()?.control {
        Control::Agent => Some(Color::Accent),
        Control::AwaitingHuman { .. } | Control::AwaitingApproval { .. } => Some(Color::NeedsYou),
        Control::Human | Control::Kept => None,
    }
}

/// Autoresizing for a pane, so a live resize keeps the rule roughly in place
/// until the next render lays it out exactly.
fn pane_mask(pane: SplitPane) -> NSAutoresizingMaskOptions {
    let side = match pane {
        SplitPane::Left => NSAutoresizingMaskOptions::ViewMaxXMargin,
        SplitPane::Right => NSAutoresizingMaskOptions::ViewMinXMargin,
    };
    fill_mask() | side
}

impl State {
    /// Focus crossed the rule: the mate is now the active tab. Trade the two
    /// views in place, so mounting finds the page already on the sheet.
    /// Call before mounting the active tab.
    pub(super) fn adopt_split_mate(&mut self) {
        let active = self.browser.active_tab().map(|t| t.id);
        let Some(tab) = active.filter(|a| self.ui.split.mate.as_ref().map(|m| m.0) == Some(*a))
        else {
            return;
        };
        let mate = self.ui.split.mate.take();
        self.ui.split.mate = self.ui.mounted.take();
        self.ui.mounted = mate;
        self.content.focus_page(tab);
        tracing::debug!(%tab, "split pane focused");
    }

    /// Shows the active split, or puts the shown tab back across the whole
    /// sheet. Call after the pill syncs, as it overrides the sheet outline.
    pub(super) fn sync_split(&mut self, chrome: &ChromeLayout) {
        if self.fullscreen_tab().is_some() {
            return;
        }
        let pair = self.sheet_split();
        let focused = self.ui.mounted.as_ref().map(|m| m.0);
        let want = pair.zip(focused).and_then(|(p, f)| p.other(f));
        if self.ui.split.mate.as_ref().map(|m| m.0) != want {
            self.unmount_mate();
            if let Some(mate) = want {
                self.mount_mate(mate);
            }
        }
        match pair {
            Some(pair) if self.ui.split.mate.is_some() => self.lay_out_split(pair, chrome),
            _ => self.end_split_layout(),
        }
    }

    /// Puts the mate's page on the sheet, beside the focused one.
    fn mount_mate(&mut self, mate: TabId) {
        let Some(tab) = self.browser.tab(mate).cloned() else {
            return;
        };
        let mtm = self.mtm;
        let profile = self.browser.profile_of(mate);
        let content = &mut self.content;
        let view = self
            .tab_views
            .view_for(mate, || content.view_for_tab(&tab, profile, mtm));
        self.ui.clip.addSubview(&view);
        self.ui.split.mate = Some((mate, view));
        self.idle.shown(mate);
        self.content.tab_shown(mate);
        // Showing the mate's page may take keyboard focus. Give it back.
        if let Some(focused) = self.ui.mounted.as_ref().map(|m| m.0) {
            self.content.focus_page(focused);
        }
        tracing::debug!(tab = %mate, "split mate mounted");
    }

    /// Takes the mate's page off the sheet. A page that still lives is told it is hidden.
    fn unmount_mate(&mut self) {
        let Some((tab, view)) = self.ui.split.mate.take() else {
            return;
        };
        view.removeFromSuperview();
        if self.tab_views.contains(tab) {
            self.content.tab_hidden(tab);
            self.idle.hidden(tab, Instant::now());
        }
    }

    /// Sets both panes' frames, the rule and the outlines.
    fn lay_out_split(&mut self, pair: SplitPair, chrome: &ChromeLayout) {
        let bounds = self.ui.clip.bounds().size;
        let layout = SplitLayout::new(bounds.width, bounds.height, pair.ratio());
        let split = &self.ui.split;
        // Pages mounted since the last pass sit on top. Keep the rule and outlines above them.
        for view in std::iter::once(&split.divider).chain(&split.rings) {
            view.removeFromSuperview();
            self.ui.clip.addSubview(view);
            view.setHidden(false);
        }
        self.place_split();
        for (ring, pane) in split.rings.iter().zip([SplitPane::Left, SplitPane::Right]) {
            let tone = pane_tone(self.browser.tab(pair.tab(pane)));
            ring.set_outline(tone.map(|color| Outline {
                color,
                width: SHEET_OUTLINE,
            }));
        }
        self.ui.card.set_outline(None);
        self.center_pill_on_focus(&layout, pair, chrome);
        if !self.ui.split.shown {
            self.ui.split.shown = true;
            tracing::debug!(left = %pair.left(), right = %pair.right(), "split view shown");
        }
    }

    /// Sets the frames of both pages, the rule and the outlines. While a held
    /// tab's pane slides, they are where the slide has them.
    pub(super) fn place_split(&self) {
        let Some(pair) = self.sheet_split() else {
            return;
        };
        let bounds = self.ui.clip.bounds().size;
        let open = SplitLayout::new(bounds.width, bounds.height, pair.ratio());
        let (layout, outlines) = self.split_drag.frames(pair, open);
        let split = &self.ui.split;
        for (tab, view) in [self.ui.mounted.as_ref(), split.mate.as_ref()]
            .into_iter()
            .flatten()
        {
            if let Some(pane) = pair.pane_of(*tab) {
                view.setFrame(ns_rect(layout.frame(pane)));
                view.setAutoresizingMask(pane_mask(pane));
            }
        }
        split.divider.setFrame(ns_rect(layout.divider));
        split.divider.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewHeightSizable
                | NSAutoresizingMaskOptions::ViewMinXMargin
                | NSAutoresizingMaskOptions::ViewMaxXMargin,
        );
        for (ring, pane) in split.rings.iter().zip([SplitPane::Left, SplitPane::Right]) {
            ring.setFrame(ns_rect(outlines.frame(pane)));
            ring.setAutoresizingMask(pane_mask(pane));
        }
    }

    /// Puts the mate's page over the focused one, for a slide where they overlap.
    pub(super) fn raise_mate(&self) {
        if let (Some((_, page)), Some((_, mate))) = (&self.ui.mounted, &self.ui.split.mate) {
            // The focused page was only just added, so it is the one to move.
            self.ui.clip.addSubview_positioned_relativeTo(
                page,
                objc2_app_kit::NSWindowOrderingMode::Below,
                Some(mate),
            );
        }
    }

    /// Moves the control pill over the focused pane, so it sits on the page it is about.
    fn center_pill_on_focus(&self, layout: &SplitLayout, pair: SplitPair, chrome: &ChromeLayout) {
        let Some(pane) = self.ui.mounted.as_ref().and_then(|m| pair.pane_of(m.0)) else {
            return;
        };
        let host = &self.ui.pill.host;
        let mut frame = host.frame();
        let area = layout.frame(pane);
        frame.origin.x = (chrome.content.x + area.x + (area.width - frame.size.width) / 2.0)
            .max(chrome.content.x)
            .round();
        host.setFrame(frame);
    }

    /// Hides the rule and outlines and gives the shown tab the whole sheet.
    fn end_split_layout(&mut self) {
        if !std::mem::take(&mut self.ui.split.shown) {
            return;
        }
        let split = &self.ui.split;
        for view in std::iter::once(&split.divider).chain(&split.rings) {
            view.setHidden(true);
        }
        if let Some((_, view)) = &self.ui.mounted {
            view.setFrame(self.ui.clip.bounds());
            view.setAutoresizingMask(fill_mask());
        }
        tracing::debug!("split view hidden");
    }

    /// A mouse button went down. If it landed in the pane without focus, that
    /// pane takes focus before the click reaches its page.
    pub(super) fn split_click(&mut self, event: &NSEvent) {
        let down = matches!(
            event.r#type(),
            NSEventType::LeftMouseDown | NSEventType::RightMouseDown | NSEventType::OtherMouseDown
        );
        if !down || event.windowNumber() != self.ui.window.windowNumber() {
            return;
        }
        let Some((mate, view)) = self.ui.split.mate.clone() else {
            return;
        };
        if self.pointer_on_page(event, mate, &view) && self.browser.activate(mate).is_ok() {
            self.render(0.0);
        }
    }

    /// True when `tab` is on the sheet beside the focused tab.
    pub(super) fn is_split_mate(&self, tab: TabId) -> bool {
        self.ui.split.mate.as_ref().is_some_and(|m| m.0 == tab)
    }

    /// Runs a split view command on the active tab. Returns the render duration.
    pub(super) fn split_command(&mut self, command: SplitCommand) -> f64 {
        let active = self.browser.active_tab().map(|t| t.id);
        match command {
            SplitCommand::Toggle => {
                let shown = self.browser.toggle_split();
                tracing::info!(split = shown.is_some(), "split view toggled");
            }
            SplitCommand::Swap => {
                if let Some(tab) = active {
                    self.browser.swap_split(tab);
                }
            }
            SplitCommand::FocusOther => {
                self.browser.focus_other_pane();
            }
        }
        0.0
    }

    /// Runs a split entry from a tab's context menu. The caller renders.
    pub(super) fn split_tab_action(&mut self, tab: TabId, action: TabAction) {
        match action {
            TabAction::Split => {
                if let Err(error) = self.browser.split_with_partner(tab) {
                    tracing::debug!(%tab, %error, "cannot split");
                }
            }
            TabAction::SwapSplit => {
                self.browser.swap_split(tab);
            }
            TabAction::Unsplit => {
                self.browser.unsplit(tab);
            }
            _ => {}
        }
    }

    /// Takes the mate's page off the sheet as the window closes.
    pub(super) fn drop_split_mate(&mut self) {
        if let Some((_, view)) = self.ui.split.mate.take() {
            view.removeFromSuperview();
        }
    }
}
