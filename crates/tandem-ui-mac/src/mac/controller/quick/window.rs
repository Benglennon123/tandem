//! One quick window's views: the window, its bar and the page sheet.
//!
//! A quick window is the human's own, so it is paper and ink, with no accent.
//! The bar holds the traffic lights, the host in `ink`, the title in `ink-2` and
//! the "Open in" button in `ink-2`, with the link rule button after it. The page sits on a sheet inset like the main
//! window's. Autoresizing keeps everything in place as the window is resized.

use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSButton, NSTextField, NSToolbar, NSView, NSWindow,
    NSWindowAnimationBehavior, NSWindowDelegate, NSWindowStyleMask, NSWindowTitleVisibility,
    NSWindowToolbarStyle,
};
use objc2_foundation::{NSNotification, NSObject, NSRect, NSSize, NSString};
use tandem_core::TabId;

use super::super::{ChromeController, fill_mask};
use crate::mac::style::{color, font, label, ns_rect, place_label, set_text, symbol, text_width};
use crate::mac::views::{BrowserWindow, Fill, Outline, Surface};
use crate::model::layout::{CONTENT_RADIUS, CORNER_BAND, Rect, corner_ring};
use crate::model::quick::{QuickLayout, layout};
use crate::tokens::{Color, Face, TypeStyle, Weight, quick, text};

/// Instance variables of [`QuickDelegate`].
pub(crate) struct QuickDelegateIvars {
    controller: Weak<ChromeController>,
    tab: TabId,
}

define_class!(
    // SAFETY: NSObject may be subclassed. The methods match AppKit's action and
    // window delegate signatures, and the ivars are only read on the main thread.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TandemQuickDelegate"]
    #[ivars = QuickDelegateIvars]
    pub(crate) struct QuickDelegate;

    impl QuickDelegate {
        #[unsafe(method(openQuickInSpace:))]
        fn open_in_space(&self, _sender: Option<&AnyObject>) {
            if let Some(controller) = self.ivars().controller.load() {
                controller.move_quick_to_space(self.ivars().tab);
            }
        }

        #[unsafe(method(chooseQuickRule:))]
        fn choose_rule(&self, _sender: Option<&AnyObject>) {
            if let Some(controller) = self.ivars().controller.load() {
                controller.choose_quick_rule(self.ivars().tab);
            }
        }
    }

    unsafe impl NSObjectProtocol for QuickDelegate {}

    unsafe impl NSWindowDelegate for QuickDelegate {
        // The human closed the window, with its close button or Command W.
        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, _notification: &NSNotification) {
            if let Some(controller) = self.ivars().controller.load() {
                let tab = self.ivars().tab;
                controller.with_state(|s| s.quick_window_closed(tab));
            }
        }
    }
);

impl QuickDelegate {
    fn new(mtm: MainThreadMarker, controller: &ChromeController, tab: TabId) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(QuickDelegateIvars {
            controller: Weak::from(controller),
            tab,
        });
        // SAFETY: init is NSObject's designated initializer.
        unsafe { msg_send![super(this), init] }
    }
}

/// One quick window and its views.
pub(super) struct QuickWindow {
    pub(super) window: Retained<NSWindow>,
    root: Retained<Surface>,
    host: Retained<NSTextField>,
    title: Retained<NSTextField>,
    open: Retained<NSButton>,
    /// Makes a link rule. Only in a window with more than one space.
    rule: Option<Retained<NSButton>>,
    /// The page sheet: flat `sheet`, rounded by `corners`.
    sheet: Retained<Surface>,
    /// Holds the page view, clipped to a plain rectangle. See `layout::corners`.
    pub(super) page: Retained<Surface>,
    corners: Retained<Surface>,
    /// The button's target and the window's delegate. The window holds its
    /// delegate weakly, so this keeps it alive.
    _delegate: Retained<QuickDelegate>,
}

