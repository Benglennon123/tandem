//! The predictors compared in the replay.
//!
//! - [`CommandBar`]: ADR 0054's rule, the baseline. The top typed match, when the
//!   human opened it twice or more and its frecency is 100 or more.
//! - [`Share`]: each typed match's share of the frecency of all typed matches.
//! - [`Blend`]: [`Share`] mixed with what the human opened after the current page
//!   before, and optionally the time of day. With nothing typed, it predicts from
//!   the current page alone. It also trusts the link under the pointer.
//!
//! Defaults are the settings the replay picked. See `docs/research/instant-experiments.md`.

use crate::model::ahead::{MIN_FRECENCY, MIN_TYPED, MIN_VISITS};

use super::learned::{Page, day_part};
use super::{Candidate, Context, Predictor, Reason, address};

/// Candidates a predictor returns at most. The budget keeps fewer.
const MAX_CANDIDATES: usize = 3;

/// Pages whose address starts with what is typed, with their ids.
fn typed_matches<'a>(ctx: &Context<'a>, typed: &str) -> Vec<(u32, &'a Page)> {
    let typed = address(typed);
    ctx.learned.starting_with(&typed).collect()
}

/// The most likely first, ties to the page seen first, at most [`MAX_CANDIDATES`].
fn top(mut scored: Vec<(u32, f64, &Page)>, reason: Reason) -> Vec<Candidate> {
    let order =
        |a: &(u32, f64, &Page), b: &(u32, f64, &Page)| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0));
    if scored.len() > MAX_CANDIDATES {
        scored.select_nth_unstable_by(MAX_CANDIDATES, order);
        scored.truncate(MAX_CANDIDATES);
    }
    scored.sort_by(order);
    scored
        .into_iter()
        .map(|(_, s, p)| Candidate::new(&p.url, s as f32, reason))
        .collect()
}

/// ADR 0054's rule: load the top typed match when it is a sure pick.
#[derive(Debug, Clone, Copy, Default)]
pub struct CommandBar;

impl Predictor for CommandBar {
    fn name(&self) -> &'static str {
        "command bar (0054)"
    }

    fn candidates(&self, ctx: &Context<'_>) -> Vec<Candidate> {
        let Some(typed) = ctx.typed.filter(|t| t.chars().count() >= MIN_TYPED) else {
            return Vec::new();
        };
        let best = typed_matches(ctx, typed)
            .into_iter()
            .map(|(id, p)| (id, p.frecency(ctx.now), p))
            .max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0)));
        best.filter(|(_, f, p)| p.visits >= MIN_VISITS && *f >= MIN_FRECENCY)
            .map(|(_, _, p)| vec![Candidate::new(&p.url, 1.0, Reason::Typed)])
            .unwrap_or_default()
    }
}

/// The frecency one recent visit adds, so novelty is counted in visits.
const ONE_VISIT: f64 = 100.0;

/// Each typed match with its share of the frecency of every typed match, and of
/// `novelty` visits' worth for a page never seen: most visits go to new pages,
/// so a match seen once is far from a sure pick. `weigh` scales each frecency.
fn typed_shares<'a>(
    ctx: &Context<'a>,
    typed: &str,
    novelty: f64,
    weigh: impl Fn(&Page) -> f64,
) -> Vec<(u32, f64, &'a Page)> {
    let scored: Vec<_> = typed_matches(ctx, typed)
        .into_iter()
        .map(|(id, p)| (id, p.frecency(ctx.now) * weigh(p), p))
        .collect();
    let total: f64 = scored.iter().map(|s| s.1).sum::<f64>() + novelty * ONE_VISIT;
    if total <= 0.0 {
        return Vec::new();
    }
    scored
        .into_iter()
        .map(|(id, f, p)| (id, f / total, p))
        .collect()
}

/// Each typed match's share of the frecency of every typed match.
#[derive(Debug, Clone, Copy)]
pub struct Share {
    /// Characters typed before it predicts.
    pub min_typed: usize,
    /// Visits' worth of frecency set aside for a page never seen.
    pub novelty: f64,
}

impl Default for Share {
    fn default() -> Self {
        Self {
            min_typed: MIN_TYPED,
            novelty: 1.0,
        }
    }
}

impl Predictor for Share {
    fn name(&self) -> &'static str {
        "frecency share"
    }

    fn candidates(&self, ctx: &Context<'_>) -> Vec<Candidate> {
        let Some(typed) = ctx.typed.filter(|t| t.chars().count() >= self.min_typed) else {
            return Vec::new();
        };
        top(
            typed_shares(ctx, typed, self.novelty, |_| 1.0),
            Reason::Typed,
        )
    }
}

