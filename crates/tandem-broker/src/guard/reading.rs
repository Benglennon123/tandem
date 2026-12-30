//! Page JavaScript that only reads runs without asking the human.
//!
//! The engine runs the script where nothing it does can change the page, start a
//! request or go on after the call, and gives no answer when the script tries. That,
//! not the script's text, is what makes it a read. Two reads still ask, since an agent
//! has no need of what they find:
//!
//! - any script on a page with a filled password field
//! - a script that names cookies or the site's storage, where sites keep sign-in
//!   tokens. This goes by the script's text, so it stops an honest script, not one
//!   written to hide the name.

use serde_json::Value;
use tandem_core::{Evaluate, Script};
use tandem_engine::{EngineError, Page};

/// Whether no password field in the page's document is filled.
const NO_PASSWORDS: &str =
    "[...document.querySelectorAll('input[type=password]')].every((i) => !i.value)";

/// What names a place where sites keep sign-in tokens, in lower case.
const TOKENS: [&str; 5] = [
    "cookie",
    "localstorage",
    "sessionstorage",
    "indexeddb",
    "caches",
];

/// Whether `script` names cookies or the site's storage.
fn names_tokens(script: &Evaluate) -> bool {
    let source = script.expression().to_lowercase();
    TOKENS.iter().any(|t| source.contains(t))
}

/// What a script that fetches or waits is written with.
const WAITING: [&str; 5] = ["async", "await", "then", "fetch", "XMLHttpRequest"];

/// Whether `script` fetches or waits, by the words in its text. Such a script is told
/// how to read pages instead of being put to the human.
pub(crate) fn waits(script: &Evaluate) -> bool {
    script
        .expression()
        .split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$'))
        .any(|word| WAITING.contains(&word))
}

/// The answer of a script that only reads, or `None` when the human must be asked.
///
/// # Errors
/// The page's error when a script that only reads threw, or an engine error.
pub(crate) async fn read(
    page: &mut dyn Page,
    script: &Evaluate,
) -> Result<Option<Value>, EngineError> {
    if names_tokens(script) {
        return Ok(None);
    }
    let probe = Evaluate {
        script: Script::Expression(NO_PASSWORDS.to_owned()),
        args: Vec::new(),
    };
    if page.read(probe).await? != Some(Value::Bool(true)) {
        return Ok(None);
    }
    page.read(script.clone()).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_that_name_tokens_are_told_apart() {
        let names = |s: &str| {
            names_tokens(&Evaluate::new(Script::Expression(s.to_owned()), vec![]).unwrap())
        };
        assert!(names("document.cookie"));
        assert!(names("window.localStorage.token"));
        assert!(!names("document.body.innerText"));
    }

    #[test]
    fn scripts_that_fetch_or_wait_are_told_apart() {
        let waits =
            |s: &str| waits(&Evaluate::new(Script::Expression(s.to_owned()), vec![]).unwrap());
        assert!(waits("async () => document.title"));
        assert!(waits("fetch('item.html').then((r) => r.text())"));
        assert!(!waits("document.querySelector('#go').click()"));
        assert!(!waits("window.fetched + strengthen"));
    }
}
