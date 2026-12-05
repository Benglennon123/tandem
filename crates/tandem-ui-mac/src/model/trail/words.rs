//! How a step reads: one short line in the past tense, for the human.

use tandem_core::action::ScrollTo;
use tandem_core::trail::{Step, Target};

/// The longest a name or typed text runs before it is cut.
pub const MAX_QUOTE: usize = 40;

/// One step as a line, such as `clicked History`. A page landing reads as the
/// page's title, or its place when it has none.
#[must_use]
pub fn words(step: &Step) -> String {
    match step {
        Step::Went { to } => format!("went to {}", cut(to, 60)),
        Step::Back => "went back".to_owned(),
        Step::Forward => "went forward".to_owned(),
        Step::Reload => "reloaded the page".to_owned(),
        Step::Landed { title, place } => {
            let title = one_line(title);
            if title.is_empty() {
                cut(place, 60)
            } else {
                cut(&title, 60)
            }
        }
        Step::Clicked { target } => format!("clicked {}", name(target.as_ref())),
        Step::ClickedAt { x, y } => format!("clicked at {x}, {y}"),
        Step::Typed {
            into,
            text,
            submitted,
        } => {
            let into = field(into.as_ref());
            let mut line = match text {
                Some(text) => format!("typed \"{}\" into {into}", cut(&one_line(text), MAX_QUOTE)),
                None => format!("typed into {into}"),
            };
            if *submitted {
                line.push_str(" and pressed Enter");
            }
            line
        }
        Step::Filled { fields } => filled(fields),
        Step::Selected { target, values } => {
            let what = match values.as_slice() {
                [one] => format!("\"{}\"", cut(one, MAX_QUOTE)),
                many => format!("{} options", many.len()),
            };
            format!("chose {what} in {}", name(target.as_ref()))
        }
        Step::Hovered { target } => format!("pointed at {}", name(target.as_ref())),
        Step::Dragged { from, to } => {
            format!("dragged {} onto {}", name(from.as_ref()), name(to.as_ref()))
        }
        Step::Pressed { key: Some(key) } => format!("pressed {key}"),
        Step::Pressed { key: None } => "pressed a key".to_owned(),
        Step::Scrolled { to, target } => scrolled(*to, target.as_ref()),
        Step::Uploaded { target, files } => {
            let files = if *files == 1 {
                "1 file".to_owned()
            } else {
                format!("{files} files")
            };
            format!("chose {files} for {}", name(target.as_ref()))
        }
        Step::Waited { text, gone } => match (text, gone) {
            (Some(text), _) => format!("waited for \"{}\"", cut(text, MAX_QUOTE)),
            (None, Some(gone)) => format!("waited for \"{}\" to go", cut(gone, MAX_QUOTE)),
            (None, None) => "waited".to_owned(),
        },
        Step::AnsweredDialog { accepted: true } => "answered a dialog with OK".to_owned(),
        Step::AnsweredDialog { accepted: false } => "answered a dialog with Cancel".to_owned(),
        Step::Read => "read the page".to_owned(),
        Step::ReadPart { part, query } => read_part(part.as_ref(), query.as_deref()),
        Step::Screenshot { part: Some(t), .. } => {
            format!("took a screenshot of {}", name(Some(t)))
        }
        Step::Screenshot {
            full_page: true, ..
        } => "took a screenshot of the whole page".to_owned(),
        Step::Screenshot { .. } => "took a screenshot".to_owned(),
        Step::Ran(did) => super::script::ran(did),
        Step::AddedRule { site, text } => format!(
            "added a rule for {}: {}",
            cut(site, 60),
            cut(&one_line(text), MAX_QUOTE * 3)
        ),
        Step::RemovedRule { site, text } => format!(
            "removed its rule for {}: {}",
            cut(site, 60),
            cut(&one_line(text), MAX_QUOTE * 3)
        ),
        Step::TriedTailor => "tried a tailor on the page".to_owned(),
        Step::ProposedTailor { name } => {
            format!(
                "made a tailor, \"{}\", waiting for you",
                cut(name, MAX_QUOTE)
            )
        }
        Step::OpenedComment { text } => {
            format!(
                "picked up your comment \"{}\"",
                cut(&one_line(text), MAX_QUOTE)
            )
        }
        Step::ResolvedComment { text } => {
            format!(
                "resolved your comment \"{}\"",
                cut(&one_line(text), MAX_QUOTE)
            )
        }
        Step::AddedComment { text } => {
            format!("left a comment: {}", cut(&one_line(text), MAX_QUOTE * 3))
        }
    }
}

