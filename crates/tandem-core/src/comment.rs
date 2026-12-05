//! Page comments: a note the human pins to an element of a live page, for a coding
//! agent to pick up and fix. See ADR 0058.
//!
//! A comment belongs to its page, the URL without its query and fragment, and is
//! listed with the rest of its site. It holds what an agent needs to find the element
//! again and understand it: a locator, a short outline of the element and what is
//! around it, the viewport and a cropped screenshot. Plain data only. The store is
//! `tandem-comments`.

use serde::{Deserialize, Serialize};
use url::Url;

/// The most characters a comment's text or an agent's reply holds.
pub const MAX_TEXT_CHARS: usize = 2_000;

/// The most bytes of outline a comment keeps of its element and what is around it.
pub const MAX_CONTEXT_BYTES: usize = 2_048;

/// The most characters of an element's own text a locator keeps.
pub const MAX_TARGET_TEXT_CHARS: usize = 120;

/// Who wrote a comment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum CommentAuthor {
    /// The human.
    Human,
    /// An agent, by the name its client gave.
    Agent {
        /// The agent's name, such as `claude`.
        name: String,
    },
}

impl CommentAuthor {
    /// The agent's name, or `None` for the human.
    #[must_use]
    pub fn agent(&self) -> Option<&str> {
        match self {
            Self::Human => None,
            Self::Agent { name } => Some(name),
        }
    }
}

/// Where a comment stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum CommentState {
    /// Waiting for someone to pick it up.
    Open,
    /// An agent opened it and is working on it.
    Taken {
        /// The agent's name.
        agent: String,
    },
    /// An agent resolved it, or the human marked it done.
    Done,
}

impl CommentState {
    /// The word a script reads: `open`, `taken` or `done`.
    #[must_use]
    pub fn word(&self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Taken { .. } => "taken",
            Self::Done => "done",
        }
    }

    /// Whether the comment still needs work: open or taken.
    #[must_use]
    pub fn is_open(&self) -> bool {
        !matches!(self, Self::Done)
    }
}

/// An agent's short note on a comment, which the human reads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reply {
    /// The agent that wrote it.
    pub agent: String,
    /// What it said.
    pub text: String,
    /// When, in Unix seconds.
    pub at: u64,
}

/// A box in CSS pixels, from the top left of the document.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    /// Left edge.
    pub x: f64,
    /// Top edge.
    pub y: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
}

impl Rect {
    /// The distance between the centres of two boxes.
    #[must_use]
    pub fn distance(&self, other: &Self) -> f64 {
        let (ax, ay) = (self.x + self.width / 2.0, self.y + self.height / 2.0);
        let (bx, by) = (other.x + other.width / 2.0, other.y + other.height / 2.0);
        (ax - bx).hypot(ay - by)
    }
}

/// A size in CSS pixels.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Size {
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
}

/// How to find a comment's element again, strongest first. The page script in the
/// engine tries the CSS path, then text, then the accessible name, and uses the box
/// only to choose between several that fit. It never places a pin on the box alone.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ElementTarget {
    /// The accessible role, such as `button`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub role: String,
    /// The accessible name, such as `Pay now`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// A CSS path that picked the element out when the comment was made.
    pub css: String,
    /// The tag name, lowercase.
    pub tag: String,
    /// The start of the element's own text, at most [`MAX_TARGET_TEXT_CHARS`].
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// Where it was, in the document.
    pub rect: Rect,
}

impl ElementTarget {
    /// A short line naming the element, such as `button "Pay now"`.
    #[must_use]
    pub fn label(&self) -> String {
        let kind = if self.role.is_empty() {
            &self.tag
        } else {
            &self.role
        };
        let name = if self.name.is_empty() {
            &self.text
        } else {
            &self.name
        };
        if name.is_empty() {
            kind.clone()
        } else {
            format!("{kind} \"{}\"", clip(name, 60))
        }
    }
}

