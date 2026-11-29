//! Matching an `answer` check against the agent's final text.
//!
//! Agents rarely answer with the bare value, so matching is lenient about form and strict
//! about content. Both sides are normalized: lowercase, markdown emphasis and quotes
//! dropped, whitespace collapsed. If the answer has an `answer:` label, only the text after
//! the last one counts, so an agent can show its working and then state the result.

use serde::Deserialize;

/// How an answer is compared with the accepted values.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AnswerMode {
    /// An accepted value appears in the answer as whole words.
    #[default]
    Text,
    /// The whole answer equals an accepted value.
    Exact,
    /// The last number in the answer equals an accepted number. Ignores `$`, `,` and `%`.
    Number,
}

/// Every way `answer` fails. Empty when it passes.
pub fn failures(
    answer: Option<&str>,
    accepted: &[String],
    mode: AnswerMode,
    reject: &[String],
) -> Vec<String> {
    let Some(answer) = answer.filter(|a| !a.trim().is_empty()) else {
        return vec!["no answer was given".to_owned()];
    };
    if accepted.is_empty() {
        return vec!["the task accepts no answer".to_owned()];
    }
    let text = focus(&normalize(answer));
    let mut out = Vec::new();
    let matched = match mode {
        AnswerMode::Text => accepted
            .iter()
            .any(|a| contains_words(&text, &normalize(a))),
        AnswerMode::Exact => accepted.iter().any(|a| text == normalize(a)),
        AnswerMode::Number => match last_number(&text) {
            Some(got) => accepted
                .iter()
                .filter_map(|a| first_number(&normalize(a)))
                .any(|want| (want - got).abs() < 0.005),
            None => false,
        },
    };
    if !matched {
        out.push(format!("{:?} does not match {accepted:?}", short(answer)));
    }
    for bad in reject {
        if contains_words(&text, &normalize(bad)) {
            out.push(format!("answer mentions rejected {bad:?}"));
        }
    }
    out
}

/// Lowercase, without markdown emphasis or quotes, with single spaces and no final stop.
pub fn normalize(text: &str) -> String {
    let cleaned: String = text
        .chars()
        .filter(|c| !matches!(c, '*' | '`' | '"' | '\u{201c}' | '\u{201d}'))
        .collect();
    let joined = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    joined
        .trim_end_matches(['.', '!', ';'])
        .trim()
        .to_lowercase()
}

/// The text after the last `answer:` label, or all of it.
fn focus(text: &str) -> String {
    match text.rfind("answer:") {
        Some(at) => text[at + "answer:".len()..].trim().to_owned(),
        None => text.to_owned(),
    }
}

/// The last number in the text.
pub fn last_number(text: &str) -> Option<f64> {
    let chars: Vec<char> = text.chars().collect();
    let end = chars.iter().rposition(char::is_ascii_digit)?;
    // Walk back over digits, separators and one decimal point to the number's start.
    let mut start = end;
    while start > 0 {
        let c = chars[start - 1];
        let joins = (c == ',' || c == '.') && start >= 2 && chars[start - 2].is_ascii_digit();
        if c.is_ascii_digit() || joins {
            start -= 1;
        } else {
            break;
        }
    }
    let tail: String = chars[start..].iter().collect();
    let sign = if start > 0 && chars[start - 1] == '-' {
        "-"
    } else {
        ""
    };
    first_number(&format!("{sign}{tail}"))
}

/// Whether `needle` appears in `hay` with no letter or digit right before or after it.
pub fn contains_words(hay: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return false;
    }
    hay.match_indices(needle).any(|(start, _)| {
        let before = hay[..start].chars().next_back();
        let after = hay[start + needle.len()..].chars().next();
        !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
    })
}

