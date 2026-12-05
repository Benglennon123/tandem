//! The list's rows: one line per comment, its number, its words and a short state.
//!
//! This page's comments come first, by pin number. The site's open comments on other
//! pages follow under a header, with their path. A plain open comment has no state,
//! so the list stays quiet until something happened.

use tandem_core::{Comment, CommentState};

use super::PageComments;
use super::card::Voice;

/// One row.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// The comment's ID.
    pub id: String,
    /// Its pin's number on this page, or `None` for one on another page.
    pub number: Option<usize>,
    /// What it says.
    pub text: String,
    /// A short state at the row's right, or empty.
    pub state: String,
    /// How the state shows.
    pub voice: Voice,
    /// Whether it is done, so its words are quieter.
    pub done: bool,
    /// The page's path, for a comment on another page.
    pub path: Option<String>,
}

/// A line of the list.
#[derive(Debug, Clone, PartialEq)]
pub enum Line {
    /// A `caption` header in `ink-3`.
    Header(String),
    /// A comment.
    Comment(Row),
}

/// What the list says when the site has no comments.
pub const EMPTY: &str = "No comments yet. Click anything on the page to add one.";

/// Every line of the list.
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
    let (state, voice) = match &c.state {
        CommentState::Taken { agent } => (format!("{agent} · on it"), Voice::Agent),
        CommentState::Done => match &c.reply {
            Some(r) => (format!("{} · resolved", r.agent), Voice::Agent),
            None => ("done".to_owned(), Voice::Quiet),
        },
        CommentState::Open if m.missing(c) => ("not found".to_owned(), Voice::Missing),
        CommentState::Open => match c.by.agent() {
            Some(agent) => (format!("from {agent}"), Voice::Agent),
            None => (String::new(), Voice::Quiet),
        },
    };
    Row {
        id: c.id.clone(),
        number,
        text: tandem_core::comment::clip(&c.text, 200),
        state,
        voice,
        done: !c.state.is_open(),
        path: number.is_none().then(|| path(&c.page)),
    }
}

/// A page's path.
fn path(page: &str) -> String {
    let rest = page.split_once("://").map_or(page, |(_, r)| r);
    match rest.find('/') {
        Some(i) => rest[i..].to_owned(),
        None => "/".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use tandem_core::comment::Reply;
    use tandem_core::{CommentAuthor, TabId};

    use super::super::tests::comment;
    use super::*;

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
    fn rows_say_only_what_happened() {
        let mut m = PageComments::default();
        m.start(TabId::new());
        let mut done = comment("c2", "https://a.test/", CommentState::Done);
        done.reply = Some(Reply {
            agent: "claude".into(),
            text: "Fixed".into(),
            at: 0,
        });
        let mut theirs = comment("c4", "https://a.test/", CommentState::Open);
        theirs.by = CommentAuthor::Agent {
            name: "claude".into(),
        };
        m.set_comments(
            "https://a.test/",
            vec![
                comment("c1", "https://a.test/", CommentState::Open),
                done,
                comment(
                    "c3",
                    "https://a.test/",
                    CommentState::Taken {
                        agent: "claude".into(),
                    },
                ),
                theirs,
                comment("c5", "https://a.test/", CommentState::Open),
            ],
        );
        m.set_found(vec!["c1".into(), "c3".into(), "c4".into()]);
        let r = rows(&m);
        let states: Vec<_> = r.iter().map(|r| (r.state.as_str(), r.voice)).collect();
        assert_eq!(
            states,
            [
                ("", Voice::Quiet),
                ("claude · resolved", Voice::Agent),
                ("claude · on it", Voice::Agent),
                ("from claude", Voice::Agent),
                ("not found", Voice::Missing),
            ]
        );
        assert!(r[1].done);
    }

    #[test]
    fn other_pages_come_under_a_header_with_their_path() {
        let mut m = PageComments::default();
        m.start(TabId::new());
        m.set_comments(
            "https://a.test/cart",
            vec![comment(
                "c1",
                "https://a.test/settings?a",
                CommentState::Open,
            )],
        );
        let l = lines(&m);
        assert_eq!(l[0], Line::Header("Elsewhere on this site".into()));
        let Line::Comment(r) = &l[1] else { panic!() };
        assert_eq!((r.number, r.path.as_deref()), (None, Some("/settings")));
    }
}
