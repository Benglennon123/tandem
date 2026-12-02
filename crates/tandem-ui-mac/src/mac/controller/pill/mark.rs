//! An agent's mark beside its name in the panel: a known maker's mark, drawn as a
//! vector shape so it stays sharp at any scale, or tandem's open ring with the
//! agent's initial. Which one, and its color, is [`crate::model::agent_mark`].

use objc2_app_kit::NSAppearanceCustomization;
use objc2_core_foundation::{CFRetained, CGAffineTransform};
use objc2_core_graphics::CGMutablePath;
use objc2_quartz_core::CAShapeLayer;

use super::*;
use crate::mac::style::{is_dark, resolved, srgb};
use crate::model::agent_mark::{AgentMark, MIN_CONTRAST, Mark, PathStep, parse, tint};

/// The ring's stroke, as the open circle in tandem's logo.
const RING: f64 = 1.5;

/// A view that draws one agent's mark.
pub(crate) struct MarkView {
    view: Retained<NSView>,
    shape: Retained<CAShapeLayer>,
    /// The placeholder's ring and initial.
    ring: Retained<Surface>,
    initial: Retained<NSTextField>,
    /// The mark it draws now, and the size it was drawn for.
    drawn: Cell<Option<(&'static str, u64)>>,
    /// It sits on the charcoal panel, which is Ink in both modes.
    panel: bool,
}

impl MarkView {
    /// An empty mark in `parent`. `panel` when `parent` is the charcoal panel, which
    /// is Ink in both modes. Elsewhere a mark too dark to read takes the mode's ink.
    pub(crate) fn new(mtm: MainThreadMarker, parent: &NSView, panel: bool) -> Self {
        let view = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
        view.setWantsLayer(true);
        let shape = CAShapeLayer::new();
        // SVG runs down the page. The view is not flipped, so turn it over.
        shape.setGeometryFlipped(true);
        if let Some(layer) = view.layer() {
            layer.addSublayer(&shape);
        }
        parent.addSubview(&view);
        let ring = Surface::new(mtm, Fill::Clear, 0.0);
        ring.set_passive(true);
        ring.set_outline(Some(Outline {
            color: Color::Ink2,
            width: RING,
        }));
        parent.addSubview(&ring);
        let initial = label(mtm, "", text::TITLE, Face::Display, Color::Ink);
        center_text(&initial);
        ring.addSubview(&initial);
        Self {
            view,
            shape,
            ring,
            initial,
            drawn: Cell::new(None),
            panel,
        }
    }

    /// Draws `mark` in a square of `size` points at `x`, `y`. A known mark that
    /// cannot be drawn shows the ring instead.
    pub(crate) fn show(&self, mtm: MainThreadMarker, mark: Mark, x: f64, y: f64, size: f64) {
        let frame = ns_rect(Rect::new(x, y, size, size));
        if let Mark::Known(known) = mark
            && self.draw(known, size)
        {
            self.view.setFrame(frame);
            self.view.setHidden(false);
            self.ring.setHidden(true);
            return;
        }
        let letter = match mark {
            Mark::Placeholder(Some(c)) => c.to_uppercase().to_string(),
            _ => String::new(),
        };
        self.view.setHidden(true);
        self.ring.setFrame(frame);
        self.ring.set_radius(size / 2.0);
        let style = TypeStyle {
            size: (size * 0.5).round(),
            line: size,
            weight: Weight::Regular,
        };
        self.initial.setFont(Some(&font(mtm, style, Face::Display)));
        set_text(&self.initial, &letter);
        place_label(&self.initial, 0.0, size, size);
        self.ring.setHidden(false);
    }

    /// Hides the mark.
    pub(crate) fn hide(&self) {
        self.view.setHidden(true);
        self.ring.setHidden(true);
    }

    /// Sets the shape to `mark` at `size`. False when it cannot be drawn.
    fn draw(&self, mark: AgentMark, size: f64) -> bool {
        let key = (mark.path, size.to_bits());
        if self.drawn.get() == Some(key) {
            return true;
        }
        let Some(path) = path_for(mark, size) else {
            tracing::warn!("an agent's mark could not be read");
            return false;
        };
        self.shape.setPath(Some(&path));
        // The panel is always Ink, so a mark too dark for it takes Ink's ink.
        // Elsewhere it takes the ink of the mode the view shows in.
        let ink = || {
            let dark = self.panel || is_dark(&self.view.effectiveAppearance());
            resolved(Color::Ink, dark, 1.0)
        };
        let fill = match tint(mark) {
            Some(c) if self.panel || is_dark(&self.view.effectiveAppearance()) => srgb(c, 1.0),
            Some(c) if c.contrast(Color::Sheet.pair().light) >= MIN_CONTRAST => srgb(c, 1.0),
            _ => ink(),
        };
        self.shape.setFillColor(Some(&fill.CGColor()));
        self.shape
            .setFrame(NSRect::new(NSPoint::ZERO, NSSize::new(size, size)));
        self.drawn.set(Some(key));
        true
    }
}

/// `mark`'s shape scaled into a square of `size` points.
fn path_for(mark: AgentMark, size: f64) -> Option<CFRetained<CGMutablePath>> {
    let steps = parse(mark.path)?;
    let k = size / f64::from(mark.view_box.max(1));
    let m = CGAffineTransform {
        a: k,
        b: 0.0,
        c: 0.0,
        d: k,
        tx: 0.0,
        ty: 0.0,
    };
    let path = CGMutablePath::new();
    let p = Some(&*path);
    for step in steps {
        // SAFETY: `m` lives for the call and the path is ours.
        unsafe {
            match step {
                PathStep::Move(x, y) => CGMutablePath::move_to_point(p, &m, x, y),
                PathStep::Line(x, y) => CGMutablePath::add_line_to_point(p, &m, x, y),
                PathStep::Curve(a, b, c, d, x, y) => {
                    CGMutablePath::add_curve_to_point(p, &m, a, b, c, d, x, y);
                }
                PathStep::Close => CGMutablePath::close_subpath(p),
            }
        }
    }
    Some(path)
}
