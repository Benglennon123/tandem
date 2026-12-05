//! Spots an action that cannot be undone, such as clicking "Send" or "Place order".
//!
//! It reads what the agent was shown: each ref's role and name from the trail's
//! [`Refs`], the field the agent last typed in, and the dialog the page left open. A
//! click at a point has no ref, so the engine names the control under the point
//! before it runs. A click is a commit when its button or link starts with a commit verb, or holds a
//! commit phrase. Enter is a commit in a field for writing a message. Accepting a
//! `confirm` is a commit when its message speaks of one. Pure, so it is tested here.

use tandem_core::dialog::{DialogKind, OpenDialog};
use tandem_core::trail::Target;
use tandem_core::{Action, NodeRef};

use crate::trail::Refs;

/// A first word that commits. Matched against the name's first word.
const VERBS: [&str; 24] = [
    "send",
    "post",
    "publish",
    "reply",
    "comment",
    "tweet",
    "submit",
    "confirm",
    "delete",
    "remove",
    "erase",
    "destroy",
    "discard",
    "unsubscribe",
    "deactivate",
    "transfer",
    "book",
    "reserve",
    "merge",
    "create",
    "approve",
    "withdraw",
    "invite",
    "subscribe",
];

/// A first word that spends money.
const PAYMENT_VERBS: [&str; 4] = ["pay", "buy", "purchase", "donate"];

/// Phrases anywhere in a name that commit.
const PHRASES: [&str; 11] = [
    "sign and send",
    "complete booking",
    "complete reservation",
    "cancel subscription",
    "cancel order",
    "cancel booking",
    "cancel reservation",
    "cancel membership",
    "close account",
    "delete account",
    "empty trash",
];

/// Phrases anywhere in a name that spend money.
const PAYMENT_PHRASES: [&str; 10] = [
    "order now",
    "place order",
    "place your order",
    "complete purchase",
    "complete order",
    "confirm and pay",
    "confirm purchase",
    "confirm order",
    "submit order",
    "start subscription",
];

/// Roles a commit is clicked on.
const CLICKABLE: [&str; 4] = ["button", "link", "menuitem", "menuitemradio"];

/// Words in a field's name that mark it as a place to write a message.
const COMPOSER: [&str; 10] = [
    "message", "reply", "comment", "post", "tweet", "chat", "compose", "write", "caption", "status",
];

/// Words in a confirm's message that mark it as a commit.
const DIALOG_WORDS: [&str; 9] = [
    "delete",
    "remove",
    "send",
    "permanently",
    "undone",
    "pay",
    "purchase",
    "unsubscribe",
    "discard",
];

/// An action that cannot be undone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Commit {
    /// The action in a few words, such as `click "Send"`.
    pub(crate) what: String,
    /// It spends money.
    pub(crate) payment: bool,
}

/// What the agent was shown on a tab, to judge an action by.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Seen<'a> {
    /// Every ref the agent was shown, with its role and name.
    pub(crate) refs: &'a Refs,
    /// The field the agent last typed in or clicked, where Enter lands.
    pub(crate) focused: Option<&'a NodeRef>,
    /// The JavaScript dialog the page left open.
    pub(crate) dialog: Option<&'a OpenDialog>,
    /// The control under the point of a click at a point, as the engine named it.
    pub(crate) at_point: Option<&'a Target>,
}

/// The commit `action` makes, if it makes one.
pub(crate) fn commit(action: &Action, seen: Seen<'_>) -> Option<Commit> {
    match action {
        Action::Click { target, .. } => click(&seen.refs.get(target)?.target),
        Action::ClickAt { .. } => click(seen.at_point?),
        Action::Type {
            target,
            submit: true,
            ..
        } => enter(Some(target), seen),
        Action::PressKey { key, target } if is_send_key(key) => enter(target.as_ref(), seen),
        Action::HandleDialog { accept: true, .. } => dialog(seen.dialog?),
        _ => None,
    }
}

/// A click on a button or link whose name commits.
fn click(target: &Target) -> Option<Commit> {
    if !CLICKABLE.contains(&target.role.as_str()) {
        return None;
    }
    let name = target.name.trim();
    let payment = named(name, &PAYMENT_VERBS, &PAYMENT_PHRASES);
    if !payment && !named(name, &VERBS, &PHRASES) {
        return None;
    }
    Some(Commit {
        what: format!("click {:?}", clip(name)),
        payment,
    })
}

