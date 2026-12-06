//! A person's pointer on its way to a link, for `--pointer human`. Pure and
//! seeded: the same seed gives the same path in every browser.
//!
//! The pointer starts where it was left. Sometimes the person scrolls first,
//! with the wheel, the pointer resting where it is. Then the pointer moves to
//! the link along a curve, slow, fast, then slow (a minimum jerk profile), in
//! the time Fitts's law gives a link that size. On some clicks it stops on
//! another link on the way, as a person reading does, and on some it overshoots
//! and comes back. It rests on the link a moment, then the button goes down and
//! up. Content sliding under the pointer and the path crossing other links both
//! hover links the person never meant to click, which is what this measures.

/// Moves are this far apart, as a 60 Hz mouse sends them.
const MOVE_GAP_MS: f64 = 16.0;
/// Fitts's law for movement time, `A + B * log2(D / W + 1)`, in ms.
const FITTS_A: f64 = 180.0;
const FITTS_B: f64 = 140.0;
/// The share of clicks that stop on another link on the way.
const PAUSE_CHANCE: f64 = 0.4;
/// The share of clicks that overshoot the link and come back.
const OVERSHOOT_CHANCE: f64 = 0.3;
/// The share of clicks on a link already in view that scroll a little first.
const NUDGE_CHANCE: f64 = 0.3;
/// The part of the view a link counts as in view in, top and bottom.
const BAND: (f64, f64) = (0.12, 0.88);
/// One wheel notch, in CSS px.
const NOTCH: f64 = 100.0;

/// A small seeded generator, SplitMix64. Enough for a benchmark's dice.
#[derive(Debug, Clone)]
pub(crate) struct Rng(u64);

impl Rng {
    /// A generator for `seed` and a name, such as a site's start page.
    pub(crate) fn new(seed: u64, name: &str) -> Self {
        // FNV-1a, so the stream does not depend on std's hasher.
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for b in name.bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        Self(seed ^ h)
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// Uniform in [0, 1).
    pub(crate) fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }

    /// Uniform in [lo, hi).
    pub(crate) fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.unit()
    }

    /// True with probability `p`.
    pub(crate) fn chance(&mut self, p: f64) -> bool {
        self.unit() < p
    }

    /// An index below `n`, which must be above 0.
    fn index(&mut self, n: usize) -> usize {
        ((self.unit() * n as f64) as usize).min(n.saturating_sub(1))
    }
}

/// A point in the view, in CSS px.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Point {
    /// From the left.
    pub(crate) x: f64,
    /// From the top.
    pub(crate) y: f64,
}

impl Point {
    fn distance(self, other: Point) -> f64 {
        (self.x - other.x).hypot(self.y - other.y)
    }
}

/// A link's box in the view, in CSS px.
#[derive(Debug, Clone, Copy, PartialEq, serde::Deserialize)]
pub(crate) struct Rect {
    /// Left edge.
    pub(crate) x: f64,
    /// Top edge.
    pub(crate) y: f64,
    /// Width.
    pub(crate) w: f64,
    /// Height.
    pub(crate) h: f64,
}

impl Rect {
    fn center(self) -> Point {
        Point {
            x: self.x + self.w / 2.0,
            y: self.y + self.h / 2.0,
        }
    }
}

/// What the pointer does, at a time from the start of the path in ms.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Act {
    /// The pointer moves here.
    Move(Point),
    /// The button goes down here.
    Press(Point),
    /// The button comes up here: the click.
    Release(Point),
}

/// The wheel turns the person gives before moving, in CSS px down, each
/// `MOVE_GAP_MS` apart. `top` is the link's top in the view, `view_h` the
/// view's height. Empty when the person does not scroll.
pub(crate) fn scroll(rng: &mut Rng, top: f64, height: f64, view_h: f64) -> Vec<f64> {
    let (lo, hi) = (BAND.0 * view_h, BAND.1 * view_h - height);
    let total = if top < lo || top > hi {
        // Out of view: bring it somewhere in the middle of the view.
        top - rng.range(0.3, 0.6) * view_h
    } else if rng.chance(NUDGE_CHANCE) {
        // In view: a little scroll, keeping it in view.
        rng.range(lo - top, hi - top)
            .clamp(-2.0 * NOTCH, 2.0 * NOTCH)
    } else {
        return Vec::new();
    };
    notches(total)
}

/// `total` px of wheel, in notches, the last one partial.
fn notches(total: f64) -> Vec<f64> {
    let mut left = total;
    let mut out = Vec::new();
    while left.abs() >= 1.0 {
        let step = left.signum() * left.abs().min(NOTCH);
        out.push(step);
        left -= step;
    }
    out
}

