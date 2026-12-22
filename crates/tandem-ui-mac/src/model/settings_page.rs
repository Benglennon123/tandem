//! The settings page: its panes, how the list groups them, how a search finds
//! them, and where its parts sit.
//!
//! Settings show on the page sheet, where a web page would be, with the sidebar
//! beside them. A search field heads the list of panes, which runs down the left
//! in three groups. The pane you picked fills a column on the right under its
//! title, as cards of one row per setting. Done, at the foot of the list, or
//! Escape leaves. All rectangles use a top-left origin with y growing down,
//! inside the sheet.

use crate::model::layout::Rect;
use crate::model::welcome::BUTTON_HEIGHT;
use crate::tokens::{space, text};

/// `settings-body`: the width of a pane's body.
pub const BODY: f64 = 496.0;
/// `settings-nav`: the width of the list of panes.
pub const NAV: f64 = 176.0;
/// `settings-row`: the height of one row in the list of panes.
pub const ROW_HEIGHT: f64 = 32.0;
/// `settings-search`: the height of the search field over the list.
pub const SEARCH_HEIGHT: f64 = 28.0;

/// Space between the sheet's edge and the page, and above the titles.
const GUTTER: f64 = space::S48;
/// Space between the list of panes and the pane.
const GAP: f64 = space::S48;
/// The gutter and gap on a sheet too narrow for the roomy ones.
const TIGHT: f64 = space::S24;

/// A group of panes in the list. The first has no header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsGroup {
    /// How tandem browses: General to Privacy.
    Browser,
    /// What you keep in tandem: passwords, imports, keys and tailors.
    Yours,
    /// tandem itself: the account and the version.
    Tandem,
}

impl SettingsGroup {
    /// The `caption` header over the group, if it has one.
    #[must_use]
    pub fn header(self) -> Option<&'static str> {
        match self {
            Self::Browser => None,
            Self::Yours => Some("Your things"),
            Self::Tandem => Some("tandem"),
        }
    }
}

/// One pane of the settings page, in the order the list shows them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsPane {
    /// The default browser, the search engine and where links from other apps open.
    #[default]
    General,
    /// Theme, sidebar side and agent accent.
    Appearance,
    /// When idle tabs unload, stale tabs archive and closed tabs go, and picture in
    /// picture.
    Tabs,
    /// How much agent work shows, and what tandem keeps of it.
    Agents,
    /// Ad blocking, what sites may use through tandem, and the reports tandem sends.
    Privacy,
    /// Saved logins, to see, copy and delete. Listed only while passwords are on. See
    Passwords,
    /// Bring in bookmarks and history from other browsers.
    Import,
    /// The keys for every action.
    Shortcuts,
    /// Tailors, each on or off, and the sites they are off for. Listed only while
    /// tailors are on.
    Tailors,
    /// The tandem account: who is signed in, and signing in or out. Listed only while
    /// the account is on.
    Account,
    /// The version, updates and the open source licenses.
    About,
}

impl SettingsPane {
    /// Every pane, in list order, listed or not.
    pub const ALL: [Self; 11] = [
        Self::General,
        Self::Appearance,
        Self::Tabs,
        Self::Agents,
        Self::Privacy,
        Self::Passwords,
        Self::Import,
        Self::Shortcuts,
        Self::Tailors,
        Self::Account,
        Self::About,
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

    /// The group it is listed in.
    #[must_use]
    pub fn group(self) -> SettingsGroup {
        match self {
            Self::General | Self::Appearance | Self::Tabs | Self::Agents | Self::Privacy => {
                SettingsGroup::Browser
            }
            Self::Passwords | Self::Import | Self::Shortcuts | Self::Tailors => {
                SettingsGroup::Yours
            }
            Self::Account | Self::About => SettingsGroup::Tandem,
        }
    }

    /// Its name in the list and its title.
    #[must_use]
    pub fn title(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Appearance => "Appearance",
            Self::Tabs => "Tabs",
            Self::Agents => "Agents",
            Self::Privacy => "Privacy",
            Self::Passwords => "Passwords",
            Self::Import => "Import",
            Self::Shortcuts => "Shortcuts",
            Self::Tailors => "Tailors",
            Self::Account => "Account",
            Self::About => "About",
        }
    }

