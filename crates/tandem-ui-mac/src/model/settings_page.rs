//! The settings page: its panes, their order, and where its parts sit.
//!
//! Settings show on the page sheet, where a web page would be, with the sidebar
//! beside them. A list of panes runs down the left. The pane you picked fills a
//! column on the right, under its title and one quiet line. Done, at the top
//! right, or Escape leaves. All rectangles use a top-left origin with y growing
//! down, inside the sheet.

use crate::model::layout::Rect;
use crate::model::welcome::BUTTON_HEIGHT;
use crate::tokens::{space, text};

/// `settings-body`: the width of a pane's body.
pub const BODY: f64 = 496.0;
/// `settings-nav`: the width of the list of panes.
pub const NAV: f64 = 176.0;
/// `settings-row`: the height of one row in the list of panes.
pub const ROW_HEIGHT: f64 = 32.0;

/// Space between the sheet's edge and the page, and above the titles.
const GUTTER: f64 = space::S48;
/// Space between the list of panes and the pane.
const GAP: f64 = space::S48;
/// The gutter and gap on a sheet too narrow for the roomy ones.
const TIGHT: f64 = space::S24;

/// One pane of the settings page, in the order the list shows them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsPane {
    /// Theme, accent and agent activity.
    #[default]
    Appearance,
    /// The search engine and its suggestions.
    Search,
    /// When idle tabs unload and stale tabs archive.
    Tabs,
    /// Tailors, each on or off, and the sites they are off for. Listed only while
    /// tailors are on. See ADR 0052.
    Tailors,
    /// The keys for every action.
    Shortcuts,
    /// Make tandem the default browser.
    DefaultBrowser,
    /// Bring in bookmarks and history from other browsers.
    Import,
    /// Saved logins, to see, copy and delete. Listed only while passwords are on. See
    /// ADR 0076.
    Passwords,
    /// Whether tandem updates itself, and its version.
    Updates,
    /// Usage and crash reports, and the switches for them.
    Privacy,
    /// What macOS lets tandem use for sites.
    Permissions,
    /// The tandem account: who is signed in, and signing in or out. Listed only while
    /// the account is on. See ADR 0063.
    Account,
}

impl SettingsPane {
    /// Every pane, in list order, listed or not.
    pub const ALL: [Self; 12] = [
        Self::Appearance,
        Self::Search,
        Self::Tabs,
        Self::Tailors,
        Self::Shortcuts,
        Self::DefaultBrowser,
        Self::Import,
        Self::Passwords,
        Self::Updates,
        Self::Privacy,
        Self::Permissions,
        Self::Account,
    ];

    /// The panes the list shows, in order. Tailors, Passwords and Account show only while
    /// on.
    #[must_use]
    pub fn shown() -> Vec<Self> {
        let account = crate::model::account::state() != crate::model::account::AccountState::Off;
        Self::listed(
            crate::model::tailors::enabled(),
            crate::model::passwords::enabled(),
            account,
        )
    }

    fn listed(tailors: bool, passwords: bool, account: bool) -> Vec<Self> {
        Self::ALL
            .into_iter()
            .filter(|p| tailors || *p != Self::Tailors)
            .filter(|p| passwords || *p != Self::Passwords)
            .filter(|p| account || *p != Self::Account)
            .collect()
    }

    /// Its place in the list, from 0.
    #[must_use]
    pub fn index(self) -> usize {
        Self::shown().iter().position(|p| *p == self).unwrap_or(0)
    }

    /// The pane at a place in the list.
    #[must_use]
    pub fn at(index: usize) -> Option<Self> {
        Self::shown().get(index).copied()
    }

    /// The pane below this one, or this one at the bottom.
    #[must_use]
    pub fn down(self) -> Self {
        Self::at(self.index() + 1).unwrap_or(self)
    }

    /// The pane above this one, or this one at the top.
    #[must_use]
    pub fn up(self) -> Self {
        self.index()
            .checked_sub(1)
            .and_then(Self::at)
            .unwrap_or(self)
    }

