//! Reads SVG path data into absolute moves, lines and cubic curves.
//!
//! Every SVG path command is read, absolute or relative: `M L H V C S Q T A Z`.
//! Quadratics and arcs become cubics, so the drawing side needs only three
//! kinds of step. Numbers may run together, as in `.3-1` or `1.5.5`, and an
//! arc's flags may touch the next number, as in `a1 1 0 01.5.5`.

use std::f64::consts::{FRAC_PI_2, PI};

/// One absolute step of a path.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PathStep {
    /// Starts a new shape at a point.
    Move(f64, f64),
    /// A straight line to a point.
    Line(f64, f64),
    /// A cubic curve: two control points, then the end.
    Curve(f64, f64, f64, f64, f64, f64),
    /// Closes the shape.
    Close,
}

/// Reads `data`. Returns `None` when it is not valid path data, so a mark that
/// cannot be drawn shows the placeholder instead.
#[must_use]
pub fn parse(data: &str) -> Option<Vec<PathStep>> {
    let mut r = Reader {
        chars: data.chars().collect(),
        at: 0,
    };
    let mut out = Vec::new();
    let mut pen = Pen::default();
    let mut command: Option<char> = None;
    loop {
        r.skip();
        let Some(c) = r.peek() else { break };
        if c.is_ascii_alphabetic() {
            r.at += 1;
            command = Some(c);
            if c.eq_ignore_ascii_case(&'z') {
                out.push(PathStep::Close);
                pen.close();
                continue;
            }
        } else if command.is_none_or(|c| c.eq_ignore_ascii_case(&'z')) {
            return None;
        }
        let c = command?;
        pen.step(c, &mut r, &mut out)?;
        // Pairs after a move are lines.
        if c == 'M' {
            command = Some('L');
        } else if c == 'm' {
            command = Some('l');
        }
    }
    Some(out)
}

/// Where the pen is, and what the last curve left for a smooth one after it.
#[derive(Debug, Default)]
struct Pen {
    x: f64,
    y: f64,
    start: (f64, f64),
    /// The last cubic's second control point, for `S`.
    cubic: Option<(f64, f64)>,
    /// The last quadratic's control point, for `T`.
    quad: Option<(f64, f64)>,
}

impl Pen {
    fn close(&mut self) {
        (self.x, self.y) = self.start;
        self.cubic = None;
        self.quad = None;
    }

    /// Reads one command's numbers and pushes its steps.
    fn step(&mut self, c: char, r: &mut Reader, out: &mut Vec<PathStep>) -> Option<()> {
        let (ox, oy) = if c.is_ascii_lowercase() {
            (self.x, self.y)
        } else {
            (0.0, 0.0)
        };
        let (mut cubic, mut quad) = (None, None);
        match c.to_ascii_lowercase() {
            'm' => {
                let (x, y) = (ox + r.number()?, oy + r.number()?);
                self.start = (x, y);
                out.push(PathStep::Move(x, y));
                (self.x, self.y) = (x, y);
            }
            'l' => {
                let (x, y) = (ox + r.number()?, oy + r.number()?);
                self.line(x, y, out);
            }
            'h' => {
                let x = ox + r.number()?;
                self.line(x, self.y, out);
            }
            'v' => {
                let y = oy + r.number()?;
                self.line(self.x, y, out);
            }
            'c' => {
                let n = r.numbers::<6>()?;
                let k = [
                    ox + n[0],
                    oy + n[1],
                    ox + n[2],
                    oy + n[3],
                    ox + n[4],
                    oy + n[5],
                ];
                cubic = Some((k[2], k[3]));
                self.curve(k, out);
            }
            's' => {
                let n = r.numbers::<4>()?;
                let (ax, ay) = self.reflect(self.cubic);
                let k = [ax, ay, ox + n[0], oy + n[1], ox + n[2], oy + n[3]];
                cubic = Some((k[2], k[3]));
                self.curve(k, out);
            }
            'q' => {
                let n = r.numbers::<4>()?;
                let q = (ox + n[0], oy + n[1]);
                quad = Some(q);
                self.quadratic(q, (ox + n[2], oy + n[3]), out);
            }
            't' => {
                let q = self.reflect(self.quad);
                let end = (ox + r.number()?, oy + r.number()?);
                quad = Some(q);
                self.quadratic(q, end, out);
            }
            'a' => {
                let (rx, ry, turn) = (r.number()?, r.number()?, r.number()?);
                let (large, sweep) = (r.flag()?, r.flag()?);
                let end = (ox + r.number()?, oy + r.number()?);
                self.arc(rx, ry, turn, large, sweep, end, out);
            }
            _ => return None,
        }
        self.cubic = cubic;
        self.quad = quad;
        Some(())
    }

    fn line(&mut self, x: f64, y: f64, out: &mut Vec<PathStep>) {
        out.push(PathStep::Line(x, y));
        (self.x, self.y) = (x, y);
    }