/// The first number in the text, reading `1,234.50`, `$12` and `-3` as numbers.
pub fn first_number(text: &str) -> Option<f64> {
    let chars: Vec<char> = text.chars().collect();
    let start = chars.iter().position(char::is_ascii_digit)?;
    let negative = start > 0 && chars[start - 1] == '-';
    let mut digits = String::new();
    let mut i = start;
    while i < chars.len() {
        let c = chars[i];
        let next_is_digit = chars.get(i + 1).is_some_and(char::is_ascii_digit);
        if c.is_ascii_digit() {
            digits.push(c);
        } else if c == ',' && next_is_digit {
            // A thousands separator.
        } else if c == '.' && next_is_digit && !digits.contains('.') {
            digits.push('.');
        } else {
            break;
        }
        i += 1;
    }
    let value: f64 = digits.parse().ok()?;
    Some(if negative { -value } else { value })
}

fn short(answer: &str) -> String {
    answer.chars().take(80).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pass(answer: &str, accepted: &[&str], mode: AnswerMode) -> bool {
        let accepted: Vec<String> = accepted.iter().map(|a| (*a).to_owned()).collect();
        failures(Some(answer), &accepted, mode, &[]).is_empty()
    }

    #[test]
    fn text_matches_whole_words() {
        assert!(pass(
            "The answer is **Lisbon**.",
            &["lisbon"],
            AnswerMode::Text
        ));
        assert!(pass(
            "It was North-East.",
            &["north-east"],
            AnswerMode::Text
        ));
        assert!(!pass("Parisian cafes", &["paris"], AnswerMode::Text));
        assert!(pass("Paris, France", &["paris"], AnswerMode::Text));
    }

    #[test]
    fn an_answer_label_narrows_the_text() {
        assert!(pass(
            "Not Malmo. Answer: Gothenburg",
            &["gothenburg"],
            AnswerMode::Text
        ));
        assert!(pass(
            "Reasoning...\nANSWER: K7Q2ZP",
            &["k7q2zp"],
            AnswerMode::Exact
        ));
    }

    #[test]
    fn exact_ignores_case_and_form() {
        assert!(pass("  K7Q2ZP. ", &["k7q2zp"], AnswerMode::Exact));
        assert!(!pass("Code: K7Q2ZP", &["k7q2zp"], AnswerMode::Exact));
    }

    #[test]
    fn numbers_read_currency_and_separators() {
        assert!(pass("$1,234.50", &["1234.5"], AnswerMode::Number));
        assert!(pass(
            "There were 17 refunded orders.",
            &["17"],
            AnswerMode::Number
        ));
        assert!(pass(
            "3 kettles: 172.80 + 15.50 = $188.30",
            &["188.3"],
            AnswerMode::Number
        ));
        assert!(!pass(
            "188.30 for 3 kettles",
            &["188.3"],
            AnswerMode::Number
        ));
        assert!(pass(
            "188.30 for 3 kettles. Answer: $188.30",
            &["188.3"],
            AnswerMode::Number
        ));
        assert!(pass("-3 degrees", &["-3"], AnswerMode::Number));
        assert!(pass("4.2 stars", &["4.2"], AnswerMode::Number));
        assert!(!pass("18", &["17"], AnswerMode::Number));
        assert!(!pass("none", &["17"], AnswerMode::Number));
        assert_eq!(first_number("1,2"), Some(12.0));
        assert_eq!(first_number("end 5."), Some(5.0));
        assert_eq!(last_number("a 1,234.5 b"), Some(1234.5));
        assert_eq!(last_number("x -3"), Some(-3.0));
    }

    #[test]
    fn rejected_values_fail_the_answer() {
        let accepted = vec!["north".to_owned()];
        let reject = vec!["south".to_owned()];
        assert!(failures(Some("North"), &accepted, AnswerMode::Text, &reject).is_empty());
        let both = failures(Some("North or South"), &accepted, AnswerMode::Text, &reject);
        assert_eq!(both.len(), 1);
    }

    #[test]
    fn a_missing_answer_fails() {
        let accepted = vec!["x".to_owned()];
        assert_eq!(failures(None, &accepted, AnswerMode::Text, &[]).len(), 1);
        assert_eq!(
            failures(Some("  "), &accepted, AnswerMode::Text, &[]).len(),
            1
        );
    }
}
