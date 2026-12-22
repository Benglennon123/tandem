//! Turns the model's path steps into Core Graphics paths.

use objc2_core_foundation::{CFRetained, CGAffineTransform};
use objc2_core_graphics::CGMutablePath;

use crate::model::agent_mark::PathStep;

/// `steps` as a path, scaled by `scale`.
pub(crate) fn cg_path(steps: &[PathStep], scale: f64) -> CFRetained<CGMutablePath> {
    let m = CGAffineTransform {
        a: scale,
        b: 0.0,
        c: 0.0,
        d: scale,
        tx: 0.0,
        ty: 0.0,
    };
    let path = CGMutablePath::new();
    let p = Some(&*path);
    for step in steps {
        // SAFETY: `m` lives for the call and the path is ours.
        unsafe {
            match *step {
                PathStep::Move(x, y) => CGMutablePath::move_to_point(p, &m, x, y),
                PathStep::Line(x, y) => CGMutablePath::add_line_to_point(p, &m, x, y),
                PathStep::Curve(a, b, c, d, x, y) => {
                    CGMutablePath::add_curve_to_point(p, &m, a, b, c, d, x, y);
                }
                PathStep::Close => CGMutablePath::close_subpath(p),
            }
        }
    }
    path
}
