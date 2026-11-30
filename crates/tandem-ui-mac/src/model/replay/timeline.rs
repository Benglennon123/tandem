//! When each picture of the replay shows: each step holds, then cross-fades into
//! the next. With Reduce Motion, steps cut. See ADR 0034.

use crate::tokens::replay;

/// One picture to write to the video.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Picture {
    /// When it shows, in seconds from the start.
    pub at: f64,
    /// The step it shows.
    pub step: usize,
    /// The next step, faded in over it to this opacity, during a cross-fade.
    pub blend: Option<(usize, f64)>,
}

/// The pictures for `steps` steps, in order, and the video's length in seconds.
#[must_use]
pub fn timeline(steps: usize, fade: bool) -> (Vec<Picture>, f64) {
    // A few frames per fade, so the casts are exact.
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    let fades = (replay::FADE * f64::from(replay::FPS)).round() as usize;
    let mut out = Vec::new();
    for step in 0..steps {
        #[allow(clippy::cast_precision_loss)]
        let start = step as f64 * replay::HOLD;
        out.push(Picture {
            at: start,
            step,
            blend: None,
        });
        if !fade || step + 1 == steps {
            continue;
        }
        let begin = start + replay::HOLD - replay::FADE;
        for k in 0..fades {
            #[allow(clippy::cast_precision_loss)]
            let (k, n) = (k as f64, fades as f64);
            out.push(Picture {
                at: begin + k / f64::from(replay::FPS),
                step,
                blend: Some((step + 1, (k + 1.0) / (n + 1.0))),
            });
        }
    }
    #[allow(clippy::cast_precision_loss)]
    let length = match steps {
        0 => 0.0,
        n => (n - 1) as f64 * replay::HOLD + replay::LAST_HOLD,
    };
    (out, length)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_hold_then_fade_into_the_next() {
        let (pictures, length) = timeline(3, true);
        let holds: Vec<f64> = pictures
            .iter()
            .filter(|p| p.blend.is_none())
            .map(|p| p.at)
            .collect();
        assert_eq!(holds, [0.0, replay::HOLD, replay::HOLD * 2.0]);
        let fades: Vec<&Picture> = pictures.iter().filter(|p| p.blend.is_some()).collect();
        assert_eq!(fades.len(), 12);
        let first = fades[0];
        assert!((first.at - (replay::HOLD - replay::FADE)).abs() < 1e-9);
        assert_eq!(first.blend.unwrap().0, 1);
        // Opacity rises and never reaches the next hold's.
        let alphas: Vec<f64> = fades[..6].iter().map(|p| p.blend.unwrap().1).collect();
        assert!(alphas.windows(2).all(|w| w[0] < w[1]));
        assert!(alphas[5] < 1.0);
        // Times only go forward.
        assert!(pictures.windows(2).all(|w| w[0].at < w[1].at));
        assert!((length - (2.0 * replay::HOLD + replay::LAST_HOLD)).abs() < 1e-9);
    }

    #[test]
    fn reduce_motion_cuts_and_nothing_is_empty() {
        let (pictures, _) = timeline(4, false);
        assert_eq!(pictures.len(), 4);
        assert!(pictures.iter().all(|p| p.blend.is_none()));
        assert_eq!(timeline(0, true), (Vec::new(), 0.0));
        assert_eq!(timeline(1, true).0.len(), 1);
    }
}