/// Frecency, what came next after the current page before, and the time of day.
#[derive(Debug, Clone, Copy)]
pub struct Blend {
    /// Characters typed before it predicts from the typed text.
    pub min_typed: usize,
    /// How much what came next counts against frecency, from 0 to 1.
    pub next_weight: f64,
    /// How much the time of day counts. 0 ignores it.
    pub day_weight: f64,
    /// With nothing typed, moves seen fewer times than this are not trusted.
    pub min_moves: u32,
    /// Visits' worth of frecency set aside for a page never seen.
    pub novelty: f64,
    /// Moves' worth set aside for a page never opened after this one.
    pub next_prior: f64,
}

impl Default for Blend {
    fn default() -> Self {
        Self {
            min_typed: MIN_TYPED,
            next_weight: 0.5,
            day_weight: 0.0,
            min_moves: 2,
            novelty: 10.0,
            next_prior: 1.0,
        }
    }
}

/// How sure a link under the pointer makes a prediction, before history adds to it.
const HOVER_CONFIDENCE: f32 = 0.6;

impl Blend {
    fn lift(&self, page: &Page, part: usize) -> f64 {
        if self.day_weight == 0.0 {
            1.0
        } else {
            page.day_part_lift(part).powf(self.day_weight)
        }
    }

    fn typed_scores<'a>(
        &self,
        ctx: &Context<'a>,
        typed: &str,
        part: usize,
    ) -> Vec<(u32, f64, &'a Page)> {
        let shares = typed_shares(ctx, typed, self.novelty, |p| self.lift(p, part));
        let moves = ctx
            .current
            .map(|c| ctx.learned.next_after(c))
            .unwrap_or(&[]);
        let moved = |id: u32| {
            moves
                .iter()
                .find(|(to, _)| *to == id)
                .map_or(0.0, |(_, n)| f64::from(*n))
        };
        let moved_total: f64 = shares.iter().map(|(id, _, _)| moved(*id)).sum();
        // Without a move from here to any match, frecency alone decides.
        let w = if moved_total > 0.0 {
            self.next_weight
        } else {
            0.0
        };
        shares
            .into_iter()
            .map(|(id, share, p)| {
                let next = moved(id) / (moved_total + self.next_prior);
                (id, (1.0 - w) * share + w * next, p)
            })
            .collect()
    }

    fn next_scores<'a>(
        &self,
        ctx: &Context<'a>,
        current: &str,
        part: usize,
    ) -> Vec<(u32, f64, &'a Page)> {
        let moves = ctx.learned.next_after(current);
        let total: u32 = moves.iter().map(|(_, n)| n).sum();
        let prior = f64::from(total) + self.next_prior;
        moves
            .iter()
            .filter(|(_, n)| *n >= self.min_moves)
            .filter_map(|&(id, n)| {
                let page = ctx.learned.page(id)?;
                Some((
                    id,
                    (f64::from(n) / prior * self.lift(page, part)).min(1.0),
                    page,
                ))
            })
            .collect()
    }

    /// How likely the human opens `url` next, from 0 to 1, by the same scores
    /// [`Predictor::candidates`] gives: from the typed text when enough is typed,
    /// otherwise from the current page. 0 for a page never seen. Leaves out the
    /// link under the pointer, so a caller that has one can weigh it itself.
    #[must_use]
    pub fn confidence(&self, ctx: &Context<'_>, url: &str) -> f32 {
        let part = day_part(ctx.now);
        let scores = match (ctx.typed, ctx.current) {
            (Some(t), _) if t.chars().count() >= self.min_typed => self.typed_scores(ctx, t, part),
            (None, Some(current)) => self.next_scores(ctx, current, part),
            _ => Vec::new(),
        };
        scores
            .iter()
            .find(|(_, _, p)| super::same_page(&p.url, url))
            .map_or(0.0, |(_, s, _)| (*s as f32).clamp(0.0, 1.0))
    }
}

