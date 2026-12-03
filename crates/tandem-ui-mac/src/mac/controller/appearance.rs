//! Appearance from the settings: the agent accent and how loudly agents show.
//!
//! [`crate::model::appearance`] turns the settings into tokens. This stores them,
//! sets the accent the style layer draws with, and repaints the window so the
//! change shows at once. The theme is app wide, see `mac::apply_theme`.

use crate::mac::style::set_accent;
use crate::model::Appearance;

use super::*;

impl State {
    /// Applies new appearance settings and repaints the window.
    pub(crate) fn set_appearance(&mut self, appearance: Appearance) {
        let s = appearance.settings;
        tracing::info!(
            theme = ?s.theme,
            accent = ?s.accent,
            density = ?s.density,
            sidebar_side = ?s.sidebar_side,
            paper_grain = s.paper_grain,
            agent_activity = ?s.agent_activity,
            essentials = ?s.essentials,
            "appearance"
        );
        self.appearance = appearance;
        set_accent(appearance.accent());
        let side = self.sidebar.set_side(s.sidebar_side);
        // A smaller shape sends extra tiles to Pinned. Render saves the session.
        let shape = self.browser.essentials_shape() != s.essentials;
        if shape {
            self.browser.set_essentials_shape(s.essentials);
        }
        if side || shape {
            self.render(COMPACT_DURATION);
        }
        // The theme may have switched: icons are fitted again with the rows.
        self.site_icons_changed();
        self.update_fills();
        if let Some(view) = self.ui.window.contentView() {
            repaint(&view);
        }
    }
}

/// Marks a view and everything inside it for drawing, so layers and dynamic
/// colors pick up the new accent.
fn repaint(view: &NSView) {
    view.setNeedsDisplay(true);
    for child in view.subviews() {
        repaint(&child);
    }
}
