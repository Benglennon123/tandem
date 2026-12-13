//! How the results list reads: each row's kind, the group headers over runs of
//! one kind, where rows and headers sit, the letters a row marks as matched,
//! and the key hints along the foot.

use super::super::fuzzy::fuzzy_match;
use super::super::history_rows::short_url;
use super::super::layout::{
    COMMAND_HEADER_HEIGHT, COMMAND_LEAD_HEIGHT, COMMAND_LIST_PAD, COMMAND_ROW_HEIGHT,
};
use super::{CommandAction, CommandItem, CommandMode};

/// Opens of the bar, per launch, that show the key hints along its foot.
pub const KEY_HINT_OPENS: u32 = 5;

/// What a row is, which picks its icon, its group and its second text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowKind {
    /// An open tab. Choosing it switches to it.
    Tab,
    /// A page from history, a typed URL or a completed host.
    Page,
    /// The address as typed.
    Typed,
    /// A web search for what was typed, or a bang search.
    Search,
    /// A search engine suggestion.
    Suggestion,
    /// A chrome command.
    Action,
    /// A closed tab in the closed tabs list.
    Closed,
    /// A page in the history list.
    History,
}

impl RowKind {
    /// The SF Symbol a row shows in place of a site icon, if it has no site.
    #[must_use]
    pub fn glyph(self) -> Option<&'static str> {
        match self {
            Self::Search | Self::Suggestion => Some("magnifyingglass"),
            Self::Action => Some("command"),
            Self::Typed => Some("globe"),
            Self::Tab | Self::Page | Self::Closed | Self::History => None,
        }
    }

    /// The group a row sits in. `prefill` is true before anything is typed.
    fn group(self, prefill: bool) -> Option<&'static str> {
        match self {
            Self::Tab if prefill => Some("This space"),
            Self::Tab => Some("Open tabs"),
            Self::Page if prefill => Some("Recent"),
            Self::Page => Some("Pages"),
            Self::Action => Some("Actions"),
            Self::Search | Self::Suggestion => Some("Search"),
            Self::Typed | Self::Closed | Self::History => None,
        }
    }

    /// Order of the groups between the lead and the searches.
    pub(super) fn rank(self) -> u8 {
        match self {
            Self::Tab => 0,
            Self::Page | Self::Typed => 1,
            Self::Action => 2,
            Self::Search | Self::Suggestion | Self::Closed | Self::History => 3,
        }
    }
}

/// True when the first row is the top hit: shown larger, with no header, as
/// what Return does. Only once something is typed in a bar that searches.
#[must_use]
pub fn has_lead(mode: CommandMode, query: &str) -> bool {
    mode.searches_the_web() && !query.trim().is_empty()
}

/// The header over each row, if one starts a group there. A header shows where
/// the group changes. The top hit needs none, and the groups start after it.
/// The history and closed lists have no groups.
#[must_use]
pub fn headers(items: &[CommandItem], mode: CommandMode, query: &str) -> Vec<Option<&'static str>> {
    if !mode.searches_the_web() {
        return vec![None; items.len()];
    }
    let lead = has_lead(mode, query);
    let prefill = query.trim().is_empty();
    let mut previous = None;
    items
        .iter()
        .enumerate()
        .map(|(i, item)| {
            if lead && i == 0 {
                return None;
            }
            let group = item.kind.group(prefill);
            let shown = if group == previous { None } else { group };
            previous = group;
            shown
        })
        .collect()
}

/// The second action of a row, run with Command Return, and the words for it.
/// A page or search opens in a background tab from a new tab, or in a new tab
/// from Command L.
#[must_use]
pub fn alternate(item: &CommandItem, mode: CommandMode) -> Option<&'static str> {
    match (&item.action, mode) {
        (CommandAction::Open(_), CommandMode::EditUrl(_)) => Some("Open in new tab"),
        (CommandAction::Open(_), _) => Some("Open in background"),
        _ => None,
    }
}

/// The top hit's second line: a tab's or page's address, or the row's own.
#[must_use]
pub fn lead_detail(item: &CommandItem) -> String {
    match item.kind {
        RowKind::Tab => short_url(&item.subtitle),
        RowKind::Action => item.subtitle.clone(),
        _ => detail(item),
    }
}

/// True while the key hints show along the foot: the first few opens of a
/// launch, counting this one.
#[must_use]
pub fn shows_key_hints(opens: u32) -> bool {
    opens <= KEY_HINT_OPENS
}

