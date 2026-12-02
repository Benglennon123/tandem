//! The web panel's views: the card with its page and the header that comes in
//! over the page's top, the grip on its inner edge, and the bar of icons that
//! opens panels.
//!
//! Panels are yours, so everything here is paper and ink. No accent.

use std::cell::{Cell, RefCell};

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSImageScaling, NSImageView, NSTextField, NSView, NSWindowOrderingMode};
use objc2_foundation::NSString;

use super::super::rows::{BADGE_RADIUS, ShownFavicon, show_favicon};
use super::super::{ChromeController, fill_mask, handler};
use crate::mac::style::{
    FADE_DURATION, animate, animate_then, center_text, color, label, ns_rect, place_label,
    reduce_motion, set_text, symbol, symbol_view,
};
use crate::mac::views::{EventView, Fill, Source, Surface};
use crate::model::icon_fit::Fitted;
use crate::model::layout::Rect;
use crate::model::web_panel::layout::{Header, PanelBar, PanelPart};
use crate::tokens::motion::Ease;
use crate::tokens::web_panel::{FAVICON, HEADER, ICON};
use crate::tokens::{Color, Face, HAIRLINE, TypeStyle, Weight, radius, text};

/// One icon button: a hover fill and its symbol.
pub(super) struct Button {
    pub(super) root: Retained<Surface>,
    icon: Retained<NSImageView>,
    /// The symbol shown now, so it is only swapped when it changes.
    symbol: Cell<&'static str>,
}

impl Button {
    fn new(mtm: MainThreadMarker, parent: &NSView) -> Self {
        let root = Surface::new(mtm, Fill::Tool { hovered: false }, radius::CONTROL);
        let icon = symbol_view(mtm, "", text::BODY.size, Weight::Medium, Color::Ink2);
        icon.setAutoresizingMask(fill_mask());
        root.addSubview(&icon);
        parent.addSubview(&root);
        Self {
            root,
            icon,
            symbol: Cell::new(""),
        }
    }

    /// Shows `name` with `tip`, lit when `hovered`, greyed when not `enabled`.
    pub(super) fn show(&self, name: &'static str, tip: &str, hovered: bool, enabled: bool) {
        if self.symbol.replace(name) != name {
            self.icon
                .setImage(symbol(name, text::BODY.size, Weight::Medium).as_deref());
            self.root.setToolTip(Some(&NSString::from_str(tip)));
        }
        self.root.set_fill(Fill::Tool {
            hovered: hovered && enabled,
        });
        let tint = match (enabled, hovered) {
            (false, _) => Color::Ink3,
            (true, true) => Color::Ink,
            (true, false) => Color::Ink2,
        };
        self.icon.setContentTintColor(Some(&color(tint)));
    }

    fn place(&self, rect: Rect) {
        self.root.setFrame(ns_rect(rect));
        self.icon
            .setFrame(ns_rect(Rect::new(0.0, 0.0, rect.width, rect.height)));
    }
}

/// The open panel: a sheet with a header over its page.
pub(super) struct Card {
    /// Holds the sheet. Casts the one shadow while the panel floats.
    pub(super) host: Retained<Surface>,
    /// The `sheet`, clipped to the 14 pt radius.
    sheet: Retained<Surface>,
    /// Takes the header's clicks: its buttons, and the rest so they never reach
    /// the page. Hidden unless the pointer is at the panel's top, so the page
    /// has the whole panel.
    pub(super) header: Retained<EventView>,
    /// The header's paper, over the page.
    header_back: Retained<Surface>,
    pub(super) buttons: Vec<(PanelPart, Button)>,
    site: Retained<NSTextField>,
    title: Retained<NSTextField>,
    rule: Retained<Surface>,
    /// Holds the panel's page view, under the header.
    pub(super) page: Retained<Surface>,
    /// The strip on the inner edge that drags the width. Sits over the edge.
    pub(super) grip: Retained<EventView>,
}

