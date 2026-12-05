//! What the card says about a comment, and what its menu offers.
//!
//! The human's words lead, in ink. Under them, only what is worth saying: an agent
//! picked it up, an agent replied, it is done, or its element is gone. A plain open
//! comment says nothing more. What an agent did is mono in the accent. One quiet
//! action shows, the one most wanted next, and the rest wait in the menu.

use tandem_core::{Comment, CommentState};

use super::{CommentAction, PageComments};

/// How a line shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Voice {
    /// The human's own state, in `ink-3`.
    Quiet,
    /// The element is not on the page now, in `ink-2`.
    Missing,
    /// An agent's activity: mono, in the accent.
    Agent,
}

/// The card for a new comment: its field's placeholder.
pub const PLACEHOLDER: &str = "Leave a comment";

/// The card for a new comment: the hint beside Save.
pub const HINT: &str = "Return to save";

/// One comment, as its card shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct Thread {
    /// Its pin's number on this page.
    pub number: Option<usize>,
    /// The element, such as `button "Pay now"`.
    pub element: String,
    /// What it says.
    pub text: String,
    /// The agent that wrote it, for an agent's comment: "claude left this".
    pub by: Option<String>,
    /// Where it stands, when there is something to say.
    pub status: Option<(String, Voice)>,
    /// The agent's reply, word for word.
    pub reply: Option<String>,
    /// Whether it is done, so its words are quieter.
    pub done: bool,
    /// The one action that shows.
    pub primary: CommentAction,
    /// The rest, in the menu, with their words. `None` is a line between groups.
    pub menu: Vec<Option<(CommentAction, &'static str)>>,
}

/// The card for comment `c`.
#[must_use]
pub fn thread(m: &PageComments, c: &Comment) -> Thread {
    let done = !c.state.is_open();
    let status = match &c.state {
        CommentState::Taken { agent } => Some((format!("{agent} is on it"), Voice::Agent)),
        CommentState::Done => match &c.reply {
            Some(r) => Some((format!("{} · resolved", r.agent), Voice::Agent)),
            None => Some(("Done".to_owned(), Voice::Quiet)),
        },
        CommentState::Open if m.missing(c) => Some((
            "Can't find this element on the page now".to_owned(),
            Voice::Missing,
        )),
        CommentState::Open => None,
    };
    let menu = if done {
        vec![
            Some((CommentAction::CopyPrompt, "Copy prompt for an agent")),
            None,
            Some((CommentAction::Delete, "Delete comment")),
        ]
    } else {
        vec![
            Some((CommentAction::OpenInClaude, "Open in Claude Code")),
            Some((CommentAction::Done, "Mark as done")),
            None,
            Some((CommentAction::Delete, "Delete comment")),
        ]
    };
    Thread {
        number: m.number(&c.id),
        element: c.target.label(),
        text: c.text.clone(),
        by: c.by.agent().map(|a| format!("{a} left this")),
        status,
        reply: c.reply.as_ref().map(|r| r.text.clone()),
        done,
        primary: if done {
            CommentAction::Reopen
        } else {
            CommentAction::CopyPrompt
        },
        menu,
    }
}

/// The words on the action that shows.
#[must_use]
pub fn primary_label(action: CommentAction) -> &'static str {
    match action {
        CommentAction::Reopen => "Reopen",
        CommentAction::Done => "Mark as done",
        CommentAction::Delete => "Delete",
        CommentAction::CopyPrompt => "Copy prompt",
        CommentAction::OpenInClaude => "Open in Claude Code",
    }
}

#[cfg(test)]
mod tests {
    use tandem_core::comment::Reply;
    use tandem_core::{CommentAuthor, TabId};

    use super::super::tests::comment;
    use super::*;

    fn mode(comments: Vec<Comment>) -> PageComments {
        let mut m = PageComments::default();
        m.start(TabId::new());
        m.set_comments("https://a.test/", comments);
        m
    }

    #[test]
    fn an_open_comment_says_nothing_more_and_offers_the_prompt() {
        let c = comment("c1", "https://a.test/", CommentState::Open);
        let t = thread(&mode(vec![c.clone()]), &c);
        assert_eq!(t.number, Some(1));
        assert_eq!(t.status, None);
        assert_eq!(t.primary, CommentAction::CopyPrompt);
        assert_eq!(primary_label(t.primary), "Copy prompt");
        assert!(
            t.menu
                .contains(&Some((CommentAction::Done, "Mark as done")))
        );
    }

    #[test]
    fn agent_activity_is_in_the_agents_voice() {
        let taken = comment(
            "c1",
            "https://a.test/",
            CommentState::Taken {
                agent: "claude".into(),
            },
        );
        let mut done = comment("c2", "https://a.test/", CommentState::Done);
        done.reply = Some(Reply {
            agent: "claude".into(),
            text: "Capped the width".into(),
            at: 0,
        });
        let mut theirs = comment("c3", "https://a.test/", CommentState::Open);
        theirs.by = CommentAuthor::Agent {
            name: "codex".into(),
        };
        let m = mode(vec![taken.clone(), done.clone(), theirs.clone()]);
        assert_eq!(
            thread(&m, &taken).status,
            Some(("claude is on it".into(), Voice::Agent))
        );
        let d = thread(&m, &done);
        assert_eq!(d.status, Some(("claude · resolved".into(), Voice::Agent)));
        assert_eq!(d.reply.as_deref(), Some("Capped the width"));
        assert_eq!(d.primary, CommentAction::Reopen);
        assert!(d.done);
        assert_eq!(thread(&m, &theirs).by.as_deref(), Some("codex left this"));
    }

    #[test]
    fn a_missing_element_says_so() {
        let c = comment("c1", "https://a.test/", CommentState::Open);
        let mut m = mode(vec![c.clone()]);
        m.set_found(vec![]);
        assert_eq!(thread(&m, &c).status.map(|s| s.1), Some(Voice::Missing));
    }
}
