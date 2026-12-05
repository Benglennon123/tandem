//! Whether an agent's page looks signed in, for usage telemetry.
//!
//! The page's cookies are read through its own DevTools and judged here, on the Mac.
//! Only the yes or no leaves this module. The site, the cookies' names and their
//! values never do, and are never logged.
//!
//! A cookie looks like a sign-in when its name says session, auth, token, login and
//! the like, and it is not an analytics or consent cookie. It is a guess: a site can
//! keep a session under any name, so read the answer as a trend, not a fact.

use serde_json::{Value, json};

/// Words in a cookie's name that point to a signed-in session.
const SESSION_WORDS: [&str; 12] = [
    "session", "sess", "sid", "auth", "token", "login", "logged", "sso", "jwt", "remember", "user",
    "account",
];

/// Name prefixes of analytics, ad and consent cookies, which say nothing about a
/// session even when they hold one of the words above.
const NOT_SESSION: [&str; 14] = [
    "_ga",
    "_gid",
    "_gcl",
    "_fb",
    "__utm",
    "_hj",
    "ajs_",
    "amplitude",
    "mp_",
    "_uet",
    "optanon",
    "cookieconsent",
    "__cf_bm",
    "_dd_s",
];

/// The `Network.getCookies` parameters: the cookies the page's own URL would send.
pub(crate) fn params() -> Value {
    json!({})
}

/// True when a `Network.getCookies` reply holds a cookie that looks like a sign-in.
pub(crate) fn looks_signed_in(reply: &Value) -> bool {
    let Some(cookies) = reply.get("cookies").and_then(Value::as_array) else {
        return false;
    };
    cookies.iter().any(|c| {
        let name = c
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        let has_value = c
            .get("value")
            .and_then(Value::as_str)
            .is_some_and(|v| !v.is_empty());
        has_value
            && !NOT_SESSION.iter().any(|p| name.starts_with(p))
            && SESSION_WORDS.iter().any(|w| name.contains(w))
    })
}

#[cfg(all(feature = "cef", target_os = "macos"))]
mod run {
    use tandem_engine::EngineError;

    use super::super::page::AgentPage;

    impl AgentPage {
        /// Whether the page looks signed in, from its cookies. See the module doc.
        pub(crate) async fn looks_signed_in(&mut self) -> Result<bool, EngineError> {
            let devtools = self.devtools().await?;
            let reply = devtools.call("Network.getCookies", super::params()).await?;
            Ok(super::looks_signed_in(&reply))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(names: &[(&str, &str)]) -> Value {
        let cookies: Vec<Value> = names
            .iter()
            .map(|(n, v)| json!({ "name": n, "value": v, "domain": "a.test" }))
            .collect();
        json!({ "cookies": cookies })
    }

    #[test]
    fn a_session_cookie_reads_as_signed_in() {
        assert!(looks_signed_in(&reply(&[("SESSIONID", "x")])));
        assert!(looks_signed_in(&reply(&[
            ("_ga", "1"),
            ("auth_token", "x")
        ])));
        assert!(looks_signed_in(&reply(&[
            ("li_at", "x"),
            ("JSESSIONID", "y")
        ])));
    }

    #[test]
    fn analytics_consent_and_empty_cookies_do_not() {
        assert!(!looks_signed_in(&reply(&[])));
        assert!(!looks_signed_in(&reply(&[("_ga", "1"), ("_gid", "2")])));
        assert!(!looks_signed_in(&reply(&[("ajs_user_id", "x")])));
        assert!(!looks_signed_in(&reply(&[("session", "")])));
        assert!(!looks_signed_in(&json!({})));
    }
}
