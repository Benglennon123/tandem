//! Addresses that look like they do something when loaded: sign out, buy,
//! delete, use up a one-time link. Pages loaded ahead skip them, from the
//! command bar (ADR 0054) and from links in a page (ADR 0062).
//! Read from a path and query, never a host. See ADR 0062.

/// Words in a path or query that say a page does something when it loads.
pub const ACTION_WORDS: &[&str] = &[
    "logout",
    "logoff",
    "signout",
    "signoff",
    "delete",
    "remove",
    "destroy",
    "erase",
    "purge",
    "trash",
    "archive",
    "unarchive",
    "unsubscribe",
    "subscribe",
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
    "reject",
    "reset",
    "verify",
    "activate",
    "deactivate",
    "enable",
    "disable",
    "toggle",
    "revoke",
    "disconnect",
    "send",
    "submit",
    "vote",
    "upvote",
    "downvote",
    "like",
    "unlike",
    "follow",
    "unfollow",
    "block",
    "unblock",
    "mute",
    "unmute",
    "hide",
    "unhide",
    "flag",
    "dismiss",
    "snooze",
    "markread",
    "markasread",
    "optout",
    "join",
    "leave",
    "invite",
    "claim",
    "redeem",
    "download",
    "export",
    "authorize",
    "oauth",
    "callback",
    "sso",
    "saml",
    "magic",
    "impersonate",
    "reboot",
    "restart",
    "shutdown",
];

/// Word pairs that say the same, such as `log-out`.
pub const ACTION_PAIRS: &[(&str, &str)] = &[
    ("log", "out"),
    ("sign", "out"),
    ("log", "off"),
    ("mark", "read"),
    ("mark", "unread"),
    ("mark", "seen"),
    ("mark", "done"),
    ("mark", "as"),
    ("opt", "out"),
    ("opt", "in"),
    ("un", "subscribe"),
    ("check", "out"),
];

/// Words in a query key that say its value is a one-time code or a secret.
/// Loading such a page may use it up, or act with it. `access_token`,
/// `X-Amz-Signature` and `_wpnonce` all hold one.
pub const ONE_TIME_KEYS: &[&str] = &[
    "token",
    "code",
    "otp",
    "nonce",
    "wpnonce",
    "ticket",
    "key",
    "sig",
    "signature",
    "auth",
    "csrf",
    "xsrf",
    "secret",
    "password",
    "session",
    "sid",
    "state",
    "expires",
    "hmac",
    "hash",
];

/// The shortest run of letters and digits read as a secret.
pub const SECRET_RUN: usize = 16;

/// The words of `s`: its runs of ASCII letters and digits, lowercased.
fn words(s: &str) -> impl Iterator<Item = String> + '_ {
    s.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_ascii_lowercase)
}

/// True when loading a page with this `path` and `query` may do something.
/// `query` is without its `?`.
#[must_use]
pub fn acts(path: &str, query: &str) -> bool {
    let all: Vec<String> = words(path).chain(words(query)).collect();
    let word = all.iter().any(|w| ACTION_WORDS.contains(&w.as_str()));
    let pair = all
        .windows(2)
        .any(|p| ACTION_PAIRS.contains(&(p[0].as_str(), p[1].as_str())));
    let one_time = query
        .split('&')
        .filter_map(|kv| kv.split('=').next())
        .any(|k| words(k).any(|w| ONE_TIME_KEYS.contains(&w.as_str())));
    word || pair || one_time
}

/// True when this `path` or `query` carries something shaped like a secret: a
/// run of [`SECRET_RUN`] or more letters and digits with at least two of each,
/// or a UUID. One-time, signed and capability links almost always carry one.
/// `query` is without its `?`.
#[must_use]
pub fn carries_secret(path: &str, query: &str) -> bool {
    [path, query].iter().any(|s| {
        let long = s.split(|c: char| !c.is_ascii_alphanumeric()).any(|run| {
            let digits = run.bytes().filter(u8::is_ascii_digit).count();
            run.len() >= SECRET_RUN && digits >= 2 && run.len() - digits >= 2
        });
        long || has_uuid(s)
    })
}

/// True when `s` holds a UUID: hex in groups of 8, 4, 4, 4 and 12, joined by
/// dashes, anywhere in it.
fn has_uuid(s: &str) -> bool {
    const DASHES: [usize; 4] = [8, 13, 18, 23];
    s.as_bytes().windows(36).any(|w| {
        w.iter().enumerate().all(|(i, b)| {
            if DASHES.contains(&i) {
                *b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
    })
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
        assert!(!acts("/wiki/Mark_Twain", ""));
        assert!(!acts("/search", "q=rust&page=2"));
    }

    #[test]
    fn new_words_pairs_and_secret_keys_act() {
        assert!(acts("/vote", "id=1&how=up"));
        assert!(acts("/notifications/mark-as-read", ""));
        assert!(acts("/email/opt-out", ""));
        assert!(acts("/a", "access_token=x"));
        assert!(acts("/a", "X-Amz-Signature=x"));
        assert!(acts("/a", "_wpnonce=x"));
        assert!(acts("/item", "id=1&auth=abc"));
    }

    #[test]
    fn secret_shapes_are_found() {
        assert!(carries_secret("/m/Zk3q9XvT2mLp8RwY4bNc", ""));
        assert!(carries_secret(
            "/u/550E8400-e29b-41d4-a716-446655440000/x",
            ""
        ));
        assert!(carries_secret(
            "/p",
            "k=9fceb02d0ae598e95dc970b74767f19372d61af8"
        ));
        assert!(!carries_secret("/wiki/Internationalization", ""));
        assert!(!carries_secret("/status/1867000000000000000", ""));
        assert!(!carries_secret("/news/articles/c5yv7k2ngp4o", ""));
        assert!(!carries_secret("/top-10-books-of-2024", ""));
    }
}
