//! The quiet pill at the bottom left of the page that shows the link under the
//! pointer. The model is `model::link::LinkHover`.
//!
//! It is a sheet pill with a rule hairline and small ink-2 mono text. It fades
//! in and out over `fast`. Nothing moves, so it already suits Reduce Motion.

use objc2::Message as _;

use super::*;
use crate::model::link::LinkHover;

/// Widest the pill gets, as a share of the page's width.
const MAX_SHARE: f64 = 0.6;

/// The hover pill and what it shows.
pub(super) struct HoverPill {
    root: Retained<NSView>,
    pill: Retained<Surface>,
    text: Retained<NSTextField>,
    hover: LinkHover,
    /// The text on screen, or `None` while the pill is faded out.
    shown: Option<String>,
}

impl HoverPill {
    /// Builds the hidden pill on top of `root`.
    pub(super) fn new(mtm: MainThreadMarker, root: &NSView) -> Self {
        let pill = Surface::decoration(mtm, Fill::Sheet, radius::CONTROL);
        pill.set_outline(Some(Outline {
            color: Color::Rule,
            width: HAIRLINE,
        }));
        pill.setAlphaValue(0.0);
        let text = label(mtm, "", text::SMALL, Face::Mono, Color::Ink2);
        pill.addSubview(&text);
        root.addSubview(&pill);
        Self {
            root: root.retain(),
            pill,
            text,
            hover: LinkHover::default(),
            shown: None,
        }
    }

    /// Shows `want` at the bottom left of `over`, or fades out for `None`.
    fn show(&mut self, want: Option<String>, over: NSRect) {
        let Some(url) = want else {
            if self.shown.take().is_some() {
                let pill = self.pill.clone();
                animate(FADE_DURATION, || pill.setAlphaValue(0.0));
            }
            return;
        };
        let height = space::S24;
        let pad = space::S8;
        set_text(&self.text, &url);
        let most = (over.size.width * MAX_SHARE).floor();
        let width = (text_width(&self.text) + pad * 2.0).ceil().min(most);
        place_label(&self.text, pad, width - pad * 2.0, height);
        let x = over.origin.x + pad;
        let y = over.origin.y + over.size.height - height - pad;
        self.pill.setFrame(ns_rect(Rect::new(x, y, width, height)));
        if self.shown.replace(url).is_none() {
            // Stay above views added since, such as the find bar.
            self.pill.removeFromSuperview();
            self.root.addSubview(&self.pill);
            let pill = self.pill.clone();
            animate(FADE_DURATION, || pill.setAlphaValue(1.0));
        }
    }
}

impl State {
    /// The page in `tab` reported the link under the pointer. Empty means none.
    pub(crate) fn set_link_hover(&mut self, tab: TabId, url: &str) {
        if self.hover_pill.hover.set(tab, url) {
            tracing::trace!(%tab, "link hover changed");
            self.sync_link_hover();
        }
    }

    /// Forgets the hovered link of `tab`, such as when its page changes.
    pub(super) fn clear_link_hover(&mut self, tab: TabId) {
        if self.hover_pill.hover.clear_tab(tab) {
            self.sync_link_hover();
        }
    }

    /// Shows the pill for the active tab's hovered link, and hides it while the
    /// command bar is open over the page.
    pub(super) fn sync_link_hover(&mut self) {
        let active = self.browser.active_tab().map(|t| t.id);
        let want = self
            .hover_pill
            .hover
            .shown(active)
            .filter(|_| !self.command.is_open());
        let over = self.ui.card.frame();
        self.hover_pill.show(want, over);
    }
}
