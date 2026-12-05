//! The comment list's rows and their words.
//!
//! The human's words stay in ink. What an agent did, picked a comment up, replied,
//! or wrote one of its own, is agent activity, so that line is mono in the accent.

use tandem_core::{Comment, CommentState};

use super::{CommentAction, PageComments};

/// How a row's status line shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Voice {
    /// The human's own state, in `ink-3`.
    Quiet,
    /// The element is not on the page now, in `ink-2`.
    Missing,
    /// An agent's activity: mono, in the accent.
    Agent,
}

/// One row of the list.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// The comment's ID.
    pub id: String,
    /// Its pin's number on this page, or `None` for one on another page.
    pub number: Option<usize>,
    /// What it says, in the writer's words.
    pub text: String,
    /// The element, and its page when it is another one.
    pub place: String,
    /// The state line under it.
    pub status: String,
    /// How the state line shows.
    pub voice: Voice,
    /// The agent's reply, mono in the accent, if it left one.
    pub reply: Option<String>,
    /// Whether it is done, so the text is quieter.
    pub done: bool,
    /// What the human can do, in the order the buttons show.
    pub actions: Vec<CommentAction>,
}

/// A header between groups of rows.
#[derive(Debug, Clone, PartialEq)]
pub enum Line {
    /// A `caption` header in `ink-3`.
    Header(String),
    /// A comment.
    Comment(Row),
}

/// The list's title line: "Comments" and how many are open here.
#[must_use]
pub fn title(m: &PageComments) -> String {
    match m.open_here() {
        0 => "Comments".to_owned(),
        1 => "Comments · 1 open".to_owned(),
        n => format!("Comments · {n} open"),
    }
}

/// The hint under the title.
pub const HINT: &str = "Click an element to comment on it. Esc to leave.";

/// What the list says when the page has no comments.
pub const EMPTY: &str = "No comments on this page yet.";

/// Every line of the list: this page's comments, then the site's other open ones.
#[must_use]
pub fn lines(m: &PageComments) -> Vec<Line> {
    let mut out: Vec<Line> = m
        .on_page()
        .map(|(n, c)| Line::Comment(row(m, Some(n), c)))
        .collect();
    let mut elsewhere = m.elsewhere().peekable();
    if elsewhere.peek().is_some() {
        out.push(Line::Header("Elsewhere on this site".to_owned()));
        out.extend(elsewhere.map(|c| Line::Comment(row(m, None, c))));
    }
    out
}

fn row(m: &PageComments, number: Option<usize>, c: &Comment) -> Row {
    let missing = number.is_some() && m.missing(c);
    let (status, voice) = status(c, missing);
    let place = match number {
        Some(_) => c.target.label(),
        None => format!("{} · {}", c.target.label(), path(&c.page)),
    };
    let mut actions = Vec::new();
    if number.is_some() && !missing && c.state.is_open() {
        actions.push(CommentAction::Show);
    }
    if c.state.is_open() {
        actions.extend([
            CommentAction::CopyPrompt,
            CommentAction::OpenInClaude,
            CommentAction::Done,
        ]);
    } else {
        actions.push(CommentAction::Reopen);
    }
    actions.push(CommentAction::Delete);
    Row {
        id: c.id.clone(),
        number,
        text: c.text.clone(),
        place,
        status,
        voice,
        reply: c
            .reply
            .as_ref()
            .map(|r| format!("{} · {}", r.agent, r.text)),
        done: !c.state.is_open(),
        actions,
    }
}

/// The state line and its voice.
fn status(c: &Comment, missing: bool) -> (String, Voice) {
    if let Some(agent) = c.by.agent() {
        let state = match &c.state {
            CommentState::Done => " · done",
            _ => "",
        };
        return (format!("{agent} · left this{state}"), Voice::Agent);
    }
    match &c.state {
        CommentState::Taken { agent } => (format!("{agent} · picked this up"), Voice::Agent),
        CommentState::Done => match &c.reply {
            Some(r) => (format!("{} · resolved", r.agent), Voice::Agent),
            None => ("Done".to_owned(), Voice::Quiet),
        },
        CommentState::Open if missing => (
            "Can't find this element on the page now".to_owned(),
            Voice::Missing,
        ),
        CommentState::Open => ("Open".to_owned(), Voice::Quiet),
    }
}