    /// Its name in the list and its title.
    #[must_use]
    pub fn title(self) -> &'static str {
        match self {
            Self::Appearance => "Appearance",
            Self::Search => "Search",
            Self::Tabs => "Tabs",
            Self::Tailors => "Tailors",
            Self::Shortcuts => "Shortcuts",
            Self::DefaultBrowser => "Default browser",
            Self::Import => "Import",
            Self::Passwords => "Passwords",
            Self::Updates => "Updates",
            Self::Privacy => "Privacy",
            Self::Permissions => "Permissions",
            Self::Account => "Account",
        }
    }

    /// The quiet line under its title.
    #[must_use]
    pub fn subtitle(self) -> &'static str {
        match self {
            Self::Appearance => "How tandem looks, and how much agent work it shows.",
            Self::Search => "Where the command bar sends a search.",
            Self::Tabs => "What happens to tabs you have not used in a while.",
            Self::Tailors => "Change how the sites you visit look and work, one tailor at a time.",
            Self::Shortcuts => "Click any shortcut to give it new keys.",
            Self::DefaultBrowser => "Make tandem the browser your links open in.",
            Self::Import => "Start from where you left off in another browser.",
            Self::Passwords => "The logins tandem fills for you, out of reach of your agents.",
            Self::Updates => "Keep tandem current without coming back for a download.",
            Self::Privacy => "What tandem shares to get better, and never your pages or searches.",
            Self::Permissions => "What the sites you allow can use through tandem.",
            Self::Account => "Your tandem account, free and never needed to browse.",
        }
    }
}

/// The measured heights the layout needs from the views.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SettingsHeights {
    /// The pane's title.
    pub title: f64,
    /// The line under the title, wrapped to the body.
    pub subtitle: f64,
}

/// Every frame of the settings page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SettingsLayout {
    /// The "Settings" heading above the list.
    pub heading: Rect,
    /// The first row of the list. The others follow it, one [`ROW_HEIGHT`] apart.
    pub first_row: Rect,
    /// The pane's title.
    pub title: Rect,
    /// The line under it.
    pub subtitle: Rect,
    /// The scrolling area that holds the pane's body, down to the bottom gutter.
    pub body: Rect,
    /// Done, its right edge on the body's.
    pub done: Rect,
}

impl SettingsLayout {
    /// Lays out the page in a window `width` by `height` points. `done` is the
    /// width Done needs.
    #[must_use]
    pub fn new(width: f64, height: f64, h: SettingsHeights, done: f64) -> Self {
        // A narrow sheet tightens the space around the page before it clips.
        let roomy = width >= NAV + GAP + BODY + 2.0 * GUTTER;
        let (gutter, gap) = if roomy { (GUTTER, GAP) } else { (TIGHT, TIGHT) };
        let block = NAV + gap + BODY;
        // Centred when there is room, never closer than the gutter to the left edge.
        let left = ((width - block) / 2.0).max(gutter).round();
        let column = left + NAV + gap;
        let top = GUTTER;

        let heading = Rect::new(left, top, NAV, text::HEADING.line);
        let first_row = Rect::new(
            left,
            heading.y + heading.height + space::S16,
            NAV,
            ROW_HEIGHT,
        );
        let done = Rect::new(
            column + BODY - done,
            top + ((h.title - BUTTON_HEIGHT) / 2.0).round(),
            done,
            BUTTON_HEIGHT,
        );
        let title = Rect::new(
            column,
            top,
            (done.x - column - space::S16).max(0.0),
            h.title,
        );
        let subtitle = Rect::new(column, title.y + h.title + space::S8, BODY, h.subtitle);
        let body_y = subtitle.y + subtitle.height + space::S32;
        let body = Rect::new(column, body_y, BODY, (height - body_y).max(0.0));
        Self {
            heading,
            first_row,
            title,
            subtitle,
            body,
            done,
        }
    }