/// The path from `from` to a point in `target`, with the press and release.
/// `others` are the other links in view, where the pointer may stop.
pub(crate) fn path(rng: &mut Rng, from: Point, target: Rect, others: &[Rect]) -> Vec<(f64, Act)> {
    let aim = Point {
        x: target.x + target.w * rng.range(0.35, 0.65),
        y: target.y + target.h * rng.range(0.35, 0.65),
    };
    let mut out = Vec::new();
    let mut t = 0.0;
    let mut at = from;
    if rng.chance(PAUSE_CHANCE)
        && let Some(stop) = stop_on(rng, from, aim, others)
    {
        let mid = Point {
            x: stop.x + stop.w * rng.range(0.3, 0.7),
            y: stop.y + stop.h * rng.range(0.3, 0.7),
        };
        t = segment(rng, &mut out, t, at, mid, stop.w.min(stop.h));
        at = mid;
        // Reading: mostly a glance, sometimes longer.
        t += if rng.chance(0.6) {
            rng.range(150.0, 400.0)
        } else {
            rng.range(500.0, 1000.0)
        };
    }
    let size = target.w.min(target.h);
    if rng.chance(OVERSHOOT_CHANCE) {
        let d = at.distance(aim).max(1.0);
        let (ux, uy) = ((aim.x - at.x) / d, (aim.y - at.y) / d);
        let past = rng.range(6.0, 18.0);
        let side = rng.range(-4.0, 4.0);
        let over = Point {
            x: aim.x + ux * past - uy * side,
            y: aim.y + uy * past + ux * side,
        };
        t = segment(rng, &mut out, t, at, over, size);
        at = over;
        t = correction(rng, &mut out, t, at, aim);
    } else {
        t = segment(rng, &mut out, t, at, aim, size);
    }
    // Resting on the link before the button goes down.
    t += rng.range(50.0, 250.0);
    out.push((t, Act::Press(aim)));
    t += rng.range(70.0, 140.0);
    out.push((t, Act::Release(aim)));
    out
}

/// Another link roughly on the way from `from` to `to`, if any is in view.
fn stop_on(rng: &mut Rng, from: Point, to: Point, others: &[Rect]) -> Option<Rect> {
    const MARGIN: f64 = 80.0;
    let (x0, x1) = (from.x.min(to.x) - MARGIN, from.x.max(to.x) + MARGIN);
    let (y0, y1) = (from.y.min(to.y) - MARGIN, from.y.max(to.y) + MARGIN);
    let near: Vec<Rect> = others
        .iter()
        .copied()
        .filter(|r| {
            let c = r.center();
            (x0..=x1).contains(&c.x) && (y0..=y1).contains(&c.y) && c.distance(to) > 30.0
        })
        .collect();
    if near.is_empty() {
        return None;
    }
    Some(near[rng.index(near.len())])
}

/// A minimum jerk move along a gentle curve, from `t`. Returns the end time.
fn segment(rng: &mut Rng, out: &mut Vec<(f64, Act)>, t: f64, a: Point, b: Point, size: f64) -> f64 {
    let d = a.distance(b);
    if d < 1.0 {
        return t;
    }
    let width = size.clamp(8.0, 200.0);
    let time = (FITTS_A + FITTS_B * (d / width + 1.0).log2()) * rng.range(0.85, 1.15);
    let bend = rng.range(-0.15, 0.15) * d;
    let (nx, ny) = (-(b.y - a.y) / d, (b.x - a.x) / d);
    let c1 = Point {
        x: a.x + (b.x - a.x) / 3.0 + nx * bend,
        y: a.y + (b.y - a.y) / 3.0 + ny * bend,
    };
    let c2 = Point {
        x: a.x + 2.0 * (b.x - a.x) / 3.0 + nx * bend,
        y: a.y + 2.0 * (b.y - a.y) / 3.0 + ny * bend,
    };
    moves(out, t, time, |s| bezier(a, c1, c2, b, s))
}

/// The small move back onto the link after an overshoot.
fn correction(rng: &mut Rng, out: &mut Vec<(f64, Act)>, t: f64, a: Point, b: Point) -> f64 {
    let time = rng.range(120.0, 220.0);
    moves(out, t, time, |s| Point {
        x: a.x + (b.x - a.x) * s,
        y: a.y + (b.y - a.y) * s,
    })
}

/// Moves every `MOVE_GAP_MS` over `time`, along `at(s)` for s in (0, 1] on a
/// minimum jerk schedule. Returns the end time.
fn moves(out: &mut Vec<(f64, Act)>, t: f64, time: f64, at: impl Fn(f64) -> Point) -> f64 {
    let steps = (time / MOVE_GAP_MS).ceil().max(1.0) as u32;
    for i in 1..=steps {
        let u = f64::from(i) / f64::from(steps);
        let s = u * u * u * (10.0 - 15.0 * u + 6.0 * u * u);
        out.push((t + time * u, Act::Move(at(s))));
    }
    t + time
}