impl QuickWindow {
    /// Builds a hidden quick window for `tab` at `frame`, in screen coordinates.
    /// `open_label` is the button's words, such as "Open in Work". `rules` adds the
    /// button that makes a link rule.
    pub(super) fn new(
        mtm: MainThreadMarker,
        controller: &ChromeController,
        tab: TabId,
        frame: NSRect,
        open_label: &str,
        rules: bool,
    ) -> Self {
        let delegate = QuickDelegate::new(mtm, controller, tab);
        let style = NSWindowStyleMask::Titled
            | NSWindowStyleMask::Closable
            | NSWindowStyleMask::Miniaturizable
            | NSWindowStyleMask::Resizable
            | NSWindowStyleMask::FullSizeContentView;
        let window = BrowserWindow::create(mtm, frame, style);
        // SAFETY: the quick windows keep their own strong reference, so AppKit must
        // not release it on close.
        unsafe { window.setReleasedWhenClosed(false) };
        window.setTitle(&NSString::from_str("Quick window"));
        window.setTitleVisibility(NSWindowTitleVisibility::Hidden);
        window.setTitlebarAppearsTransparent(true);
        // The same empty compact toolbar as the main window, so the traffic lights
        // sit centred in a bar of the same height.
        window.setToolbar(Some(&NSToolbar::new(mtm)));
        window.setToolbarStyle(NSWindowToolbarStyle::UnifiedCompact);
        window.setMinSize(NSSize::new(quick::MIN_WIDTH, quick::MIN_HEIGHT));
        window.setBackgroundColor(Some(&color(Color::Paper)));
        // tandem fades it in itself, so AppKit's own zoom does not run as well.
        window.setAnimationBehavior(NSWindowAnimationBehavior::None);
        window.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));

        let root = Surface::new(mtm, Fill::Paper, 0.0);
        window.setContentView(Some(&root));

        let host_style = TypeStyle {
            weight: Weight::Medium,
            ..text::BODY
        };
        let host = label(mtm, "", host_style, Face::Ui, Color::Ink);
        let title = label(mtm, "", text::BODY, Face::Ui, Color::Ink2);
        root.addSubview(&host);
        root.addSubview(&title);

        let target: &AnyObject = &delegate;
        // SAFETY: the target implements the action, taking one object argument,
        // and the window keeps it alive for as long as the button exists.
        let open = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(open_label),
                Some(target),
                Some(sel!(openQuickInSpace:)),
                mtm,
            )
        };
        open.setBordered(false);
        open.setFont(Some(&font(mtm, text::SMALL, Face::Ui)));
        open.setContentTintColor(Some(&color(Color::Ink2)));
        open.setToolTip(Some(&NSString::from_str(&format!(
            "{open_label} as a tab (\u{2318}Return)"
        ))));
        root.addSubview(&open);
        let rule = rules.then(|| rule_button(mtm, &delegate));
        if let Some(rule) = &rule {
            root.addSubview(rule);
        }

        let sheet = Surface::new(mtm, Fill::Page, CONTENT_RADIUS);
        root.addSubview(&sheet);
        let page = Surface::new(mtm, Fill::Page, 0.0);
        page.set_clips(true);
        page.setAutoresizingMask(fill_mask());
        sheet.addSubview(&page);
        let corners = Surface::decoration(mtm, Fill::Clear, 0.0);
        corners.set_outline(Some(Outline {
            color: Color::Paper,
            width: CORNER_BAND,
        }));
        corners.setAutoresizingMask(fill_mask());
        sheet.addSubview(&corners);

        let this = Self {
            window,
            root,
            host,
            title,
            open,
            rule,
            sheet,
            page,
            corners,
            _delegate: delegate,
        };
        this.lay_out();
        this
    }

    /// Sets the bar's host and title, and the full address as its tooltip.
    pub(super) fn set_header(&self, host: &str, title: &str, url: &str) {
        set_text(&self.host, host);
        set_text(&self.title, title);
        self.host.setToolTip(Some(&NSString::from_str(url)));
        self.title.setToolTip(Some(&NSString::from_str(url)));
        self.lay_out();
    }

    /// Places every view for the window's current size. Autoresizing keeps them
    /// in place from here as the window is resized.
    pub(super) fn lay_out(&self) {
        let size = self.root.bounds().size;
        let l = layout(
            size.width,
            size.height,
            text_width(&self.host),
            self.open.intrinsicContentSize().width.ceil(),
            self.rule.is_some(),
        );
        self.apply(&l);
    }

    fn apply(&self, l: &QuickLayout) {
        place(
            &self.host,
            l.host,
            NSAutoresizingMaskOptions::ViewMaxYMargin,
        );
        place(
            &self.title,
            l.title,
            NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewMaxYMargin,
        );
        place(
            &self.open,
            l.open,
            NSAutoresizingMaskOptions::ViewMinXMargin | NSAutoresizingMaskOptions::ViewMaxYMargin,
        );
        if let Some(rule) = &self.rule {
            place(
                rule,
                l.rule,
                NSAutoresizingMaskOptions::ViewMinXMargin
                    | NSAutoresizingMaskOptions::ViewMaxYMargin,
            );
        }
        self.sheet.setFrame(ns_rect(l.sheet));
        self.sheet.setAutoresizingMask(fill_mask());
        let inner = Rect::new(0.0, 0.0, l.sheet.width, l.sheet.height);
        self.page.setFrame(ns_rect(inner));
        let ring = corner_ring(inner.width, inner.height, CONTENT_RADIUS);
        self.corners.setFrame(ns_rect(ring.frame));
        self.corners.set_radius(ring.radius);
    }

    /// Puts a page view on the sheet, filling it.
    pub(super) fn show_page(&self, view: &NSView) {
        view.setFrame(self.page.bounds());
        view.setAutoresizingMask(fill_mask());
        self.page.addSubview(view);
    }

    /// Closes the window without telling the controller, which already knows.
    pub(super) fn close(&self) {
        self.window.setDelegate(None);
        self.window.orderOut(None);
        self.window.close();
    }

    /// True when `window` is this quick window.
    pub(super) fn is(&self, window: &NSWindow) -> bool {
        *window == *self.window
    }
}

/// The chevron after "Open in", whose menu makes a link rule.
fn rule_button(mtm: MainThreadMarker, delegate: &QuickDelegate) -> Retained<NSButton> {
    let target: &AnyObject = delegate;
    let action = sel!(chooseQuickRule:);
    // SAFETY: the target implements the action, taking one object argument, and the
    // window keeps it alive for as long as the button exists.
    let button = unsafe {
        match symbol("chevron.down", text::CAPTION.size, Weight::Medium) {
            Some(image) => {
                NSButton::buttonWithImage_target_action(&image, Some(target), Some(action), mtm)
            }
            None => NSButton::buttonWithTitle_target_action(
                &NSString::from_str("\u{2026}"),
                Some(target),
                Some(action),
                mtm,
            ),
        }
    };
    button.setBordered(false);
    button.setContentTintColor(Some(&color(Color::Ink2)));
    let words = "Always open this site in a space";
    button.setToolTip(Some(&NSString::from_str(words)));
    crate::mac::access::name(&button, words);
    button
}

/// Places a bar view in its slot, centred on the bar's height.
fn place(view: &NSView, slot: Rect, mask: NSAutoresizingMaskOptions) {
    place_label(view, slot.x, slot.width, quick::BAR);
    view.setAutoresizingMask(mask);
}
