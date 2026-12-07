//! Predicting the page the human opens next, so it can load ahead.
//!
//! A page loaded ahead opens in 0 ms, but a wrong guess costs a renderer's
//! memory and a request to the site. A [`Predictor`] offers [`Candidate`]s, each
//! with a confidence and a reason. [`choose`] keeps the ones worth loading within
//! a [`Budget`] and drops any page that is not safe to load unasked.
//!
//! The predictors read [`Learned`]: what the human visited, when in the day, and
//! what they opened next after each page. [`sim`] replays a history through a
//! predictor and counts hits, wasted loads and memory, in seconds.
//!
//! Plain data. No engine, no clock of its own.

pub mod learned;
pub mod predictors;
pub mod sim;

use std::time::SystemTime;

use url::Url;

pub use learned::Learned;
pub use predictors::{Blend, CommandBar, Share};

/// One megabyte, in bytes.
pub const MB: u64 = 1024 * 1024;

/// The memory a page loaded ahead is assumed to cost: one hidden renderer.
/// ADR 0054 measured 58 MB more at peak with one page loading ahead.
pub const PAGE_BYTES: u64 = 60 * MB;

/// Everything a predictor may read at one moment.
#[derive(Debug, Clone, Copy)]
pub struct Context<'a> {
    /// The page on screen, if the human is on one.
    pub current: Option<&'a str>,
    /// The text typed in the command bar, when it is open for a new page.
    pub typed: Option<&'a str>,
    /// The link under the pointer.
    pub hovered: Option<&'a str>,
    /// Now.
    pub now: SystemTime,
    /// What the human did before now.
    pub learned: &'a Learned,
}

/// Why a page is a candidate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// The typed text starts its address and the human opens it often.
    Typed,
    /// The human opened it after the current page before.
    Next,
    /// The pointer is on a link to it.
    Hover,
}

/// A page worth loading ahead, and how sure the predictor is.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    /// The page.
    pub url: String,
    /// From 0 to 1: how likely the human opens it next.
    pub confidence: f32,
    /// Why.
    pub reason: Reason,
    /// The memory loading it is expected to cost.
    pub bytes: u64,
}

impl Candidate {
    /// A candidate that costs one hidden page.
    #[must_use]
    pub fn new(url: &str, confidence: f32, reason: Reason) -> Self {
        Self {
            url: url.to_owned(),
            confidence: confidence.clamp(0.0, 1.0),
            reason,
            bytes: PAGE_BYTES,
        }
    }
}

/// Picks pages that may be worth loading ahead.
pub trait Predictor {
    /// A short name for reports.
    fn name(&self) -> &'static str;
    /// Candidates for this moment, most likely first. [`choose`] applies the budget.
    fn candidates(&self, ctx: &Context<'_>) -> Vec<Candidate>;
}

/// How much loading ahead may cost at once.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Budget {
    /// Pages loading ahead at once.
    pub pages: usize,
    /// Memory they may take together.
    pub bytes: u64,
    /// Candidates less sure than this are not loaded.
    pub min_confidence: f32,
}

impl Budget {
    /// One page at a time, as ADR 0054 allows, when the pick is likely.
    pub const ONE: Self = Self {
        pages: 1,
        bytes: PAGE_BYTES,
        min_confidence: 0.5,
    };

    /// While typing in the command bar: one page, from [`Blend`]'s typed share.
    /// The replay picked 0.1: as many hits as ADR 0054's rule, a third fewer loads.
    pub const TYPED: Self = Self {
        pages: 1,
        bytes: PAGE_BYTES,
        min_confidence: 0.1,
    };

    /// On a page with nothing typed: one page, only when it is the usual next one.
    /// The replay picked 0.7, where every load was opened.
    pub const IDLE: Self = Self {
        pages: 1,
        bytes: PAGE_BYTES,
        min_confidence: 0.7,
    };
}

/// The candidates to load ahead: sure enough, safe to load, and within `budget`.
/// Most likely first. Never more pages or bytes than the budget allows.
#[must_use]
pub fn choose(mut candidates: Vec<Candidate>, budget: &Budget) -> Vec<Candidate> {
    candidates.retain(|c| c.confidence >= budget.min_confidence && safe(&c.url));
    candidates.sort_by(|a, b| {
        b.confidence
            .total_cmp(&a.confidence)
            .then_with(|| a.url.cmp(&b.url))
    });
    let mut chosen: Vec<Candidate> = Vec::new();
    let mut bytes = 0u64;
    for c in candidates {
        if chosen.len() >= budget.pages {
            break;
        }
        let Some(total) = bytes.checked_add(c.bytes) else {
            continue;
        };
        if total > budget.bytes || chosen.iter().any(|k| same_page(&k.url, &c.url)) {
            continue;
        }
        bytes = total;
        chosen.push(c);
    }
    chosen
}