/// One comment.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Comment {
    /// Short and stable, such as `c12`.
    pub id: String,
    /// The page's full URL when the comment was made.
    pub url: String,
    /// The page it belongs to. See [`page_key`].
    pub page: String,
    /// The page's title then.
    #[serde(default)]
    pub title: String,
    /// What the writer said.
    pub text: String,
    /// Who wrote it.
    pub by: CommentAuthor,
    /// The element it is pinned to.
    pub target: ElementTarget,
    /// A short outline of the element and what is around it, at most
    /// [`MAX_CONTEXT_BYTES`].
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub context: String,
    /// The viewport then, in CSS pixels.
    pub viewport: Size,
    /// The file name of the cropped screenshot, in the store's folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screenshot: Option<String>,
    /// Where it stands.
    pub state: CommentState,
    /// The agent's note, once one replied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply: Option<Reply>,
    /// When it was made, in Unix seconds.
    pub created_at: u64,
    /// When it last changed, in Unix seconds.
    pub updated_at: u64,
}

impl Comment {
    /// The site it is on: the page's origin.
    #[must_use]
    pub fn site(&self) -> String {
        crate::site::of(&self.url).unwrap_or_default()
    }
}

/// What a new comment holds, before the store gives it an ID and times.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NewComment {
    /// The page's URL.
    pub url: String,
    /// The page's title.
    pub title: String,
    /// What the writer said.
    pub text: String,
    /// Who wrote it.
    pub by: CommentAuthor,
    /// The element.
    pub target: ElementTarget,
    /// A short outline around the element.
    pub context: String,
    /// The viewport, in CSS pixels.
    pub viewport: Size,
    /// A PNG of the element and a little around it.
    #[serde(skip)]
    pub screenshot: Option<Vec<u8>>,
}

/// The page a URL is on, for comments: scheme, host, port and path, without query
/// or fragment. `None` for anything but `http`, `https` and `file`.
#[must_use]
pub fn page_key(url: &str) -> Option<String> {
    let mut url = Url::parse(url).ok()?;
    if !matches!(url.scheme(), "http" | "https" | "file") {
        return None;
    }
    url.set_query(None);
    url.set_fragment(None);
    Some(url.to_string())
}

/// Trims `text` to one line of at most `max` characters, with an ellipsis when cut.
#[must_use]
pub fn clip(text: &str, max: usize) -> String {
    let line: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= max {
        return line;
    }
    let mut out: String = line.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_drops_its_query_and_fragment() {
        assert_eq!(
            page_key("http://localhost:3000/checkout?step=2#pay").as_deref(),
            Some("http://localhost:3000/checkout")
        );
        assert_eq!(
            page_key("https://shop.example/").as_deref(),
            Some("https://shop.example/")
        );
        assert_eq!(page_key("about:blank"), None);
        assert_eq!(page_key("not a url"), None);
    }

    #[test]
    fn a_label_prefers_role_and_name() {
        let mut t = ElementTarget {
            role: "button".into(),
            name: "Pay now".into(),
            tag: "button".into(),
            ..ElementTarget::default()
        };
        assert_eq!(t.label(), "button \"Pay now\"");
        t.role.clear();
        t.name.clear();
        t.text = "Total   $42\n".into();
        assert_eq!(t.label(), "button \"Total $42\"");
        t.text.clear();
        assert_eq!(t.label(), "button");
    }

    #[test]
    fn clip_keeps_one_short_line() {
        assert_eq!(clip("a\n b", 10), "a b");
        assert_eq!(clip("abcdefghij", 5), "abcd…");
    }

    #[test]
    fn states_read_as_words() {
        assert_eq!(CommentState::Open.word(), "open");
        let taken = CommentState::Taken {
            agent: "claude".into(),
        };
        assert_eq!(taken.word(), "taken");
        assert!(taken.is_open());
        assert!(!CommentState::Done.is_open());
    }

    #[test]
    fn a_comment_round_trips_as_json() {
        let c = Comment {
            id: "c1".into(),
            url: "http://localhost:3000/a?b".into(),
            page: "http://localhost:3000/a".into(),
            title: "A".into(),
            text: "too wide".into(),
            by: CommentAuthor::Human,
            target: ElementTarget::default(),
            context: String::new(),
            viewport: Size {
                width: 800,
                height: 600,
            },
            screenshot: None,
            state: CommentState::Taken {
                agent: "claude".into(),
            },
            reply: None,
            created_at: 1,
            updated_at: 2,
        };
        let json = serde_json::to_string(&c).unwrap();
        assert!(json.contains(r#""state":{"kind":"taken","agent":"claude"}"#), "{json}");
        let back: Comment = serde_json::from_str(&json).unwrap();
        assert_eq!(back, c);
        assert_eq!(back.site(), "http://localhost:3000");
    }
}
