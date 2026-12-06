//! One load-ahead decision over a large history: the predictor runs on the main
//! thread on every key press and every page commit, so it must stay well under 1 ms.

use std::hint::black_box;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tandem_ui_mac::model::predict::{Blend, Budget, Context, Learned, Predictor, choose};

use crate::{ms, within};

/// Visits in the history: a heavy year.
const VISITS: u64 = 40_000;

/// Words the made-up hosts start with, as the history fixture's do.
const WORDS: [&str; 16] = [
    "rust", "notes", "github", "issue", "docs", "search", "news", "recipe", "travel", "music",
    "video", "design", "review", "pull", "release", "guide",
];

/// A year of visits over 400 sites, most pages seen once, a few daily, with
/// runs of pages visited one after another.
fn learned() -> Learned {
    let t0 = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let urls: Vec<String> = (0..VISITS)
        .map(|i| {
            let page = if i % 10 < 3 { i % 50 } else { i };
            let site = page % 400;
            let word = WORDS[usize::try_from(site).unwrap() % WORDS.len()];
            format!("https://{word}{site}.example/page/{page}")
        })
        .collect();
    Learned::from_visits(
        urls.iter()
            .enumerate()
            .map(|(i, u)| (u.as_str(), t0 + Duration::from_secs(i as u64 * 600))),
    )
}

fn ctx<'a>(learned: &'a Learned, typed: Option<&'a str>) -> Context<'a> {
    Context {
        current: Some("https://music9.example/page/9"),
        typed,
        hovered: Some("https://video10.example/page/10"),
        now: SystemTime::now(),
        learned,
    }
}

#[test]
fn one_typed_decision() {
    let learned = learned();
    let blend = Blend::default();
    // "gi" matches one site in 16: thousands of pages.
    within("predict, typed", ms(1), || {
        let picked = choose(blend.candidates(&ctx(&learned, Some("gi"))), &Budget::TYPED);
        black_box(picked);
    });
}

#[test]
fn one_typed_decision_with_many_matches() {
    let learned = learned();
    let blend = Blend::default();
    // "re" matches three sites in 16: recipe, review and release.
    within("predict, typed, three times the matches", ms(3), || {
        let picked = choose(blend.candidates(&ctx(&learned, Some("re"))), &Budget::TYPED);
        black_box(picked);
    });
}

#[test]
fn one_idle_decision() {
    let learned = learned();
    let blend = Blend::default();
    within("predict, on a page", ms(1), || {
        let picked = choose(blend.candidates(&ctx(&learned, None)), &Budget::IDLE);
        black_box(picked);
    });
}
