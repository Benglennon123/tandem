//! The Glance card's views: the scrim, the floating sheet, its header and buttons.
//!
//! Glance is the human's own preview, so the card is paper and ink, with no accent.

use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObjectProtocol};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSButton, NSCellImagePosition, NSTextField, NSView, NSWindowOrderingMode};
use objc2_foundation::{NSObject, NSString};

use super::super::{ChromeController, State, fill_mask, handler};
use crate::mac::style::{color, font, label, ns_rect, place_label, symbol, text_width};
use crate::mac::views::{EventView, Fill, Outline, Source, Surface};
use crate::model::glance::{HEADER_HEIGHT, page_frame};
use crate::model::layout::Rect;
use crate::tokens::{Color, Face, TypeStyle, Weight, radius, space, text};

/// Size of the close button.
const BUTTON: f64 = 20.0;

/// Instance variables of [`GlanceDelegate`].
pub(crate) struct GlanceDelegateIvars {
    controller: Weak<ChromeController>,
}

define_class!(
    // SAFETY: NSObject may be subclassed. The methods match AppKit's action
    // signature, and the weak ivar is only read on the main thread.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TandemGlanceDelegate"]
    #[ivars = GlanceDelegateIvars]
    pub(crate) struct GlanceDelegate;

    impl GlanceDelegate {
        #[unsafe(method(openGlanceAsTab:))]
        fn open_as_tab(&self, _sender: Option<&AnyObject>) {
            if let Some(controller) = self.ivars().controller.load() {
                controller.with_state(State::promote_glance);
            }
        }

        #[unsafe(method(chooseGlanceSpace:))]
        fn choose_space(&self, _sender: Option<&AnyObject>) {
            if let Some(controller) = self.ivars().controller.load() {
                controller.choose_glance_space();
            }
        }

        #[unsafe(method(closeGlance:))]
        fn close(&self, _sender: Option<&AnyObject>) {
            if let Some(controller) = self.ivars().controller.load() {
                controller.with_state(State::dismiss_glance);
            }
        }
    }

    unsafe impl NSObjectProtocol for GlanceDelegate {}
);

impl GlanceDelegate {
    fn new(mtm: MainThreadMarker, controller: &ChromeController) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(GlanceDelegateIvars {
            controller: Weak::from(controller),
        });
        // SAFETY: init is NSObject's designated initializer.
        unsafe { msg_send![super(this), init] }
    }
}

/// The views of the Glance card. Built once, hidden while no Glance is open.
pub(super) struct Card {
    /// Flat `paper` at 72 percent over the opener's page.
    pub(super) scrim: Retained<Surface>,
    /// Floating host: casts the one shadow.
    pub(super) host: Retained<Surface>,
    /// The `sheet` inside the host, clipped to the 14 pt radius.
    panel: Retained<Surface>,
    /// The `wash` bar behind the header, so the card reads as its own window.
    bar: Retained<Surface>,
    host_label: Retained<NSTextField>,
    title_label: Retained<NSTextField>,
    rule: Retained<Surface>,
    /// Names the space whose profile the page loads in. A press lists the others.
    space: Retained<NSButton>,
    open: Retained<NSButton>,
    close: Retained<NSButton>,
    /// Holds the preview's page view, below the header.
    pub(super) page: Retained<Surface>,
    /// Keeps the buttons' target alive.
    _delegate: Retained<GlanceDelegate>,
}

