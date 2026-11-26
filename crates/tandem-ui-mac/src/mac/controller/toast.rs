//! A brief, calm confirmation at the top of the page, such as "Link copied".
//!
//! It is a small sheet pill in ink. It fades in, holds, and fades out. Nothing
//! moves, so it already suits Reduce Motion.

use objc2::Message as _;
use objc2_app_kit::NSPasteboard;

use super::*;
use crate::mac::style::flash;

/// How long the confirmation stays fully visible, between its fades.
const HOLD: f64 = 1.2;
/// Key of the flash animation on the pill's layer.
const FLASH_KEY: &str = "tandem.toast";
/// Shown after the tab's URL is copied.
const COPIED: &str = "Link copied";

/// The confirmation pill.
pub(super) struct Toast {
    root: Retained<NSView>,
    pill: Retained<Surface>,
    text: Retained<NSTextField>,
}

impl Toast {
    /// Builds the hidden pill on top of `root`.
    pub(super) fn new(mtm: MainThreadMarker, root: &NSView) -> Self {
        let pill = Surface::new(mtm, Fill::Sheet, radius::CONTROL);
        pill.set_shadow(true);
        pill.setAlphaValue(0.0);
        let text = label(mtm, "", text::SMALL, Face::Ui, Color::Ink2);
        center_text(&text);
        pill.addSubview(&text);
        root.addSubview(&pill);
        Self {
            root: root.retain(),
            pill,
            text,
        }
    }

    /// Shows `message` centered at the top of `over` for a moment.
    fn show(&self, message: &str, over: NSRect) {
        set_text(&self.text, message);
        let height = space::S24;
        let width = (text_width(&self.text) + space::S12 * 2.0).ceil();
        place_label(&self.text, 0.0, width, height);
        let x = (over.origin.x + (over.size.width - width) / 2.0).round();
        let y = over.origin.y + space::S12;
        self.pill.setFrame(ns_rect(Rect::new(x, y, width, height)));
        // Stay above views added since, such as the command bar.
        self.pill.removeFromSuperview();
        self.root.addSubview(&self.pill);
        flash(&self.pill, FLASH_KEY, HOLD);
    }
}

impl State {
    /// Copies the active tab's URL to the clipboard and says so.
    pub(super) fn copy_url(&mut self) {
        let Some(url) = self.browser.active_tab().map(|t| t.url.clone()) else {
            return;
        };
        if url.is_empty() {
            return;
        }
        let board = NSPasteboard::generalPasteboard();
        board.clearContents();
        // SAFETY: reading an immutable framework constant.
        let kind = unsafe { objc2_app_kit::NSPasteboardTypeString };
        if !board.setString_forType(&NSString::from_str(&url), kind) {
            tracing::warn!("could not copy the URL");
            return;
        }
        tracing::debug!("tab URL copied");
        self.toast.show(COPIED, self.ui.card.frame());
    }
}