    /// The words of the settings it holds, which a search of the list also finds.
    #[must_use]
    pub fn keywords(self) -> &'static [&'static str] {
        match self {
            Self::General => &[
                "default browser",
                "search engine",
                "suggestions",
                "links from other apps",
                "quick window",
                "link rules",
                "spaces",
            ],
            Self::Appearance => &["theme", "dark", "light", "sidebar", "accent", "color"],
            Self::Tabs => &[
                "unload",
                "memory",
                "archive",
                "closed tabs",
                "picture in picture",
                "video",
            ],
            Self::Agents => &["activity", "replay", "history"],
            Self::Privacy => &[
                "ads",
                "trackers",
                "blocking",
                "permissions",
                "camera",
                "microphone",
                "location",
                "bluetooth",
                "notifications",
                "screen recording",
                "usage",
                "crash reports",
            ],
            Self::Passwords => &["logins", "passkeys"],
            Self::Import => &["bookmarks", "chrome", "safari", "arc", "firefox"],
            Self::Shortcuts => &["keys", "keyboard"],
            Self::Tailors => &["css", "sites"],
            Self::Account => &["sign in", "sign out"],
            Self::About => &["updates", "version", "licenses"],
        }
    }

    /// True when a search for `query` finds it, by its title or a setting it holds.
    /// An empty search finds every pane.
    #[must_use]
    pub fn matches(self, query: &str) -> bool {
        let query = query.trim().to_lowercase();
        query.is_empty()
            || self.title().to_lowercase().contains(&query)
            || self.keywords().iter().any(|k| k.contains(&query))
    }
}

/// One line of the list of panes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavItem {
    /// A group's header.
    Header(SettingsGroup),
    /// A pane's row.
    Pane(SettingsPane),
}

/// The lines of the list for `panes`, keeping those a search for `query` finds,
/// with a header over each group that has a header and a pane left.
#[must_use]
pub fn nav_items(panes: &[SettingsPane], query: &str) -> Vec<NavItem> {
    let mut items = Vec::new();
    let mut group = None;
    for pane in panes.iter().filter(|p| p.matches(query)) {
        if group != Some(pane.group()) {
            group = Some(pane.group());
            if pane.group().header().is_some() {
                items.push(NavItem::Header(pane.group()));
            }
        }
        items.push(NavItem::Pane(*pane));
    }
    items
}

/// The measured sizes the layout needs from the views.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SettingsHeights {
    /// The pane's title.
    pub title: f64,
    /// The width Done needs.
    pub done: f64,
}

/// Every frame of the settings page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SettingsLayout {
    /// The search field over the list.
    pub search: Rect,
    /// The first line of the list. The others follow it, one [`ROW_HEIGHT`] apart.
    pub first_row: Rect,
    /// The pane's title.
    pub title: Rect,
    /// The scrolling area that holds the pane's body, down to the bottom of the sheet.
    pub body: Rect,
    /// Done, at the foot of the list.
    pub done: Rect,
}

impl SettingsLayout {
    /// Lays out the page in a sheet `width` by `height` points, with a list of
    /// `lines` lines.
    #[must_use]
    pub fn new(width: f64, height: f64, h: SettingsHeights, lines: usize) -> Self {
        // A narrow sheet tightens the space around the page before it clips.
        let roomy = width >= NAV + GAP + BODY + 2.0 * GUTTER;
        let (gutter, gap) = if roomy { (GUTTER, GAP) } else { (TIGHT, TIGHT) };
        let block = NAV + gap + BODY;
        // Centred when there is room, never closer than the gutter to the left edge.
        let left = ((width - block) / 2.0).max(gutter).round();
        let column = left + NAV + gap;
        let top = GUTTER;

        let search = Rect::new(left, top, NAV, SEARCH_HEIGHT);
        let first_row = Rect::new(left, search.y + SEARCH_HEIGHT + space::S16, NAV, ROW_HEIGHT);
        // The list is short, so the cast is exact.
        #[allow(clippy::cast_precision_loss)]
        let list_end = first_row.y + lines as f64 * ROW_HEIGHT;
        // At the foot of the sheet, or under the list on a short one.
        let done_y = (height - gutter - BUTTON_HEIGHT).max(list_end + space::S24);
        let done = Rect::new(left, done_y, h.done.min(NAV), BUTTON_HEIGHT);
        let title = Rect::new(
            column,
            top + ((SEARCH_HEIGHT - h.title) / 2.0).round(),
            BODY,
            h.title,
        );
        let body_y = title.y + h.title + space::S24;
        let body = Rect::new(column, body_y, BODY, (height - body_y).max(0.0));
        Self {
            search,
            first_row,
            title,
            body,
            done,
        }
    }

    /// The frame of the line at `index` in the list.
    #[must_use]
    pub fn line(&self, index: usize) -> Rect {
        // The index is small, so the cast is exact.
        #[allow(clippy::cast_precision_loss)]
        let step = index as f64 * ROW_HEIGHT;
        Rect {
            y: self.first_row.y + step,
            ..self.first_row
        }
    }
}

/// The height of the title the layout expects, `heading` on one line.
pub const TITLE_HEIGHT: f64 = text::HEADING.line;

#[cfg(test)]
mod tests {
    use super::*;

    const HEIGHTS: SettingsHeights = SettingsHeights {
        title: TITLE_HEIGHT,
        done: 80.0,
    };

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn panes_are_found_by_their_place_in_the_list() {
        assert_eq!(SettingsPane::default(), SettingsPane::General);
        assert_eq!(SettingsPane::at(0), Some(SettingsPane::General));
        assert_eq!(SettingsPane::General.index(), 0);
        let shown = SettingsPane::shown();
        for (i, pane) in shown.iter().enumerate() {
            assert_eq!(SettingsPane::at(i), Some(*pane));
        }
        assert_eq!(SettingsPane::at(shown.len()), None);
        assert_eq!(shown.last(), Some(&SettingsPane::About));
    }

