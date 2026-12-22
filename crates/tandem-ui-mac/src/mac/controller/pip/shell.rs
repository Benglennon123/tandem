//! The floating window itself: a [`ClickPanel`] with the buttons and a stage for
//! what floats.
//!
//! A song has no stage: its whole window is a small player (see [`super::music`]).
//!
//! Over a video a clear event view covers the stage, for the buttons and for
//! dragging. A call takes clicks and keys, so its buttons and its site's name sit
//! in a bar above the stage, which drags the window.

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly as _};
use objc2_app_kit::{
    NSAnimatablePropertyContainer, NSAutoresizingMaskOptions, NSImageView, NSPanel,
    NSTextAlignment, NSTextField, NSTitlebarSeparatorStyle, NSView, NSWindowButton,
    NSWindowCollectionBehavior, NSWindowOrderingMode, NSWindowStyleMask, NSWindowTitleVisibility,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

use crate::mac::style::{animate, animate_then, color, label, ns_rect, place_label, symbol};
use crate::mac::views::{ClickPanel, EventView, Fill, Handler, Source, Surface};
use crate::model::pip::{Button, Kind};
use crate::tokens::motion::{Ease, FAST};
use crate::tokens::pip::{BAR, CALL_MIN, LETTERBOX};
use crate::tokens::{Color, Face, Weight, text};

/// `NSFloatingWindowLevel`: above normal windows, as a picture in picture is.
const FLOATING_LEVEL: isize = 3;

/// One round button.
struct Control {
    button: Button,
    surface: Retained<Surface>,
    icon: Retained<NSImageView>,
}

/// A floating window, empty until something fills its stage.
pub(super) struct Shell {
    pub(super) panel: Retained<NSPanel>,
    /// Holds what floats, and clips it.
    pub(super) stage: Retained<NSView>,
    /// Takes the pointer: over a video's stage, or the bar above a call's.
    pub(super) overlay: Retained<EventView>,
    controls: Vec<Control>,
    /// The site's name in a call's bar.
    site: Option<Retained<NSTextField>>,
    shown: bool,
    kind: Kind,
}

impl Shell {
    /// Makes a window for `kind` at `frame`, in screen coordinates. `site` is the
    /// name a call's bar shows. [`Shell::fade_in`] puts it on screen.
    pub(super) fn new(
        mtm: MainThreadMarker,
        frame: NSRect,
        kind: Kind,
        site: &str,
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
            Kind::Call | Kind::Document => {
                |w, h, x, y| Button::at(Kind::Call, w, h, x, y).is_some()
            }
            Kind::Music => |w, h, x, y| Button::at(Kind::Music, w, h, x, y).is_some(),
        };
        panel.send_clicks_to(&overlay, claims);
        let panel = Retained::into_super(panel);
        set_up(&panel);
        // A call's chat takes typing, so a click in it makes the panel key. tandem
        // itself stays in the background.
        panel.setBecomesKeyOnlyIfNeeded(!kind.has_bar());
        if kind.has_bar() {
            panel.setContentMinSize(NSSize::new(CALL_MIN.0, CALL_MIN.1 + BAR));
            panel.setBackgroundColor(Some(&color(Color::Paper)));
        } else if kind == Kind::Music {
            panel.setBackgroundColor(Some(&color(Color::Paper)));
        } else {
            panel.setBackgroundColor(Some(&letterbox()));
        }

        let controls = Button::over(kind)
            .iter()
            .map(|&button| {
                let (fill, tint) = look(button, kind);
                let surface = Surface::new(mtm, fill, button.size(kind) / 2.0);
                surface.setAlphaValue(if button.waits(kind) { 0.0 } else { 1.0 });
                let icon = NSImageView::initWithFrame(NSImageView::alloc(mtm), NSRect::ZERO);
                icon.setContentTintColor(Some(&color(tint)));
                surface.addSubview(&icon);
                overlay.addSubview(&surface);
                Control {
                    button,
                    surface,
                    icon,
                }
            })
            .collect();
        let site = kind.has_bar().then(|| {
            let name = label(mtm, site, text::SMALL, Face::Ui, Color::Ink2);
            name.setAlignment(NSTextAlignment::Center);
            overlay.addSubview(&name);
            name
        });

        let stage = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
        stage.setWantsLayer(true);
        if let Some(layer) = stage.layer() {
            layer.setMasksToBounds(true);
        }
        if let Some(content) = panel.contentView() {
            let bounds = content.bounds();
            if kind.has_bar() {
                let (w, h) = (bounds.size.width, bounds.size.height);
                stage.setFrame(rect(0.0, 0.0, w, h - BAR));
                overlay.setFrame(rect(0.0, h - BAR, w, BAR));
                overlay.setAutoresizingMask(
                    NSAutoresizingMaskOptions::ViewWidthSizable
                        | NSAutoresizingMaskOptions::ViewMinYMargin,
                );
            } else {
                stage.setFrame(bounds);
                overlay.setFrame(bounds);
                overlay.setAutoresizingMask(sizable());
            }
            stage.setAutoresizingMask(sizable());
            content.addSubview(&stage);
            content.addSubview(&overlay);
        }
        let this = Self {
            panel,
            stage,
            overlay,
            controls,
            site,
            shown: false,
            kind,
        };
        this.set_playing(true);
        this.layout();
        this
    }

    /// Puts `view` on the stage, above what is there, and keeps it filled.
    pub(super) fn fill(&self, view: &NSView) {
        view.removeFromSuperview();
        view.setFrame(self.stage.bounds());
        view.setAutoresizingMask(sizable());
        self.stage.addSubview(view);
    }

    /// Puts `view` in the window, under the buttons.
    pub(super) fn under_controls(&self, view: &NSView) {
        self.overlay
            .addSubview_positioned_relativeTo(view, NSWindowOrderingMode::Below, None);
    }

    /// Lays the buttons out for the window's size.
    pub(super) fn layout(&self) {
        let (width, height) = self.size();
        for c in &self.controls {
            c.surface
                .setFrame(ns_rect(c.button.frame(self.kind, width, height)));
            let side = c.button.size(self.kind);
            c.icon.setFrame(rect(0.0, 0.0, side, side));
        }
        if let Some(site) = &self.site {
            place_label(site, BAR, width - 2.0 * BAR, BAR);
        }
    }

    /// The size the buttons lay out in: a video's whole window, or a call's bar.
    pub(super) fn size(&self) -> (f64, f64) {
        let size = self.overlay.bounds().size;
        (size.width, size.height)
    }

    /// What floats.
    pub(super) fn kind(&self) -> Kind {
        self.kind
    }

    /// Shows pause or play on the middle button.
    pub(super) fn set_playing(&self, playing: bool) {
        for c in &self.controls {
            let size = c.button.symbol_size(self.kind);
            let image = symbol(c.button.symbol(playing), size, Weight::Medium);
            c.icon.setImage(image.as_deref());
            let label = NSString::from_str(c.button.label(playing));
            c.surface.setToolTip(Some(&label));
        }
    }

    /// Dims a button the page has no use for now.
    pub(super) fn set_usable(&self, button: Button, usable: bool) {
        let tint = if usable { Color::Ink } else { Color::Ink3 };
        for c in self.controls.iter().filter(|c| c.button == button) {
            c.icon.setContentTintColor(Some(&color(tint)));
        }
    }

    /// Shows the buttons that wait for the pointer to be over the window. See
    /// [`Button::waits`].
    pub(super) fn show_controls(&mut self, on: bool) {
        if self.shown == on {
            return;
        }
        self.shown = on;
        let alpha = if on { 1.0 } else { 0.0 };
        animate(FAST, || {
            for c in self.controls.iter().filter(|c| c.button.waits(self.kind)) {
                c.surface.setAlphaValue(alpha);
            }
        });
    }

    /// Where the stage shows now, in screen coordinates.
    pub(super) fn stage_on_screen(&self) -> NSRect {
        let in_window = self.stage.convertRect_toView(self.stage.bounds(), None);
        self.panel.convertRectToScreen(in_window)
    }

    /// Fades the window in, without taking focus.
    pub(super) fn fade_in(&self) {
        self.panel.setAlphaValue(0.0);
        self.panel.orderFrontRegardless();
        animate(FAST, || self.panel.setAlphaValue(1.0));
    }

    /// Lets clicks through and fades the window out, then runs `done`.
    pub(super) fn fade_out(&mut self, done: impl Fn() + 'static) {
        self.shown = false;
        for c in self.controls.iter().filter(|c| c.button.waits(self.kind)) {
            c.surface.setAlphaValue(0.0);
        }
        self.panel.setIgnoresMouseEvents(true);
        let panel = self.panel.clone();
        animate_then(
            FAST,
            Ease::In,
            move || panel.animator().setAlphaValue(0.0),
            done,
        );
    }

    /// Takes the window off the screen for good.
    pub(super) fn close(&self) {
        self.overlay.removeFromSuperview();
        self.panel.orderOut(None);
        self.panel.close();
    }
}

/// What a button is filled with, and its symbol's color. Play is the one strong button
/// of the music player. The other controls there have no circle.
fn look(button: Button, kind: Kind) -> (Fill, Color) {
    match (kind, button) {
        (Kind::Music, Button::Play) => (
            Fill::Primary {
                hovered: false,
                pressed: false,
            },
            Color::Paper,
        ),
        (Kind::Music, Button::Previous | Button::Next) => (Fill::Clear, Color::Ink),
        _ => (Fill::Sheet, Color::Ink),
    }
}

/// Makes a panel float over every app and Space, with no title bar of its own.
fn set_up(panel: &NSPanel) {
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
    hide_title_bar(panel);
    panel.setFloatingPanel(true);
    panel.setHidesOnDeactivate(false);
    // Hiding tandem with ⌘H leaves it too, so the window stays.
    panel.setCanHide(false);
    panel.setLevel(FLOATING_LEVEL);
    panel.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary,
    );
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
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
