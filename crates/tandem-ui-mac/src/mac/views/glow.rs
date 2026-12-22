//! How a [`Surface`](super::Surface) answers the pointer: it lights in the same
//! frame, and fades once the pointer has gone.
//!
//! Lighting never waits on an animation, so the chrome feels attached to the
//! hand. Only going back to rest fades, over `fast`. The fades run on the render
//! server and move nothing, so Reduce Motion keeps them.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_core_graphics::CGColor;
use objc2_foundation::NSString;
use objc2_quartz_core::{CABasicAnimation, CALayer, CAMediaTiming as _, CAMediaTimingFunction};

use super::Fill;
use crate::tokens::motion::Ease;

/// Key of the fade back to rest on a layer.
const FADE_KEY: &str = "tandem.glow.fade";
/// Key of the answer to a press on a layer.
const PRESS_KEY: &str = "tandem.glow.press";

/// What the pointer does to a fill.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Glow {
    /// Lit only because the pointer is there.
    Lit,
    /// The same fill with the pointer away.
    Rest,
    /// A fill that shows state, such as the active tab.
    State,
}

impl Fill {
    fn glow(self) -> Glow {
        let lit = match self {
            Self::Row {
                selected: false,
                hovered,
            }
            | Self::Tile {
                selected: false,
                hovered,
            }
            | Self::Tool { hovered }
            | Self::Address { hovered } => hovered,
            Self::Ghost {
                hovered,
                pressed,
                on: false,
            }
            | Self::Wash { hovered, pressed }
            | Self::Primary { hovered, pressed } => hovered || pressed,
            _ => return Glow::State,
        };
        if lit { Glow::Lit } else { Glow::Rest }
    }

    /// True when going to `next` is the pointer leaving, which fades. State
    /// changes, such as a tab becoming active, always land in one frame.
    pub(super) fn fades_to(self, next: Self) -> bool {
        std::mem::discriminant(&self) == std::mem::discriminant(&next)
            && self.glow() == Glow::Lit
            && next.glow() == Glow::Rest
    }
}

/// Fades `layer`'s background from `from` to `to`, back to rest.
pub(super) fn fade(layer: &CALayer, from: &CGColor, to: &CGColor, secs: f64) {
    run(layer, FADE_KEY, from, to, secs);
}

/// Drops a fade still running, so a lit fill shows at once.
pub(super) fn stop_fade(layer: &CALayer) {
    layer.removeAnimationForKey(&NSString::from_str(FADE_KEY));
}

/// Answers a press: `layer`'s background jumps to `from`, then eases to `to`.
pub(super) fn press(layer: &CALayer, from: &CGColor, to: &CGColor, secs: f64) {
    run(layer, PRESS_KEY, from, to, secs);
}

fn run(layer: &CALayer, key: &str, from: &CGColor, to: &CGColor, secs: f64) {
    let anim: Retained<CABasicAnimation> =
        CABasicAnimation::animationWithKeyPath(Some(&NSString::from_str("backgroundColor")));
    // SAFETY: a `CGColor` is the documented value for a background color
    // animation, and every Core Foundation object is an Objective-C one.
    unsafe {
        anim.setFromValue(Some(as_object(from)));
        anim.setToValue(Some(as_object(to)));
    }
    anim.setDuration(secs);
    let (x1, y1, x2, y2) = Ease::Out.points();
    anim.setTimingFunction(Some(&CAMediaTimingFunction::functionWithControlPoints(
        x1, y1, x2, y2,
    )));
    layer.addAnimation_forKey(&anim, Some(&NSString::from_str(key)));
}

/// A color as the object Core Animation wants.
fn as_object(color: &CGColor) -> &AnyObject {
    // SAFETY: Core Foundation types are toll-free usable as Objective-C objects,
    // and the borrow keeps the color alive.
    unsafe { &*std::ptr::from_ref(color).cast::<AnyObject>() }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn row(selected: bool, hovered: bool) -> Fill {
        Fill::Row { selected, hovered }
    }

    #[test]
    fn only_the_pointer_leaving_fades() {
        assert!(row(false, true).fades_to(row(false, false)));
        assert!(Fill::Tool { hovered: true }.fades_to(Fill::Tool { hovered: false }));
        // Lighting up is instant.
        assert!(!row(false, false).fades_to(row(false, true)));
        // So is a tab becoming active, or giving that up.
        assert!(!row(false, true).fades_to(row(true, true)));
        assert!(!row(true, true).fades_to(row(false, false)));
        // And one fill turning into another.
        assert!(!Fill::Tool { hovered: true }.fades_to(row(false, false)));
    }
}