fn read_part(part: Option<&Target>, query: Option<&str>) -> String {
    let within = part.map(|t| name(Some(t)));
    match (query.map(one_line).filter(|q| !q.is_empty()), within) {
        (Some(q), Some(w)) => format!("looked for \"{}\" in {w}", cut(&q, MAX_QUOTE)),
        (Some(q), None) => format!("looked for \"{}\"", cut(&q, MAX_QUOTE)),
        (None, Some(w)) => format!("read {w}"),
        (None, None) => "read part of the page".to_owned(),
    }
}

fn scrolled(to: ScrollTo, target: Option<&Target>) -> String {
    let within = |dir: &str| match target {
        Some(t) => format!("scrolled {dir} in {}", name(Some(t))),
        None => format!("scrolled {dir}"),
    };
    match to {
        ScrollTo::Down => within("down"),
        ScrollTo::Up => within("up"),
        ScrollTo::Top => within("to the top"),
        ScrollTo::Bottom => within("to the bottom"),
        ScrollTo::Percent => within("part way down"),
        ScrollTo::IntoView => format!("scrolled to {}", name(target)),
    }
}

pub(super) fn filled(fields: &[Option<Target>]) -> String {
    let names: Vec<String> = fields.iter().map(|f| field(f.as_ref())).collect();
    match names.as_slice() {
        [] => "filled a form".to_owned(),
        [one] => format!("filled {one}"),
        [a, b] => format!("filled {a} and {b}"),
        [a, b, c] => format!("filled {a}, {b} and {c}"),
        many => format!("filled {} fields", many.len()),
    }
}

/// A target by its name, or by its role when it has none.
pub(super) fn name(target: Option<&Target>) -> String {
    match target {
        Some(t) if !t.name.trim().is_empty() => cut(&one_line(&t.name), MAX_QUOTE),
        Some(t) => role_words(&t.role),
        None => "an item".to_owned(),
    }
}

/// A field by its name, or "a field".
fn field(target: Option<&Target>) -> String {
    match target {
        Some(t) if !t.name.trim().is_empty() => cut(&one_line(&t.name), MAX_QUOTE),
        _ => "a field".to_owned(),
    }
}

/// An unnamed node by what it is: "a button", "a field".
fn role_words(role: &str) -> String {
    match role {
        "textbox" | "searchbox" | "combobox" | "spinbutton" => "a field".to_owned(),
        "" | "generic" | "none" => "an item".to_owned(),
        other => {
            let article = if other.starts_with(['a', 'e', 'i', 'o', 'u']) {
                "an"
            } else {
                "a"
            };
            format!("{article} {other}")
        }
    }
}

