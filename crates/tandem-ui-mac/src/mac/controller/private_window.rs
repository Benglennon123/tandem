//! How a private window looks: always dark, on a deeper paper, with "Private"
//! and `eye.slash` on the tool shelf, "Search privately" in an empty address
//! bar, and a serif empty state. Told apart by tone and words, never by the
//! accent: color means agent, and agents never see this window. See the
//! "Private windows" section of `docs/brand.md`.

use objc2_app_kit::{NSAppearance, NSAppearanceCustomization, NSAppearanceNameDarkAqua};

use super::*;

/// The empty private window's heading, in the serif.
const HEADING: &str = "Private window";
/// The line under it.
const NOTE: &str = "Nothing here is saved, and agents can't see it.";
/// The tag's words on the tool shelf.
const TAG: &str = "Private";
/// What the tag says on hover.
const TAG_TIP: &str = "Nothing in this window is saved. Agents can't see it.";
/// The symbol a private window shows on its tag and in its empty address bar.
pub(super) const SYMBOL: &str = "eye.slash";
/// The empty address bar's words in a private window.
pub(super) const ADDRESS_PLACEHOLDER: &str = "Search privately";

impl State {
    /// Styles this window as private. Called once, as it joins the coordinator.
    pub(super) fn style_private(&mut self) {
        // Always dark, as Chrome's incognito is, so it never passes for a
        // normal window in light mode.
        // SAFETY: reading an immutable framework constant.
        let dark = NSAppearance::appearanceNamed(unsafe { NSAppearanceNameDarkAqua });
        self.ui.window.setAppearance(dark.as_deref());
        self.ui
            .window
            .setBackgroundColor(Some(&color(Color::PrivatePaper)));
        self.ui.backdrop.set_fill(Fill::PrivatePaper);
        self.ui.glass.paper.set_fill(Fill::PrivatePaper);
        self.ui.downloads_card.set_fill(Fill::PrivatePaper);
        self.closed_on_private_paper();
        self.ui.corners.set_outline(Some(Outline {
            color: Color::PrivatePaper,
            width: layout::CORNER_BAND,
        }));
        self.private_empty_state();
        self.private_tag();
        // Drawn before the window knew it was private.
        self.update_address();
    }

    /// "Private window" in the serif over a quiet line, where a normal window
    /// says "No tabs yet".
    fn private_empty_state(&mut self) {
        let empty = &self.ui.empty;
        set_text(empty, HEADING);
        empty.setFont(Some(&font(self.mtm, text::DISPLAY, Face::Display)));
        empty.setTextColor(Some(&color(Color::Ink)));
        let frame = empty.frame();
        let top = frame.origin.y - text::DISPLAY.line;
        empty.setFrame(NSRect::new(
            NSPoint::new(frame.origin.x, top),
            NSSize::new(frame.size.width, text::DISPLAY.line),
        ));
        let note = label(self.mtm, NOTE, text::BODY, Face::Ui, Color::Ink2);
        center_text(&note);
        note.setFrame(NSRect::new(
            NSPoint::new(frame.origin.x, top + text::DISPLAY.line + space::S8),
            NSSize::new(frame.size.width, text::BODY.line),
        ));
        note.setAutoresizingMask(empty.autoresizingMask());
        note.setHidden(empty.isHidden());
        // Beside the heading, in the page's clip.
        self.ui.clip.addSubview(&note);
        self.ui.empty_note = Some(note);
    }

    /// `eye.slash` and "Private" on a pill, where "Alpha" sits.
    fn private_tag(&self) {
        let slot = &self.ui.bar_tag;
        for old in slot.subviews().iter() {
            old.removeFromSuperview();
        }
        let pill = Surface::new(self.mtm, Fill::Tag, radius::CONTROL);
        let icon = symbol_view(self.mtm, SYMBOL, ICON_TINY, Weight::Medium, Color::Ink);
        let words = label(self.mtm, TAG, text::CAPTION, Face::Ui, Color::Ink);
        let h = layout::BAR_TAG_HEIGHT;
        let words_w = text_width(&words);
        let width = space::S8 + ICON_TINY + space::S4 + words_w + space::S8;
        pill.setFrame(ns_rect(Rect::new(0.0, 0.0, width, h)));
        icon.setFrame(ns_rect(Rect::new(
            space::S8,
            (h - ICON_TINY) / 2.0,
            ICON_TINY,
            ICON_TINY,
        )));
        place_label(&words, space::S8 + ICON_TINY + space::S4, words_w, h);
        pill.addSubview(&icon);
        pill.addSubview(&words);
        pill.setToolTip(Some(&NSString::from_str(TAG_TIP)));
        slot.addSubview(&pill);
    }

    /// Shows or hides the empty state's second line with its heading.
    pub(super) fn show_private_note(&self, shown: bool) {
        if let Some(note) = &self.ui.empty_note {
            note.setHidden(!shown);
        }
    }
}
