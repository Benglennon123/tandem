//! What FedCM's prompts say, and what each of their answers means. Pure.
#![cfg_attr(not(all(feature = "cef", target_os = "macos")), allow(dead_code))]

use super::wire::{Accounts, Answer, Notice};
use crate::site::{Copy, Row};

/// A prompt for one FedCM event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Choices {
    /// The title, message and buttons.
    pub copy: Copy,
    /// One row per account, then a row per identity provider that lets the human
    /// sign in to another account.
    pub rows: Vec<Row>,
    /// What choosing each row means, in the order of `rows`.
    pub answers: Vec<Answer>,
    /// What the accept button means. A chooser has no accept button: its rows are
    /// the answers.
    pub accept: Answer,
}

/// The one identity provider every account comes from, if there is one.
fn only_idp(accounts: &Accounts) -> Option<&str> {
    let mut names = accounts.idps.iter().map(|idp| idp.name.as_str());
    let first = names.next()?;
    names.all(|name| name == first).then_some(first)
}

/// The account chooser.
pub(super) fn accounts(accounts: &Accounts) -> Choices {
    let only = only_idp(accounts);
    let title = match only {
        Some(idp) => format!("Sign in to {} with {idp}", accounts.rp),
        None => format!("Sign in to {}", accounts.rp),
    };
    let message = if accounts.disclosure {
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
        });
        answers.push(Answer::Login(i));
    }
    Choices {
        copy: Copy {
            reason: title.clone(),
            title,
            message,
            fields: Vec::new(),
            accept: String::new(),
            decline: Some("Cancel".to_owned()),
        },
        rows,
        answers,
        accept: Answer::Dismiss,
    }
}

/// The identity provider says the human is signed in but sent no account.
pub(super) fn failure(notice: &Notice) -> Choices {
    let title = format!("Sign in to {} with {}", notice.rp, notice.idp);
    Choices {
        copy: Copy {
            reason: title.clone(),
            title,
            message: format!("Sign in to {} to continue.", notice.idp),
            fields: Vec::new(),
            accept: "Continue".to_owned(),
            decline: Some("Cancel".to_owned()),
        },
        rows: Vec::new(),
        answers: Vec::new(),
        accept: Answer::Login(0),
    }
}

/// The sign-in failed.
pub(super) fn error(notice: &Notice) -> Choices {
    let title = format!("Couldn't sign in to {} with {}", notice.rp, notice.idp);
    Choices {
        copy: Copy {
            reason: title.clone(),
            title,
            message: "Try again, or use another way to sign in.".to_owned(),
            fields: Vec::new(),
            accept: "OK".to_owned(),
            decline: None,
        },
        rows: Vec::new(),
        answers: Vec::new(),
        accept: Answer::Dismiss,
    }
}

#[cfg(test)]
mod tests {
    use super::super::wire::{Account, Idp};
    use super::*;

    fn account(name: &str, email: &str, idp: &str) -> Account {
        Account {
            name: name.into(),
            email: email.into(),
            idp: idp.into(),
        }
    }

    fn idp(name: &str, add_account: bool) -> Idp {
        Idp {
            name: name.into(),
            add_account,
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
    fn one_provider_names_it_in_the_title_and_lists_its_accounts() {
        let choices = accounts(&request(
            vec![
                account("Ada", "ada@idp.example", "idp.example"),
                account("Bea", "bea@idp.example", "idp.example"),
            ],
            vec![idp("idp.example", true)],
            false,
        ));
        assert_eq!(choices.copy.title, "Sign in to rp.example with idp.example");
        assert_eq!(choices.copy.message, "");
        assert_eq!(choices.copy.accept, "");
        assert_eq!(choices.copy.decline.as_deref(), Some("Cancel"));
        assert_eq!(
            choices.rows,
            vec![
                Row {
                    name: "Ada".into(),
                    detail: "ada@idp.example".into()
                },
                Row {
                    name: "Bea".into(),
                    detail: "bea@idp.example".into()
                },
                Row {
                    name: "Use another account".into(),
                    detail: String::new()
                },
            ]
        );
        assert_eq!(
            choices.answers,
            vec![Answer::Account(0), Answer::Account(1), Answer::Login(0)]
        );
        assert_eq!(choices.accept, Answer::Dismiss);
    }

    #[test]
    fn a_sign_up_says_what_the_site_gets() {
        let choices = accounts(&request(
            vec![account("Ada", "ada@idp.example", "idp.example")],
            vec![idp("idp.example", false)],
            true,
        ));
        assert_eq!(
            choices.copy.message,
            "idp.example will share your name, email address and profile picture with this site."
        );
        assert_eq!(choices.answers, vec![Answer::Account(0)]);
    }

    #[test]
    fn several_providers_name_each_account_s_provider() {
        let choices = accounts(&request(
            vec![
                account("Ada", "ada@one.example", "one.example"),
                account("Ada", "ada@two.example", "two.example"),
            ],
            vec![idp("one.example", false), idp("two.example", true)],
            false,
        ));
        assert_eq!(choices.copy.title, "Sign in to rp.example");
        assert_eq!(choices.rows[1].detail, "ada@two.example with two.example");
        assert_eq!(choices.rows[2].name, "Use another two.example account");
        assert_eq!(choices.answers[2], Answer::Login(1));
    }

    #[test]
    fn notices_continue_or_close() {
        let notice = Notice {
            request: 1,
            rp: "rp.example".into(),
            idp: "idp.example".into(),
        };
        let failure = failure(&notice);
        assert_eq!(failure.copy.accept, "Continue");
        assert_eq!(failure.accept, Answer::Login(0));
        let error = error(&notice);
        assert_eq!(error.copy.decline, None);
        assert_eq!(error.accept, Answer::Dismiss);
    }

    #[test]
    fn copy_keeps_the_brand_voice() {
        let notice = Notice {
            request: 1,
            rp: "rp.example".into(),
            idp: "idp.example".into(),
        };
        let all = [
            accounts(&request(
                vec![account("Ada", "ada@idp.example", "idp.example")],
                vec![idp("idp.example", true)],
                true,
            )),
            failure(&notice),
            error(&notice),
        ];
        for choices in all {
            let text = format!("{} {}", choices.copy.title, choices.copy.message);
            assert!(!text.contains('!'), "{text}");
        }
    }
}
