//! Which navigations leave a start page. Pinned tabs and Essentials are start
//! points: a link clicked in one opens in a new tab, so the start page stays put.
//! The app decides which tabs are start points and which URLs leave them. This
//! module decides which navigations count. No CEF types, so it is tested in every
//! build.
#![cfg_attr(not(all(feature = "cef", target_os = "macos")), allow(dead_code))]

/// Chromium's transition source for a link click, `TT_LINK`.
const LINK: u32 = 0;
/// The source part of a transition, `TT_SOURCE_MASK`.
const SOURCE_MASK: u32 = 0xFF;
/// Qualifiers that mean the navigation was not a fresh click: back or forward,
/// and client or server redirects.
const NOT_A_CLICK: u32 = 0x0100_0000 | 0x4000_0000 | 0x8000_0000;

/// True for a navigation the human started by clicking a link in the main frame.
/// Typed URLs, reloads, history, form posts and redirects stay in the tab: a login
/// form, for one, has to finish where it started.
pub(crate) fn is_link_click(
    transition: u32,
    user_gesture: bool,
    is_redirect: bool,
    main_frame: bool,
) -> bool {
    main_frame
        && user_gesture
        && !is_redirect
        && transition & SOURCE_MASK == LINK
        && transition & NOT_A_CLICK == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clicked_link_counts() {
        assert!(is_link_click(LINK, true, false, true));
        // TT_CHAIN_START and TT_CHAIN_END ride along on a plain click.
        assert!(is_link_click(0x3000_0000, true, false, true));
    }

    #[test]
    fn everything_else_stays_in_the_tab() {
        assert!(!is_link_click(LINK, false, false, true), "no gesture");
        assert!(!is_link_click(LINK, true, true, true), "redirect");
        assert!(!is_link_click(LINK, true, false, false), "subframe");
        assert!(!is_link_click(1, true, false, true), "explicit load");
        assert!(!is_link_click(7, true, false, true), "form submit");
        assert!(!is_link_click(8, true, false, true), "reload");
        assert!(!is_link_click(0x0100_0000, true, false, true), "back");
        assert!(
            !is_link_click(0x4000_0000, true, false, true),
            "client redirect"
        );
    }
}