    #[test]
    fn panes_hide_while_their_feature_is_off() {
        let off = SettingsPane::listed(false, false, false);
        for pane in [
            SettingsPane::Tailors,
            SettingsPane::Passwords,
            SettingsPane::Account,
        ] {
            assert!(!off.contains(&pane));
        }
        let on = SettingsPane::listed(true, true, true);
        assert_eq!(on, SettingsPane::ALL);
    }

    #[test]
    fn groups_run_in_list_order() {
        let groups: Vec<_> = SettingsPane::ALL.iter().map(|p| p.group()).collect();
        let mut sorted = groups.clone();
        sorted.dedup();
        assert_eq!(
            sorted,
            [
                SettingsGroup::Browser,
                SettingsGroup::Yours,
                SettingsGroup::Tandem
            ]
        );
    }

    #[test]
    fn the_list_heads_each_group_but_the_first() {
        let items = nav_items(&SettingsPane::ALL, "");
        assert_eq!(items[0], NavItem::Pane(SettingsPane::General));
        let headers: Vec<_> = items
            .iter()
            .filter(|i| matches!(i, NavItem::Header(_)))
            .collect();
        assert_eq!(headers.len(), 2);
        assert_eq!(items.len(), SettingsPane::ALL.len() + 2);
    }

    #[test]
    fn a_search_finds_panes_by_the_settings_they_hold() {
        let found = |q: &str| -> Vec<_> {
            nav_items(&SettingsPane::ALL, q)
                .into_iter()
                .filter_map(|i| match i {
                    NavItem::Pane(p) => Some(p),
                    NavItem::Header(_) => None,
                })
                .collect()
        };
        assert_eq!(found("camera"), [SettingsPane::Privacy]);
        assert_eq!(found("  Dark "), [SettingsPane::Appearance]);
        assert_eq!(found("default"), [SettingsPane::General]);
        assert_eq!(found("update"), [SettingsPane::About]);
        assert!(found("zzz").is_empty());
        // A group with nothing found loses its header.
        assert_eq!(
            nav_items(&SettingsPane::ALL, "keyboard"),
            [
                NavItem::Header(SettingsGroup::Yours),
                NavItem::Pane(SettingsPane::Shortcuts)
            ]
        );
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
            let s = pane.title();
            assert!(!s.contains('!'), "{s}");
            assert!(s.chars().next().is_some_and(char::is_uppercase), "{s}");
            assert!(!s.chars().skip(1).any(char::is_uppercase), "{s}");
            for k in pane.keywords() {
                assert_eq!(*k, k.to_lowercase(), "{k}");
            }
        }
    }

    #[test]
    fn the_page_is_centred_on_a_wide_window() {
        let l = SettingsLayout::new(1600.0, 1000.0, HEIGHTS, 13);
        let block = NAV + GAP + BODY;
        assert!(close(l.search.x, ((1600.0 - block) / 2.0).round()));
        assert!(close(l.body.x + l.body.width - l.search.x, block));
    }

    #[test]
    fn a_narrow_sheet_tightens_the_gaps() {
        let l = SettingsLayout::new(720.0, 800.0, HEIGHTS, 13);
        assert!(close(l.search.x, TIGHT));
        assert!(close(l.title.x, TIGHT + NAV + TIGHT));
        assert!(l.body.x + l.body.width <= 720.0);
    }

    #[test]
    fn the_title_sits_level_with_the_search_field() {
        let l = SettingsLayout::new(1440.0, 900.0, HEIGHTS, 13);
        let title_mid = l.title.y + l.title.height / 2.0;
        let search_mid = l.search.y + l.search.height / 2.0;
        assert!((title_mid - search_mid).abs() <= 0.5);
    }

    #[test]
    fn the_body_runs_to_the_bottom_under_the_title() {
        let l = SettingsLayout::new(1440.0, 900.0, HEIGHTS, 13);
        assert!(l.body.y >= l.title.y + l.title.height);
        assert!(close(l.body.y + l.body.height, 900.0));
        let tiny = SettingsLayout::new(1440.0, 50.0, HEIGHTS, 13);
        assert!(close(tiny.body.height, 0.0));
    }

    #[test]
    fn lines_stack_under_the_search_and_done_stays_below_them() {
        let l = SettingsLayout::new(1440.0, 900.0, HEIGHTS, 13);
        assert!(l.first_row.y >= l.search.y + l.search.height);
        assert!(close(l.line(1).y - l.first_row.y, ROW_HEIGHT));
        assert!(close(l.done.y + l.done.height, 900.0 - GUTTER));
        let short = SettingsLayout::new(1440.0, 400.0, HEIGHTS, 13);
        assert!(short.done.y >= short.line(12).y + ROW_HEIGHT);
    }
}
