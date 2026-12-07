//! The floating window: a [`ClickPanel`] that holds a tab's page view, with a
//! clear event view over it for the buttons and for dragging.

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly as _, Message as _};
use objc2_app_kit::{
    NSAnimatablePropertyContainer, NSAutoresizingMaskOptions, NSImageView, NSPanel,
    NSTitlebarSeparatorStyle, NSView, NSWindowButton, NSWindowCollectionBehavior,
    NSWindowStyleMask, NSWindowTitleVisibility,
};
use objc2_foundation::{NSRect, NSSize, NSString};

use crate::mac::style::{animate, animate_then, color, ns_rect, symbol};
use crate::mac::views::{ClickPanel, EventView, Fill, Handler, Source, Surface};
use crate::model::pip::{Button, Kind, VideoSize, min_size};
use crate::tokens::motion::{Ease, FAST};
use crate::tokens::pip::{BUTTON, LETTERBOX, SYMBOL};
use crate::tokens::{Color, Weight};

/// `NSFloatingWindowLevel`: above normal windows, as a picture in picture is.
const FLOATING_LEVEL: isize = 3;

/// One round button over the video.
struct Control {
    button: Button,
    surface: Retained<Surface>,
    icon: Retained<NSImageView>,
}

/// The floating window and the page view it holds.
pub(super) struct PipWindow {
    panel: Retained<NSPanel>,
    /// The tab's page view, while it sits in the window.
    page: Retained<NSView>,
    overlay: Retained<EventView>,
    controls: Vec<Control>,
    shown: bool,
    video: VideoSize,
    kind: Kind,
}

impl PipWindow {
    /// Opens a window at `frame`, in screen coordinates, and moves `page` into it,
    /// with the buttons over `kind`.
    pub(super) fn open(
        mtm: MainThreadMarker,
        page: &NSView,
        frame: NSRect,
        (video, kind): (VideoSize, Kind),
        handler: Handler,
    ) -> Self {
        let style = NSWindowStyleMask::Titled
            | NSWindowStyleMask::Closable
            | NSWindowStyleMask::Resizable
            | NSWindowStyleMask::FullSizeContentView
            | NSWindowStyleMask::NonactivatingPanel;
        let overlay = EventView::new(mtm, Source::Pip, true, true);
        overlay.track_pointer_always();
        overlay.set_handler(handler);
        let panel = ClickPanel::create(mtm, frame, style);
        // The back and close buttons sit in the title bar's band, which would
        // otherwise take the first click on a panel that is not key.
        let claims: fn(f64, f64, f64, f64) -> bool = match kind {
            Kind::Video => |w, h, x, y| Button::at(Kind::Video, w, h, x, y).is_some(),
            Kind::Call => |w, h, x, y| Button::at(Kind::Call, w, h, x, y).is_some(),
        };
        panel.send_clicks_to(&overlay, claims);
        let panel = Retained::into_super(panel);
        // SAFETY: the panel is owned here, so AppKit must not free it on close.
        unsafe { panel.setReleasedWhenClosed(false) };
        panel.setTitle(&NSString::from_str("Picture in picture"));
        panel.setTitleVisibility(NSWindowTitleVisibility::Hidden);
        panel.setTitlebarAppearsTransparent(true);
        // The title bar's hairline would draw over the top of the video.
        panel.setTitlebarSeparatorStyle(NSTitlebarSeparatorStyle::None);
        for kind in [
            NSWindowButton::CloseButton,
            NSWindowButton::MiniaturizeButton,
            NSWindowButton::ZoomButton,
        ] {
            if let Some(button) = panel.standardWindowButton(kind) {
                button.setHidden(true);
            }
        }
        hide_title_bar(&panel);
        panel.setFloatingPanel(true);
        panel.setHidesOnDeactivate(false);
        panel.setBecomesKeyOnlyIfNeeded(true);
        panel.setLevel(FLOATING_LEVEL);
        panel.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary,
        );
        let aspect = NSSize::new(f64::from(video.width), f64::from(video.height));
        panel.setContentAspectRatio(aspect);
        let (min_w, min_h) = min_size(video);
        panel.setContentMinSize(NSSize::new(min_w, min_h));
        panel.setBackgroundColor(Some(&letterbox()));

        let controls = Button::over(kind)
            .iter()
            .map(|&button| {
                let surface = Surface::new(mtm, Fill::Sheet, BUTTON / 2.0);
                surface.setAlphaValue(0.0);
                let icon = NSImageView::initWithFrame(NSImageView::alloc(mtm), NSRect::ZERO);
                icon.setContentTintColor(Some(&color(Color::Ink)));
                surface.addSubview(&icon);
                overlay.addSubview(&surface);
                Control {
                    button,
                    surface,
                    icon,
                }
            })
            .collect();

