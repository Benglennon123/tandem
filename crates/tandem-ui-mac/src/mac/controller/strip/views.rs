//! The strip's own views: the space button at the start of the tab row, and
//! the downloads and settings buttons at the toolbar row's end.
//!
//! The space button reads as a control at rest, on the address bar's fill: the
//! space's name in `ink`, its profile in `ink-3` when it is not Default, and a
//! chevron. Its menu is `model::space_menu::switcher_menu`. All three are
//! yours, so they stay in ink.

use std::cell::Cell;

use super::*;
use crate::mac::controller::downloads::ring::ProgressRing;

/// Size of the space button's chevron.
const CHEVRON: f64 = 10.0;

/// One of the strip's own buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::mac::controller) enum StripButton {
    /// The space button.
    Space,
    /// The downloads button.
    Downloads,
    /// The settings button.
    Settings,
}

/// The strip's own views. Hidden while the sidebar sits on a side.
pub(in crate::mac::controller) struct StripViews {
    space: Retained<Surface>,
    name: Retained<NSTextField>,
    profile: Retained<NSTextField>,
    chevron: Retained<NSImageView>,
    downloads: Retained<Surface>,
    /// The downloads button's resting glyph, hidden while the ring shows.
    downloads_icon: Retained<NSImageView>,
    /// Fills as running downloads arrive, in place of the resting glyph.
    pub(in crate::mac::controller) ring: ProgressRing,
    settings: Retained<Surface>,
    /// How wide the space button's words and chevron are, from the last update.
    pub(in crate::mac::controller) words: Cell<f64>,
    /// True while the downloads card is open.
    pub(in crate::mac::controller) shelf_open: Cell<bool>,
    /// The button under the pointer.
    hover: Cell<Option<StripButton>>,
}

/// A toolbar sized button holding one symbol, and that symbol's view.
fn tool_button(
    mtm: MainThreadMarker,
    parent: &NSView,
    name: &str,
    tip: &str,
) -> (Retained<Surface>, Retained<NSImageView>) {
    let root = Surface::new(mtm, Fill::Tool { hovered: false }, radius::CONTROL);
    let icon = symbol_view(mtm, name, text::BODY.size, Weight::Medium, Color::Ink2);
    icon.setFrame(ns_rect(Rect::new(
        0.0,
        0.0,
        layout::TOOL_SIZE,
        layout::TOOL_SIZE,
    )));
    root.addSubview(&icon);
    root.setToolTip(Some(&NSString::from_str(tip)));
    root.setHidden(true);
    parent.addSubview(&root);
    (root, icon)
}

/// Builds the strip's views into the sidebar view, hidden.
pub(in crate::mac::controller) fn build_strip(
    mtm: MainThreadMarker,
    parent: &NSView,
) -> StripViews {
    let space = Surface::new(mtm, Fill::Address { hovered: false }, radius::CONTROL);
    space.setToolTip(Some(&NSString::from_str("Spaces and profile")));
    space.setHidden(true);
    let name = label(mtm, "", text::BODY, Face::Ui, Color::Ink);
    name.setFont(Some(&font(
        mtm,
        TypeStyle {
            weight: Weight::Medium,
            ..text::BODY
        },
        Face::Ui,
    )));
    space.addSubview(&name);
    let profile = label(mtm, "", text::CAPTION, Face::Ui, Color::Ink3);
    space.addSubview(&profile);
    let chevron = symbol_view(mtm, "chevron.down", ICON_TINY, Weight::Medium, Color::Ink2);
    space.addSubview(&chevron);
    parent.addSubview(&space);
    let (downloads, downloads_icon) = tool_button(mtm, parent, "arrow.down.circle", "Downloads");
    let ring = ProgressRing::new(mtm, &downloads);
    ring.place(layout::TOOL_SIZE);
    let (settings, _) = tool_button(mtm, parent, "gearshape", "Settings  \u{2318},");
    StripViews {
        space,
        name,
        profile,
        chevron,
        downloads,
        downloads_icon,
        ring,
        settings,
        words: Cell::new(0.0),
        shelf_open: Cell::new(false),
        hover: Cell::new(None),
    }
}