impl Predictor for Blend {
    fn name(&self) -> &'static str {
        "blend"
    }

    fn candidates(&self, ctx: &Context<'_>) -> Vec<Candidate> {
        let part = day_part(ctx.now);
        let mut out = match (ctx.typed, ctx.current) {
            (Some(t), _) if t.chars().count() >= self.min_typed => {
                top(self.typed_scores(ctx, t, part), Reason::Typed)
            }
            (Some(_), _) | (None, None) => Vec::new(),
            (None, Some(current)) => top(self.next_scores(ctx, current, part), Reason::Next),
        };
        if let Some(link) = ctx.hovered {
            let known = out
                .iter()
                .find(|c| c.url == link)
                .map_or(0.0, |c| c.confidence);
            out.retain(|c| c.url != link);
            let sure = HOVER_CONFIDENCE + (1.0 - HOVER_CONFIDENCE) * known;
            out.insert(0, Candidate::new(link, sure, Reason::Hover));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use super::super::Learned;
    use super::*;

    fn at(mins: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(1_000_000_000 + mins * 60)
    }

    fn ctx<'a>(
        learned: &'a Learned,
        current: Option<&'a str>,
        typed: Option<&'a str>,
    ) -> Context<'a> {
        Context {
            current,
            typed,
            hovered: None,
            now: at(10_000),
            learned,
        }
    }

    fn urls(c: &[Candidate]) -> Vec<&str> {
        c.iter().map(|c| c.url.as_str()).collect()
    }

    /// Mail then calendar, every morning for a week, and news once.
    fn routine() -> Learned {
        let mut visits = Vec::new();
        for day in 0..7u64 {
            let t = day * 24 * 60;
            visits.push(("https://mail.test/", at(t)));
            visits.push(("https://calendar.test/", at(t + 1)));
        }
        visits.push(("https://news.test/", at(7 * 24 * 60)));
        visits.push(("https://mallard.test/", at(7 * 24 * 60 + 60)));
        Learned::from_visits(visits)
    }

    #[test]
    fn command_bar_loads_a_sure_typed_pick_only() {
        let learned = routine();
        let got = CommandBar.candidates(&ctx(&learned, None, Some("ma")));
        assert_eq!(urls(&got), ["https://mail.test/"]);
        assert!(
            CommandBar
                .candidates(&ctx(&learned, None, Some("m")))
                .is_empty()
        );
        assert!(
            CommandBar
                .candidates(&ctx(&learned, None, Some("ne")))
                .is_empty()
        );
        assert!(
            CommandBar
                .candidates(&ctx(&learned, Some("https://mail.test/"), None))
                .is_empty()
        );
    }

    #[test]
    fn share_is_the_fraction_of_frecency() {
        let learned = routine();
        let got = Share::default().candidates(&ctx(&learned, None, Some("ma")));
        assert_eq!(urls(&got), ["https://mail.test/", "https://mallard.test/"]);
        // Seven of eight visits, with one set aside for a page never seen.
        assert!((got[0].confidence - 7.0 / 9.0).abs() < 0.01);
    }

    #[test]
    fn blend_predicts_the_usual_next_page() {
        let learned = routine();
        let blend = Blend::default();
        let got = blend.candidates(&ctx(&learned, Some("https://mail.test/"), None));
        assert_eq!(urls(&got), ["https://calendar.test/"]);
        assert!(got[0].confidence > 0.5);
        assert!(
            blend
                .candidates(&ctx(&learned, Some("https://news.test/"), None))
                .is_empty()
        );
    }

    #[test]
    fn confidence_matches_the_candidates() {
        let learned = routine();
        let blend = Blend::default();
        for c in [
            ctx(&learned, Some("https://mail.test/"), None),
            ctx(&learned, None, Some("ma")),
        ] {
            for cand in blend.candidates(&c) {
                assert!((blend.confidence(&c, &cand.url) - cand.confidence).abs() < 1e-6);
            }
            assert_eq!(blend.confidence(&c, "https://never.test/"), 0.0);
        }
    }

    #[test]
    fn blend_trusts_the_link_under_the_pointer() {
        let learned = routine();
        let mut c = ctx(&learned, Some("https://mail.test/"), None);
        c.hovered = Some("https://calendar.test/");
        let got = Blend::default().candidates(&c);
        assert_eq!(got[0].reason, Reason::Hover);
        assert_eq!(urls(&got), ["https://calendar.test/"]);
        assert!(got[0].confidence > HOVER_CONFIDENCE);
        c.hovered = Some("https://elsewhere.test/");
        let got = Blend::default().candidates(&c);
        assert_eq!(
            urls(&got),
            ["https://elsewhere.test/", "https://calendar.test/"]
        );
    }

    #[test]
    fn blend_uses_what_came_next_among_typed_matches() {
        // Mallard is opened after news, though mail is far more frecent.
        let mut learned = routine();
        for k in 0..3 {
            learned.observe("https://news.test/", at(8 * 24 * 60 + k * 10));
            learned.observe("https://mallard.test/", at(8 * 24 * 60 + k * 10 + 1));
        }
        let blend = Blend {
            next_weight: 0.8,
            ..Blend::default()
        };
        let got = blend.candidates(&ctx(&learned, Some("https://news.test/"), Some("ma")));
        assert_eq!(got[0].url, "https://mallard.test/");
    }
}
