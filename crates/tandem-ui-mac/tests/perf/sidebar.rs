//! Sidebar geometry for a full browser: what every render and every pointer
//! move over the sidebar computes.

use std::collections::HashMap;
use std::hint::black_box;

use tandem_ui_mac::model::layout::{self, Rect, SidebarItem};

use crate::fixtures;
use crate::{ms, within, within_each};

/// The default sidebar width, in points.
const WIDTH: f64 = 240.0;

#[test]
fn laying_out_every_space() {
    let (browser, sidebar) = fixtures::browser();
    within("sidebar layout, 200 tabs in 5 spaces", ms(5), || {
        let chrome = layout::chrome_layout(1440.0, 900.0, &sidebar, false);
        for space in browser.spaces() {
            let l = layout::layout_space(
                space,
                browser.essentials(),
                browser.essentials_shape(),
                chrome.sidebar.width,
            );
            black_box(l);
        }
    });
}

/// Rows kept per space, keyed by item, as the AppKit layer keeps its views.
type Rows = Vec<HashMap<SidebarItem, Rect>>;

fn rows(browser: &tandem_ui_mac::model::Browser) -> Rows {
    browser
        .spaces()
        .iter()
        .map(|space| {
            let l = layout::layout_space(
                space,
                browser.essentials(),
                browser.essentials_shape(),
                WIDTH,
            );
            l.items.into_iter().collect()
        })
        .collect()
}

#[test]
fn syncing_rows_after_a_tab_moves() {
    let (mut browser, _) = fixtures::browser();
    let before = rows(&browser);
    // One tab closes and one opens, the common change between two renders.
    let first = browser
        .active_space()
        .section(tandem_ui_mac::model::Section::Tabs)[0];
    let _ = browser.close_tab(first);
    browser.open_tab("https://new.example/", "New");
    within_each(
        "sidebar sync, 200 tabs in 5 spaces",
        ms(8),
        || before.clone(),
        |mut kept| {
            for (space, rows) in browser.spaces().iter().zip(kept.iter_mut()) {
                let l = layout::layout_space(
                    space,
                    browser.essentials(),
                    browser.essentials_shape(),
                    WIDTH,
                );
                let now: HashMap<SidebarItem, Rect> = l.items.into_iter().collect();
                rows.retain(|item, _| now.contains_key(item));
                for (item, rect) in now {
                    rows.entry(item).or_insert(rect);
                }
            }
            black_box(kept);
        },
    );
}

#[test]
fn hit_testing_a_pointer_sweep() {
    let (browser, _) = fixtures::browser();
    let l = layout::layout_space(
        browser.active_space(),
        browser.essentials(),
        browser.essentials_shape(),
        WIDTH,
    );
    within("sidebar hit test, 1000 pointer moves", ms(8), || {
        for i in 0..1000 {
            let y = f64::from(i) * l.height / 1000.0;
            black_box(l.hit(WIDTH / 2.0, y));
        }
    });
}
