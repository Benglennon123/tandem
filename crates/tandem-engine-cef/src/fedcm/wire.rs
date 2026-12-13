//! The `Tandem.*` FedCM messages CEF patch 0016 answers, built and read here. Pure,
//! so its tests run without CEF.
#![cfg_attr(not(all(feature = "cef", target_os = "macos")), allow(dead_code))]

use serde::Deserialize;
use serde_json::{Value, json};

/// Turns FedCM's UI on or off in a tab.
const SET: &str = "Tandem.setFedCm";
/// Answers a FedCM prompt.
const ANSWER: &str = "Tandem.answerFedCm";
/// Names a popup as the one a request asked for. Sent on the popup's own browser.
const POPUP_SHOWN: &str = "Tandem.fedcmPopupShown";

/// How every FedCM event starts. Chromium writes a message's keys in order, so
/// `method` comes before `params`, and nothing a site chose comes before either.
const EVENT_START: &[u8] = br#"{"method":"Tandem.fedcm"#;

/// The longest event read. Account names and pictures come from the identity provider.
const MAX_EVENT: usize = 1024 * 1024;

fn call(id: i32, method: &str, params: Value) -> Vec<u8> {
    json!({ "id": id, "method": method, "params": params })
        .to_string()
        .into_bytes()
}

/// Turns FedCM's UI on or off.
pub(super) fn set(id: i32, enabled: bool) -> Vec<u8> {
    call(id, SET, json!({ "enabled": enabled }))
}

/// What the human chose on a FedCM prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Answer {
    /// The account at this index in [`Accounts::accounts`].
    Account(usize),
    /// Sign in to the identity provider at this index, in a popup.
    Login(usize),
    /// No sign-in.
    Dismiss,
}

/// Answers request `request`.
pub(super) fn answer(id: i32, request: i32, answer: Answer) -> Vec<u8> {
    let params = match answer {
        Answer::Account(i) => json!({ "request": request, "account": i }),
        Answer::Login(i) => json!({ "request": request, "login": i }),
        Answer::Dismiss => json!({ "request": request, "dismiss": true }),
    };
    call(id, ANSWER, params)
}

/// Tells request `request` that the browser this is sent on is its popup.
pub(super) fn popup_shown(id: i32, request: i32) -> Vec<u8> {
    call(id, POPUP_SHOWN, json!({ "request": request }))
}

/// One account the identity provider offers.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(super) struct Account {
    /// The name to show.
    pub name: String,
    /// The email or other identifier to show under it.
    pub email: String,
    /// The identity provider's name, such as `accounts.google.com`.
    pub idp: String,
    /// The first name, for "Continue as". May be empty.
    #[serde(rename = "givenName", default)]
    pub given_name: String,
    /// The profile picture, as base64 PNG. Empty for none.
    #[serde(default)]
    pub picture: String,
}

/// One identity provider in a request.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(super) struct Idp {
    /// Its name, such as `accounts.google.com`.
    pub name: String,
    /// It lets the human sign in to another account from the chooser.
    #[serde(rename = "addAccount")]
    pub add_account: bool,
    /// Its icon, as base64 PNG. Empty for none.
    #[serde(default)]
    pub icon: String,
}

/// A site asks the human to choose an account.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(super) struct Accounts {
    /// Names the request in answers.
    pub request: i32,
    /// The site asking, such as `example.com`.
    pub rp: String,
    /// The human pressed the site's sign-in button. Otherwise the site asked as the
    /// page loaded.
    pub active: bool,
    /// An account would sign up, so the site would get the human's name, email and
    /// picture for the first time.
    pub disclosure: bool,
    /// The accounts to choose from.
    pub accounts: Vec<Account>,
    /// The identity providers they come from.
    pub idps: Vec<Idp>,
}

/// A request that cannot go on as asked.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(super) struct Notice {
    /// Names the request in answers.
    pub request: i32,
    /// The site asking.
    pub rp: String,
    /// The identity provider.
    pub idp: String,
}

/// The identity provider wants a page of its own, in a popup.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(super) struct Popup {
    /// Names the request in [`popup_shown`].
    pub request: i32,
    /// The page to open.
    pub url: String,
}

#[derive(Deserialize)]
struct Closed {
    request: i32,
}

/// A FedCM event from CEF.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Event {
    /// Choose an account.
    Accounts(Accounts),
    /// The identity provider says the human is signed in, but sent no account.
    /// Continuing signs in there.
    Failure(Notice),
    /// The sign-in failed.
    Error(Notice),
    /// Open a popup.
    Popup(Popup),
    /// The request ended. Remove its prompt.
    Closed(i32),
}

