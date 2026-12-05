//! What an approval ask says, what each button answers, and how the answer reads
//! in the steps afterwards. See ADR 0037 and ADR 0058.
//!
//! When an agent tries something that cannot be undone, or page JavaScript on a new
//! site, its tab waits in `AwaitingApproval`. The agent panel asks the human in its
//! steps, or a card over the page does while the panel is folded. The default button
//! allows it only this once, and a payment gets no other way to allow it.

mod flow;

pub use flow::{Placed, flow};

use tandem_core::{Answer, Ask, AskKind};

/// What an ask says, in the agent panel or on the card over the page.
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
fn answer(ask: &Ask, accept: bool, also: bool) -> Answer {
    match (accept, also, ask.kind) {
        (true, _, _) => Answer::Once,
        (false, true, AskKind::Commit) => Answer::Site,
        (false, true, AskKind::Script) => Answer::Always,
        (false, false, _) => Answer::Deny,
    }
}

/// The buttons in the order the panel shows them, with the choice each makes:
/// the default first, then the quieter allow, then decline.
#[must_use]
pub fn panel_buttons(copy: &ApprovalCopy) -> Vec<(&'static str, Choice)> {
    let mut out = vec![(copy.accept, Choice::Accept)];
    if let Some(also) = copy.also {
        out.push((also, Choice::Also));
    }
    out.push((copy.decline, Choice::Decline));
    out
}

/// Which button the human pressed, wherever the ask showed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Choice {
    /// The default, which allows it once.
    Accept,
    /// The quieter, wider allow.
    Also,
    /// Don't allow.
    Decline,
}

impl Choice {
    /// The answer this choice gives `ask`.
    #[must_use]
    pub fn answer(self, ask: &Ask) -> Answer {
        answer(ask, self == Self::Accept, self == Self::Also)
    }
}

/// The step that says what the human chose, in their words, such as
/// `you allowed: click "Send"`.
#[must_use]
pub fn answered(ask: &Ask, answer: Answer) -> String {
    match answer {
        Answer::Once => format!("you allowed: {}", ask.what),
        Answer::Site => "you allowed it on this site".to_owned(),
        Answer::Always => format!("you always allow scripts on {}", ask.site),
        Answer::Deny => "you didn't allow it".to_owned(),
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
    fn the_panel_offers_the_default_first_and_a_payment_no_site_allow() {
        let words = |ask: &Ask| -> Vec<&str> {
            panel_buttons(&copy(ask))
                .into_iter()
                .map(|(w, _)| w)
                .collect()
        };
        assert_eq!(
            words(&ask(AskKind::Commit, false)),
            ["Allow", "Allow on this site", "Don't allow"]
        );
        assert_eq!(words(&ask(AskKind::Commit, true)), ["Allow", "Don't allow"]);
        for kind in [AskKind::Commit, AskKind::Script] {
            for payment in [false, true] {
                let ask = ask(kind, payment);
                for (_, choice) in panel_buttons(&copy(&ask)) {
                    assert!(ask.answers().contains(&choice.answer(&ask)));
                }
            }
        }
    }

    #[test]
    fn an_answer_reads_in_the_humans_words() {
        let commit = ask(AskKind::Commit, false);
        assert_eq!(
            answered(&commit, Answer::Once),
            "you allowed: click \"Send\""
        );
        assert_eq!(
            answered(&commit, Answer::Site),
            "you allowed it on this site"
        );
        assert_eq!(answered(&commit, Answer::Deny), "you didn't allow it");
        assert_eq!(
            answered(&ask(AskKind::Script, false), Answer::Always),
            "you always allow scripts on mail.example"
        );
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
