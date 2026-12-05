//! The model work behind each chrome action the responsiveness benchmark times,
//! over 200 tabs: a tab switch, opening the command bar, a new tab, closing one, a
//! split and the sidebar. Each runs inside the frame the human waits for, so it
//! must stay a small part of the 50 ms target. See docs/performance.md,
//! Responsiveness.

use std::hint::black_box;

use tandem_ui_mac::model::layout::chrome_layout;
use tandem_ui_mac::model::{CommandBar, CommandMode};

use crate::{fixtures, ms, within, within_each};

#[test]
fn switching_tabs() {
    let (mut browser, _) = fixtures::browser();
    within("action, 20 tab switches", ms(5), || {
        for _ in 0..20 {
            black_box(browser.cycle_tab(true));
        }
    });
}

#[test]
fn opening_the_command_bar() {
    let (browser, _) = fixtures::browser();
    let mut bar = CommandBar::default();
    bar.set_history(Some(fixtures::history().clone()));
    bar.set_deferred_history(true);
    within("action, command bar open", ms(8), || {
        bar.open(
            CommandMode::EditUrl(browser.active_tab().map(|t| t.id).unwrap()),
            &browser,
        );
        black_box(bar.items());
        bar.close();
    });
}

#[test]
fn opening_and_closing_a_tab() {
    let (browser, _) = fixtures::browser();
    within_each(
        "action, new tab then close it",
        ms(5),
        || browser.clone(),
        |mut browser| {
            let tab = browser.open_tab("https://new.example/", "");
            black_box(browser.close_tab(tab).unwrap());
        },
    );
}

#[test]
fn toggling_split_view() {
    let (browser, _) = fixtures::browser();
    within_each(
        "action, split on and off",
        ms(5),
        || browser.clone(),
        |mut browser| {
            black_box(browser.toggle_split());
            black_box(browser.toggle_split());
        },
    );
}

#[test]
fn toggling_the_sidebar() {
    let (_, mut sidebar) = fixtures::browser();
    within("action, sidebar off and on with layout", ms(2), || {
        for _ in 0..2 {
            sidebar.toggle_compact();
            black_box(chrome_layout(1280.0, 820.0, &sidebar, false));
        }
    });
}
