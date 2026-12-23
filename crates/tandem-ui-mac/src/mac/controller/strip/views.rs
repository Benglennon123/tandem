//! The strip's own views: the space button at the start of the tab row, the
//! hairline where your tabs run on past the row's end, and the downloads and
//! settings buttons at the toolbar row's end. The agents, update and account
//! buttons there are the sidebar shelf's own.
//!
//! The space button reads as a control at rest, on the address bar's fill: the
//! space's name in `ink`, its profile in `ink-3` when it is not Default, and a
//! chevron. Its menu is `model::space_menu::switcher_menu`. All three are
//! yours, so they stay in ink.

use std::cell::Cell;

use super::*;
use crate::mac::controller::downloads::ring::ProgressRing;
use crate::model::access::shelf;

/// Size of the space button's chevron.
const CHEVRON: f64 = 10.0;

/// One of the strip's own buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::mac::controller) enum StripButton {
    /// The space button.
    Space,
    /// The downloads button.
    Downloads,
    /// The agents button.
    Agents,
    /// The settings button.
    Settings,
    /// The restart to update button.
    Update,
    /// The account button.
    Account,
}

/// The strip's own views. Hidden while the sidebar sits on a side.
pub(in crate::mac::controller) struct StripViews {
    space: Retained<Surface>,
    name: Retained<NSTextField>,
    chevron: Retained<NSImageView>,
    downloads: Retained<Surface>,
    /// The downloads button's resting glyph, hidden while the ring shows.
    downloads_icon: Retained<NSImageView>,
    /// Fills as running downloads arrive, in place of the resting glyph.
    pub(in crate::mac::controller) ring: ProgressRing,
    settings: Retained<Surface>,
    /// The hairline at the list's right end while more tabs wait past it. The
    /// sidebar's own list hairline marks the left end.
    pub(in crate::mac::controller) end_edge: Retained<Surface>,
    /// The rows were last built for the strip, rather than for a side.
    pub(in crate::mac::controller) rows_across: Cell<bool>,
    /// Where the list showed at the last render.
    pub(in crate::mac::controller) view: Cell<Option<(f64, f64)>>,
    /// The width tabs keep while you close them with the pointer.
    pub(in crate::mac::controller) held: Cell<Option<f64>>,
    /// The pointer is over the toolbar row, where a swipe changes space.
    pub(in crate::mac::controller) on_tools: Cell<bool>,
    /// How wide the space button's words and chevron are, from the last update.
    pub(in crate::mac::controller) words: Cell<f64>,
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
    space.setToolTip(Some(&NSString::from_str("Spaces")));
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
    let chevron = symbol_view(mtm, "chevron.down", ICON_TINY, Weight::Medium, Color::Ink2);
    space.addSubview(&chevron);
    parent.addSubview(&space);
    let (downloads, downloads_icon) = tool_button(mtm, parent, "arrow.down.circle", "Downloads");
    let ring = ProgressRing::new(mtm, &downloads);
    ring.place(layout::TOOL_SIZE);
    let (settings, _) = tool_button(mtm, parent, "gearshape", "Settings  \u{2318},");
    let end_edge = Surface::new(mtm, Fill::Separator, 0.0);
    end_edge.setHidden(true);
    parent.addSubview(&end_edge);
    StripViews {
        space,
        name,
        chevron,
        downloads,
        downloads_icon,
        ring,
        settings,
        end_edge,
        rows_across: Cell::new(false),
        view: Cell::new(None),
        held: Cell::new(None),
        on_tools: Cell::new(false),
        words: Cell::new(0.0),
        hover: Cell::new(None),
    }
}

impl StripViews {
    /// Hides every strip view, for a sidebar on a side.
    pub(in crate::mac::controller) fn hide(&self) {
        self.space.setHidden(true);
        self.downloads.setHidden(true);
        self.settings.setHidden(true);
        self.end_edge.setHidden(true);
        self.held.set(None);
    }
}

impl State {
    /// Sets the space button's words and measures them, ahead of the layout.
    pub(in crate::mac::controller) fn update_strip_text(&self) {
        let strip = &self.ui.strip;
        let space = self.browser.active_space();
        set_text(&strip.name, space.name());
        let words = text_width(&strip.name) + space::S8 + CHEVRON;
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
        // A long name gives way.
        let room = (chevron_x - space::S8 - space::S12).max(0.0);
        let name_w = text_width(&strip.name).min(room);
        place_label(&strip.name, space::S12, name_w, b.height);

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
            hovered: on(StripButton::Downloads) || self.downloads.is_open(),
        });
        strip.settings.set_fill(Fill::Tool {
            hovered: on(StripButton::Settings) || self.cover_page() == Some(CoverPage::Settings),
        });
        self.agents_hover(Pointer::Moved, on(StripButton::Agents));
        self.update_hover(Pointer::Moved, on(StripButton::Update));
        self.account_hover(Pointer::Moved, on(StripButton::Account));
    }

    /// Fills the downloads button's ring from the running downloads, or puts
    /// back its resting glyph when none run.
    pub(in crate::mac::controller) fn update_download_ring(&self) {
        let strip = &self.ui.strip;
        let ring = self.downloads.model().ring();
        strip.ring.show(ring);
        strip.downloads_icon.setHidden(strip.ring.is_shown());
    }

    /// Tells VoiceOver about the strip's own buttons. Hidden ones stay silent.
    pub(in crate::mac::controller) fn access_strip(&self) {
        let strip = &self.ui.strip;
        let running = self.downloads.model().in_progress();
        for (view, said) in [
            (
                &strip.space,
                shelf::spaces(self.browser.active_space().name()),
            ),
            (&strip.downloads, shelf::downloads(running)),
            (&strip.settings, shelf::settings()),
        ] {
            crate::mac::access::apply(view, &said, crate::mac::views::PressAt::Middle);
        }
    }

    /// The pointer moved onto or off one of the strip's buttons.
    pub(in crate::mac::controller) fn strip_hover(&self, button: Option<StripButton>) {
        if self.ui.strip.hover.replace(button) != button {
            self.update_strip_fills();
        }
    }
}
