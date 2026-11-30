//! How a script reads in the trail: what the broker saw it do, then what it read.
//! Never "ran a script". See ADR 0041.

use tandem_core::action::ScrollTo;
use tandem_core::trail::{Answer, ScriptDid, Target};

use super::words::{cut, filled, name};

/// Most names a line lists before it counts them.
const MAX_NAMED: usize = 3;

/// A script as one line, such as `clicked Load more and read 40 rows`.
pub(super) fn ran(did: &ScriptDid) -> String {
    let mut parts = Vec::new();
    if let Some(to) = &did.went {
        parts.push(format!("went to {}", cut(to, 60)));
    }
    parts.extend(clicked(&did.clicked));
    if !did.filled.is_empty() {
        let fields: Vec<Option<Target>> = did.filled.iter().cloned().map(Some).collect();
        parts.push(filled(&fields));
    }
    match did.submitted {
        0 => {}
        1 => parts.push("sent a form".to_owned()),
        n => parts.push(format!("sent {n} forms")),
    }
    match did.scrolled {
        Some(ScrollTo::Up) => parts.push("scrolled up".to_owned()),
        Some(_) => parts.push("scrolled down".to_owned()),
        None => {}
    }
    // Other changes only show when nothing above says why the page changed.
    if did.changed && parts.is_empty() {
        parts.push("changed the page".to_owned());
    }
    parts.extend(read(&did.answer));
    match parts.as_slice() {
        [] if did.slow => "waited".to_owned(),
        [] => "checked the page".to_owned(),
        _ => joined(&parts),
    }
}

/// What it clicked: `clicked Next`, `clicked Next 3 times`, `clicked 5 items`.
fn clicked(targets: &[Target]) -> Option<String> {
    let names: Vec<String> = targets.iter().map(|t| name(Some(t))).collect();
    let first = names.first()?;
    if names.iter().all(|n| n == first) {
        return Some(match names.len() {
            1 => format!("clicked {first}"),
            n => format!("clicked {first} {n} times"),
        });
    }
    if names.len() <= MAX_NAMED {
        return Some(format!("clicked {}", joined(&names)));
    }
    Some(format!("clicked {} items", names.len()))
}

/// What the answer read, by its shape.
fn read(answer: &Answer) -> Option<String> {
    Some(match answer {
        Answer::Nothing => return None,
        Answer::Flag => "checked the page".to_owned(),
        Answer::Number => "read a number".to_owned(),
        Answer::Text { lines: 0 | 1 } => "read a line of text".to_owned(),
        Answer::Text { lines } => format!("read {lines} lines of text"),
        Answer::List { items: 0, noun, .. } => {
            format!("found no {}", noun.as_deref().unwrap_or("items"))
        }
        Answer::List {
            items,
            noun,
            fields,
        } => {
            let count = count(*items, noun.as_deref());
            match details(fields) {
                Some(details) => format!("read {details} of {count}"),
                None => format!("read {count}"),
            }
        }
        Answer::Record { fields } => match details(fields) {
            Some(details) => format!("read {details}"),
            None => "read a value".to_owned(),
        },
    })
}

/// `115 videos`, `1 video`, `3 items`.
fn count(items: usize, noun: Option<&str>) -> String {
    let noun = noun.map_or_else(|| "items".to_owned(), |n| cut(n, 24));
    if items == 1 {
        let one = noun
            .strip_suffix('s')
            .filter(|s| !s.is_empty())
            .unwrap_or(&noun);
        format!("1 {one}")
    } else {
        format!("{items} {noun}")
    }
}

/// `the title, length and progress`, or `5 details` when there are too many or
/// some have no plain name.
fn details(fields: &[String]) -> Option<String> {
    match fields.len() {
        0 => None,
        n if n <= MAX_NAMED && fields.iter().all(|f| !f.is_empty()) => {
            Some(format!("the {}", joined(fields)))
        }
        1 => Some("1 detail".to_owned()),
        n => Some(format!("{n} details")),
    }
}

/// `a`, `a and b`, `a, b and c`.
fn joined(parts: &[String]) -> String {
    match parts {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(items: usize, noun: Option<&str>, fields: &[&str]) -> Answer {
        Answer::List {
            items,
            noun: noun.map(str::to_owned),
            fields: fields.iter().map(|f| (*f).to_owned()).collect(),
        }
    }

    fn reads(answer: Answer) -> String {
        ran(&ScriptDid {
            answer,
            ..ScriptDid::default()
        })
    }

    #[test]
    fn the_watch_later_read_says_what_it_read() {
        assert_eq!(
            reads(list(115, Some("videos"), &["title", "length", "progress"])),
            "read the title, length and progress of 115 videos"
        );
        assert_eq!(reads(list(115, None, &[])), "read 115 items");
        assert_eq!(
            reads(list(1, Some("videos"), &["title"])),
            "read the title of 1 video"
        );
        assert_eq!(
            reads(list(40, None, &["a", "b", "c", "d"])),
            "read 4 details of 40 items"
        );
        assert_eq!(reads(list(0, Some("results"), &[])), "found no results");
    }

    #[test]
    fn every_answer_says_something_true() {
        assert_eq!(reads(Answer::Nothing), "checked the page");
        assert_eq!(reads(Answer::Flag), "checked the page");
        assert_eq!(reads(Answer::Number), "read a number");
        assert_eq!(reads(Answer::Text { lines: 1 }), "read a line of text");
        assert_eq!(reads(Answer::Text { lines: 80 }), "read 80 lines of text");
        let record = |f: &[&str]| Answer::Record {
            fields: f.iter().map(|s| (*s).to_owned()).collect(),
        };
        assert_eq!(reads(record(&["title", "url"])), "read the title and url");
        assert_eq!(reads(record(&["title", ""])), "read 2 details");
        assert_eq!(reads(record(&[])), "read a value");
        let waited = ScriptDid {
            slow: true,
            ..ScriptDid::default()
        };
        assert_eq!(ran(&waited), "waited");
    }

    #[test]
    fn changes_come_first_then_the_read() {
        let did = ScriptDid {
            went: Some("shop.test/cart".into()),
            clicked: vec![Target::new("button", "Add to cart")],
            filled: vec![Target::new("textbox", "Quantity")],
            submitted: 1,
            scrolled: Some(ScrollTo::Down),
            changed: true,
            answer: Answer::Flag,
            slow: true,
        };
        assert_eq!(
            ran(&did),
            "went to shop.test/cart, clicked Add to cart, filled Quantity, sent a form, \
             scrolled down and checked the page"
        );
    }

    #[test]
    fn clicks_are_named_or_counted() {
        let did = |names: &[&str]| ScriptDid {
            clicked: names.iter().map(|n| Target::new("button", *n)).collect(),
            ..ScriptDid::default()
        };
        assert_eq!(ran(&did(&["Next", "Next", "Next"])), "clicked Next 3 times");
        assert_eq!(
            ran(&did(&["Load more", ""])),
            "clicked Load more and a button"
        );
        assert_eq!(ran(&did(&["a", "b", "c", "d"])), "clicked 4 items");
        let changed = ScriptDid {
            changed: true,
            ..ScriptDid::default()
        };
        assert_eq!(ran(&changed), "changed the page");
        let up = ScriptDid {
            scrolled: Some(ScrollTo::Up),
            answer: list(20, Some("rows"), &[]),
            ..ScriptDid::default()
        };
        assert_eq!(ran(&up), "scrolled up and read 20 rows");
    }
}
