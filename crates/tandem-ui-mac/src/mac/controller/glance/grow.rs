//! The Glance card's motion: it grows from the link as it opens, draws back toward
//! it as it closes, and grows onto the page as it becomes a tab.
//!
//! Each is a transform on the card's layer, animated on the render server. The
//! card's frame and the page's size never change on the way, so Chromium never
//! lays the page out mid-motion. The math is [`CardMotion`], in the model.

use objc2_foundation::{NSString, NSValue};
use objc2_quartz_core::{
    CABasicAnimation, CALayer, CAMediaTiming as _, CAMediaTimingFunction, CATransform3D,
    NSValueCATransform3DAdditions as _, kCAFillModeForwards,
};

use crate::mac::views::Surface;
use crate::model::glance::CardMotion;
use crate::tokens::motion::Ease;

/// Key of the card's motion on its layer.
const KEY: &str = "tandem.glance.motion";

/// Moves `card` from `from` to where it rests over `duration`.
pub(super) fn arrive(card: &Surface, from: CardMotion, duration: f64, ease: Ease) {
    run(card, from, CardMotion::REST, duration, ease);
}

/// Moves `card` from where it rests to `to` over `duration`, and holds it there
/// until [`settle`]. The card hides once it is there, so it never draws at rest.
pub(super) fn leave(card: &Surface, to: CardMotion, duration: f64, ease: Ease) {
    run(card, CardMotion::REST, to, duration, ease);
}

/// Stops any motion and puts the card back where it rests.
pub(super) fn settle(card: &Surface) {
    if let Some(layer) = card.layer() {
        layer.removeAnimationForKey(&NSString::from_str(KEY));
    }
}

fn run(card: &Surface, from: CardMotion, to: CardMotion, duration: f64, ease: Ease) {
    let Some(layer) = card.layer() else { return };
    let anim = CABasicAnimation::animationWithKeyPath(Some(&NSString::from_str("transform")));
    // SAFETY: an NSValue of a CATransform3D is the type `transform` takes.
    unsafe {
        anim.setFromValue(Some(&NSValue::valueWithCATransform3D(transform(
            &layer, from,
        ))));
        anim.setToValue(Some(&NSValue::valueWithCATransform3D(transform(
            &layer, to,
        ))));
        anim.setFillMode(kCAFillModeForwards);
    }
    anim.setDuration(duration);
    // A leaving card holds its last frame until it hides. An arriving one ends at
    // rest, which is the layer's own value, so nothing is held.
    anim.setRemovedOnCompletion(to == CardMotion::REST);
    let (x1, y1, x2, y2) = ease.points();
    anim.setTimingFunction(Some(&CAMediaTimingFunction::functionWithControlPoints(
        x1, y1, x2, y2,
    )));
    layer.addAnimation_forKey(&anim, Some(&NSString::from_str(KEY)));
}

/// The layer transform that draws `motion`, for the way this layer's axes run.
fn transform(layer: &CALayer, motion: CardMotion) -> CATransform3D {
    let a = layer.anchorPoint();
    let b = layer.bounds();
    let anchor = (
        b.origin.x + a.x * b.size.width,
        b.origin.y + a.y * b.size.height,
    );
    // True when y runs down the screen in this layer, as in a flipped view's.
    let y_down = layer.contentsAreFlipped();
    let (dx, dy) = motion.layer_shift(anchor, b.size.height, y_down);
    CATransform3D {
        m11: motion.sx,
        m12: 0.0,
        m13: 0.0,
        m14: 0.0,
        m21: 0.0,
        m22: motion.sy,
        m23: 0.0,
        m24: 0.0,
        m31: 0.0,
        m32: 0.0,
        m33: 1.0,
        m34: 0.0,
        m41: dx,
        m42: dy,
        m43: 0.0,
        m44: 1.0,
    }
}
