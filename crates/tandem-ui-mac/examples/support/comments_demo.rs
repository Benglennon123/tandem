//! Comment mode over the active page: `--demo comments`, a new comment's card,
//! `comments-thread`, an answered comment's card, `comments-list`, the list, and
//! `comments-pill`, the mode alone.

use tandem_core::comment::{ElementTarget, Rect, Reply, Size, page_key};
use tandem_core::{Comment, CommentAuthor, CommentState};

fn comment(id: &str, url: &str, text: &str, element: (&str, &str), state: CommentState) -> Comment {
    Comment {
        id: id.to_owned(),
        url: url.to_owned(),
        page: page_key(url).unwrap_or_default(),
        title: String::new(),
        text: text.to_owned(),
        by: CommentAuthor::Human,
        target: ElementTarget {
            role: element.0.to_owned(),
            name: element.1.to_owned(),
            tag: element.0.to_owned(),
            ..ElementTarget::default()
        },
        context: String::new(),
        viewport: Size::default(),
        screenshot: None,
        state,
        reply: None,
        created_at: 0,
        updated_at: 0,
    }
}

/// Sample comments on the page at `url` and one elsewhere on its site.
pub(crate) fn comments(url: &str) -> Vec<Comment> {
    let other = page_key(url)
        .and_then(|p| url::Url::parse(&p).ok())
        .and_then(|u| u.join("/settings").ok())
        .map_or_else(String::new, |u| u.to_string());
    let mut done = comment(
        "c3",
        url,
        "Header should stick when scrolling",
        ("banner", ""),
        CommentState::Done,
    );
    done.reply = Some(Reply {
        agent: "claude".to_owned(),
        text: "Made the header sticky at the top".to_owned(),
        at: 0,
    });
    let mut theirs = comment(
        "c4",
        url,
        "I couldn't reproduce this below 400px",
        ("link", "Pricing"),
        CommentState::Open,
    );
    theirs.by = CommentAuthor::Agent {
        name: "claude".to_owned(),
    };
    vec![
        comment(
            "c1",
            url,
            "This button overflows on narrow widths",
            ("button", "Start free trial"),
            CommentState::Open,
        ),
        comment(
            "c2",
            url,
            "Wrong total here, it misses tax",
            ("cell", "$42.00"),
            CommentState::Taken {
                agent: "claude".to_owned(),
            },
        ),
        done,
        theirs,
        comment(
            "c5",
            url,
            "Logo is blurry on retina",
            ("img", "tandem"),
            CommentState::Open,
        ),
        comment(
            "c6",
            &other,
            "Save button stays disabled",
            ("button", "Save"),
            CommentState::Open,
        ),
    ]
}

/// What the page would say: which comments it found, and the element the human
/// clicked, for the comment box.
pub(crate) fn found() -> Vec<String> {
    ["c1", "c2", "c4"].map(str::to_owned).to_vec()
}

/// Where the demo's element sits in the page.
pub(crate) fn anchor() -> tandem_ui_mac::model::page_comments::Anchor {
    tandem_ui_mac::model::page_comments::Anchor {
        view: Rect {
            x: 120.0,
            y: 200.0,
            width: 160.0,
            height: 40.0,
        },
        viewport: Size {
            width: 1200,
            height: 800,
        },
    }
}

/// The element the `comments` demo has picked.
pub(crate) fn picked() -> tandem_ui_mac::model::page_comments::Draft {
    tandem_ui_mac::model::page_comments::Draft {
        label: "button \"Start free trial\"".to_owned(),
        at: anchor(),
    }
}
