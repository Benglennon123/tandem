//! A page shown outside the sidebar: a Glance or a quick window.
//!
//! Both hold a [`Tab`] that sits in no space until it is moved into one. Its page
//! reports the same things a sidebar tab's does, and both name it the same way in
//! their header: the host, then the title when it says more.

use super::tab::{NavState, Tab};

/// What a page reports back, for a tab outside the sidebar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageReport<'a> {
    /// The page title changed.
    Title(&'a str),
    /// The main frame moved to a new URL.
    Url(&'a str),
    /// Loading or history changed.
    Nav(NavState),
    /// The page's favicon, as PNG bytes. Kept for when it becomes a tab.
    Favicon(Vec<u8>),
}

/// Applies `report` to `tab`. Returns true when the header should change. A
/// favicon never changes the header.
pub fn apply(tab: &mut Tab, report: PageReport<'_>) -> bool {
    match report {
        PageReport::Title(title) => {
            let changed = tab.title != title;
            title.clone_into(&mut tab.title);
            changed
        }
        PageReport::Url(url) => {
            let changed = tab.url != url;
            url.clone_into(&mut tab.url);
            changed
        }
        PageReport::Nav(nav) => {
            let changed = tab.nav != nav;
            tab.nav = nav;
            changed
        }
        PageReport::Favicon(png) => {
            tab.favicon = Some(png.into());
            false
        }
    }
}

/// The page title for a header that already names the host, or nothing while
/// the title is empty or just the host again.
#[must_use]
pub fn header_title(tab: &Tab) -> String {
    let title = tab.title.trim();
    if title.is_empty() || title == tab.host() {
        String::new()
    } else {
        title.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_say_when_the_header_changes() {
        let mut tab = Tab::new("https://example.com/a", "");
        assert!(apply(&mut tab, PageReport::Title("A")));
        assert!(!apply(&mut tab, PageReport::Title("A")));
        assert!(apply(&mut tab, PageReport::Url("https://example.com/b")));
        assert!(!apply(&mut tab, PageReport::Url("https://example.com/b")));
        let loading = NavState {
            loading: true,
            ..NavState::default()
        };
        assert!(apply(&mut tab, PageReport::Nav(loading)));
        assert!(!apply(&mut tab, PageReport::Nav(loading)));
        assert!(!apply(&mut tab, PageReport::Favicon(vec![1, 2])));
        assert_eq!(tab.favicon.as_deref(), Some(&[1u8, 2][..]));
        assert_eq!(tab.url, "https://example.com/b");
        assert_eq!(tab.title, "A");
    }

    #[test]
    fn a_title_that_repeats_the_host_is_left_out() {
        let mut tab = Tab::new("https://www.example.com/", "");
        assert_eq!(header_title(&tab), "");
        tab.title = "example.com".into();
        assert_eq!(header_title(&tab), "");
        tab.title = "  An example ".into();
        assert_eq!(header_title(&tab), "An example");
    }
}
