//! The tab menu's control entries for an agent's tab: take over, hand back, and
//! keep the tab so the agent cannot take it back.

use tandem_core::{Control, TabId};

use super::browser::Browser;
use super::tab_menu::{MenuEntry, TabAction, item};

/// The control entries for `tab`'s menu, then a divider. Empty for a tab no agent
/// holds, or one its agent is done with.
pub(super) fn entries(browser: &Browser, tab: TabId) -> Vec<MenuEntry> {
    let Some(agent) = browser.tab(tab).and_then(|t| t.agent.as_ref()) else {
        return Vec::new();
    };
    if agent.done {
        return Vec::new();
    }
    let mut menu = match agent.control {
        Control::Agent | Control::AwaitingApproval { .. } => vec![
            item("Take over", TabAction::TakeOver, true),
            item("Keep control", TabAction::KeepControl, true),
        ],
        Control::AwaitingHuman { .. } | Control::Human => vec![
            item("Hand back", TabAction::HandBack, true),
            item("Keep control", TabAction::KeepControl, true),
        ],
        Control::Kept => vec![
            item("Hand back", TabAction::HandBack, true),
            item(
                &format!("Let {} take it back", agent.name),
                TabAction::StopKeeping,
                true,
            ),
        ],
    };
    menu.push(MenuEntry::Separator);
    menu
}

/// The control a control entry gives the tab. `None` for any other action.
#[must_use]
pub fn control_for(action: TabAction) -> Option<Control> {
    Some(match action {
        TabAction::TakeOver | TabAction::StopKeeping => Control::Human,
        TabAction::HandBack => Control::Agent,
        TabAction::KeepControl => Control::Kept,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(menu: &[MenuEntry]) -> Vec<&str> {
        menu.iter()
            .filter_map(|e| match e {
                MenuEntry::Item { title, .. } => Some(title.as_str()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn each_control_offers_its_next_steps() {
        let mut b = Browser::new("Home");
        let tab = b.open_agent_tab("claude", "https://a.test/", "");
        assert_eq!(titles(&entries(&b, tab)), ["Take over", "Keep control"]);
        b.set_control(tab, Control::Human).unwrap();
        assert_eq!(titles(&entries(&b, tab)), ["Hand back", "Keep control"]);
        b.set_control(tab, Control::Kept).unwrap();
        assert_eq!(
            titles(&entries(&b, tab)),
            ["Hand back", "Let claude take it back"]
        );
    }

    #[test]
    fn your_own_tabs_have_no_control_entries() {
        let mut b = Browser::new("Home");
        let tab = b.open_tab("https://news.test/", "News");
        assert!(entries(&b, tab).is_empty());
    }

    #[test]
    fn each_entry_names_its_control() {
        assert_eq!(control_for(TabAction::TakeOver), Some(Control::Human));
        assert_eq!(control_for(TabAction::HandBack), Some(Control::Agent));
        assert_eq!(control_for(TabAction::KeepControl), Some(Control::Kept));
        assert_eq!(control_for(TabAction::StopKeeping), Some(Control::Human));
        assert_eq!(control_for(TabAction::Close), None);
    }
}
