//! Takes anything personal out of text before it leaves the machine.
//!
//! Panic messages and crash frames are written by our code, but they can quote a
//! URL, a file path or an email address. Those become placeholders. What is left
//! is cut to a fixed length.

/// The longest message we send.
pub(crate) const MAX_MESSAGE: usize = 300;

/// `s` with URLs, emails and home paths replaced, cut to [`MAX_MESSAGE`] chars.
pub(crate) fn message(s: &str) -> String {
    let mut out = String::with_capacity(s.len().min(MAX_MESSAGE));
    for (i, word) in s.split(' ').enumerate() {
        if i > 0 {
            out.push(' ');
        }
        out.push_str(&word_or_placeholder(word));
    }
    out.chars().take(MAX_MESSAGE).collect()
}

fn word_or_placeholder(word: &str) -> String {
    let bare = word.trim_matches(|c: char| matches!(c, '"' | '\'' | '`' | '(' | ')' | ',' | ':'));
    if bare.contains("://") || bare.starts_with("data:") || bare.starts_with("about:") {
        return word.replace(bare, "<url>");
    }
    if bare.contains('@') && bare.contains('.') {
        return word.replace(bare, "<email>");
    }
    if bare.contains('/') && (bare.starts_with('/') || bare.starts_with('~')) {
        return word.replace(bare, &path(bare));
    }
    word.to_owned()
}

/// A source path cut to where our code or a crate starts, such as
/// `crates/tandem-broker/src/lib.rs`. Paths outside source become `<path>`.
pub(crate) fn path(p: &str) -> String {
    for marker in ["/crates/", "/apps/", "/registry/src/", "/rustc/"] {
        if let Some(i) = p.find(marker) {
            return p[i + 1..].to_owned();
        }
    }
    if p.starts_with("crates/") || p.starts_with("apps/") || p.starts_with("src/") {
        return p.to_owned();
    }
    "<path>".to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_emails_and_paths_are_replaced() {
        assert_eq!(
            message("failed to load https://bank.example/acct?id=4 for me@mail.test"),
            "failed to load <url> for <email>"
        );
        assert_eq!(
            message("open /Users/sam/Documents/taxes.pdf: denied"),
            "open <path>: denied"
        );
        assert_eq!(message("bad \"data:text/html,hi\""), "bad \"<url>\"");
    }

    #[test]
    fn source_paths_keep_their_repo_part() {
        assert_eq!(
            path("/Users/sam/Code/tandem/crates/tandem-broker/src/lib.rs"),
            "crates/tandem-broker/src/lib.rs"
        );
        assert_eq!(
            path("/Users/sam/.cargo/registry/src/index/rmcp-3/src/a.rs"),
            "registry/src/index/rmcp-3/src/a.rs"
        );
        assert_eq!(
            path("apps/tandem-shell/src/main.rs"),
            "apps/tandem-shell/src/main.rs"
        );
        assert_eq!(path("/etc/hosts"), "<path>");
    }

    #[test]
    fn long_messages_are_cut() {
        let long = "word ".repeat(200);
        assert_eq!(message(&long).chars().count(), MAX_MESSAGE);
    }

    #[test]
    fn plain_text_is_kept() {
        assert_eq!(
            message("index out of bounds: the len is 3"),
            "index out of bounds: the len is 3"
        );
    }
}