impl Card {
    /// Builds the hidden card in `root`, below `below` so the sidebar peeks over it.
    pub(super) fn new(
        mtm: MainThreadMarker,
        controller: &ChromeController,
        root: &NSView,
        below: &NSView,
    ) -> Self {
        let host = Surface::new(mtm, Fill::Clear, radius::SHEET);
        host.setHidden(true);
        root.addSubview_positioned_relativeTo(&host, NSWindowOrderingMode::Below, Some(below));

        let sheet = Surface::new(mtm, Fill::Sheet, radius::SHEET);
        sheet.set_clips(true);
        sheet.setAutoresizingMask(fill_mask());
        host.addSubview(&sheet);

        let page = Surface::new(mtm, Fill::Page, 0.0);
        page.set_clips(true);
        sheet.addSubview(&page);

        let header = EventView::new(mtm, Source::Panel, true, false);
        header.set_handler(handler(controller));
        header.track_pointer();
        header.setHidden(true);
        sheet.addSubview(&header);
        let header_back = Surface::new(mtm, Fill::Sheet, 0.0);
        header.addSubview(&header_back);
        let parts = [
            PanelPart::Back,
            PanelPart::Forward,
            PanelPart::Reload,
            PanelPart::Mode,
            PanelPart::Close,
        ];
        let buttons = parts
            .into_iter()
            .map(|p| (p, Button::new(mtm, &header)))
            .collect();
        let site_style = TypeStyle {
            weight: Weight::Medium,
            ..text::BODY
        };
        let site = label(mtm, "", site_style, Face::Ui, Color::Ink);
        let title = label(mtm, "", text::SMALL, Face::Ui, Color::Ink2);
        header.addSubview(&site);
        header.addSubview(&title);
        let rule = Surface::new(mtm, Fill::Separator, 0.0);
        header.addSubview(&rule);

        let grip = EventView::new(mtm, Source::PanelGrip, true, false);
        grip.set_handler(handler(controller));
        grip.track_pointer();
        grip.setHidden(true);
        root.addSubview_positioned_relativeTo(&grip, NSWindowOrderingMode::Below, Some(below));

        Self {
            host,
            sheet,
            header,
            header_back,
            buttons,
            site,
            title,
            rule,
            page,
            grip,
        }
    }

    /// Shows or hides the card and its grip together.
    pub(super) fn set_hidden(&self, hidden: bool) {
        self.host.setHidden(hidden);
        self.grip.setHidden(hidden);
    }

    /// Brings the header in over the page's top, or takes it away, with a short
    /// fade. Reduce Motion skips the fade.
    pub(super) fn show_header(&self, shown: bool) {
        let header = self.header.clone();
        if shown {
            header.setHidden(false);
            if reduce_motion() {
                header.setAlphaValue(1.0);
            } else {
                animate(FADE_DURATION, || header.setAlphaValue(1.0));
            }
            return;
        }
        if reduce_motion() {
            header.setHidden(true);
            return;
        }
        let faded = header.clone();
        animate_then(
            FADE_DURATION,
            Ease::In,
            move || header.setAlphaValue(0.0),
            // Hidden once faded, so it never catches clicks meant for the page.
            // Brought back mid fade, it is opaque again and stays.
            move || {
                if faded.alphaValue() < 0.5 {
                    faded.setHidden(true);
                }
            },
        );
    }

    /// Sets the header's site and page title.
    pub(super) fn set_header(&self, site: &str, title: &str) {
        set_text(&self.site, site);
        set_text(&self.title, title);
    }

    /// Places the card at `frame` and the grip at `grip`, in root coordinates,
    /// with `header` laid out for the card's width.
    pub(super) fn layout(&self, frame: Rect, floating: bool, grip: Rect, header: &Header) {
        self.host.setFrame(ns_rect(frame));
        self.host.set_shadow(floating);
        let (w, h) = (frame.width, frame.height);
        self.sheet.setFrame(ns_rect(Rect::new(0.0, 0.0, w, h)));
        self.header
            .setFrame(ns_rect(Rect::new(0.0, 0.0, w, HEADER)));
        self.header_back
            .setFrame(ns_rect(Rect::new(0.0, 0.0, w, HEADER)));
        for (part, button) in &self.buttons {
            if let Some((_, r)) = header.parts.iter().find(|(p, _)| p == part) {
                button.place(*r);
            }
        }
        let t = header.title;
        let site_w = self.site.intrinsicContentSize().width.ceil().min(t.width);
        place_label(&self.site, t.x, site_w, HEADER);
        let title_x = t.x + site_w + crate::tokens::space::S8;
        place_label(&self.title, title_x, t.max_x() - title_x, HEADER);
        self.rule
            .setFrame(ns_rect(Rect::new(0.0, HEADER - HAIRLINE, w, HAIRLINE)));
        let page = crate::model::web_panel::layout::page_frame(w, h);
        self.page.setFrame(ns_rect(page));
        self.grip.setFrame(ns_rect(grip));
    }
}

/// One panel's icon on the bar.
struct Icon {
    root: Retained<Surface>,
    badge: Retained<Surface>,
    letter: Retained<NSTextField>,
    favicon: (Retained<NSImageView>, ShownFavicon),
}

