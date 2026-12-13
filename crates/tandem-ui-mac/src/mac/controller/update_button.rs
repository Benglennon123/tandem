//! The restart to update button on the sidebar's tool shelf, once a new version has
//! downloaded and waits to install. An arrow up in a circle, in ink like every tool,
//! never the accent: the update is yours. A click asks, then restarts tandem into it. Until
//! then it installs when tandem quits. What it says comes from
//! [`crate::model::update`].

use std::cell::RefCell;

use super::*;
use crate::model::update;

/// The symbol on the button.
const SYMBOL: &str = "arrow.up.circle";

/// The button's views.
pub(super) struct UpdateViews {
    button: Retained<Surface>,
    /// The version the toast last named, so each window says it once.
    told: RefCell<Option<String>>,
}

/// Builds the hidden button in `parent`, the sidebar. The sidebar takes its
/// clicks, so it only draws.
pub(super) fn build(mtm: MainThreadMarker, parent: &NSView) -> UpdateViews {
    let button = Surface::new(mtm, Fill::Tool { hovered: false }, radius::CONTROL);
    // As settings, downloads, agents and the account: a toolbar button in ink-2.
    let icon = NSImageView::initWithFrame(NSImageView::alloc(mtm), NSRect::ZERO);
    icon.setContentTintColor(Some(&color(Color::Ink2)));
    let size = layout::TOOL_SIZE;
    icon.setFrame(ns_rect(Rect::new(0.0, 0.0, size, size)));
    icon.setImage(symbol(SYMBOL, text::BODY.size, Weight::Medium).as_deref());
    button.addSubview(&icon);
    button.setHidden(true);
    parent.addSubview(&button);
    UpdateViews {
        button,
        told: RefCell::new(None),
    }
}

impl State {
    /// Frames the update button at `rect`, in sidebar coordinates, or hides it.
    pub(super) fn place_update_button(&self, rect: Option<Rect>) {
        let views = &self.ui.update;
        let shown = rect.zip(update::ready());
        views.button.setHidden(shown.is_none());
        let Some((rect, version)) = shown else { return };
        views.button.setFrame(ns_rect(rect));
        views
            .button
            .setToolTip(Some(&NSString::from_str(&update::tooltip(&version))));
        let said = crate::model::access::shelf::update(&version);
        crate::mac::access::apply(&views.button, &said, crate::mac::views::PressAt::Middle);
    }

    /// Lights the update button under the pointer.
    pub(super) fn update_hover(&self, kind: Pointer, on: bool) {
        let on = match kind {
            Pointer::Moved => on,
            Pointer::Exited => false,
            _ => return,
        };
        self.ui.update.button.set_fill(Fill::Tool { hovered: on });
    }

    /// A new version is ready: redraws the shelf, which gains the button, and says
    /// so once in a toast, which also shows with the tabs on top.
    pub(crate) fn update_ready(&mut self, version: &str) {
        let told = self.ui.update.told.replace(Some(version.to_owned()));
        if told.as_deref() != Some(version) {
            self.show_notice(&update::notice(version));
        }
        self.render(0.0);
    }
}
