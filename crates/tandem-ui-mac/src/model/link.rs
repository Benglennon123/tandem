//! Links the chrome shows or copies: a tab as a Markdown link, with its
//! shortcut, and the link under the pointer for the hover pill.

use tandem_core::TabId;

use super::keys::{Command, MenuGroup, Modifiers, Shortcut};

/// Most characters the hover pill shows before it ends in an ellipsis.
pub const HOVER_MAX_CHARS: usize = 96;

/// The tab as a Markdown link: `[Title](url)`. Brackets in the title and
/// parentheses in the URL are escaped so the link stays one link. An empty
/// title falls back to the URL.
#[must_use]
pub fn markdown_link(title: &str, url: &str) -> String {
    let title = title.trim();
    let title = if title.is_empty() { url } else { title };
    let mut text = String::with_capacity(title.len());
    for c in title.chars() {
        if matches!(c, '[' | ']' | '\\') {
            text.push('\\');
        }
        text.push(if c.is_whitespace() { ' ' } else { c });
    }
    let url = url
        .replace('(', "%28")
        .replace(')', "%29")
        .replace(' ', "%20");
    format!("[{text}]({url})")
}

impl Modifiers {
    /// Command, Shift and Option.
    pub const CMD_SHIFT_OPTION: Self = Self {
        command: true,
        shift: true,
        control: false,
        option: true,
    };
}

/// Shift Option Command C copies the tab as a Markdown link, next to Copy URL.
pub(super) fn copy_markdown_shortcut() -> Shortcut {
    Shortcut {
        command: Command::CopyMarkdownUrl,
        key: "c".to_owned(),
        modifiers: Modifiers::CMD_SHIFT_OPTION,
        title: "Copy Markdown link".to_owned(),
        group: MenuGroup::Edit,
    }
}

/// The link under the pointer, as the page reports it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LinkHover {
    tab: Option<TabId>,
    url: String,
}

impl LinkHover {
    /// The page in `tab` reported a link under the pointer. Empty means none.
    /// Returns true if what the pill shows may have changed.
    pub fn set(&mut self, tab: TabId, url: &str) -> bool {
        let url = url.trim();
        if url.is_empty() {
            return self.clear_tab(tab);
        }
        if self.tab == Some(tab) && self.url == url {
            return false;
        }
        self.tab = Some(tab);
        url.clone_into(&mut self.url);
        true
    }

    /// Forgets the link if it belongs to `tab`, such as when the tab closes or
    /// its page changes. Returns true if it did.
    pub fn clear_tab(&mut self, tab: TabId) -> bool {
        if self.tab != Some(tab) {
            return false;
        }
        *self = Self::default();
        true
    }

    /// The text for the pill while `active` shows, shortened to
    /// [`HOVER_MAX_CHARS`]. `None` hides the pill.
    #[must_use]
    pub fn shown(&self, active: Option<TabId>) -> Option<String> {
        if active.is_none() || self.tab != active {
            return None;
        }
        Some(shorten(&self.url, HOVER_MAX_CHARS))
    }
}

/// `text` cut to `max` characters, ending in an ellipsis when cut.
fn shorten(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max.saturating_sub(1)).collect();
    out.push('\u{2026}');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_link_wraps_title_and_url() {
        assert_eq!(
            markdown_link("Rust", "https://www.rust-lang.org/"),
            "[Rust](https://www.rust-lang.org/)"
        );
    }

    #[test]
    fn markdown_link_escapes_what_would_break_it() {
        assert_eq!(
            markdown_link("[draft] notes\nv2", "https://x.test/a_(b) c"),
            "[\\[draft\\] notes v2](https://x.test/a_%28b%29%20c)"
        );
    }

    #[test]
    fn markdown_link_without_a_title_uses_the_url() {
        assert_eq!(
            markdown_link("  ", "https://x.test/"),
            "[https://x.test/](https://x.test/)"
        );
    }

    #[test]
    fn hover_shows_only_for_its_tab() {
        let (a, b) = (TabId::new(), TabId::new());
        let mut hover = LinkHover::default();
        assert_eq!(hover.shown(Some(a)), None);
        assert!(hover.set(a, "https://x.test/"));
        assert!(!hover.set(a, "https://x.test/"));
        assert_eq!(hover.shown(Some(a)).as_deref(), Some("https://x.test/"));
        assert_eq!(hover.shown(Some(b)), None);
        assert_eq!(hover.shown(None), None);
    }

    #[test]
    fn hover_clears_when_the_pointer_leaves_or_the_tab_goes() {
        let (a, b) = (TabId::new(), TabId::new());
        let mut hover = LinkHover::default();
        hover.set(a, "https://x.test/");
        assert!(!hover.set(b, ""));
        assert!(!hover.clear_tab(b));
        assert!(hover.set(a, ""));
        assert_eq!(hover.shown(Some(a)), None);
        hover.set(a, "https://x.test/");
        assert!(hover.clear_tab(a));
        assert_eq!(hover, LinkHover::default());
    }

    #[test]
    fn long_links_end_in_an_ellipsis() {
        let a = TabId::new();
        let mut hover = LinkHover::default();
        let long = format!("https://x.test/{}", "a".repeat(200));
        hover.set(a, &long);
        let shown = hover.shown(Some(a)).expect("shown");
        assert_eq!(shown.chars().count(), HOVER_MAX_CHARS);
        assert!(shown.ends_with('\u{2026}'));
    }
}
