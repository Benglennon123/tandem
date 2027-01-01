//! What the page's context menu offers, as plain data.
//!
//! The `cef` build reads a right click into a [`MenuContext`], lays it out with
//! [`menu_items`] and shows the result as a native `NSMenu`. Keeping the layout
//! here means it is tested without Chromium.
#![cfg_attr(not(all(feature = "cef", target_os = "macos")), allow(dead_code))]

/// Something the context menu can do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MenuAction {
    /// Swap the misspelled word for the suggestion at this index.
    ReplaceSpelling(usize),
    /// Add the misspelled word to the dictionary.
    AddToDictionary,
    /// Open the link under the pointer in a new tab.
    OpenLinkInNewTab,
    /// Copy the link's URL.
    CopyLink,
    /// Save the image under the pointer to a file.
    SaveImage,
    /// Copy the image under the pointer.
    CopyImage,
    /// Float the video under the pointer in picture in picture. See [`crate::pip`].
    PictureInPicture,
    /// Search the web for the selected text.
    SearchSelection,
    /// Cut the selection from an editable field.
    Cut,
    /// Copy the selection.
    Copy,
    /// Paste into an editable field.
    Paste,
    /// Go back in history.
    Back,
    /// Go forward in history.
    Forward,
    /// Reload the page.
    Reload,
    /// Open DevTools on the element under the pointer.
    InspectElement,
    /// Show the tailors on this page, with their switches.
    Tailors,
}

/// One row of the context menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum MenuEntry {
    /// A command.
    Item {
        /// What it does.
        action: MenuAction,
        /// Its title, in sentence case.
        title: String,
        /// False to show it greyed out.
        enabled: bool,
    },
    /// A divider between groups.
    Separator,
}

/// What was under the pointer at the right click.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct MenuContext {
    /// The misspelled word, if the click was on one in an editable field.
    pub misspelled: Option<String>,
    /// Spellings offered for that word, best first.
    pub suggestions: Vec<String>,
    /// The link's URL, if the click was on a link.
    pub link: Option<String>,
    /// The image's URL, if the click was on an image.
    pub image: Option<String>,
    /// The click was on a video in the main frame, which can float.
    pub video: bool,
    /// The selected text, if any.
    pub selection: Option<String>,
    /// The click was in an editable field.
    pub editable: bool,
    /// The field allows cut.
    pub can_cut: bool,
    /// The selection allows copy.
    pub can_copy: bool,
    /// The clipboard has something to paste here.
    pub can_paste: bool,
    /// History has a page to go back to.
    pub can_go_back: bool,
    /// History has a page to go forward to.
    pub can_go_forward: bool,
    /// Tailors are on, so the page menu offers them.
    pub tailors: bool,
}

/// Most spellings the menu offers for one word.
const MAX_SUGGESTIONS: usize = 5;

/// Longest selection quoted in the search item before it is cut short.
const QUOTE_CHARS: usize = 24;

/// The search item's title, quoting the selection and shortening it if long.
#[must_use]
pub(crate) fn search_title(selection: &str) -> String {
    let flat = selection.split_whitespace().collect::<Vec<_>>().join(" ");
    let quoted = if flat.chars().count() > QUOTE_CHARS {
        let cut: String = flat.chars().take(QUOTE_CHARS).collect();
        // End on a whole word when there is one to end on.
        let cut = cut.rsplit_once(' ').map_or(cut.as_str(), |(head, _)| head);
        format!("{}\u{2026}", cut.trim_end())
    } else {
        flat
    };
    format!("Search for \u{201C}{quoted}\u{201D}")
}

fn item(action: MenuAction, title: &str, enabled: bool) -> MenuEntry {
    MenuEntry::Item {
        action,
        title: title.to_owned(),
        enabled,
    }
}