/// The bar of panel icons above the sidebar's bottom bar, or in the tab strip's
/// toolbar row.
pub(super) struct Bar {
    /// Takes the bar's clicks, hovers and right clicks.
    pub(super) host: Retained<EventView>,
    icons: RefCell<Vec<Icon>>,
    add: Button,
}

impl Bar {
    /// Builds the empty bar in `parent`, the sidebar's paper, above its tab list.
    pub(super) fn new(
        mtm: MainThreadMarker,
        controller: &ChromeController,
        parent: &NSView,
    ) -> Self {
        let host = EventView::new(mtm, Source::PanelBar, true, false);
        host.set_handler(handler(controller));
        host.track_pointer();
        host.setHidden(true);
        parent.addSubview(&host);
        let add = Button::new(mtm, &host);
        Self {
            host,
            icons: RefCell::new(Vec::new()),
            add,
        }
    }

    /// Makes one icon per panel, adding or removing views as the count changed.
    pub(super) fn sync(&self, mtm: MainThreadMarker, count: usize) {
        let mut icons = self.icons.borrow_mut();
        while icons.len() > count {
            if let Some(icon) = icons.pop() {
                icon.root.removeFromSuperview();
            }
        }
        while icons.len() < count {
            icons.push(build_icon(mtm, &self.host));
        }
        self.host.setHidden(count == 0);
    }

    /// Frames the bar at `frame`, in its parent's coordinates, and its icons as
    /// `bar` lays them out.
    pub(super) fn layout(&self, frame: Rect, bar: &PanelBar) {
        self.host.setFrame(ns_rect(frame));
        for (icon, rect) in self.icons.borrow().iter().zip(&bar.icons) {
            icon.root.setFrame(ns_rect(*rect));
            let inset = (ICON - FAVICON) / 2.0;
            let inner = Rect::new(inset, inset, FAVICON, FAVICON);
            icon.badge.setFrame(ns_rect(inner));
            icon.favicon
                .0
                .setFrame(ns_rect(Rect::new(0.0, 0.0, FAVICON, FAVICON)));
            place_label(&icon.letter, 0.0, FAVICON, FAVICON);
        }
        if let Some(add) = bar.add {
            self.add.place(add);
        }
    }

    /// Sets icon `index`'s image or letter, its tooltip, and its fill: lit while
    /// its panel is open or the pointer is over it.
    pub(super) fn show_icon(&self, index: usize, look: IconLook<'_>) {
        let icons = self.icons.borrow();
        let Some(icon) = icons.get(index) else {
            return;
        };
        let (view, shown) = &icon.favicon;
        let has_image = show_favicon(view, shown, look.fitted.image.as_ref());
        icon.letter.setHidden(has_image);
        set_text(&icon.letter, &look.letter.to_string());
        icon.badge
            .set_fill(if has_image { Fill::Clear } else { Fill::Badge });
        icon.root.setToolTip(Some(&NSString::from_str(look.tip)));
        icon.root.set_fill(Fill::Tile {
            selected: look.open,
            hovered: look.hovered,
        });
        // An open panel's icon wears an ink outline, as the active Essential does.
        icon.root
            .set_outline(look.open.then_some(crate::mac::views::Outline {
                color: Color::Ink,
                width: HAIRLINE,
            }));
    }

    /// The "+", lit while the pointer is over it.
    pub(super) fn show_add(&self, hovered: bool, enabled: bool) {
        self.add
            .show("plus", "Add page to web panels", hovered, enabled);
    }
}

/// How one icon looks.
pub(super) struct IconLook<'a> {
    pub(super) fitted: &'a Fitted,
    pub(super) letter: char,
    pub(super) tip: &'a str,
    pub(super) open: bool,
    pub(super) hovered: bool,
}

fn build_icon(mtm: MainThreadMarker, parent: &NSView) -> Icon {
    let root = Surface::new(
        mtm,
        Fill::Tile {
            selected: false,
            hovered: false,
        },
        radius::CONTROL,
    );
    let badge = Surface::new(mtm, Fill::Badge, BADGE_RADIUS);
    let letter = label(mtm, "", text::CAPTION, Face::Ui, Color::Ink);
    center_text(&letter);
    badge.addSubview(&letter);
    let favicon = NSImageView::initWithFrame(NSImageView::alloc(mtm), ns_rect(Rect::default()));
    favicon.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
    favicon.setHidden(true);
    badge.addSubview(&favicon);
    root.addSubview(&badge);
    parent.addSubview(&root);
    Icon {
        root,
        badge,
        letter,
        favicon: (favicon, RefCell::new(None)),
    }
}