        if let Some(content) = panel.contentView() {
            let bounds = content.bounds();
            page.removeFromSuperview();
            page.setFrame(bounds);
            page.setAutoresizingMask(sizable());
            content.addSubview(page);
            overlay.setFrame(bounds);
            overlay.setAutoresizingMask(sizable());
            content.addSubview(&overlay);
        }
        let this = Self {
            panel,
            page: page.retain(),
            overlay,
            controls,
            shown: false,
            video,
            kind,
        };
        this.set_playing(true);
        this.layout();
        this.panel.setAlphaValue(0.0);
        this.panel.orderFrontRegardless();
        animate(FAST, || this.panel.setAlphaValue(1.0));
        this
    }

    /// Lays the buttons out for the window's size.
    pub(super) fn layout(&self) {
        let size = self.overlay.bounds().size;
        let icon = NSRect::new(
            objc2_foundation::NSPoint::new(0.0, 0.0),
            NSSize::new(BUTTON, BUTTON),
        );
        for c in &self.controls {
            c.surface
                .setFrame(ns_rect(c.button.frame(size.width, size.height)));
            c.icon.setFrame(icon);
        }
    }

    /// The window's content size.
    pub(super) fn size(&self) -> (f64, f64) {
        let size = self.overlay.bounds().size;
        (size.width, size.height)
    }

    /// Shows pause or play on the middle button.
    pub(super) fn set_playing(&self, playing: bool) {
        for c in &self.controls {
            let image = symbol(c.button.symbol(playing), SYMBOL, Weight::Medium);
            c.icon.setImage(image.as_deref());
            let label = NSString::from_str(c.button.label(playing));
            c.surface.setToolTip(Some(&label));
        }
    }

    /// Shows the buttons while the pointer is over the window.
    pub(super) fn show_controls(&mut self, on: bool) {
        if self.shown == on {
            return;
        }
        self.shown = on;
        let alpha = if on { 1.0 } else { 0.0 };
        animate(FAST, || {
            for c in &self.controls {
                c.surface.setAlphaValue(alpha);
            }
        });
    }

    /// True while `page` sits in this window.
    pub(super) fn holds(&self, page: &NSView) -> bool {
        std::ptr::eq(&*self.page, page)
    }

    /// Where the video shows now, in screen coordinates.
    pub(super) fn content_on_screen(&self) -> NSRect {
        self.panel.contentRectForFrameRect(self.panel.frame())
    }

    /// The video's size, for the window's shape.
    pub(super) fn video(&self) -> VideoSize {
        self.video
    }

    /// A video or a whole call.
    pub(super) fn kind(&self) -> Kind {
        self.kind
    }

    /// The tab's page view.
    pub(super) fn page(&self) -> Retained<NSView> {
        self.page.clone()
    }

    /// Fades the window out, then runs `done`.
    pub(super) fn fade(&mut self, done: impl Fn() + 'static) {
        self.leaving();
        let panel = self.panel.clone();
        animate_then(
            FAST,
            Ease::In,
            move || panel.animator().setAlphaValue(0.0),
            done,
        );
    }

    /// Hides the buttons at once and lets clicks through, as the window goes.
    fn leaving(&mut self) {
        self.shown = false;
        for c in &self.controls {
            c.surface.setAlphaValue(0.0);
        }
        self.panel.setIgnoresMouseEvents(true);
    }

    /// Takes the page view out and closes the window. The caller puts the page
    /// view back where it belongs.
    pub(super) fn close(self) -> Retained<NSView> {
        let in_panel = self
            .panel
            .contentView()
            // SAFETY: reading the view hierarchy on the main thread.
            .zip(unsafe { self.page.superview() })
            .is_some_and(|(content, parent)| std::ptr::eq(&*content, &*parent));
        if in_panel {
            self.page.removeFromSuperview();
        }
        self.overlay.removeFromSuperview();
        self.panel.orderOut(None);
        self.panel.close();
        self.page
    }
}

/// Hides the panel's see-through title bar. It sits over the top of the video,
/// and would otherwise zoom the window on a double click there. Walks up from the
/// close button to the view the window's frame view holds, never the frame view
/// itself, as the depth differs between macOS versions.
fn hide_title_bar(panel: &NSPanel) {
    let Some(frame) = panel
        .contentView()
        // SAFETY: reading the view hierarchy on the main thread.
        .and_then(|content| unsafe { content.superview() })
    else {
        return;
    };
    let mut view: Option<Retained<NSView>> = panel
        .standardWindowButton(NSWindowButton::CloseButton)
        .map(|b| b.into_super().into_super());
    let mut chain = Vec::new();
    while let Some(v) = view {
        chain.push(v.class().name().to_string_lossy().into_owned());
        // SAFETY: as above.
        let parent = unsafe { v.superview() };
        if parent.as_deref().is_some_and(|p| std::ptr::eq(p, &*frame)) {
            v.setHidden(true);
            tracing::debug!(?chain, "picture in picture title bar hidden");
            return;
        }
        view = parent;
    }
    tracing::warn!(?chain, "picture in picture title bar not found");
}

/// The color around a video of another shape.
fn letterbox() -> Retained<objc2_app_kit::NSColor> {
    let (r, g, b) = LETTERBOX.unit();
    objc2_app_kit::NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, 1.0)
}

/// Grows with its parent in both directions.
fn sizable() -> NSAutoresizingMaskOptions {
    NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable
}
