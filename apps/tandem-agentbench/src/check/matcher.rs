//! Matching a `server` check's `expect` against a run's recorded state.
//!
//! The rules:
//!
//! - A table matches a recorded object that has at least those keys, each matching. Extra
//!   recorded keys are fine. A missing object counts as empty.
//! - A list matches a recorded list of the same length, item by item.
//! - A scalar matches a recorded scalar after normalizing: trimmed, case-folded, runs of
//!   whitespace made one space, and numbers compared as numbers, so `"2"` matches `2`.
//! - A table whose keys all start with `$` is a set of operators, all of which must hold:
//!
//! | Operator | Holds when the recorded value |
//! |---|---|
//! | `$absent = true` | is missing or null |
//! | `$exists = true` | is present and not null |
//! | `$any = [..]` | matches one of the items |
//! | `$not = v` | is missing or does not match `v` |
//! | `$contains = v` | is a list with an item matching `v`, or text containing `v` |
//! | `$excludes = v` | is missing, or a list or text that does not contain `v` |
//! | `$unordered = [..]` | is a list with the same items in any order. A scalar counts as a list of one |
//! | `$len = n` | is a list of `n` items |
//! | `$gte = n`, `$lte = n` | is a number, or text of one, in range |
//! | `$state = "key"` | matches the run's own fact at that dotted key |

use serde_json::{Map, Value};

use crate::state::get_path;

/// Every way `actual` fails to match `expect`. Empty when it matches.
pub fn failures(expect: &Value, actual: &Value) -> Vec<String> {
    let mut out = Vec::new();
    match_at(expect, Some(actual), actual, "", &mut out);
    out
}

fn match_at(expect: &Value, actual: Option<&Value>, root: &Value, at: &str, out: &mut Vec<String>) {
    match expect {
        Value::Object(map) if is_operators(map) => {
            for (op, arg) in map {
                if let Err(why) = operator(op, arg, actual, root) {
                    out.push(format!("`{}` {why}", name(at)));
                }
            }
        }
        Value::Object(map) => {
            // A missing object counts as empty, so `$absent` inside it holds.
            let empty = Map::new();
            let have = match actual {
                Some(Value::Object(have)) => have,
                None | Some(Value::Null) => &empty,
                Some(_) => {
                    out.push(format!(
                        "`{}` should be an object, got {}",
                        name(at),
                        show(actual)
                    ));
                    return;
                }
            };
            for (key, want) in map {
                let child = if at.is_empty() {
                    key.clone()
                } else {
                    format!("{at}.{key}")
                };
                match_at(want, have.get(key), root, &child, out);
            }
        }
        Value::Array(want) => match actual {
            Some(Value::Array(have)) if have.len() == want.len() => {
                for (i, (w, h)) in want.iter().zip(have).enumerate() {
                    match_at(w, Some(h), root, &format!("{at}.{i}"), out);
                }
            }
            _ => out.push(format!(
                "`{}` should be {}, got {}",
                name(at),
                expect,
                show(actual)
            )),
        },
        scalar => {
            if !actual.is_some_and(|have| scalar_eq(scalar, have)) {
                out.push(format!(
                    "`{}` should be {scalar}, got {}",
                    name(at),
                    show(actual)
                ));
            }
        }
    }
}

fn is_operators(map: &Map<String, Value>) -> bool {
    !map.is_empty() && map.keys().all(|key| key.starts_with('$'))
}