/// Lays out the menu for a right click. Groups are separated, and the menu
/// always ends with Inspect element.
#[must_use]
pub(crate) fn menu_items(ctx: &MenuContext) -> Vec<MenuEntry> {
    use MenuAction as A;
    let mut groups: Vec<Vec<MenuEntry>> = Vec::new();
    // Spelling leads, as in other browsers: it is why one right clicks such a word.
    if ctx.misspelled.is_some() {
        if !ctx.suggestions.is_empty() {
            groups.push(
                ctx.suggestions
                    .iter()
                    .take(MAX_SUGGESTIONS)
                    .enumerate()
                    .map(|(i, word)| item(A::ReplaceSpelling(i), word, true))
                    .collect(),
            );
        }
        groups.push(vec![item(A::AddToDictionary, "Add to dictionary", true)]);
    }
    if ctx.link.is_some() {
        groups.push(vec![
            item(A::OpenLinkInNewTab, "Open link in new tab", true),
            item(A::CopyLink, "Copy link", true),
        ]);
    }
    if ctx.image.is_some() {
        groups.push(vec![
            item(A::SaveImage, "Save image as\u{2026}", true),
            item(A::CopyImage, "Copy image", true),
        ]);
    }
    if ctx.video {
        groups.push(vec![item(A::PictureInPicture, "Picture in picture", true)]);
    }
    let selection = ctx
        .selection
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(text) = selection {
        groups.push(vec![MenuEntry::Item {
            action: A::SearchSelection,
            title: search_title(text),
            enabled: true,
        }]);
    }
    if ctx.editable {
        groups.push(vec![
            item(A::Cut, "Cut", ctx.can_cut),
            item(A::Copy, "Copy", ctx.can_copy),
            item(A::Paste, "Paste", ctx.can_paste),
        ]);
    } else if selection.is_some() {
        groups.push(vec![item(A::Copy, "Copy", true)]);
    }
    // A click on the page itself, with nothing more specific under it.
    if groups.is_empty() {
        groups.push(vec![
            item(A::Back, "Back", ctx.can_go_back),
            item(A::Forward, "Forward", ctx.can_go_forward),
            item(A::Reload, "Reload", true),
        ]);
        if ctx.tailors {
            groups.push(vec![item(
                A::Tailors,
                "Tailors for this site\u{2026}",
                true,
            )]);
        }
    }
    groups.push(vec![item(A::InspectElement, "Inspect element", true)]);

    let mut entries = Vec::new();
    for (i, group) in groups.into_iter().enumerate() {
        if i > 0 {
            entries.push(MenuEntry::Separator);
        }
        entries.extend(group);
    }
    entries
}

/// How recent a real mouse event must be to count as the human asking for a menu.
pub(crate) const HUMAN_CLICK_AGE: f64 = 1.0;

