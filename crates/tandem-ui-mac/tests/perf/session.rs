//! The session save that runs after every render, and the restore at launch.

use std::hint::black_box;

use tandem_ui_mac::model::SavedSession;

use crate::fixtures::{self, TABS};
use crate::{ms, within};

#[test]
fn capturing_the_session() {
    let (browser, sidebar) = fixtures::browser();
    let last = SavedSession::capture(&browser, &sidebar);
    assert_eq!(last.tab_count(), TABS - fixtures::SPACES * fixtures::AGENT);
    // The store compares each capture with the last, and writes only a change.
    within("session capture and compare, 200 tabs", ms(5), || {
        let now = SavedSession::capture(&browser, &sidebar);
        assert!(black_box(now == last));
    });
}

#[test]
fn restoring_the_session() {
    let (browser, sidebar) = fixtures::browser();
    let saved = SavedSession::capture(&browser, &sidebar);
    within("session restore, 200 tabs", ms(15), || {
        black_box(saved.restore());
    });
}
