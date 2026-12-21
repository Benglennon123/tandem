//! What a tab dragged out of the list looks like: the card in hand, and the
//! empty pane that opens on the page where it would land.

use super::*;
use crate::model::Tab;
use crate::model::split::SplitPane;
use crate::tokens::{SHEET_OUTLINE, split};

/// Side of the site icon on the card.
const ICON: f64 = space::S24;

/// The tab in hand, as a small page: its icon over its title.
pub(super) struct SplitCard {
    root: Retained<Surface>,
    icon: Retained<NSImageView>,
    badge: Retained<Surface>,
    letter: Retained<NSTextField>,
    title: Retained<NSTextField>,
}

impl SplitCard {
    pub(super) fn new(mtm: MainThreadMarker, window: &NSView) -> Self {
        let (w, h) = split::CARD;
        let root = Surface::decoration(mtm, Fill::Sheet, radius::ROW);
        root.set_shadow(true);
        root.setHidden(true);
        let line = text::BODY.line;
        let top = ((h - ICON - space::S8 - line) / 2.0).round();
        let at = ns_rect(Rect::new((w - ICON) / 2.0, top, ICON, ICON));
        let badge = Surface::new(mtm, Fill::Badge, BADGE_RADIUS);
        badge.setFrame(at);
        let letter = label(mtm, "", text::CAPTION, Face::Ui, Color::Ink);
        center_text(&letter);
        place_label(&letter, 0.0, ICON, ICON);
        badge.addSubview(&letter);
        root.addSubview(&badge);
        let icon = NSImageView::initWithFrame(NSImageView::alloc(mtm), at);
        icon.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
        root.addSubview(&icon);
        let title = label(mtm, "", text::BODY, Face::Ui, Color::Ink);
        center_text(&title);
        title.setFrame(ns_rect(Rect::new(
            space::S12,
            top + ICON + space::S8,
            w - 2.0 * space::S12,
            line,
        )));
        root.addSubview(&title);
        window.addSubview(&root);
        Self {
            root,
            icon,
            badge,
            letter,
            title,
        }
    }

    /// Picks `tab` up, with the icon its row shows.
    pub(super) fn show(&self, tab: &Tab, icon: Option<&NSImage>) {
        self.icon.setImage(icon);
        self.badge.setHidden(icon.is_some());
        set_text(&self.letter, &tab.badge().to_string());
        set_text(&self.title, &tab.display_title());
        self.root.setHidden(false);
        self.root.setAlphaValue(0.0);
        animate(FADE_DURATION, || self.root.setAlphaValue(1.0));
    }

    /// Follows the pointer to `x`, `y` in the window.
    pub(super) fn follow(&self, x: f64, y: f64) {
        let (w, h) = split::CARD;
        let at = Rect::new((x - w / 2.0).round(), (y - h / 2.0).round(), w, h);
        self.root.setFrame(ns_rect(at));
    }

    pub(super) fn hide(&self) {
        self.root.setHidden(true);
    }
}

/// The room a held tab's pane opens on the sheet: `paper`, with an empty pane
/// on it that reads as a second sheet.
pub(super) struct SplitRoom {
    root: Retained<Surface>,
    pane: Retained<Surface>,
}

impl SplitRoom {
    pub(super) fn new(mtm: MainThreadMarker, private: bool) -> Self {
        let paper = if private {
            Fill::PrivatePaper
        } else {
            Fill::Paper
        };
        let root = Surface::decoration(mtm, paper, 0.0);
        let pane = Surface::new(mtm, Fill::Tag, radius::SHEET);
        pane.set_outline(Some(Outline {
            color: Color::Ink3,
            width: SHEET_OUTLINE,
        }));
        root.addSubview(&pane);
        Self { root, pane }
    }

    /// Puts the room over the pages in `clip`, at `alpha`.
    pub(super) fn raise(&self, clip: &NSView, alpha: f64) {
        self.root.removeFromSuperview();
        clip.addSubview(&self.root);
        self.root.setAlphaValue(alpha);
    }

    /// Fills `frame`, on the `side` of the sheet, with a gap to the page beside it.
    pub(super) fn place(&self, frame: Rect, side: SplitPane) {
        self.root.setFrame(ns_rect(frame));
        let x = match side {
            SplitPane::Left => 0.0,
            SplitPane::Right => space::S8,
        };
        let pane = Rect::new(x, 0.0, frame.width - space::S8, frame.height);
        self.pane.setFrame(ns_rect(pane));
    }

    pub(super) fn fade(&self, alpha: f64) {
        self.root.setAlphaValue(alpha);
    }

    pub(super) fn remove(&self) {
        self.root.removeFromSuperview();
    }
}