    fn curve(&mut self, k: [f64; 6], out: &mut Vec<PathStep>) {
        out.push(PathStep::Curve(k[0], k[1], k[2], k[3], k[4], k[5]));
        (self.x, self.y) = (k[4], k[5]);
    }

    /// The last control point mirrored through the pen, or the pen itself.
    fn reflect(&self, last: Option<(f64, f64)>) -> (f64, f64) {
        last.map_or((self.x, self.y), |(x, y)| {
            (2.0 * self.x - x, 2.0 * self.y - y)
        })
    }

    /// A quadratic through `q` to `end`, as the cubic that draws it.
    fn quadratic(&mut self, q: (f64, f64), end: (f64, f64), out: &mut Vec<PathStep>) {
        let k = 2.0 / 3.0;
        let c1 = (self.x + k * (q.0 - self.x), self.y + k * (q.1 - self.y));
        let c2 = (end.0 + k * (q.0 - end.0), end.1 + k * (q.1 - end.1));
        self.curve([c1.0, c1.1, c2.0, c2.1, end.0, end.1], out);
    }

    /// An elliptical arc to `end`, as cubics of at most a quarter turn each. See
    /// the SVG spec's notes on turning endpoint arcs into centre arcs.
    #[allow(clippy::too_many_arguments, clippy::many_single_char_names)]
    fn arc(
        &mut self,
        rx: f64,
        ry: f64,
        turn: f64,
        large: bool,
        sweep: bool,
        end: (f64, f64),
        out: &mut Vec<PathStep>,
    ) {
        let (x1, y1) = (self.x, self.y);
        let (x2, y2) = end;
        let (mut rx, mut ry) = (rx.abs(), ry.abs());
        if rx == 0.0 || ry == 0.0 || (x1 == x2 && y1 == y2) {
            self.line(x2, y2, out);
            return;
        }
        let (sin, cos) = turn.to_radians().sin_cos();
        let (dx, dy) = ((x1 - x2) / 2.0, (y1 - y2) / 2.0);
        let (xp, yp) = (cos * dx + sin * dy, -sin * dx + cos * dy);
        let grow = (xp * xp) / (rx * rx) + (yp * yp) / (ry * ry);
        if grow > 1.0 {
            rx *= grow.sqrt();
            ry *= grow.sqrt();
        }
        let num = rx * rx * ry * ry - rx * rx * yp * yp - ry * ry * xp * xp;
        let den = rx * rx * yp * yp + ry * ry * xp * xp;
        let sign = if large == sweep { -1.0 } else { 1.0 };
        let k = sign * (num / den).max(0.0).sqrt();
        let (cxp, cyp) = (k * rx * yp / ry, -k * ry * xp / rx);
        let cx = cos * cxp - sin * cyp + (x1 + x2) / 2.0;
        let cy = sin * cxp + cos * cyp + (y1 + y2) / 2.0;
        let angle =
            |ux: f64, uy: f64, vx: f64, vy: f64| (ux * vy - uy * vx).atan2(ux * vx + uy * vy);
        let (ux, uy) = ((xp - cxp) / rx, (yp - cyp) / ry);
        let (vx, vy) = ((-xp - cxp) / rx, (-yp - cyp) / ry);
        let start = angle(1.0, 0.0, ux, uy);
        let mut delta = angle(ux, uy, vx, vy);
        if !sweep && delta > 0.0 {
            delta -= 2.0 * PI;
        } else if sweep && delta < 0.0 {
            delta += 2.0 * PI;
        }
        // At most four quarter turns, so the cast is exact.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let parts = (delta.abs() / FRAC_PI_2).ceil().max(1.0) as usize;
        #[allow(clippy::cast_precision_loss)]
        let each = delta / parts as f64;
        let t = 4.0 / 3.0 * (each / 4.0).tan();
        let at = |u: f64, v: f64| {
            (
                cx + rx * cos * u - ry * sin * v,
                cy + rx * sin * u + ry * cos * v,
            )
        };
        for i in 0..parts {
            #[allow(clippy::cast_precision_loss)]
            let a1 = start + each * i as f64;
            let a2 = a1 + each;
            let (s1, c1) = a1.sin_cos();
            let (s2, c2) = a2.sin_cos();
            let p1 = at(c1 - t * s1, s1 + t * c1);
            let p2 = at(c2 + t * s2, s2 - t * c2);
            let p = if i + 1 == parts { end } else { at(c2, s2) };
            self.curve([p1.0, p1.1, p2.0, p2.1, p.0, p.1], out);
        }
    }
}

/// Reads numbers and flags from path data.
struct Reader {
    chars: Vec<char>,
    at: usize,
}