fn bezier(a: Point, b: Point, c: Point, d: Point, s: f64) -> Point {
    let r = 1.0 - s;
    let (wa, wb, wc, wd) = (r * r * r, 3.0 * r * r * s, 3.0 * r * s * s, s * s * s);
    Point {
        x: wa * a.x + wb * b.x + wc * c.x + wd * d.x,
        y: wa * a.y + wb * b.y + wc * c.y + wd * d.y,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINK: Rect = Rect {
        x: 400.0,
        y: 300.0,
        w: 80.0,
        h: 18.0,
    };

    fn inside(r: Rect, p: Point) -> bool {
        (r.x..=r.x + r.w).contains(&p.x) && (r.y..=r.y + r.h).contains(&p.y)
    }

    #[test]
    fn the_same_seed_gives_the_same_path() {
        let others = [Rect {
            x: 200.0,
            y: 250.0,
            w: 60.0,
            h: 18.0,
        }];
        let from = Point { x: 100.0, y: 500.0 };
        let a = path(&mut Rng::new(7, "site"), from, LINK, &others);
        let b = path(&mut Rng::new(7, "site"), from, LINK, &others);
        let c = path(&mut Rng::new(8, "site"), from, LINK, &others);
        assert_eq!(a, b);
        assert_ne!(a, c);
    }

    #[test]
    fn every_path_ends_with_a_click_on_the_link_in_time_order() {
        let from = Point { x: 900.0, y: 50.0 };
        for seed in 0..200 {
            let steps = path(&mut Rng::new(seed, "x"), from, LINK, &[]);
            assert!(steps.windows(2).all(|w| w[0].0 <= w[1].0));
            let n = steps.len();
            let (tp, Act::Press(p)) = steps[n - 2] else {
                panic!("no press")
            };
            let (tr, Act::Release(r)) = steps[n - 1] else {
                panic!("no release")
            };
            assert!(inside(LINK, p) && p == r);
            assert!((70.0..140.0).contains(&(tr - tp)));
            let (_, Act::Move(last)) = steps[n - 3] else {
                panic!("no move before the press")
            };
            assert!(last.distance(p) < 1e-6, "the press is where the pointer is");
        }
    }

    #[test]
    fn the_pointer_is_slow_at_both_ends_and_fast_in_the_middle() {
        let mut out = Vec::new();
        let a = Point { x: 0.0, y: 0.0 };
        let b = Point { x: 600.0, y: 0.0 };
        moves(&mut out, 0.0, 640.0, |s| Point {
            x: a.x + (b.x - a.x) * s,
            y: 0.0,
        });
        let xs: Vec<f64> = out
            .iter()
            .map(|(_, act)| match act {
                Act::Move(p) => p.x,
                _ => 0.0,
            })
            .collect();
        let first = xs[0];
        let middle = xs[xs.len() / 2] - xs[xs.len() / 2 - 1];
        let last = xs[xs.len() - 1] - xs[xs.len() - 2];
        assert!(first < middle / 4.0 && last < middle / 4.0);
        // Peak speed of a 600 px move in 640 ms: about 1.75 px per ms.
        assert!((1.4..2.2).contains(&(middle / MOVE_GAP_MS)));
    }

    #[test]
    fn some_clicks_stop_on_another_link_on_the_way() {
        let stop = Rect {
            x: 250.0,
            y: 380.0,
            w: 60.0,
            h: 18.0,
        };
        let from = Point { x: 100.0, y: 500.0 };
        let stopped = (0..400)
            .filter(|&seed| {
                path(&mut Rng::new(seed, "x"), from, LINK, &[stop])
                    .iter()
                    .any(|(_, act)| matches!(act, Act::Move(p) if inside(stop, *p)))
            })
            .count();
        // The share that pause, plus some that only cross it.
        assert!((120..=280).contains(&stopped), "{stopped} of 400");
        // A link far off the way is never a stop.
        let far = Rect {
            x: 1200.0,
            y: 50.0,
            w: 60.0,
            h: 18.0,
        };
        let any = (0..200).any(|seed| {
            path(&mut Rng::new(seed, "x"), from, LINK, &[far])
                .iter()
                .any(|(_, act)| matches!(act, Act::Move(p) if inside(far, *p)))
        });
        assert!(!any);
    }

    #[test]
    fn a_link_out_of_view_is_scrolled_into_the_middle() {
        let view_h = 800.0;
        for seed in 0..50 {
            let wheel = scroll(&mut Rng::new(seed, "x"), 1500.0, 18.0, view_h);
            let total: f64 = wheel.iter().sum();
            let top = 1500.0 - total;
            assert!((0.3 * view_h..=0.6 * view_h).contains(&top), "{top}");
            assert!(wheel.iter().all(|d| d.abs() <= NOTCH));
        }
        let up: f64 = scroll(&mut Rng::new(1, "x"), -300.0, 18.0, view_h)
            .iter()
            .sum();
        assert!(up < 0.0);
    }

    #[test]
    fn a_link_in_view_mostly_stays_put_and_stays_in_view() {
        let view_h = 800.0;
        let mut nudged = 0;
        for seed in 0..300 {
            let wheel = scroll(&mut Rng::new(seed, "x"), 400.0, 18.0, view_h);
            if wheel.is_empty() {
                continue;
            }
            nudged += 1;
            let top = 400.0 - wheel.iter().sum::<f64>();
            assert!((BAND.0 * view_h..=BAND.1 * view_h).contains(&top));
        }
        assert!((50..=130).contains(&nudged), "{nudged} of 300");
    }
}