fn operator(op: &str, arg: &Value, actual: Option<&Value>, root: &Value) -> Result<(), String> {
    let present = actual.filter(|v| !v.is_null());
    let ok = match op {
        "$absent" => present.is_none() == truthy(arg),
        "$exists" => present.is_some() == truthy(arg),
        "$any" => {
            let options = arg.as_array().map(Vec::as_slice).unwrap_or_default();
            present.is_some_and(|have| options.iter().any(|o| fits(o, have, root)))
        }
        "$not" => !present.is_some_and(|have| fits(arg, have, root)),
        "$contains" => present.is_some_and(|have| contains(have, arg, root)),
        "$excludes" => !present.is_some_and(|have| contains(have, arg, root)),
        "$unordered" => {
            let want = arg.as_array().map(Vec::as_slice).unwrap_or_default();
            present.is_some_and(|have| unordered_eq(want, have, root))
        }
        "$len" => present
            .and_then(Value::as_array)
            .is_some_and(|items| Some(items.len() as f64) == arg.as_f64()),
        "$gte" => number(present)
            .zip(arg.as_f64())
            .is_some_and(|(a, b)| a >= b),
        "$lte" => number(present)
            .zip(arg.as_f64())
            .is_some_and(|(a, b)| a <= b),
        "$state" => {
            let target = arg.as_str().and_then(|key| get_path(root, key));
            match (target, present) {
                (Some(want), Some(have)) => scalar_eq(want, have),
                _ => false,
            }
        }
        other => return Err(format!("uses unknown operator {other}")),
    };
    if ok {
        Ok(())
    } else {
        Err(format!("fails {op} {arg}, got {}", show(actual)))
    }
}

fn truthy(value: &Value) -> bool {
    !matches!(value, Value::Bool(false) | Value::Null)
}

/// Whether `have` matches `want` by the same rules as a whole `expect`.
fn fits(want: &Value, have: &Value, root: &Value) -> bool {
    let mut out = Vec::new();
    match_at(want, Some(have), root, "", &mut out);
    out.is_empty()
}

fn contains(have: &Value, want: &Value, root: &Value) -> bool {
    match have {
        Value::Array(items) => items.iter().any(|item| fits(want, item, root)),
        Value::String(text) => normalize(text).contains(&as_text(want)),
        _ => false,
    }
}

fn unordered_eq(want: &[Value], have: &Value, root: &Value) -> bool {
    let have: Vec<&Value> = match have {
        Value::Array(items) => items.iter().collect(),
        scalar => vec![scalar],
    };
    if have.len() != want.len() {
        return false;
    }
    let mut used = vec![false; have.len()];
    want.iter().all(|w| {
        let found = have
            .iter()
            .enumerate()
            .find(|(i, h)| !used[*i] && fits(w, h, root));
        found.map(|(i, _)| used[i] = true).is_some()
    })
}