impl Reader {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }

    /// Skips spaces and commas.
    fn skip(&mut self) {
        while self.peek().is_some_and(|c| c.is_whitespace() || c == ',') {
            self.at += 1;
        }
    }

    /// The next number.
    fn number(&mut self) -> Option<f64> {
        self.skip();
        let begin = self.at;
        if matches!(self.peek(), Some('-' | '+')) {
            self.at += 1;
        }
        let mut dot = false;
        while let Some(c) = self.peek() {
            match c {
                '0'..='9' => self.at += 1,
                '.' if !dot => {
                    dot = true;
                    self.at += 1;
                }
                'e' | 'E' => {
                    self.at += 1;
                    if matches!(self.peek(), Some('-' | '+')) {
                        self.at += 1;
                    }
                }
                _ => break,
            }
        }
        let text: String = self.chars[begin..self.at].iter().collect();
        text.parse().ok()
    }

    /// The next `N` numbers.
    fn numbers<const N: usize>(&mut self) -> Option<[f64; N]> {
        let mut out = [0.0; N];
        for slot in &mut out {
            *slot = self.number()?;
        }
        Some(out)
    }

    /// An arc flag: one `0` or `1`, which may touch what follows.
    fn flag(&mut self) -> Option<bool> {
        self.skip();
        let flag = match self.peek()? {
            '0' => false,
            '1' => true,
            _ => return None,
        };
        self.at += 1;
        Some(flag)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn end(steps: &[PathStep]) -> (f64, f64) {
        match steps.iter().rev().find(|s| **s != PathStep::Close) {
            Some(PathStep::Move(x, y) | PathStep::Line(x, y) | PathStep::Curve(.., x, y)) => {
                (*x, *y)
            }
            _ => (f64::NAN, f64::NAN),
        }
    }

    fn near(a: (f64, f64), b: (f64, f64)) -> bool {
        (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9
    }

    #[test]
    fn relative_steps_add_up_and_numbers_run_together() {
        let steps = parse("m10 10 5-2h1v.5c1 1 2 2 3 3L0 .5.5.5z").unwrap();
        assert_eq!(
            steps,
            vec![
                PathStep::Move(10.0, 10.0),
                PathStep::Line(15.0, 8.0),
                PathStep::Line(16.0, 8.0),
                PathStep::Line(16.0, 8.5),
                PathStep::Curve(17.0, 9.5, 18.0, 10.5, 19.0, 11.5),
                PathStep::Line(0.0, 0.5),
                PathStep::Line(0.5, 0.5),
                PathStep::Close,
            ]
        );
    }

    #[test]
    fn a_smooth_curve_mirrors_the_last_control_point() {
        let steps = parse("M0 0C0 10 10 10 10 0S20 -10 20 0").unwrap();
        assert_eq!(
            steps[2],
            PathStep::Curve(10.0, -10.0, 20.0, -10.0, 20.0, 0.0)
        );
    }

    #[test]
    fn quadratics_become_the_cubics_that_draw_them() {
        let steps = parse("M0 0Q15 30 30 0T60 0").unwrap();
        assert_eq!(steps[1], PathStep::Curve(10.0, 20.0, 20.0, 20.0, 30.0, 0.0));
        // The smooth one mirrors (15, 30) through (30, 0) to (45, -30).
        assert_eq!(
            steps[2],
            PathStep::Curve(40.0, -20.0, 50.0, -20.0, 60.0, 0.0)
        );
    }

    #[test]
    fn an_arc_ends_where_it_says_and_bulges_the_right_way() {
        // A half circle of radius 10 from (0, 0) to (20, 0), sweeping clockwise on
        // screen, passes over the top, through y = -10.
        let steps = parse("M0 0A10 10 0 0 1 20 0").unwrap();
        assert_eq!(steps.len(), 3);
        assert!(near(end(&steps), (20.0, 0.0)));
        let PathStep::Curve(.., x, y) = steps[1] else {
            panic!("an arc is curves")
        };
        assert!(near((x, y), (10.0, -10.0)));
        // Flags may touch the next number.
        let tight = parse("M0 0a10 10 0 0120 0").unwrap();
        assert!(near(end(&tight), (20.0, 0.0)));
    }

    #[test]
    fn an_arc_too_small_for_its_ends_grows_to_reach() {
        let steps = parse("M0 0A1 1 0 0 0 20 0").unwrap();
        assert!(near(end(&steps), (20.0, 0.0)));
        assert!(steps.iter().all(|s| match s {
            PathStep::Curve(a, b, c, d, e, f) => [a, b, c, d, e, f].iter().all(|v| v.is_finite()),
            _ => true,
        }));
    }

    #[test]
    fn bad_data_is_refused() {
        assert_eq!(parse("M0 0 L5"), None);
        assert_eq!(parse("10 10"), None);
        assert_eq!(parse("M0 0 X1 1"), None);
        assert_eq!(parse("M0 0 A1 1 0 2 1 5 5"), None);
    }
}
