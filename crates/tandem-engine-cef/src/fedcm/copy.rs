//! What FedCM's prompts say, and what each of their answers means. Pure.
#![cfg_attr(not(all(feature = "cef", target_os = "macos")), allow(dead_code))]

use std::sync::Arc;

use base64::Engine as _;

use super::wire::{Accounts, Answer, Notice};
use crate::site::{Copy, Row};

/// A prompt for one FedCM event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Choices {
    /// The title, the line under it, and the buttons.
    pub copy: Copy,
    /// The identity provider's icon, beside the title.
    pub icon: Option<Arc<[u8]>>,
    /// One row per account, then a row per identity provider that lets the human
    /// sign in to another account.
    pub rows: Vec<Row>,
    /// A quiet line under the rows, such as what the site will get.
    pub note: String,
    /// What choosing each row means, in the order of `rows`.
    pub answers: Vec<Answer>,
    /// What the accept button means.
    pub accept: Answer,
}

/// The one identity provider every account comes from, if there is one.
fn only_idp(accounts: &Accounts) -> Option<&str> {
    let mut names = accounts.idps.iter().map(|idp| idp.name.as_str());
    let first = names.next()?;
    names.all(|name| name == first).then_some(first)
}

/// Image bytes from base64, or `None` when empty or not base64.
fn picture(base64: &str) -> Option<Arc<[u8]>> {
    if base64.is_empty() {
        return None;
    }
    base64::engine::general_purpose::STANDARD
        .decode(base64)
        .ok()
        .map(Arc::from)
}

/// The account chooser.
pub(super) fn accounts(accounts: &Accounts) -> Choices {
    let only = only_idp(accounts);
    let note = if accounts.disclosure {
        let who = only.unwrap_or("The account's provider");
        format!("{who} will share your name, email address and profile picture with this site.")
    } else {
        String::new()
    };
    let mut rows = Vec::new();
    let mut answers = Vec::new();
    for (i, account) in accounts.accounts.iter().enumerate() {
        let detail = if only.is_some() || account.email.is_empty() {
            account.email.clone()
        } else {
            format!("{} with {}", account.email, account.idp)
        };
        rows.push(Row {
            name: account.name.clone(),
            detail,
            picture: picture(&account.picture),
            more: false,
        });
        answers.push(Answer::Account(i));
    }
    for (i, idp) in accounts.idps.iter().enumerate() {
        if !idp.add_account {
            continue;
        }
        let name = if only.is_some() {
            "Use another account".to_owned()
        } else {
            format!("Use another {} account", idp.name)
        };
        rows.push(Row {
            name,
            detail: String::new(),
            picture: None,
            more: true,
        });
        answers.push(Answer::Login(i));
    }
    // One account gets a button to continue with it, as Chrome has. With more, the
    // rows are the answers.
    let (accept, accept_answer) = match accounts.accounts.as_slice() {
        [account] => {
            let name = if account.given_name.is_empty() {
                &account.name
            } else {
                &account.given_name
            };
            (format!("Continue as {name}"), Answer::Account(0))
        }
        _ => (String::new(), Answer::Dismiss),
    };
    let title = format!("Sign in to {}", accounts.rp);
    Choices {
        copy: Copy {
            reason: title.clone(),
            title,
            message: only.map(|idp| format!("with {idp}")).unwrap_or_default(),
            fields: Vec::new(),
            accept,
            decline: None,
        },
        icon: only
            .and_then(|_| accounts.idps.first())
            .and_then(|idp| picture(&idp.icon)),
        rows,
        note,
        answers,
        accept: accept_answer,
    }
}

/// A notice with no rows: what it says, and what accepting it means.
fn notice(copy: Copy, accept: Answer) -> Choices {
    Choices {
        copy,
        icon: None,
        rows: Vec::new(),
        note: String::new(),
        answers: Vec::new(),
        accept,
    }
}

/// The identity provider says the human is signed in but sent no account.
pub(super) fn failure(notice_of: &Notice) -> Choices {
    let title = format!("Sign in to {} with {}", notice_of.rp, notice_of.idp);
    notice(
        Copy {
            reason: title.clone(),
            title,
            message: format!("Sign in to {} to continue.", notice_of.idp),
            fields: Vec::new(),
            accept: "Continue".to_owned(),
            decline: Some("Cancel".to_owned()),
        },
        Answer::Login(0),
    )
}

/// The sign-in failed.
pub(super) fn error(notice_of: &Notice) -> Choices {
    let title = format!(
        "Couldn't sign in to {} with {}",
        notice_of.rp, notice_of.idp
    );
    notice(
        Copy {
            reason: title.clone(),
            title,
            message: "Try again, or use another way to sign in.".to_owned(),
            fields: Vec::new(),
            accept: "OK".to_owned(),
            decline: None,
        },
        Answer::Dismiss,
    )
}

#[cfg(test)]
mod tests {
    use super::super::wire::{Account, Idp};
    use super::*;

