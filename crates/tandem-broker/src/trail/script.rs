//! Says what an agent's script did, for the trail. The script runs with a watcher
//! before it, in the same task, and a second call reads what the watcher saw:
//! clicks, fields changed, forms sent, scrolling, a new URL and other changes to
//! the page. The answer adds what it read, by shape alone. Values never leave the
//! page. See ADR 0041.

use serde::Deserialize;
use serde_json::{Map, Value};
use tandem_core::action::ScrollTo;
use tandem_core::trail::{Answer, ScriptDid, Target};
use tandem_core::{Evaluate, Script};
use url::Url;

use super::step::place;

/// Runs before the agent's script and watches it.
const START: &str = include_str!("watch/start.js");

/// Reads what the watcher saw and stops it.
const END: &str = include_str!("watch/end.js");

/// How long a script runs before a script that did nothing else reads as waiting.
pub(crate) const SLOW_MS: u128 = 1000;

/// The longest field name kept, in characters.
const MAX_FIELD_CHARS: usize = 24;

/// `script` with the watcher run first, in the same task, so that it sees which
/// changes the script made before it first yields.
pub(crate) fn watched(script: &Evaluate) -> Evaluate {
    Evaluate {
        script: Script::Expression(format!("{START}\n{}", script.expression())),
        args: Vec::new(),
    }
}

/// The call that reads what the watcher saw and stops it.
pub(crate) fn end() -> Evaluate {
    Evaluate {
        script: Script::Expression(END.to_owned()),
        args: Vec::new(),
    }
}

/// What the watcher reported. Missing fields read as nothing done.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Seen {
    gone: bool,
    href: Option<String>,
    was: Option<String>,
    dy: f64,
    clicked: Vec<Named>,
    filled: Vec<Named>,
    submitted: usize,
    changed: bool,
}

/// A node by role and name, as the watcher named it.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Named {
    role: String,
    name: String,
}

impl From<Named> for Target {
    fn from(n: Named) -> Self {
        Target::new(n.role, n.name.trim())
    }
}

/// What a script did, from the watcher's `report` and the script's `answer`.
pub(crate) fn did(report: &Value, answer: &Value, slow: bool) -> ScriptDid {
    let seen = Seen::deserialize(report).unwrap_or_default();
    let went = went(&seen);
    let scrolled = if went.is_some() || seen.dy.abs() < 1.0 {
        None
    } else if seen.dy > 0.0 {
        Some(ScrollTo::Down)
    } else {
        Some(ScrollTo::Up)
    };
    ScriptDid {
        went,
        clicked: seen.clicked.into_iter().map(Target::from).collect(),
        filled: seen.filled.into_iter().map(Target::from).collect(),
        submitted: seen.submitted,
        scrolled,
        changed: seen.changed,
        answer: shape(answer),
        slow,
    }
}

/// Where the page went, when the script loaded a new document or changed the URL
/// in place. A fragment alone is not a move.
fn went(seen: &Seen) -> Option<String> {
    let bare = |href: &str| {
        let mut url = Url::parse(href).ok()?;
        url.set_fragment(None);
        Some(url)
    };
    let now = bare(seen.href.as_deref()?)?;
    let moved = seen.gone || seen.was.as_deref().and_then(bare).as_ref() != Some(&now);
    moved.then(|| place(&now))
}

/// The shape of an answer, never its values.
fn shape(answer: &Value) -> Answer {
    match answer {
        Value::Null => Answer::Nothing,
        Value::Bool(_) => Answer::Flag,
        Value::Number(_) => Answer::Number,
        Value::String(s) if s.trim().is_empty() => Answer::Nothing,
        Value::String(s) => Answer::Text {
            lines: s
                .trim()
                .lines()
                .filter(|l| !l.trim().is_empty())
                .count()
                .max(1),
        },
        Value::Array(items) => list(items, None),
        Value::Object(map) => record(map),
    }
}

/// An object, or the list it carries: `{ videos: [...], total: 115 }` reads as a
/// list of videos.
fn record(map: &Map<String, Value>) -> Answer {
    let longest = map
        .iter()
        .filter_map(|(k, v)| v.as_array().map(|a| (k, a)))
        .max_by_key(|(_, a)| a.len());
    if let Some((key, items)) = longest
        && items.len() > 1
    {
        return list(items, plain(key).filter(|n| n.ends_with('s')));
    }
    if map.is_empty() {
        return Answer::Nothing;
    }
    Answer::Record {
        fields: fields(map.keys()),
    }
}

fn list(items: &[Value], noun: Option<String>) -> Answer {
    let fields = match items.first() {
        Some(Value::Object(first)) => fields(first.keys()),
        _ => Vec::new(),
    };
    Answer::List {
        items: items.len(),
        noun,
        fields,
    }
}