/// Enter in a field for writing a message sends it.
fn enter(target: Option<&NodeRef>, seen: Seen<'_>) -> Option<Commit> {
    let known = seen.refs.get(target.or(seen.focused)?)?;
    let name = known.target.name.trim();
    let words = words(name);
    if words.iter().any(|w| w == "search") || !words.iter().any(|w| COMPOSER.contains(&w.as_str()))
    {
        return None;
    }
    Some(Commit {
        what: format!("press Enter in {:?}", clip(name)),
        payment: false,
    })
}

/// Accepting a `confirm` whose message speaks of a commit.
fn dialog(open: &OpenDialog) -> Option<Commit> {
    if open.kind != DialogKind::Confirm {
        return None;
    }
    let words = words(&open.message);
    if !words.iter().any(|w| DIALOG_WORDS.contains(&w.as_str())) {
        return None;
    }
    let payment = words
        .iter()
        .any(|w| matches!(w.as_str(), "pay" | "purchase"));
    Some(Commit {
        what: format!("accept {:?}", clip(open.message.trim())),
        payment,
    })
}

/// True for Enter, or Command or Control with Enter. Shift+Enter makes a new line.
fn is_send_key(key: &str) -> bool {
    let parts: Vec<String> = key.split('+').map(|p| p.trim().to_lowercase()).collect();
    let Some((last, held)) = parts.split_last() else {
        return false;
    };
    matches!(last.as_str(), "enter" | "return") && !held.iter().any(|m| m == "shift")
}

/// True when `name` starts with one of `verbs`, or holds one of `phrases`.
fn named(name: &str, verbs: &[&str], phrases: &[&str]) -> bool {
    let words = words(name);
    if words.first().is_some_and(|w| verbs.contains(&w.as_str())) {
        return true;
    }
    let joined = format!(" {} ", words.join(" "));
    phrases.iter().any(|p| joined.contains(&format!(" {p} ")))
}

/// The lowercase words of `text`.
fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// At most 60 characters of `text`, on one line.
fn clip(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= 60 {
        return line;
    }
    let mut cut: String = line.chars().take(59).collect();
    cut.push('…');
    cut
}

#[cfg(test)]
mod tests {
    use tandem_core::SnapshotNode;
    use tandem_core::action::MouseButton;

    use super::*;

    fn refs(nodes: &[(&str, &str, &str)]) -> Refs {
        let nodes: Vec<SnapshotNode> = nodes
            .iter()
            .map(|(r, role, name)| SnapshotNode {
                node_ref: Some(NodeRef::from(*r)),
                role: (*role).into(),
                name: (*name).into(),
                states: Vec::new(),
                value: None,
                url: None,
                options: Vec::new(),
                children: Vec::new(),
            })
            .collect();
        let mut refs = Refs::default();
        refs.learn(&nodes);
        refs
    }