/// A page's path, for a row from another page.
fn path(page: &str) -> String {
    let rest = page.split_once("://").map_or(page, |(_, r)| r);
    match rest.find('/') {
        Some(i) => rest[i..].to_owned(),
        None => "/".to_owned(),
    }
}

/// The words on an action's button.
#[must_use]
pub fn action_label(action: CommentAction) -> &'static str {
    match action {
        CommentAction::Show => "Show",
        CommentAction::Done => "Done",
        CommentAction::Reopen => "Reopen",
        CommentAction::Delete => "Delete",
        CommentAction::CopyPrompt => "Copy prompt",
        CommentAction::OpenInClaude => "Claude Code",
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
        m.set_comments("http://localhost:3000/cart", comments);
        m
    }

    fn rows(m: &PageComments) -> Vec<Row> {
        lines(m)
            .into_iter()
            .filter_map(|l| match l {
                Line::Comment(r) => Some(r),
                Line::Header(_) => None,
            })
            .collect()
    }

    #[test]
    fn an_open_comment_is_quiet_and_can_be_handed_off() {
        let m = mode(vec![comment(
            "c1",
            "http://localhost:3000/cart",
            CommentState::Open,
        )]);
        let r = &rows(&m)[0];
        assert_eq!(r.number, Some(1));
        assert_eq!(r.place, "button \"Pay\"");
        assert_eq!((r.status.as_str(), r.voice), ("Open", Voice::Quiet));
        assert_eq!(
            r.actions,
            [
                CommentAction::Show,
                CommentAction::CopyPrompt,
                CommentAction::OpenInClaude,
                CommentAction::Done,
                CommentAction::Delete
            ]
        );
        assert_eq!(title(&m), "Comments · 1 open");
    }

    #[test]
    fn agent_activity_speaks_in_the_agents_voice() {
        let taken = comment(
            "c1",
            "http://localhost:3000/cart",
            CommentState::Taken {
                agent: "claude".into(),
            },
        );
        let mut done = comment("c2", "http://localhost:3000/cart", CommentState::Done);
        done.reply = Some(Reply {
            agent: "claude".into(),
            text: "Capped the width".into(),
            at: 0,
        });
        let mut theirs = comment("c3", "http://localhost:3000/cart", CommentState::Open);
        theirs.by = CommentAuthor::Agent {
            name: "codex".into(),
        };
        let m = mode(vec![taken, done, theirs]);
        let r = rows(&m);
        assert_eq!(
            (r[0].status.as_str(), r[0].voice),
            ("claude · picked this up", Voice::Agent)
        );
        assert_eq!(
            (r[1].status.as_str(), r[1].voice),
            ("claude · resolved", Voice::Agent)
        );
        assert_eq!(r[1].reply.as_deref(), Some("claude · Capped the width"));
        assert_eq!(r[1].actions, [CommentAction::Reopen, CommentAction::Delete]);
        assert!(r[1].done);
        assert_eq!(
            (r[2].status.as_str(), r[2].voice),
            ("codex · left this", Voice::Agent)
        );
    }

    #[test]
    fn a_missing_element_says_so_and_cannot_be_shown() {
        let mut m = mode(vec![comment(
            "c1",
            "http://localhost:3000/cart",
            CommentState::Open,
        )]);
        m.set_found(vec![]);
        let r = &rows(&m)[0];
        assert_eq!(r.status, "Can't find this element on the page now");
        assert_eq!(r.voice, Voice::Missing);
        assert!(!r.actions.contains(&CommentAction::Show));
    }

    #[test]
    fn other_pages_come_under_a_header_with_their_path() {
        let m = mode(vec![comment(
            "c1",
            "http://localhost:3000/settings?a",
            CommentState::Open,
        )]);
        let l = lines(&m);
        assert_eq!(l[0], Line::Header("Elsewhere on this site".into()));
        let Line::Comment(r) = &l[1] else { panic!() };
        assert_eq!(r.number, None);
        assert_eq!(r.place, "button \"Pay\" · /settings");
        assert_eq!(title(&m), "Comments");
    }
}