/// Field names made plain, such as `durationText` as `duration text`. Names that
/// do not read as words are counted but not named, as an empty string.
fn fields<'a>(keys: impl Iterator<Item = &'a String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for key in keys {
        let name = plain(key).unwrap_or_default();
        if name.is_empty() || !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

/// A key as lowercase words: `watchedPercent` and `watched_percent` as
/// `watched percent`. `None` unless it reads as a short name made of letters.
fn plain(key: &str) -> Option<String> {
    let mut words = String::new();
    let mut prev_lower = false;
    for c in key.chars() {
        if c == '_' || c == '-' || c == ' ' {
            words.push(' ');
            prev_lower = false;
        } else if c.is_ascii_alphanumeric() {
            if c.is_ascii_uppercase() && prev_lower {
                words.push(' ');
            }
            prev_lower = c.is_ascii_lowercase() || c.is_ascii_digit();
            words.push(c.to_ascii_lowercase());
        } else {
            return None;
        }
    }
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    let letters = words.chars().filter(char::is_ascii_alphabetic).count();
    (letters >= 2 && words.chars().count() <= MAX_FIELD_CHARS).then_some(words)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_watcher_runs_first_in_the_same_call() {
        let script = Evaluate::new(Script::Function("(n) => n".into()), vec![json!(2)]).unwrap();
        let watched = watched(&script);
        assert!(watched.args.is_empty());
        let source = watched.expression();
        assert!(source.starts_with("// Runs just before"), "{source}");
        assert!(source.ends_with("\n((n) => n)(...[2])"), "{source}");
    }

    #[test]
    fn a_youtube_read_is_a_list_of_videos_with_its_fields() {
        let answer = json!({
            "total": 115,
            "videos": [
                { "title": "a", "durationText": "3:01", "watched_percent": 40 },
                { "title": "b", "durationText": "9:12", "watched_percent": 0 },
            ],
        });
        let did = did(
            &json!({ "href": "https://x.com/a", "was": "https://x.com/a" }),
            &answer,
            false,
        );
        assert_eq!(
            did,
            ScriptDid {
                answer: Answer::List {
                    items: 2,
                    noun: Some("videos".into()),
                    // In key order, as JSON objects keep them.
                    fields: vec![
                        "duration text".into(),
                        "title".into(),
                        "watched percent".into()
                    ],
                },
                ..ScriptDid::default()
            }
        );
    }

    #[test]
    fn answers_are_read_by_shape_only() {
        assert_eq!(shape(&json!(null)), Answer::Nothing);
        assert_eq!(shape(&json!(" ")), Answer::Nothing);
        assert_eq!(shape(&json!(true)), Answer::Flag);
        assert_eq!(shape(&json!(3.5)), Answer::Number);
        assert_eq!(shape(&json!("a\n\nb\nc")), Answer::Text { lines: 3 });
        assert_eq!(
            shape(&json!(["a", "b"])),
            Answer::List {
                items: 2,
                noun: None,
                fields: vec![]
            }
        );
        // A key that is no name is counted, not named. One list of one is no list.
        assert_eq!(
            shape(&json!({ "url": "u", "$x": 1, "rows": [1] })),
            Answer::Record {
                fields: vec![String::new(), "rows".into(), "url".into()]
            }
        );
        // A list key that is not a plural names nothing.
        assert_eq!(
            shape(&json!({ "data": [{ "a1": 1 }, {}] })),
            Answer::List {
                items: 2,
                noun: None,
                fields: vec![String::new()]
            }
        );
        assert_eq!(shape(&json!({})), Answer::Nothing);
    }

    #[test]
    fn plain_names_read_as_words() {
        assert_eq!(plain("durationText").as_deref(), Some("duration text"));
        assert_eq!(plain("watched_percent").as_deref(), Some("watched percent"));
        assert_eq!(plain("URL").as_deref(), Some("url"));
        assert_eq!(plain("x"), None);
        assert_eq!(plain("0"), None);
        assert_eq!(plain("a.b"), None);
        assert_eq!(plain("aVeryLongFieldNameThatGoesOnAndOn"), None);
    }

    #[test]
    fn effects_name_clicks_fields_scrolls_and_moves() {
        let report = json!({
            "href": "https://shop.test/cart?id=9#top",
            "was": "https://shop.test/list",
            "dy": 600,
            "clicked": [{ "role": "button", "name": " Add to cart " }],
            "filled": [{ "role": "textbox", "name": "Quantity" }],
            "submitted": 1,
            "changed": true,
        });
        let did = did(&report, &json!(null), false);
        assert_eq!(did.went.as_deref(), Some("shop.test/cart"));
        assert_eq!(did.clicked, [Target::new("button", "Add to cart")]);
        assert_eq!(did.filled, [Target::new("textbox", "Quantity")]);
        assert_eq!(did.submitted, 1);
        // A move says where; a scroll on the way there says nothing more.
        assert_eq!(did.scrolled, None);
        assert!(did.changed);
    }

    #[test]
    fn a_fragment_is_no_move_and_a_new_document_is() {
        let same = json!({ "href": "https://a.test/p#2", "was": "https://a.test/p#1", "dy": -300 });
        let did_same = did(&same, &json!(1), false);
        assert_eq!(did_same.went, None);
        assert_eq!(did_same.scrolled, Some(ScrollTo::Up));
        let gone = json!({ "gone": true, "href": "https://a.test/p" });
        assert_eq!(
            did(&gone, &json!(1), false).went.as_deref(),
            Some("a.test/p")
        );
        // A report that cannot be read says nothing was seen.
        assert_eq!(
            did(&json!("nonsense"), &json!(null), true),
            ScriptDid {
                slow: true,
                ..ScriptDid::default()
            }
        );
    }
}
