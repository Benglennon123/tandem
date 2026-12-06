//! Addresses that look like they do something when loaded: sign out, buy,
//! delete, use up a one-time link. Pages loaded ahead skip them, from the
//! command bar (ADR 0054) and from links in a page (`TANDEM_LINK_AHEAD`).
//! Read from a path and query, never a host.

/// Words in a path or query that say a page does something when it loads.
pub const ACTION_WORDS: &[&str] = &[
    "logout",
    "logoff",
    "signout",
    "signoff",
    "delete",
    "remove",
    "unsubscribe",
    "cancel",
    "checkout",
    "purchase",
    "pay",
    "buy",
    "order",
    "confirm",
    "approve",
    "accept",
    "decline",
    "reset",
    "verify",
    "activate",
    "deactivate",
    "revoke",
    "disconnect",
    "send",
    "submit",
];

/// Word pairs that say the same, such as `log-out`.
pub const ACTION_PAIRS: &[(&str, &str)] = &[("log", "out"), ("sign", "out"), ("log", "off")];

/// Query keys that carry a one-time code. Loading such a page uses it up.
pub const ONE_TIME_KEYS: &[&str] = &["token", "code", "otp", "nonce", "ticket", "key", "sig"];

/// True when loading a page with this `path` and `query` may do something.
/// `query` is without its `?`.
#[must_use]
pub fn acts(path: &str, query: &str) -> bool {
    let path = path.to_lowercase();
    let query = query.to_lowercase();
    let words: Vec<&str> = path
        .split(|c: char| !c.is_ascii_alphanumeric())
        .chain(query.split(|c: char| !c.is_ascii_alphanumeric()))
        .filter(|w| !w.is_empty())
        .collect();
    let word = words.iter().any(|w| ACTION_WORDS.contains(w));
    let pair = words
        .windows(2)
        .any(|p| ACTION_PAIRS.contains(&(p[0], p[1])));
    let one_time = query
        .split('&')
        .filter_map(|kv| kv.split('=').next())
        .any(|k| ONE_TIME_KEYS.contains(&k));
    word || pair || one_time
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn action_words_pairs_and_one_time_keys_act() {
        assert!(acts("/account/logout", ""));
        assert!(acts("/Log-Out", ""));
        assert!(acts("/cart/checkout/", ""));
        assert!(acts("/welcome", "token=abc"));
        assert!(acts("/a", "x=1&Code=9"));
    }

    #[test]
    fn plain_pages_do_not_act() {
        assert!(!acts("/wiki/Display_device", ""));
        assert!(!acts("/news/articles/payroll", "page=2"));
        assert!(!acts("/docs/keyboard", "q=sendmail"));
    }
}
