//! The command bar over a large history: the SQLite reads it runs off the main
//! thread, and the matching it runs on the main thread on every key press.

use std::hint::black_box;

use tandem_ui_mac::model::command::{HISTORY_LIMIT, HistoryQuery};
use tandem_ui_mac::model::fuzzy::fuzzy_match;
use tandem_ui_mac::model::{CommandBar, CommandMode};

use crate::fixtures;
use crate::{ms, within, within_each};

/// What the human types, one key at a time.
const TYPED: &str = "github rust";

#[test]
fn frecency_candidates_for_a_query() {
    let store = fixtures::history();
    within("history candidates, typed query", ms(150), || {
        let found = store.candidates("rust notes", fixtures::now()).unwrap();
        assert!(!black_box(found).is_empty());
    });
}

#[test]
fn frecency_candidates_with_nothing_typed() {
    let store = fixtures::history();
    within("history candidates, empty query", ms(150), || {
        let found = store.candidates("", fixtures::now()).unwrap();
        assert!(!black_box(found).is_empty());
    });
}

#[test]
fn history_view_search() {
    let store = fixtures::history();
    within("history view search", ms(25), || {
        let found = store.recent("github", HISTORY_LIMIT).unwrap();
        assert_eq!(black_box(found).len(), HISTORY_LIMIT);
    });
}

/// A bar whose last lookup answered the first key, as when the human has just
/// started typing and the next answer has not arrived.
fn primed_bar() -> (CommandBar, tandem_ui_mac::model::Browser) {
    let (browser, _) = fixtures::browser();
    let mut bar = CommandBar::default();
    bar.set_history(Some(fixtures::history().clone()));
    bar.set_deferred_history(true);
    bar.open(CommandMode::NewTab, &browser);
    bar.set_query("g", &browser);
    let (store, query) = bar.take_history_lookup().unwrap();
    bar.history_arrived(query.run(&store), &browser);
    (bar, browser)
}

#[test]
fn typing_a_word_in_the_command_bar() {
    let (bar, browser) = primed_bar();
    let per_key = TYPED.len();
    within_each(
        "command bar, typing 11 keys",
        ms(600),
        || bar.clone(),
        |mut bar| {
            for n in 1..=per_key {
                bar.set_query(&TYPED[..n], &browser);
            }
            assert!(!black_box(bar.items()).is_empty());
        },
    );
}

#[test]
fn history_rows_arriving_in_the_command_bar() {
    let (mut bar, browser) = primed_bar();
    bar.set_query(TYPED, &browser);
    let answer = HistoryQuery::for_input(CommandMode::NewTab, TYPED).run(fixtures::history());
    within_each(
        "command bar, history rows arrive",
        ms(40),
        || (bar.clone(), answer.clone()),
        |(mut bar, answer)| {
            bar.history_arrived(answer, &browser);
            assert!(!black_box(bar.items()).is_empty());
        },
    );
}

/// More rows than the bar ever matches at once: a few hundred history
/// candidates, the open tabs and typed URLs.
const MATCHED_ROWS: usize = 5_000;

#[test]
fn fuzzy_matching_many_history_urls() {
    let urls: Vec<String> = fixtures::history()
        .recent("", MATCHED_ROWS)
        .unwrap()
        .into_iter()
        .map(|e| e.url)
        .collect();
    within("fuzzy match, 5000 URLs", ms(150), || {
        let hits = urls
            .iter()
            .filter_map(|u| fuzzy_match("gthbrst", u))
            .count();
        assert!(black_box(hits) > 0 && hits <= MATCHED_ROWS);
    });
}
