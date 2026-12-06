//! Which navigations open a page afresh, at its top: a link, a typed address, a
//! bookmark. The app may cover those with a picture of the page from an earlier
//! visit while it loads. History steps, reloads, form posts and redirects are
//! not, since they restore a place, repeat a page or land somewhere else. No CEF
//! types, so it is tested in every build.
#![cfg_attr(not(all(feature = "cef", target_os = "macos")), allow(dead_code))]

/// The source part of a transition, `TT_SOURCE_MASK`.
const SOURCE_MASK: u32 = 0xFF;
/// `TT_LINK`, `TT_TYPED`, `TT_AUTO_BOOKMARK`, `TT_GENERATED` and
/// `TT_AUTO_TOPLEVEL`.
const FRESH_SOURCES: [u32; 5] = [0, 1, 2, 5, 6];
/// Back or forward, and client or server redirects.
const NOT_FRESH: u32 = 0x0100_0000 | 0x4000_0000 | 0x8000_0000;

/// True for a main frame navigation that opens a page afresh.
pub(crate) fn opens_new_page(transition: u32, is_redirect: bool, main_frame: bool) -> bool {
    main_frame
        && !is_redirect
        && FRESH_SOURCES.contains(&(transition & SOURCE_MASK))
        && transition & NOT_FRESH == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_typed_addresses_and_bookmarks_open_afresh() {
        assert!(opens_new_page(0, false, true));
        assert!(opens_new_page(0x3000_0000, false, true));
        assert!(opens_new_page(1 | 0x0200_0000, false, true));
        assert!(opens_new_page(2, false, true));
        assert!(opens_new_page(5, false, true));
    }

    #[test]
    fn everything_else_does_not() {
        assert!(!opens_new_page(0, false, false));
        assert!(!opens_new_page(0, true, true));
        assert!(!opens_new_page(0x0100_0000, false, true));
        assert!(!opens_new_page(0x4000_0000, false, true));
        assert!(!opens_new_page(7, false, true));
        assert!(!opens_new_page(8, false, true));
    }
}
