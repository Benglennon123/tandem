//! The pins on the page, numbered as the list is.
//!
//! A pin is the human's mark, so it is ink with sheet text, ringed in sheet so it
//! reads on any page. An agent's part shows in the accent: the ring of a comment an
//! agent picked up, and the fill of a comment an agent wrote. Done comments have no
//! pin. The page draws them, so colors go as CSS hex.

use tandem_core::ElementTarget;
use tandem_core::{Comment, CommentState};

use super::PageComments;
use crate::tokens::{Accent, Color, Rgb};

/// One pin for the page.
#[derive(Debug, Clone, PartialEq)]
pub struct PinSpec {
    /// The comment's ID.
    pub id: String,
    /// Its number in the list.
    pub label: String,
    /// Where its element is.
    pub target: ElementTarget,
    /// Fill, as `#RRGGBB`.
    pub fill: String,
    /// Text.
    pub text: String,
    /// Ring.
    pub ring: String,
}

fn css(c: Rgb) -> String {
    format!("#{:02X}{:02X}{:02X}", c.r, c.g, c.b)
}

/// The pins for the open comments on this page, in `dark` or light with `accent`.
#[must_use]
pub fn pins(m: &PageComments, dark: bool, accent: Accent) -> Vec<PinSpec> {
    let ink = css(Color::Ink.pair().pick(dark));
    let sheet = css(Color::Sheet.pair().pick(dark));
    let agent = css(accent.pair().pick(dark));
    m.on_page()
        .filter(|(_, c)| c.state.is_open())
        .map(|(n, c)| {
            let (fill, ring) = colors(c, &ink, &sheet, &agent);
            PinSpec {
                id: c.id.clone(),
                label: n.to_string(),
                target: c.target.clone(),
                fill,
                text: sheet.clone(),
                ring,
            }
        })
        .collect()
}

fn colors(c: &Comment, ink: &str, sheet: &str, agent: &str) -> (String, String) {
    if c.by.agent().is_some() {
        return (agent.to_owned(), sheet.to_owned());
    }
    match c.state {
        CommentState::Taken { .. } => (ink.to_owned(), agent.to_owned()),
        _ => (ink.to_owned(), sheet.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use tandem_core::{CommentAuthor, TabId};

    use super::super::tests::comment;
    use super::*;

    #[test]
    fn pins_are_ink_and_agents_add_the_accent() {
        let mut m = PageComments::default();
        m.start(TabId::new());
        let mut theirs = comment("c4", "https://a.test/", CommentState::Open);
        theirs.by = CommentAuthor::Agent {
            name: "claude".into(),
        };
        m.set_comments(
            "https://a.test/",
            vec![
                comment("c1", "https://a.test/", CommentState::Open),
                comment("c2", "https://a.test/", CommentState::Done),
                comment(
                    "c3",
                    "https://a.test/",
                    CommentState::Taken {
                        agent: "claude".into(),
                    },
                ),
                theirs,
            ],
        );
        let p = pins(&m, false, Accent::InkBlue);
        let labels: Vec<_> = p
            .iter()
            .map(|p| (p.id.as_str(), p.label.as_str()))
            .collect();
        assert_eq!(
            labels,
            [("c1", "1"), ("c3", "3"), ("c4", "4")],
            "done has no pin"
        );
        assert_eq!(
            (p[0].fill.as_str(), p[0].ring.as_str()),
            ("#22201C", "#FBFAF6")
        );
        assert_eq!(p[0].text, "#FBFAF6");
        assert_eq!(
            (p[1].fill.as_str(), p[1].ring.as_str()),
            ("#22201C", "#3A5BB8")
        );
        assert_eq!(p[2].fill, "#3A5BB8");
        let dark = pins(&m, true, Accent::Moss);
        assert_eq!(
            (dark[0].fill.as_str(), dark[0].text.as_str()),
            ("#F2EEE6", "#2B2A26")
        );
        assert_eq!(dark[1].ring, "#A3D69B");
    }
}