    fn seen(refs: &Refs) -> Seen<'_> {
        Seen {
            refs,
            focused: None,
            dialog: None,
            at_point: None,
        }
    }

    fn click_on(r: &str) -> Action {
        Action::Click {
            target: NodeRef::from(r),
            button: MouseButton::Left,
            count: 1,
            modifiers: Vec::new(),
        }
    }

    #[test]
    fn buttons_that_commit_are_held() {
        let refs = refs(&[
            ("e1", "button", "Send"),
            ("e2", "button", "Delete draft"),
            ("e3", "link", "Post comment"),
            ("e4", "button", "Create repository"),
            ("e5", "menuitem", "Cancel subscription"),
            ("e6", "button", "Complete booking"),
            ("e7", "button", "Complete reservation"),
        ]);
        for r in ["e1", "e2", "e3", "e4", "e5", "e6", "e7"] {
            let found = commit(&click_on(r), seen(&refs));
            assert!(found.is_some_and(|c| !c.payment), "{r}");
        }
        assert_eq!(
            commit(&click_on("e1"), seen(&refs)).unwrap().what,
            "click \"Send\""
        );
    }

    #[test]
    fn payments_are_marked() {
        let refs = refs(&[
            ("e1", "button", "Place order"),
            ("e2", "button", "Pay £24.00"),
            ("e3", "button", "Buy now"),
        ]);
        for r in ["e1", "e2", "e3"] {
            assert!(commit(&click_on(r), seen(&refs)).unwrap().payment, "{r}");
        }
    }

    #[test]
    fn ordinary_clicks_go_ahead() {
        let refs = refs(&[
            ("e1", "button", "Next"),
            ("e2", "link", "Posted 3 hours ago"),
            ("e3", "button", "Cancel"),
            ("e4", "textbox", "Send to"),
            ("e5", "button", "Add to cart"),
            ("e6", "link", "Orders"),
            ("e7", "button", "Sign in"),
            ("e8", "link", "Order history"),
        ]);
        for r in ["e1", "e2", "e3", "e4", "e5", "e6", "e7", "e8", "e99"] {
            assert_eq!(commit(&click_on(r), seen(&refs)), None, "{r}");
        }
    }

    #[test]
    fn enter_in_a_message_box_sends() {
        let refs = refs(&[
            ("e1", "textbox", "Message #general"),
            ("e2", "searchbox", "Search messages"),
            ("e3", "textbox", "Email address"),
        ]);
        let typed = |r: &str| Action::Type {
            target: NodeRef::from(r),
            text: "hi".into(),
            mode: tandem_core::action::TypeMode::Replace,
            submit: true,
        };
        assert!(commit(&typed("e1"), seen(&refs)).is_some());
        assert_eq!(commit(&typed("e2"), seen(&refs)), None);
        assert_eq!(commit(&typed("e3"), seen(&refs)), None);

        // Enter with no ref lands in the field the agent last typed in.
        let focused = NodeRef::from("e1");
        let at_focus = Seen {
            focused: Some(&focused),
            ..seen(&refs)
        };
        let key = |k: &str| Action::PressKey {
            key: k.into(),
            target: None,
        };
        assert!(commit(&key("Enter"), at_focus).is_some());
        assert!(commit(&key("Meta+Enter"), at_focus).is_some());
        assert_eq!(commit(&key("Shift+Enter"), at_focus), None);
        assert_eq!(commit(&key("Tab"), at_focus), None);
        assert_eq!(commit(&key("Enter"), seen(&refs)), None);
    }

    #[test]
    fn accepting_a_confirm_that_deletes_is_held() {
        let refs = Refs::default();
        let open = |kind, message: &str| OpenDialog {
            kind,
            message: message.into(),
            default_text: None,
        };
        let accept = Action::HandleDialog {
            accept: true,
            text: None,
        };
        let deletes = open(DialogKind::Confirm, "Delete Vega? This cannot be undone.");
        let with = |d| Seen {
            dialog: Some(d),
            ..seen(&refs)
        };
        assert!(commit(&accept, with(&deletes)).is_some());
        let leave = open(DialogKind::Confirm, "Leave this page?");
        assert_eq!(commit(&accept, with(&leave)), None);
        let alert = open(DialogKind::Alert, "Deleted");
        assert_eq!(commit(&accept, with(&alert)), None);
        let decline = Action::HandleDialog {
            accept: false,
            text: None,
        };
        assert_eq!(commit(&decline, with(&deletes)), None);
    }

    #[test]
    fn a_click_at_a_point_is_judged_by_what_is_under_it() {
        let refs = Refs::default();
        let at = Action::ClickAt {
            x: 812,
            y: 440,
            button: MouseButton::Left,
            count: 1,
            modifiers: Vec::new(),
        };
        let send = Target::new("button", "Send");
        let under = |t| Seen {
            at_point: Some(t),
            ..seen(&refs)
        };
        assert_eq!(commit(&at, under(&send)).unwrap().what, "click \"Send\"");
        assert_eq!(commit(&at, under(&Target::new("link", "Inbox"))), None);
        // Nothing named under the point, as on a canvas: the click goes ahead.
        assert_eq!(commit(&at, seen(&refs)), None);
    }

    #[test]
    fn long_names_are_clipped() {
        let long = "Send ".repeat(30);
        assert!(clip(&long).chars().count() <= 60);
        assert!(clip(&long).ends_with('…'));
    }
}