    /// The row for a pane in the list.
    #[must_use]
    pub fn row(&self, pane: SettingsPane) -> Rect {
        // The index is small, so the cast is exact.
        #[allow(clippy::cast_precision_loss)]
        let step = pane.index() as f64 * ROW_HEIGHT;
        Rect {
            y: self.first_row.y + step,
            ..self.first_row
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEIGHTS: SettingsHeights = SettingsHeights {
        title: 26.0,
        subtitle: 18.0,
    };

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn panes_walk_up_and_down_and_stop_at_the_ends() {
        assert_eq!(SettingsPane::default(), SettingsPane::Appearance);
        assert_eq!(SettingsPane::Appearance.up(), SettingsPane::Appearance);
        assert_eq!(SettingsPane::Appearance.down(), SettingsPane::Search);
        assert_eq!(SettingsPane::Import.down(), SettingsPane::Updates);
        assert_eq!(SettingsPane::Tabs.down(), SettingsPane::Shortcuts);
        assert_eq!(SettingsPane::Shortcuts.down(), SettingsPane::DefaultBrowser);
        assert_eq!(SettingsPane::Privacy.down(), SettingsPane::Permissions);
        assert_eq!(SettingsPane::Permissions.down(), SettingsPane::Permissions);
        assert_eq!(SettingsPane::Privacy.up(), SettingsPane::Updates);
        assert_eq!(SettingsPane::Import.up(), SettingsPane::DefaultBrowser);
        let shown = SettingsPane::shown();
        for (i, pane) in shown.iter().enumerate() {
            assert_eq!(SettingsPane::at(i), Some(*pane));
        }
        assert_eq!(SettingsPane::at(shown.len()), None);
    }

    #[test]
    fn tailors_are_listed_only_while_on() {
        assert!(!SettingsPane::listed(false, true, true).contains(&SettingsPane::Tailors));
        let on = SettingsPane::listed(true, true, true);
        assert_eq!(on.len(), SettingsPane::ALL.len());
        assert_eq!(on[3], SettingsPane::Tailors);
    }

    #[test]
    fn passwords_are_listed_only_while_on_after_the_import() {
        assert!(!SettingsPane::listed(true, false, true).contains(&SettingsPane::Passwords));
        let on = SettingsPane::listed(false, true, false);
        let at = on.iter().position(|p| *p == SettingsPane::Passwords);
        assert_eq!(at.map(|i| on[i - 1]), Some(SettingsPane::Import));
    }

    #[test]
    fn account_is_listed_only_while_on_and_last() {
        assert!(!SettingsPane::listed(true, true, false).contains(&SettingsPane::Account));
        let on = SettingsPane::listed(false, false, true);
        assert_eq!(on.last(), Some(&SettingsPane::Account));
    }

    #[test]
    fn account_status_names_who_is_signed_in() {
        use crate::model::account::status_line;
        assert_eq!(status_line(Some("a@b.c")), "Signed in as a@b.c.");
        assert_eq!(status_line(None), "You are not signed in.");
    }

    #[test]
    fn copy_is_short_and_calm() {
        for pane in SettingsPane::ALL {
            for s in [pane.title(), pane.subtitle()] {
                assert!(!s.contains('!'), "{s}");
                let first = s.chars().next().unwrap_or(' ');
                assert!(first.is_uppercase(), "{s}");
                // Sentence case: no capital after the first letter.
                assert!(!s.chars().skip(1).any(char::is_uppercase), "{s}");
            }
        }
    }

    #[test]
    fn the_page_is_centred_on_a_wide_window() {
        let l = SettingsLayout::new(1600.0, 1000.0, HEIGHTS, 80.0);
        let block = NAV + GAP + BODY;
        assert!(close(l.heading.x, ((1600.0 - block) / 2.0).round()));
        assert!(close(l.body.x + l.body.width - l.heading.x, block));
        assert!(close(l.done.x + l.done.width, l.body.x + l.body.width));
    }

    #[test]
    fn a_narrow_sheet_tightens_the_gaps() {
        let l = SettingsLayout::new(720.0, 800.0, HEIGHTS, 80.0);
        assert!(close(l.heading.x, TIGHT));
        assert!(close(l.title.x, TIGHT + NAV + TIGHT));
        assert!(l.body.x + l.body.width <= 720.0);
    }

    #[test]
    fn the_title_and_done_share_a_row_without_overlap() {
        let l = SettingsLayout::new(1440.0, 900.0, HEIGHTS, 80.0);
        assert!(l.title.x + l.title.width <= l.done.x);
        let title_mid = l.title.y + l.title.height / 2.0;
        let done_mid = l.done.y + l.done.height / 2.0;
        assert!((title_mid - done_mid).abs() <= 0.5);
        assert!(close(l.heading.y, l.title.y));
    }

    #[test]
    fn the_body_runs_to_the_bottom_under_the_subtitle() {
        let l = SettingsLayout::new(1440.0, 900.0, HEIGHTS, 80.0);
        assert!(l.subtitle.y >= l.title.y + l.title.height);
        assert!(l.body.y >= l.subtitle.y + l.subtitle.height);
        assert!(close(l.body.y + l.body.height, 900.0));
        let tiny = SettingsLayout::new(1440.0, 50.0, HEIGHTS, 80.0);
        assert!(close(tiny.body.height, 0.0));
    }

    #[test]
    fn rows_stack_under_the_heading() {
        let l = SettingsLayout::new(1440.0, 900.0, HEIGHTS, 80.0);
        assert!(l.first_row.y >= l.heading.y + l.heading.height);
        let mut last = l.heading.y;
        for pane in SettingsPane::shown() {
            let row = l.row(pane);
            assert!(row.y > last);
            assert!(close(row.height, ROW_HEIGHT));
            last = row.y;
        }
        assert!(close(
            l.row(SettingsPane::Search).y - l.first_row.y,
            ROW_HEIGHT
        ));
    }
}