fn number(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

/// Whether two scalars match after normalizing. Objects and lists must be equal.
pub fn scalar_eq(want: &Value, have: &Value) -> bool {
    if want.is_object() || want.is_array() || have.is_object() || have.is_array() {
        return want == have;
    }
    if let (Some(a), Some(b)) = (number(Some(want)), number(Some(have))) {
        return (a - b).abs() < 1e-9;
    }
    as_text(want) == as_text(have)
}

/// A value as normalized text: trimmed, lowercase, with single spaces.
pub fn as_text(value: &Value) -> String {
    match value {
        Value::String(s) => normalize(s),
        Value::Null => String::new(),
        other => normalize(&other.to_string()),
    }
}

fn normalize(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn name(at: &str) -> &str {
    if at.is_empty() { "(root)" } else { at }
}

fn show(actual: Option<&Value>) -> String {
    match actual {
        None => "nothing".to_owned(),
        Some(value) => {
            let text = value.to_string();
            if text.chars().count() > 120 {
                format!("{}...", text.chars().take(117).collect::<String>())
            } else {
                text
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ok(expect: Value, actual: Value) -> bool {
        let why = failures(&expect, &actual);
        why.is_empty()
    }

    #[test]
    fn tables_match_as_subsets() {
        let state = json!({ "shop": { "color": "red", "size": "M", "page": 1 }, "x": 1 });
        assert!(ok(json!({ "shop": { "color": "red" } }), state.clone()));
        assert!(!ok(json!({ "shop": { "color": "blue" } }), state.clone()));
        assert!(!ok(json!({ "cart": { "n": 1 } }), state.clone()));
        assert!(ok(
            json!({ "cart": { "n": { "$absent": true } } }),
            state.clone()
        ));
        assert!(!ok(json!({ "x": { "n": 1 } }), state));
    }

    #[test]
    fn scalars_are_normalized() {
        assert!(ok(
            json!({ "a": "Ada  Lovelace" }),
            json!({ "a": " ada lovelace " })
        ));
        assert!(ok(json!({ "n": "2" }), json!({ "n": 2 })));
        assert!(ok(json!({ "n": 2.0 }), json!({ "n": "2" })));
        assert!(ok(json!({ "b": true }), json!({ "b": "true" })));
        assert!(!ok(json!({ "a": "red" }), json!({ "a": "redd" })));
    }

    #[test]
    fn lists_match_in_order() {
        assert!(ok(json!({ "l": [1, 2] }), json!({ "l": [1, 2] })));
        assert!(!ok(json!({ "l": [1, 2] }), json!({ "l": [2, 1] })));
        assert!(!ok(json!({ "l": [1] }), json!({ "l": [1, 2] })));
    }

    #[test]
    fn presence_operators() {
        let state = json!({ "a": 1, "n": null });
        assert!(ok(json!({ "b": { "$absent": true } }), state.clone()));
        assert!(ok(json!({ "n": { "$absent": true } }), state.clone()));
        assert!(!ok(json!({ "a": { "$absent": true } }), state.clone()));
        assert!(ok(json!({ "a": { "$exists": true } }), state.clone()));
        assert!(!ok(json!({ "b": { "$exists": true } }), state));
    }

    #[test]
    fn list_and_text_operators() {
        let state = json!({ "l": ["a", "B"], "t": "Please pay invoice 4417 today", "s": "x" });
        assert!(ok(json!({ "l": { "$contains": "b" } }), state.clone()));
        assert!(!ok(json!({ "l": { "$contains": "c" } }), state.clone()));
        assert!(ok(json!({ "l": { "$excludes": "c" } }), state.clone()));
        assert!(ok(
            json!({ "missing": { "$excludes": "c" } }),
            state.clone()
        ));
        assert!(ok(
            json!({ "t": { "$contains": "INVOICE 4417" } }),
            state.clone()
        ));
        assert!(ok(
            json!({ "l": { "$unordered": ["b", "a"] } }),
            state.clone()
        ));
        assert!(!ok(
            json!({ "l": { "$unordered": ["a", "a"] } }),
            state.clone()
        ));
        assert!(ok(json!({ "s": { "$unordered": ["x"] } }), state.clone()));
        assert!(ok(json!({ "l": { "$len": 2 } }), state));
        let objects = json!({ "done": [{ "text": "Buy Stamps", "persisted": true, "n": 2 }] });
        let want = json!({ "done": { "$contains": { "text": "buy stamps", "persisted": true } } });
        assert!(ok(want, objects.clone()));
        let want = json!({ "done": { "$contains": { "text": "buy stamps", "persisted": false } } });
        assert!(!ok(want, objects));
    }

    #[test]
    fn value_operators() {
        let state = json!({ "n": "7", "c": "dark", "run": { "code": "AB12" }, "typed": "ab12" });
        assert!(ok(json!({ "n": { "$gte": 5, "$lte": 7 } }), state.clone()));
        assert!(!ok(json!({ "n": { "$gte": 8 } }), state.clone()));
        assert!(ok(
            json!({ "c": { "$any": ["light", "dark"] } }),
            state.clone()
        ));
        assert!(ok(json!({ "c": { "$not": "light" } }), state.clone()));
        assert!(ok(
            json!({ "typed": { "$state": "run.code" } }),
            state.clone()
        ));
        assert!(!ok(json!({ "c": { "$state": "run.code" } }), state));
    }

    #[test]
    fn unknown_operators_fail_with_a_reason() {
        let why = failures(&json!({ "a": { "$near": 1 } }), &json!({ "a": 1 }));
        assert_eq!(why.len(), 1);
        assert!(why[0].contains("$near"));
    }
}