/// `text` on one line, with runs of space made one.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `text` cut to `max` characters, ending in an ellipsis when cut.
pub(super) fn cut(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let kept: String = text.chars().take(max.saturating_sub(1)).collect();
    format!("{}…", kept.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(role: &str, name: &str) -> Option<Target> {
        Some(Target::new(role, name))
    }

    #[test]
    fn the_wikipedia_trail_reads_plainly() {
        let steps = [
            Step::Went {
                to: "en.wikipedia.org/wiki/Main_Page".into(),
            },
            Step::Typed {
                into: t("searchbox", "Search Wikipedia"),
                text: Some("tandem bicycle".into()),
                submitted: true,
            },
            Step::Landed {
                title: "Tandem bicycle - Wikipedia".into(),
                place: "en.wikipedia.org/wiki/Tandem_bicycle".into(),
            },
            Step::Clicked {
                target: t("link", "History"),
            },
            Step::Read,
        ];
        let lines: Vec<String> = steps.iter().map(words).collect();
        assert_eq!(
            lines,
            [
                "went to en.wikipedia.org/wiki/Main_Page",
                "typed \"tandem bicycle\" into Search Wikipedia and pressed Enter",
                "Tandem bicycle - Wikipedia",
                "clicked History",
                "read the page",
            ]
        );
    }

    #[test]
    fn secrets_and_unknown_fields_read_without_text() {
        let typed = Step::Typed {
            into: t("textbox", "Password"),
            text: None,
            submitted: false,
        };
        assert_eq!(words(&typed), "typed into Password");
        let unknown = Step::Typed {
            into: None,
            text: None,
            submitted: true,
        };
        assert_eq!(words(&unknown), "typed into a field and pressed Enter");
        assert_eq!(words(&Step::Pressed { key: None }), "pressed a key");
    }

    #[test]
    fn unnamed_targets_read_by_role() {
        assert_eq!(
            words(&Step::Clicked {
                target: t("button", " ")
            }),
            "clicked a button"
        );
        assert_eq!(
            words(&Step::Clicked {
                target: t("image", "")
            }),
            "clicked an image"
        );
        assert_eq!(words(&Step::Clicked { target: None }), "clicked an item");
        assert_eq!(
            words(&Step::Filled {
                fields: vec![t("textbox", "Email"), None, t("textbox", "Name")]
            }),
            "filled Email, a field and Name"
        );
        assert_eq!(
            words(&Step::Filled {
                fields: vec![None; 5]
            }),
            "filled 5 fields"
        );
    }

    #[test]
    fn long_text_is_cut_on_one_line() {
        let long = "a\nvery   long ".repeat(10);
        let line = words(&Step::Typed {
            into: t("textbox", "Notes"),
            text: Some(long),
            submitted: false,
        });
        assert!(line.contains('…'), "{line}");
        assert!(!line.contains('\n'));
        assert_eq!(
            words(&Step::Landed {
                title: " ".into(),
                place: "example.com".into()
            }),
            "example.com"
        );
    }

    #[test]
    fn looks_say_what_they_looked_at() {
        let part = |part, query: Option<&str>| {
            words(&Step::ReadPart {
                part,
                query: query.map(str::to_owned),
            })
        };
        assert_eq!(part(t("list", "Results"), None), "read Results");
        assert_eq!(part(t("table", ""), None), "read a table");
        assert_eq!(part(None, None), "read part of the page");
        assert_eq!(part(None, Some("price")), "looked for \"price\"");
        assert_eq!(
            part(t("list", "Results"), Some(" in\nstock ")),
            "looked for \"in stock\" in Results"
        );
        let shot = |part, full_page| words(&Step::Screenshot { part, full_page });
        assert_eq!(shot(None, false), "took a screenshot");
        assert_eq!(shot(None, true), "took a screenshot of the whole page");
        assert_eq!(shot(t("img", "Chart"), false), "took a screenshot of Chart");
    }

    #[test]
    fn scrolls_say_where_they_went() {
        let s = |to, target| words(&Step::Scrolled { to, target });
        assert_eq!(s(ScrollTo::Down, None), "scrolled down");
        assert_eq!(s(ScrollTo::Bottom, None), "scrolled to the bottom");
        assert_eq!(
            s(ScrollTo::IntoView, t("heading", "History")),
            "scrolled to History"
        );
        assert_eq!(
            s(ScrollTo::Up, t("list", "Results")),
            "scrolled up in Results"
        );
    }

    #[test]
    fn an_added_rule_reads_in_full() {
        let step = Step::AddedRule {
            site: "bank.example".into(),
            text: "Never submit\nforms here".into(),
        };
        assert_eq!(
            words(&step),
            "added a rule for bank.example: Never submit forms here"
        );
        let step = Step::RemovedRule {
            site: "bank.example".into(),
            text: "Never submit forms here".into(),
        };
        assert_eq!(
            words(&step),
            "removed its rule for bank.example: Never submit forms here"
        );
    }
}
