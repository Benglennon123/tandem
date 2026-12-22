//! The downloads button on the sidebar's tool shelf, between settings and
//! agents. A quiet down arrow at rest. While downloads run, the progress ring
//! takes its place and fills. It stays lit while its card is open.

use super::super::*;
use super::ring::ProgressRing;
use crate::model::downloads::Ring;

/// Tooltip on the button.
const TIP: &str = "Downloads  \u{2325}\u{2318}L";

/// The button's views.
pub(super) struct BarButton {
    button: Retained<Surface>,
    icon: Retained<NSImageView>,
    ring: ProgressRing,
}

impl BarButton {
    /// Builds the button in `parent`, the sidebar. The sidebar takes its
    /// clicks, so it only draws.
    pub(super) fn new(mtm: MainThreadMarker, parent: &NSView) -> Self {
        let button = Surface::new(mtm, Fill::Tool { hovered: false }, radius::CONTROL);
        // As settings and the agents button: a toolbar button in ink-2.
        let icon = symbol_view(
            mtm,
            "arrow.down.circle",
            text::BODY.size,
            Weight::Medium,
            Color::Ink2,
        );
        let size = layout::TOOL_SIZE;
        icon.setFrame(ns_rect(Rect::new(0.0, 0.0, size, size)));
        button.addSubview(&icon);
        let ring = ProgressRing::new(mtm, &button);
        ring.place(size);
        button.setToolTip(Some(&NSString::from_str(TIP)));
        parent.addSubview(&button);
        Self { button, icon, ring }
    }

    /// Frames the button at `rect`, in sidebar coordinates, or hides it.
    pub(super) fn place(&self, rect: Option<Rect>) {
        self.button.setHidden(rect.is_none());
        if let Some(rect) = rect {
            self.button.setFrame(ns_rect(rect));
        }
    }

    /// Fills the ring, or puts back the arrow when nothing runs.
    pub(super) fn show_ring(&self, ring: Option<Ring>) {
        self.ring.show(ring);
        self.icon.setHidden(self.ring.is_shown());
    }

    /// Tells VoiceOver what the button is, with how many downloads run.
    pub(super) fn describe(&self, running: usize) {
        let said = crate::model::access::shelf::downloads(running);
        crate::mac::access::apply(&self.button, &said, crate::mac::views::PressAt::Middle);
    }

    /// Answers a press.
    pub(super) fn press(&self) {
        self.button.press();
    }

    /// Lights the button: under the pointer, or while its card is open.
    pub(super) fn light(&self, lit: bool) {
        self.button.set_fill(Fill::Tool { hovered: lit });
    }
}