/// Whether `message` may be a FedCM event, from its first bytes. Everything else on the
/// observer is skipped before parsing.
pub(super) fn is_event(message: &[u8]) -> bool {
    message.len() <= MAX_EVENT && message.starts_with(EVENT_START)
}

#[derive(Deserialize)]
struct Message {
    method: String,
    params: Value,
}

/// Reads a FedCM event. `None` for anything else.
pub(super) fn read(message: &[u8]) -> Option<Event> {
    if !is_event(message) {
        return None;
    }
    let Message { method, params } = serde_json::from_slice(message).ok()?;
    let event = match method.as_str() {
        "Tandem.fedcmAccounts" => Event::Accounts(serde_json::from_value(params).ok()?),
        "Tandem.fedcmFailure" => Event::Failure(serde_json::from_value(params).ok()?),
        "Tandem.fedcmError" => Event::Error(serde_json::from_value(params).ok()?),
        "Tandem.fedcmPopup" => Event::Popup(serde_json::from_value(params).ok()?),
        "Tandem.fedcmClosed" => {
            Event::Closed(serde_json::from_value::<Closed>(params).ok()?.request)
        }
        _ => return None,
    };
    Some(event)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(bytes: &[u8]) -> Value {
        serde_json::from_slice(bytes).unwrap()
    }

    #[test]
    fn calls_carry_their_method_and_params() {
        assert_eq!(
            parsed(&set(3, true)),
            json!({ "id": 3, "method": "Tandem.setFedCm", "params": { "enabled": true } })
        );
        assert_eq!(
            parsed(&answer(4, 7, Answer::Account(1)))["params"],
            json!({ "request": 7, "account": 1 })
        );
        assert_eq!(
            parsed(&answer(4, 7, Answer::Login(0)))["params"],
            json!({ "request": 7, "login": 0 })
        );
        assert_eq!(
            parsed(&answer(4, 7, Answer::Dismiss))["params"],
            json!({ "request": 7, "dismiss": true })
        );
        assert_eq!(
            parsed(&popup_shown(5, 7)),
            json!({ "id": 5, "method": "Tandem.fedcmPopupShown", "params": { "request": 7 } })
        );
    }

    #[test]
    fn reads_an_account_chooser_as_chromium_writes_it() {
        let message = br#"{"method":"Tandem.fedcmAccounts","params":{"accounts":[{"email":"a@example.com","givenName":"A","idp":"idp.example","name":"A B","picture":"iVBO"}],"active":false,"disclosure":true,"idps":[{"addAccount":true,"icon":"","name":"idp.example"}],"request":2,"rp":"rp.example"}}"#;
        assert_eq!(
            read(message),
            Some(Event::Accounts(Accounts {
                request: 2,
                rp: "rp.example".into(),
                active: false,
                disclosure: true,
                accounts: vec![Account {
                    name: "A B".into(),
                    email: "a@example.com".into(),
                    idp: "idp.example".into(),
                    given_name: "A".into(),
                    picture: "iVBO".into(),
                }],
                idps: vec![Idp {
                    name: "idp.example".into(),
                    add_account: true,
                    icon: String::new(),
                }],
            }))
        );
    }

    #[test]
    fn reads_the_other_events() {
        let notice = Notice {
            request: 1,
            rp: "rp.example".into(),
            idp: "idp.example".into(),
        };
        assert_eq!(
            read(br#"{"method":"Tandem.fedcmFailure","params":{"idp":"idp.example","request":1,"rp":"rp.example"}}"#),
            Some(Event::Failure(notice.clone()))
        );
        assert_eq!(
            read(br#"{"method":"Tandem.fedcmError","params":{"idp":"idp.example","request":1,"rp":"rp.example"}}"#),
            Some(Event::Error(notice))
        );
        assert_eq!(
            read(br#"{"method":"Tandem.fedcmPopup","params":{"request":1,"url":"https://idp.example/login"}}"#),
            Some(Event::Popup(Popup {
                request: 1,
                url: "https://idp.example/login".into(),
            }))
        );
        assert_eq!(
            read(br#"{"method":"Tandem.fedcmClosed","params":{"request":9}}"#),
            Some(Event::Closed(9))
        );
    }

    #[test]
    fn skips_everything_else() {
        assert!(!is_event(br#"{"id":1,"result":{}}"#));
        assert!(!is_event(
            br#"{"method":"Tandem.passwordSaveOffered","params":{}}"#
        ));
        assert_eq!(
            read(br#"{"method":"Tandem.fedcmUnknown","params":{}}"#),
            None
        );
        assert_eq!(
            read(br#"{"method":"Tandem.fedcmAccounts","params":{}}"#),
            None
        );
        let long = [br#"{"method":"Tandem.fedcm"#.as_slice(), &[b' '; MAX_EVENT]].concat();
        assert!(!is_event(&long));
    }
}