    fn account(name: &str, given: &str, email: &str, idp: &str) -> Account {
        Account {
            name: name.into(),
            email: email.into(),
            idp: idp.into(),
            given_name: given.into(),
            picture: String::new(),
        }
    }

    fn idp(name: &str, add_account: bool) -> Idp {
        Idp {
            name: name.into(),
            add_account,
            icon: String::new(),
        }
    }

    fn request(accounts: Vec<Account>, idps: Vec<Idp>, disclosure: bool) -> Accounts {
        Accounts {
            request: 1,
            rp: "rp.example".into(),
            active: false,
            disclosure,
            accounts,
            idps,
        }
    }

    #[test]
    fn several_accounts_from_one_provider_are_the_answers() {
        let choices = accounts(&request(
            vec![
                account("Ada Lovelace", "Ada", "ada@idp.example", "idp.example"),
                account("Bea Example", "Bea", "bea@idp.example", "idp.example"),
            ],
            vec![idp("idp.example", true)],
            false,
        ));
        assert_eq!(choices.copy.title, "Sign in to rp.example");
        assert_eq!(choices.copy.message, "with idp.example");
        assert_eq!(choices.copy.accept, "");
        assert_eq!(choices.copy.decline, None);
        assert_eq!(choices.note, "");
        let names: Vec<_> = choices.rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(
            names,
            ["Ada Lovelace", "Bea Example", "Use another account"]
        );
        assert_eq!(choices.rows[1].detail, "bea@idp.example");
        assert!(!choices.rows[0].more && choices.rows[2].more);
        assert_eq!(
            choices.answers,
            vec![Answer::Account(0), Answer::Account(1), Answer::Login(0)]
        );
        assert_eq!(choices.accept, Answer::Dismiss);
    }

    #[test]
    fn one_account_continues_by_its_first_name() {
        let choices = accounts(&request(
            vec![account(
                "Ada Lovelace",
                "Ada",
                "ada@idp.example",
                "idp.example",
            )],
            vec![idp("idp.example", false)],
            true,
        ));
        assert_eq!(choices.copy.accept, "Continue as Ada");
        assert_eq!(choices.accept, Answer::Account(0));
        assert_eq!(
            choices.note,
            "idp.example will share your name, email address and profile picture with this site."
        );
        let nameless = accounts(&request(
            vec![account(
                "Ada Lovelace",
                "",
                "ada@idp.example",
                "idp.example",
            )],
            vec![idp("idp.example", false)],
            false,
        ));
        assert_eq!(nameless.copy.accept, "Continue as Ada Lovelace");
    }

    #[test]
    fn several_providers_name_each_account_s_provider() {
        let choices = accounts(&request(
            vec![
                account("Ada", "", "ada@one.example", "one.example"),
                account("Ada", "", "ada@two.example", "two.example"),
            ],
            vec![idp("one.example", false), idp("two.example", true)],
            false,
        ));
        assert_eq!(choices.copy.title, "Sign in to rp.example");
        assert_eq!(choices.copy.message, "");
        assert_eq!(choices.rows[1].detail, "ada@two.example with two.example");
        assert_eq!(choices.rows[2].name, "Use another two.example account");
        assert_eq!(choices.answers[2], Answer::Login(1));
    }

    #[test]
    fn pictures_and_icons_decode_from_base64() {
        let mut ada = account("Ada", "", "ada@idp.example", "idp.example");
        ada.picture = "AQID".into();
        let mut provider = idp("idp.example", false);
        provider.icon = "BAU=".into();
        let choices = accounts(&request(vec![ada], vec![provider], false));
        assert_eq!(choices.rows[0].picture.as_deref(), Some(&[1u8, 2, 3][..]));
        assert_eq!(choices.icon.as_deref(), Some(&[4u8, 5][..]));
        assert_eq!(picture("not base64!"), None);
        assert_eq!(picture(""), None);
    }

    #[test]
    fn notices_continue_or_close() {
        let notice_of = Notice {
            request: 1,
            rp: "rp.example".into(),
            idp: "idp.example".into(),
        };
        let failure = failure(&notice_of);
        assert_eq!(failure.copy.accept, "Continue");
        assert_eq!(failure.accept, Answer::Login(0));
        assert!(failure.rows.is_empty());
        let error = error(&notice_of);
        assert_eq!(error.copy.decline, None);
        assert_eq!(error.accept, Answer::Dismiss);
    }

    #[test]
    fn copy_keeps_the_brand_voice() {
        let notice_of = Notice {
            request: 1,
            rp: "rp.example".into(),
            idp: "idp.example".into(),
        };
        let all = [
            accounts(&request(
                vec![account("Ada", "Ada", "ada@idp.example", "idp.example")],
                vec![idp("idp.example", true)],
                true,
            )),
            failure(&notice_of),
            error(&notice_of),
        ];
        for choices in all {
            let text = format!(
                "{} {} {} {}",
                choices.copy.title, choices.copy.message, choices.copy.accept, choices.note
            );
            assert!(!text.contains('!'), "{text}");
        }
    }
}
