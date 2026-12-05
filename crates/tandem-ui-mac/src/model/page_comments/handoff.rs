//! Handing a comment to an agent from the list: a ready prompt any agent can take,
//! and a link that opens Claude Code with it filled in. See ADR 0058.
//!
//! Claude Code's `claude-cli://open` link opens a new terminal session with the
//! prompt typed but not sent, so the human reads it and presses Return. It has no
//! way to know the project, so the session starts where Claude Code last ran unless
//! the human picks one.

use tandem_core::Comment;

/// The most characters Claude Code takes in a link's prompt.
const MAX_LINK_PROMPT: usize = 5_000;

/// The prompt for one comment: what it says, where, and how to open it in tandem.
#[must_use]
pub fn prompt(c: &Comment) -> String {
    let page = c.page.split_once("://").map_or(c.page.as_str(), |(_, r)| r);
    format!(
        "Fix my tandem comment {id} on {page}, on {element}: \"{text}\"\n\
         Use the tandem MCP server: tandem.openComment(\"{id}\") puts you on the page with the element's ref, \
         then fix it in this project's code, check the page again, and finish with \
         tandem.resolveComment(\"{id}\", \"what you changed\").",
        id = c.id,
        element = c.target.label(),
        text = c.text,
    )
}

/// The link that opens Claude Code with [`prompt`] filled in.
#[must_use]
pub fn claude_link(c: &Comment) -> String {
    let prompt: String = prompt(c).chars().take(MAX_LINK_PROMPT).collect();
    format!("claude-cli://open?q={}", encode(&prompt))
}

/// Percent-encodes everything but unreserved characters, as a query value needs.
fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 3);
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use tandem_core::CommentState;

    use super::super::tests::comment;
    use super::*;

    #[test]
    fn the_prompt_names_the_comment_and_the_calls() {
        let c = comment("c7", "http://localhost:3000/cart?x", CommentState::Open);
        let p = prompt(&c);
        assert!(
            p.starts_with(
                "Fix my tandem comment c7 on localhost:3000/cart, on button \"Pay\": \"text of c7\""
            ),
            "{p}"
        );
        assert!(p.contains("tandem.openComment(\"c7\")"));
        assert!(p.contains("tandem.resolveComment(\"c7\""));
    }

    #[test]
    fn the_link_is_claude_codes_with_an_encoded_prompt() {
        let c = comment("c7", "http://localhost:3000/", CommentState::Open);
        let link = claude_link(&c);
        assert!(
            link.starts_with("claude-cli://open?q=Fix%20my%20tandem%20comment%20c7"),
            "{link}"
        );
        assert!(!link[20..].contains(' '));
        assert!(link.contains("%0A"), "the newline is kept");
        assert_eq!(encode("a b/é"), "a%20b%2F%C3%A9");
    }
}