impl Card {
    /// Builds the hidden card inside `root`, below `above` so the command bar covers it.
    pub(super) fn new(
        mtm: MainThreadMarker,
        controller: &ChromeController,
        root: &NSView,
        above: &NSView,
    ) -> Self {
        let delegate = GlanceDelegate::new(mtm, controller);

        // Paper, not glass: a flat scrim, no blur. A click on it dismisses.
        let scrim = Surface::new(mtm, Fill::GlanceScrim, radius::SHEET);
        scrim.set_clips(true);
        scrim.setHidden(true);
        let catcher = EventView::new(mtm, Source::Glance, true, false);
        catcher.set_handler(handler(controller));
        catcher.setAutoresizingMask(fill_mask());
        scrim.addSubview(&catcher);
        root.addSubview_positioned_relativeTo(&scrim, NSWindowOrderingMode::Below, Some(above));

        let host = Surface::new(mtm, Fill::Clear, radius::SHEET);
        host.set_shadow(true);
        host.setHidden(true);
        root.addSubview_positioned_relativeTo(&host, NSWindowOrderingMode::Below, Some(above));

        let panel = Surface::new(mtm, Fill::Sheet, radius::SHEET);
        panel.set_clips(true);
        panel.setAutoresizingMask(fill_mask());
        // A `rule` hairline keeps the card's edge crisp where the shadow is faint or off.
        panel.set_outline(Some(Outline {
            color: Color::Rule,
            width: crate::tokens::HAIRLINE,
        }));
        host.addSubview(&panel);

        let bar = Surface::new(mtm, Fill::Bar, 0.0);
        panel.addSubview(&bar);

        let host_style = TypeStyle {
            weight: Weight::Medium,
            ..text::BODY
        };
        let host_label = label(mtm, "", host_style, Face::Ui, Color::Ink);
        let title_label = label(mtm, "", text::BODY, Face::Ui, Color::Ink2);
        panel.addSubview(&host_label);
        panel.addSubview(&title_label);

        let rule = Surface::new(mtm, Fill::Separator, 0.0);
        panel.addSubview(&rule);

        let page = Surface::new(mtm, Fill::Page, 0.0);
        page.set_clips(true);
        panel.addSubview(&page);

        let target: &AnyObject = &delegate;
        // SAFETY: the target implements the action, taking one object argument,
        // and the card keeps it alive for as long as the button exists.
        let open = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str("Open as tab"),
                Some(target),
                Some(sel!(openGlanceAsTab:)),
                mtm,
            )
        };
        open.setBordered(false);
        open.setFont(Some(&font(mtm, text::SMALL, Face::Ui)));
        // The card's one main action, so it reads first.
        open.setContentTintColor(Some(&color(Color::Ink)));
        open.setToolTip(Some(&NSString::from_str("Open as tab (⌘Return)")));
        panel.addSubview(&open);

        // SAFETY: as `open`.
        let space_button = unsafe {
            match symbol("chevron.down", text::CAPTION.size, Weight::Medium) {
                Some(image) => NSButton::buttonWithTitle_image_target_action(
                    &NSString::from_str(""),
                    &image,
                    Some(target),
                    Some(sel!(chooseGlanceSpace:)),
                    mtm,
                ),
                None => NSButton::buttonWithTitle_target_action(
                    &NSString::from_str(""),
                    Some(target),
                    Some(sel!(chooseGlanceSpace:)),
                    mtm,
                ),
            }
        };
        space_button.setBordered(false);
        space_button.setImagePosition(NSCellImagePosition::ImageTrailing);
        space_button.setFont(Some(&font(mtm, text::SMALL, Face::Ui)));
        space_button.setContentTintColor(Some(&color(Color::Ink2)));
        space_button.setHidden(true);
        panel.addSubview(&space_button);

        // SAFETY: as above.
        let close = unsafe {
            match symbol("xmark", text::SMALL.size, Weight::Medium) {
                Some(image) => NSButton::buttonWithImage_target_action(
                    &image,
                    Some(target),
                    Some(sel!(closeGlance:)),
                    mtm,
                ),
                None => NSButton::buttonWithTitle_target_action(
                    &NSString::from_str("Close"),
                    Some(target),
                    Some(sel!(closeGlance:)),
                    mtm,
                ),
            }
        };
        close.setBordered(false);
        close.setContentTintColor(Some(&color(Color::Ink2)));
        close.setToolTip(Some(&NSString::from_str("Close (Escape)")));
        panel.addSubview(&close);

        Self {
            scrim,
            host,
            panel,
            bar,
            host_label,
            title_label,
            rule,
            space: space_button,
            open,
            close,
            page,
            _delegate: delegate,
        }
    }

    /// Shows or hides every part of the card at once.
    pub(super) fn set_hidden(&self, hidden: bool) {
        self.scrim.setHidden(hidden);
        self.host.setHidden(hidden);
        self.set_leaving(false);
        if hidden {
            super::grow::settle(&self.host);
            self.set_hollow(false);
            // A fade out leaves them clear. The next open sets its own start.
            self.scrim.setAlphaValue(1.0);
            self.host.setAlphaValue(1.0);
        }
    }

    /// Empties the card down to its header and edge, as it grows onto the page
    /// that has just become a tab, so the page shows through. The shadow goes too,
    /// as it would show through the hollow.
    pub(super) fn set_hollow(&self, hollow: bool) {
        self.panel
            .set_fill(if hollow { Fill::Clear } else { Fill::Sheet });
        self.page
            .set_fill(if hollow { Fill::Clear } else { Fill::Page });
        self.host.set_shadow(!hollow);
    }

    /// Makes the card catch clicks again, or not, as a fade out ends or is undone.
    pub(super) fn set_leaving(&self, leaving: bool) {
        self.scrim.set_passive(leaving);
        self.host.set_passive(leaving);
    }

    /// Sets the header's host and title, and fits the labels to the new text.
    pub(super) fn set_header(&self, host: &str, title: &str) {
        crate::mac::style::set_text(&self.host_label, host);
        crate::mac::style::set_text(&self.title_label, title);
        self.layout_header(self.panel.frame().size.width);
    }

    /// Names the space the page loads in, or hides the button with `None`, as in
    /// a private window, where spaces have no profiles.
    pub(super) fn set_space(&self, name: Option<&str>) {
        let Some(name) = name else {
            if !self.space.isHidden() {
                self.space.setHidden(true);
                self.layout_header(self.panel.frame().size.width);
            }
            return;
        };
        let changed = self.space.isHidden() || self.space.title().to_string() != name;
        if changed {
            self.space.setTitle(&NSString::from_str(name));
            self.space.setToolTip(Some(&NSString::from_str(&format!(
                "Uses the sign-ins of {name}. Choose another space"
            ))));
            self.space.setHidden(false);
            self.layout_header(self.panel.frame().size.width);
        }
    }

    /// Places the scrim over `content` and the card at `card`, in root coordinates.
    pub(super) fn layout(&self, content: Rect, content_radius: f64, card: Rect) {
        self.scrim.setFrame(ns_rect(content));
        self.scrim.set_radius(content_radius);
        self.host.setFrame(ns_rect(card));
        self.host.set_radius(radius::SHEET);
        let inner = Rect::new(0.0, 0.0, card.width, card.height);
        self.panel.setFrame(ns_rect(inner));
        self.bar
            .setFrame(ns_rect(Rect::new(0.0, 0.0, card.width, HEADER_HEIGHT)));
        self.layout_header(card.width);
        self.rule.setFrame(ns_rect(Rect::new(
            0.0,
            HEADER_HEIGHT - crate::tokens::HAIRLINE,
            card.width,
            crate::tokens::HAIRLINE,
        )));
        self.page.setFrame(ns_rect(page_frame(inner)));
    }

    /// Places the host, title and buttons in a header `width` wide. The host label
    /// is measured here, so this runs again whenever its text changes.
    fn layout_header(&self, width: f64) {
        let pad = space::S12;
        let close_x = width - pad - BUTTON;
        // Measured, so the gap to the close button is the same in every language
        // and type size.
        let open_w = self.open.intrinsicContentSize().width.ceil();
        let open_x = close_x - space::S8 - open_w;
        let close_y = (HEADER_HEIGHT - BUTTON) / 2.0;
        self.close
            .setFrame(ns_rect(Rect::new(close_x, close_y, BUTTON, BUTTON)));
        place_label(&self.open, open_x, open_w, HEADER_HEIGHT);
        // The space sits before "Open as tab", the place it would open in.
        let controls_x = if self.space.isHidden() {
            open_x
        } else {
            let space_w = self.space.intrinsicContentSize().width.ceil();
            let space_x = open_x - space::S16 - space_w;
            place_label(&self.space, space_x, space_w, HEADER_HEIGHT);
            space_x
        };

        let host_w = text_width(&self.host_label).min((controls_x - 2.0 * pad).max(0.0) / 2.0);
        place_label(&self.host_label, pad, host_w, HEADER_HEIGHT);
        let title_x = pad + host_w + space::S8;
        place_label(
            &self.title_label,
            title_x,
            controls_x - space::S8 - title_x,
            HEADER_HEIGHT,
        );
    }
}
