//! What the approval card says, and what each button answers. See ADR 0037.
//!
//! When an agent tries something that cannot be undone, or page JavaScript on a new
//! site, its tab waits in `AwaitingApproval`. A card over the page asks the human.
//! The default button allows it only this once, and a payment gets no other way to
//! allow it.

use tandem_core::{Answer, Ask, AskKind};

/// The approval card's words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalCopy {
    /// The question, such as `Click "Send"?`.
    pub title: String,
    /// One or two calm lines under it.
    pub message: String,
    /// The default button. Allows it once.
    pub accept: &'static str,
    /// The quieter way to allow it more widely, if the ask offers one.
    pub also: Option<&'static str>,
    /// The button that refuses.
    pub decline: &'static str,
}

/// The card for `ask`.
#[must_use]
pub fn copy(ask: &Ask) -> ApprovalCopy {
    match ask.kind {
        AskKind::Commit => ApprovalCopy {
            title: format!("{}?", capitalized(&ask.what)),
            message: if ask.payment {
                format!(
                    "On {}. This spends money, so you are asked every time.",
                    ask.site
                )
            } else {
                format!("On {}. This can't be undone.", ask.site)
            },
            accept: "Allow",
            also: (!ask.payment).then_some("Allow on this site"),
            decline: "Don't allow",
        },
        AskKind::Script => ApprovalCopy {
            title: format!("Run a script on {}?", ask.site),
            message: "A script can read anything this page shows and act as you.".to_owned(),
            accept: "Allow once",
            also: Some("Always allow"),
            decline: "Don't allow",
        },
    }
}

/// The answer each button gives: the default, the quieter one, then decline.
#[must_use]
pub fn answer(ask: &Ask, accept: bool, also: bool) -> Answer {
    match (accept, also, ask.kind) {
        (true, _, _) => Answer::Once,
        (false, true, AskKind::Commit) => Answer::Site,
        (false, true, AskKind::Script) => Answer::Always,
        (false, false, _) => Answer::Deny,
    }
}

/// `text` with its first letter in capitals, for a sentence case title.
fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(kind: AskKind, payment: bool) -> Ask {
        Ask {
            kind,
            what: "click \"Send\"".into(),
            site: "mail.example".into(),
            payment,
        }
    }

    #[test]
    fn a_commit_asks_in_sentence_case() {
        let copy = copy(&ask(AskKind::Commit, false));
        assert_eq!(copy.title, "Click \"Send\"?");
        assert_eq!(copy.message, "On mail.example. This can't be undone.");
        assert_eq!(copy.also, Some("Allow on this site"));
    }

    #[test]
    fn a_payment_has_no_site_wide_allow() {
        let ask = ask(AskKind::Commit, true);
        assert_eq!(copy(&ask).also, None);
        assert!(copy(&ask).message.contains("spends money"));
    }

    #[test]
    fn every_button_gives_an_answer_the_ask_offers() {
        for kind in [AskKind::Commit, AskKind::Script] {
            for payment in [false, true] {
                let ask = ask(kind, payment);
                let card = copy(&ask);
                let mut buttons = vec![(true, false), (false, false)];
                if card.also.is_some() {
                    buttons.push((false, true));
                }
                for (accept, also) in buttons {
                    let given = answer(&ask, accept, also);
                    assert!(ask.answers().contains(&given), "{ask:?} {given:?}");
                }
            }
        }
    }

    #[test]
    fn copy_is_calm() {
        for kind in [AskKind::Commit, AskKind::Script] {
            let card = copy(&ask(kind, false));
            for line in [card.title.as_str(), card.message.as_str()] {
                assert!(!line.contains('!'), "{line}");
            }
        }
    }
}