/// Where the list's rows and headers sit, from the top of the list.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ListLayout {
    /// Top of each row.
    pub rows: Vec<f64>,
    /// The first row is the top hit, taller than the rest.
    pub lead: bool,
    /// Top and words of each header.
    pub headers: Vec<(f64, &'static str)>,
    /// Height of the whole list, padding included. Zero with no rows.
    pub height: f64,
}

impl ListLayout {
    /// Lays out rows under `headers`, one entry per row. With `lead`, the
    /// first row is the taller top hit.
    #[must_use]
    pub fn new(headers: &[Option<&'static str>], lead: bool) -> Self {
        if headers.is_empty() {
            return Self::default();
        }
        let mut out = Self {
            lead,
            ..Self::default()
        };
        let mut y = COMMAND_LIST_PAD;
        for (i, header) in headers.iter().enumerate() {
            if let Some(words) = header {
                out.headers.push((y, words));
                y += COMMAND_HEADER_HEIGHT;
            }
            out.rows.push(y);
            y += out.row_height(i);
        }
        out.height = y + COMMAND_LIST_PAD;
        out
    }

    /// Height of row `i`.
    #[must_use]
    pub fn row_height(&self, i: usize) -> f64 {
        if self.lead && i == 0 {
            COMMAND_LEAD_HEIGHT
        } else {
            COMMAND_ROW_HEIGHT
        }
    }

    /// The row at `y`, if any. A header belongs to no row.
    #[must_use]
    pub fn row_at(&self, y: f64) -> Option<usize> {
        self.rows
            .iter()
            .enumerate()
            .position(|(i, top)| (*top..top + self.row_height(i)).contains(&y))
    }
}

/// The quiet text after a row's title: a tab's site, a page's address, or the
/// row's own second line. An action's shortcut goes at the right instead.
#[must_use]
pub fn detail(item: &CommandItem) -> String {
    match item.kind {
        RowKind::Tab => short_url(&item.subtitle)
            .split('/')
            .next()
            .unwrap_or_default()
            .to_owned(),
        RowKind::Action => String::new(),
        _ => item.subtitle.clone(),
    }
}

/// Characters of the title to mark as matching `query`. A suggestion marks the
/// typed text it starts with. What was typed itself marks nothing.
#[must_use]
pub fn marks(query: &str, item: &CommandItem) -> Vec<usize> {
    let q = query.trim();
    if q.is_empty() {
        return Vec::new();
    }
    match item.kind {
        RowKind::Typed | RowKind::Search => Vec::new(),
        RowKind::Suggestion => {
            let lower = item.title.to_lowercase();
            if lower.starts_with(&q.to_lowercase()) {
                (0..q.chars().count()).collect()
            } else {
                Vec::new()
            }
        }
        _ => fuzzy_match(q, &item.title).map_or_else(Vec::new, |m| m.indices),
    }
}

/// The key hints along the foot: each key, then what it does.
#[must_use]
pub fn key_hints(mode: CommandMode) -> &'static [(&'static str, &'static str)] {
    match mode {
        CommandMode::NewTab | CommandMode::EditUrl(_) => {
            &[("↵", "open"), ("↑↓", "move"), ("esc", "close")]
        }
        CommandMode::History => &[("↵", "open"), ("⌘⌫", "remove"), ("esc", "close")],
        CommandMode::Closed => &[("↵", "reopen"), ("⌘⌫", "remove"), ("esc", "close")],
    }
}

#[cfg(test)]
mod tests {
    use tandem_core::TabId;

    use super::*;
    use crate::model::command::CommandAction;

    fn row(kind: RowKind, title: &str) -> CommandItem {
        CommandItem {
            action: CommandAction::Open(String::new()),
            title: title.to_owned(),
            subtitle: String::new(),
            hint: "",
            agent: false,
            kind,
        }
    }

    #[test]
    fn the_top_hit_has_no_header_and_groups_follow_it() {
        let items = [
            row(RowKind::Search, "git"),
            row(RowKind::Tab, "GitHub"),
            row(RowKind::Tab, "GitLab"),
            row(RowKind::Page, "tandem"),
            row(RowKind::Suggestion, "github login"),
            row(RowKind::Suggestion, "github copilot"),
        ];
        assert_eq!(
            headers(&items, CommandMode::NewTab, "git"),
            vec![
                None,
                Some("Open tabs"),
                None,
                Some("Pages"),
                Some("Search"),
                None
            ]
        );
    }

