//! A brief, calm confirmation at the top of the page, such as "Link copied".
//!
//! It is a small sheet pill in ink. It fades in, holds, and fades out. Nothing
//! moves, so it already suits Reduce Motion.

use objc2::Message as _;
use objc2_app_kit::NSPasteboard;

use super::*;
use crate::mac::style::flash;
use crate::model::link::markdown_link;

/// How long the confirmation stays fully visible, between its fades.
const HOLD: f64 = 1.2;
/// Key of the flash animation on the pill's layer.
const FLASH_KEY: &str = "tandem.toast";
/// Shown after the tab's URL is copied.
const COPIED: &str = "Link copied";
/// Shown after the tab is copied as a Markdown link.
const COPIED_MARKDOWN: &str = "Markdown link copied";

/// The confirmation pill.
pub(super) struct Toast {
    root: Retained<NSView>,
    pill: Retained<Surface>,
    text: Retained<NSTextField>,
}

impl Toast {
    /// Builds the hidden pill on top of `root`.
    pub(super) fn new(mtm: MainThreadMarker, root: &NSView) -> Self {
        let pill = Surface::decoration(mtm, Fill::Sheet, radius::CONTROL);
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
        self.copy_and_confirm(&url, COPIED);
    }

    /// Copies the active tab as a Markdown link, `[Title](url)`, and says so.
    pub(super) fn copy_markdown_url(&mut self) {
        let Some(link) = self
            .browser
            .active_tab()
            .filter(|t| !t.url.is_empty())
            .map(|t| markdown_link(&t.display_title(), &t.url))
        else {
            return;
        };
        self.copy_and_confirm(&link, COPIED_MARKDOWN);
    }

    /// Shows a short confirmation the app sends, such as "Restart to apply".
    pub(crate) fn show_notice(&mut self, message: &str) {
        self.toast.show(message, self.ui.card.frame());
    }

    /// Puts `text` on the clipboard, then shows `message`. Empty text is skipped.
    fn copy_and_confirm(&mut self, text: &str, message: &str) {
        if copy_to_clipboard(text) {
            tracing::debug!(message, "copied to the clipboard");
            self.toast.show(message, self.ui.card.frame());
        }
    }
}

/// Puts `text` on the clipboard. Returns false for empty text, or if it failed.
pub(super) fn copy_to_clipboard(text: &str) -> bool {
    if text.is_empty() {
        return false;
    }
    let board = NSPasteboard::generalPasteboard();
    board.clearContents();
    // SAFETY: reading an immutable framework constant.
    let kind = unsafe { objc2_app_kit::NSPasteboardTypeString };
    let copied = board.setString_forType(&NSString::from_str(text), kind);
    if !copied {
        tracing::warn!("could not copy to the clipboard");
    }
    copied
}