impl StripViews {
    /// Hides every strip view, for a sidebar on a side.
    pub(in crate::mac::controller) fn hide(&self) {
        self.space.setHidden(true);
        self.downloads.setHidden(true);
        self.settings.setHidden(true);
    }
}

impl State {
    /// Sets the space button's words and measures them, ahead of the layout.
    pub(in crate::mac::controller) fn update_strip_text(&self) {
        let strip = &self.ui.strip;
        let space = self.browser.active_space();
        set_text(&strip.name, space.name());
        // Only a profile of its own is worth naming. Default goes unsaid.
        let profile = space
            .profile()
            .map(|p| self.browser.profiles().name_of(Some(p)).to_owned());
        set_text(&strip.profile, profile.as_deref().unwrap_or_default());
        strip.profile.setHidden(profile.is_none());
        let profile_w = profile.map_or(0.0, |_| space::S8 + text_width(&strip.profile));
        let words = text_width(&strip.name) + profile_w + space::S8 + CHEVRON;
        strip.words.set(words);
    }

    /// Frames and fills of the strip's own views.
    pub(in crate::mac::controller) fn apply_strip_views(&self, bar: &StripBar) {
        let strip = &self.ui.strip;
        let b = bar.space;
        strip.space.setHidden(false);
        strip.space.setFrame(ns_rect(b));
        let chevron_x = b.width - space::S12 - CHEVRON;
        strip.chevron.setFrame(ns_rect(Rect::new(
            chevron_x,
            ((b.height - CHEVRON) / 2.0).round(),
            CHEVRON,
            CHEVRON,
        )));
        // A long name gives way first, then the profile.
        let room = (chevron_x - space::S8 - space::S12).max(0.0);
        let name_w = text_width(&strip.name).min(room);
        place_label(&strip.name, space::S12, name_w, b.height);
        let profile_x = space::S12 + name_w + space::S8;
        let profile_w =
            text_width(&strip.profile).min((chevron_x - space::S8 - profile_x).max(0.0));
        place_label(&strip.profile, profile_x, profile_w, b.height);

        strip.settings.setHidden(false);
        strip.settings.setFrame(ns_rect(bar.settings));
        match bar.downloads {
            Some(d) => {
                strip.downloads.setHidden(false);
                strip.downloads.setFrame(ns_rect(d));
            }
            None => strip.downloads.setHidden(true),
        }
        self.update_download_ring();
        self.update_strip_fills();
    }

    /// Lights the button under the pointer, the settings button while settings
    /// show, and the downloads button while its card is open.
    pub(in crate::mac::controller) fn update_strip_fills(&self) {
        let strip = &self.ui.strip;
        let on = |b| strip.hover.get() == Some(b);
        strip.space.set_fill(Fill::Address {
            hovered: on(StripButton::Space),
        });
        strip.downloads.set_fill(Fill::Tool {
            hovered: on(StripButton::Downloads) || strip.shelf_open.get(),
        });
        strip.settings.set_fill(Fill::Tool {
            hovered: on(StripButton::Settings) || self.cover_in_page(),
        });
    }

    /// Fills the downloads button's ring from the running downloads, or puts
    /// back its resting glyph when none run.
    pub(in crate::mac::controller) fn update_download_ring(&self) {
        let strip = &self.ui.strip;
        let ring = self.downloads.model().ring();
        strip.ring.show(ring);
        strip.downloads_icon.setHidden(strip.ring.is_shown());
    }

    /// The pointer moved onto or off one of the strip's buttons.
    pub(in crate::mac::controller) fn strip_hover(&self, button: Option<StripButton>) {
        if self.ui.strip.hover.replace(button) != button {
            self.update_strip_fills();
        }
    }
}
