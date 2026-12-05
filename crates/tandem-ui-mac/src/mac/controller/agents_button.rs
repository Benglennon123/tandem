//! The brain on the tool shelf: a small still `needs-you` dot at its top right
//! while any agent, in any window, waits on the human. The button stays ink;
//! the dot is a status color, so it is a dot and never a fill. See docs/brand.md.

use super::*;

/// How far inside the button's top right corner the dot sits: clear of the
/// glyph, and inside the button so it never touches what is around it.
const DOT_IN: f64 = 3.0;

/// Tooltip while nothing waits.
const TIP: &str = "Agents and site rules  \u{21e7}\u{2318}A";
/// Tooltip while an agent waits on you.
const TIP_NEEDS_YOU: &str = "An agent needs you  \u{21e7}\u{2318}A";

/// Builds the hidden dot in `parent`, the sidebar, over the agents button.
pub(super) fn build_needs_you_dot(mtm: MainThreadMarker, parent: &NSView) -> Retained<Surface> {
    let dot = Surface::decoration(mtm, Fill::Status(Color::NeedsYou), STATUS_DOT / 2.0);
    dot.setHidden(true);
    parent.addSubview(&dot);
    dot
}

/// Where the dot goes for the agents button at `button`.
fn dot_frame(button: Rect) -> Rect {
    Rect::new(
        button.max_x() - STATUS_DOT - DOT_IN,
        button.y + DOT_IN,
        STATUS_DOT,
        STATUS_DOT,
    )
}

/// The agents button's tooltip at rest.
pub(super) fn agents_tip() -> &'static str {
    TIP
}

impl State {
    /// Frames the agents button at `button`, in sidebar coordinates, with its dot.
    pub(super) fn place_agents_button(&self, button: Rect) {
        self.ui.agents.setFrame(ns_rect(button));
        self.ui.agents_dot.setFrame(ns_rect(dot_frame(button)));
    }

    /// Shows or hides the dot: some agent waits on the human, or none does.
    pub(crate) fn set_agents_need_you(&mut self, need: bool) {
        if self.ui.agents_dot.isHidden() != need {
            return;
        }
        tracing::debug!(need, "agents button needs you");
        self.ui.agents_dot.setHidden(!need);
        let tip = if need { TIP_NEEDS_YOU } else { TIP };
        self.ui.agents.setToolTip(Some(&NSString::from_str(tip)));
    }
}