    #[test]
    fn rows_like_the_top_hit_still_get_their_header() {
        let items = [row(RowKind::Tab, "GitHub"), row(RowKind::Tab, "GitLab")];
        assert_eq!(
            headers(&items, CommandMode::NewTab, "git"),
            vec![None, Some("Open tabs")]
        );
        assert!(has_lead(CommandMode::NewTab, "git"));
        assert!(!has_lead(CommandMode::NewTab, " "));
        assert!(!has_lead(CommandMode::History, "git"));
    }

    #[test]
    fn command_return_opens_pages_elsewhere() {
        let page = row(RowKind::Page, "A");
        assert_eq!(
            alternate(&page, CommandMode::NewTab),
            Some("Open in background")
        );
        assert_eq!(
            alternate(&page, CommandMode::EditUrl(TabId::new())),
            Some("Open in new tab")
        );
        let mut tab = row(RowKind::Tab, "B");
        tab.action = CommandAction::SwitchTab(TabId::new());
        assert_eq!(alternate(&tab, CommandMode::NewTab), None);
    }

    #[test]
    fn key_hints_show_for_the_first_opens() {
        assert!(shows_key_hints(1));
        assert!(shows_key_hints(KEY_HINT_OPENS));
        assert!(!shows_key_hints(KEY_HINT_OPENS + 1));
    }

    #[test]
    fn the_empty_bar_names_this_space_and_recent_pages() {
        let items = [row(RowKind::Tab, "A"), row(RowKind::Page, "B")];
        assert_eq!(
            headers(&items, CommandMode::NewTab, " "),
            vec![Some("This space"), Some("Recent")]
        );
    }

    #[test]
    fn lists_have_no_headers() {
        let items = [row(RowKind::History, "A"), row(RowKind::History, "B")];
        assert_eq!(headers(&items, CommandMode::History, ""), vec![None, None]);
        let closed = [row(RowKind::Closed, "A")];
        assert_eq!(headers(&closed, CommandMode::Closed, ""), vec![None]);
    }

    #[test]
    fn headers_push_rows_down_and_take_no_clicks() {
        let layout = ListLayout::new(&[Some("Open tabs"), None, Some("Search")], false);
        let pad = COMMAND_LIST_PAD;
        let (row, head) = (COMMAND_ROW_HEIGHT, COMMAND_HEADER_HEIGHT);
        assert_eq!(
            layout.headers,
            vec![(pad, "Open tabs"), (pad + head + 2.0 * row, "Search")]
        );
        assert_eq!(
            layout.rows,
            vec![pad + head, pad + head + row, pad + 2.0 * head + 2.0 * row]
        );
        assert_eq!(layout.height, pad + 2.0 * head + 3.0 * row + pad);
        assert_eq!(layout.row_at(pad + 1.0), None);
        assert_eq!(layout.row_at(pad + head + 1.0), Some(0));
        assert_eq!(layout.row_at(pad + head + row + 1.0), Some(1));
        assert_eq!(layout.row_at(layout.height), None);
        assert_eq!(ListLayout::new(&[], false).height, 0.0);
    }

    #[test]
    fn the_top_hit_is_taller() {
        let layout = ListLayout::new(&[None, Some("Open tabs")], true);
        let pad = COMMAND_LIST_PAD;
        let lead = COMMAND_LEAD_HEIGHT;
        assert_eq!(layout.rows, vec![pad, pad + lead + COMMAND_HEADER_HEIGHT]);
        assert_eq!(layout.row_at(pad + lead - 1.0), Some(0));
        assert_eq!(layout.row_at(pad + lead + 1.0), None);
    }

    #[test]
    fn a_tab_shows_its_host_and_an_action_nothing() {
        let mut tab = row(RowKind::Tab, "Pull requests");
        tab.action = CommandAction::SwitchTab(TabId::new());
        tab.subtitle = "https://www.github.com/x/y/pulls".into();
        assert_eq!(detail(&tab), "github.com");
        let mut action = row(RowKind::Action, "Pin tab");
        action.subtitle = "⌘D".into();
        assert_eq!(detail(&action), "");
    }

    #[test]
    fn marks_follow_the_match() {
        assert_eq!(marks("git", &row(RowKind::Tab, "GitHub")), vec![0, 1, 2]);
        assert_eq!(
            marks("Git", &row(RowKind::Suggestion, "github login")),
            vec![0, 1, 2]
        );
        assert!(marks("git", &row(RowKind::Search, "git")).is_empty());
        assert!(marks("", &row(RowKind::Tab, "GitHub")).is_empty());
    }
}