/// Whether to show the native menu. A human's tab always gets it. On a page an agent
/// drives, only a real mouse event in the last [`HUMAN_CLICK_AGE`] seconds counts,
/// since an agent's input never passes through AppKit. A native menu runs a modal
/// loop on the UI thread, which would stall the agent and the whole app.
pub(crate) fn show_native_menu(agent_page: bool, last_mouse_event_age: Option<f64>) -> bool {
    !agent_page || last_mouse_event_age.is_some_and(|age| (0.0..HUMAN_CLICK_AGE).contains(&age))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_agent_right_click_gets_no_native_menu() {
        assert!(show_native_menu(false, None));
        assert!(!show_native_menu(true, None));
        assert!(show_native_menu(true, Some(0.2)));
        assert!(!show_native_menu(true, Some(40.0)));
    }

    fn actions(entries: &[MenuEntry]) -> Vec<Option<MenuAction>> {
        entries
            .iter()
            .map(|e| match e {
                MenuEntry::Item { action, .. } => Some(*action),
                MenuEntry::Separator => None,
            })
            .collect()
    }

    #[test]
    fn a_video_offers_picture_in_picture() {
        let ctx = MenuContext {
            video: true,
            ..MenuContext::default()
        };
        assert_eq!(
            actions(&menu_items(&ctx)),
            vec![
                Some(MenuAction::PictureInPicture),
                None,
                Some(MenuAction::InspectElement),
            ]
        );
    }

    #[test]
    fn a_misspelled_word_leads_with_its_spellings() {
        let ctx = MenuContext {
            misspelled: Some("teh".into()),
            suggestions: vec!["the".into(), "ten".into()],
            editable: true,
            ..MenuContext::default()
        };
        let entries = menu_items(&ctx);
        assert_eq!(
            entries[0],
            MenuEntry::Item {
                action: MenuAction::ReplaceSpelling(0),
                title: "the".into(),
                enabled: true,
            }
        );
        assert_eq!(
            actions(&entries)[1..6],
            [
                Some(MenuAction::ReplaceSpelling(1)),
                None,
                Some(MenuAction::AddToDictionary),
                None,
                Some(MenuAction::Cut),
            ]
        );
    }

    #[test]
    fn a_word_with_no_spellings_can_still_be_added() {
        let ctx = MenuContext {
            misspelled: Some("qzxv".into()),
            editable: true,
            ..MenuContext::default()
        };
        assert_eq!(
            actions(&menu_items(&ctx))[0],
            Some(MenuAction::AddToDictionary)
        );
    }

    #[test]
    fn spellings_are_capped() {
        let ctx = MenuContext {
            misspelled: Some("teh".into()),
            suggestions: vec!["the".into(); 9],
            editable: true,
            ..MenuContext::default()
        };
        let offered = actions(&menu_items(&ctx))
            .iter()
            .filter(|a| matches!(a, Some(MenuAction::ReplaceSpelling(_))))
            .count();
        assert_eq!(offered, MAX_SUGGESTIONS);
    }

    #[test]
    fn plain_page_gets_history_and_reload() {
        let ctx = MenuContext {
            can_go_back: true,
            ..MenuContext::default()
        };
        let entries = menu_items(&ctx);
        assert_eq!(
            actions(&entries),
            vec![
                Some(MenuAction::Back),
                Some(MenuAction::Forward),
                Some(MenuAction::Reload),
                None,
                Some(MenuAction::InspectElement),
            ]
        );
        assert!(matches!(entries[1], MenuEntry::Item { enabled: false, .. }));
    }

    #[test]
    fn a_plain_page_offers_its_tailors_when_they_are_on() {
        let ctx = MenuContext {
            tailors: true,
            ..MenuContext::default()
        };
        let entries = menu_items(&ctx);
        assert!(actions(&entries).contains(&Some(MenuAction::Tailors)));
        let link = MenuContext {
            tailors: true,
            link: Some("https://a.test/".to_owned()),
            ..MenuContext::default()
        };
        assert!(!actions(&menu_items(&link)).contains(&Some(MenuAction::Tailors)));
    }

    #[test]
    fn linked_image_offers_both() {
        let ctx = MenuContext {
            link: Some("https://a.com".into()),
            image: Some("https://a.com/i.png".into()),
            ..MenuContext::default()
        };
        assert_eq!(
            actions(&menu_items(&ctx)),
            vec![
                Some(MenuAction::OpenLinkInNewTab),
                Some(MenuAction::CopyLink),
                None,
                Some(MenuAction::SaveImage),
                Some(MenuAction::CopyImage),
                None,
                Some(MenuAction::InspectElement),
            ]
        );
    }

    #[test]
    fn selection_offers_search_and_copy() {
        let ctx = MenuContext {
            selection: Some("  rust objc2  ".into()),
            ..MenuContext::default()
        };
        let entries = menu_items(&ctx);
        assert_eq!(
            entries[0],
            MenuEntry::Item {
                action: MenuAction::SearchSelection,
                title: "Search for \u{201C}rust objc2\u{201D}".into(),
                enabled: true,
            }
        );
        assert_eq!(actions(&entries)[2], Some(MenuAction::Copy));
    }

    #[test]
    fn editable_field_follows_edit_flags() {
        let ctx = MenuContext {
            editable: true,
            can_paste: true,
            ..MenuContext::default()
        };
        let entries = menu_items(&ctx);
        let enabled: Vec<bool> = entries
            .iter()
            .filter_map(|e| match e {
                MenuEntry::Item {
                    action: MenuAction::Cut | MenuAction::Copy | MenuAction::Paste,
                    enabled,
                    ..
                } => Some(*enabled),
                _ => None,
            })
            .collect();
        assert_eq!(enabled, vec![false, false, true]);
    }

    #[test]
    fn long_selection_is_shortened() {
        let title = search_title("the quick brown fox jumps over\nthe lazy dog");
        assert_eq!(
            title,
            "Search for \u{201C}the quick brown fox\u{2026}\u{201D}"
        );
    }
}