/// True for an `http` or `https` page that does nothing when loaded.
fn safe(url: &str) -> bool {
    Url::parse(url).is_ok_and(|u| matches!(u.scheme(), "http" | "https") && !super::ahead::acts(&u))
}

/// True when `a` and `b` are the same page, a trailing slash aside.
#[must_use]
pub fn same_page(a: &str, b: &str) -> bool {
    a.trim_end_matches('/') == b.trim_end_matches('/')
}

/// A page's address as the human types it: lowercase, without the scheme or `www.`.
#[must_use]
pub fn address(url: &str) -> String {
    let lower = url.to_lowercase();
    let rest = lower.split_once("://").map_or(lower.as_str(), |(_, r)| r);
    rest.strip_prefix("www.").unwrap_or(rest).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cand(url: &str, confidence: f32) -> Candidate {
        Candidate::new(url, confidence, Reason::Typed)
    }

    #[test]
    fn keeps_the_surest_within_the_budget() {
        let budget = Budget {
            pages: 2,
            bytes: 2 * PAGE_BYTES,
            min_confidence: 0.3,
        };
        let picked = choose(
            vec![
                cand("https://a.test/", 0.4),
                cand("https://b.test/", 0.9),
                cand("https://c.test/", 0.2),
                cand("https://d.test/", 0.6),
            ],
            &budget,
        );
        let urls: Vec<&str> = picked.iter().map(|c| c.url.as_str()).collect();
        assert_eq!(urls, ["https://b.test/", "https://d.test/"]);
    }

    #[test]
    fn bytes_limit_pages_too() {
        let budget = Budget {
            pages: 3,
            bytes: PAGE_BYTES + PAGE_BYTES / 2,
            min_confidence: 0.0,
        };
        let picked = choose(
            vec![cand("https://a.test/", 0.9), cand("https://b.test/", 0.8)],
            &budget,
        );
        assert_eq!(picked.len(), 1);
    }

    #[test]
    fn drops_unsafe_and_repeated_pages() {
        let budget = Budget {
            pages: 5,
            bytes: 5 * PAGE_BYTES,
            min_confidence: 0.0,
        };
        let picked = choose(
            vec![
                cand("https://a.test/logout", 0.9),
                cand("file:///etc/hosts", 0.9),
                cand("chrome://webrtc-internals", 0.9),
                cand("https://b.test/x", 0.8),
                cand("https://b.test/x/", 0.7),
                cand("https://c.test/?token=1", 0.6),
            ],
            &budget,
        );
        let urls: Vec<&str> = picked.iter().map(|c| c.url.as_str()).collect();
        assert_eq!(urls, ["https://b.test/x"]);
    }

    #[test]
    fn address_drops_scheme_and_www() {
        assert_eq!(address("https://WWW.Example.com/A"), "example.com/a");
        assert_eq!(address("http://news.test/"), "news.test/");
    }

    /// A small deterministic generator, so the property test needs no crate.
    fn lcg(seed: &mut u64) -> u64 {
        *seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        *seed >> 33
    }

    #[test]
    fn never_exceeds_the_budget_whatever_the_input() {
        let mut seed = 7;
        for _ in 0..2_000 {
            let pages = usize::try_from(lcg(&mut seed) % 4).unwrap_or(0);
            let bytes = lcg(&mut seed) % (4 * PAGE_BYTES);
            let budget = Budget {
                pages,
                bytes,
                min_confidence: (lcg(&mut seed) % 100) as f32 / 100.0,
            };
            let n = lcg(&mut seed) % 12;
            let candidates = (0..n)
                .map(|_| {
                    let mut c = cand(
                        &format!(
                            "https://s{}.test/{}",
                            lcg(&mut seed) % 5,
                            lcg(&mut seed) % 3
                        ),
                        (lcg(&mut seed) % 120) as f32 / 100.0 - 0.1,
                    );
                    c.bytes = lcg(&mut seed) % (2 * PAGE_BYTES)
                        + if n.is_multiple_of(3) { u64::MAX / 2 } else { 0 };
                    c
                })
                .collect();
            let picked = choose(candidates, &budget);
            assert!(picked.len() <= budget.pages);
            let total: u64 = picked.iter().map(|c| c.bytes).sum();
            assert!(total <= budget.bytes);
            assert!(picked.iter().all(|c| c.confidence >= budget.min_confidence));
        }
    }
}
