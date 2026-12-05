//! The mode pill's words: what to do, and how many comments wait.

use super::PageComments;

/// What the pill says to do.
pub const HINT: &str = "Click anything to comment";

/// The pill's count, which drops the list: this page's open comments, else the
/// site's, else none.
#[must_use]
pub fn count(m: &PageComments) -> String {
    match (m.open_here(), m.open_elsewhere()) {
        (0, 0) => "No comments".to_owned(),
        (0, 1) => "1 on this site".to_owned(),
        (0, n) => format!("{n} on this site"),
        (1, _) => "1 comment".to_owned(),
        (n, _) => format!("{n} comments"),
    }
}

/// The tooltip on the pill's close button.
pub const LEAVE: &str = "Leave comment mode  ⎋";

#[cfg(test)]
mod tests {
    use tandem_core::{CommentState, TabId};

    use super::super::tests::comment;
    use super::*;

    #[test]
    fn the_count_names_this_page_first() {
        let mut m = PageComments::default();
        m.start(TabId::new());
        m.set_comments("https://a.test/", vec![]);
        assert_eq!(count(&m), "No comments");
        m.set_comments(
            "https://a.test/",
            vec![comment("c1", "https://a.test/b", CommentState::Open)],
        );
        assert_eq!(count(&m), "1 on this site");
        m.set_comments(
            "https://a.test/",
            vec![
                comment("c1", "https://a.test/", CommentState::Open),
                comment("c2", "https://a.test/", CommentState::Open),
                comment("c3", "https://a.test/", CommentState::Done),
            ],
        );
        assert_eq!(count(&m), "2 comments");
    }
}
