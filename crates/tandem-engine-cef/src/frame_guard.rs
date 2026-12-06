//! Which pages must never have their last frame captured, read without CEF. See
//! `docs/adr/0061-last-frame-on-for-everyone.md`.
//!
//! A page whose main document says `Cache-Control: no-store` asked not to be
//! kept, as Safari keeps such pages out of its back and forward cache. A page
//! with a password or one-time code typed, or its field focused, may show the
//! secret or the moment it was typed. Neither is captured. A check that cannot
//! answer counts as a refusal.

use serde_json::{Value, json};

/// True when a `Cache-Control` header value has the `no-store` directive.
pub(crate) fn forbids_storing(cache_control: &str) -> bool {
    cache_control.split(',').any(|directive| {
        directive
            .split('=')
            .next()
            .is_some_and(|name| name.trim().eq_ignore_ascii_case("no-store"))
    })
}

/// Script that answers true when the page holds a secret field in use: the
/// focused element is a password or one-time code field, or one has a value.
const SECRET_FIELDS: &str = r#"(() => {
  const secret = (e) => e instanceof HTMLInputElement &&
    (e.type === 'password' || /\bone-time-code\b/i.test(e.autocomplete || ''));
  if (secret(document.activeElement)) return true;
  for (const e of document.querySelectorAll('input')) {
    if (secret(e) && e.value) return true;
  }
  return false;
})()"#;

/// The `Runtime.evaluate` parameters for the secret field check.
pub(crate) fn secret_check() -> Value {
    json!({ "expression": SECRET_FIELDS, "returnByValue": true, "silent": true })
}

/// True unless the check's reply says plainly that no secret field is in use.
pub(crate) fn shows_secret(reply: &Value) -> bool {
    reply["result"]["value"].as_bool() != Some(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_store_is_read_from_any_directive() {
        assert!(forbids_storing("no-store"));
        assert!(forbids_storing("private, No-Store, max-age=0"));
        assert!(!forbids_storing("no-cache, max-age=0"));
        assert!(!forbids_storing(""));
        assert!(!forbids_storing("x-no-store-hint=1"));
    }

    #[test]
    fn only_a_plain_false_allows_the_capture() {
        assert!(!shows_secret(
            &json!({"result": {"type": "boolean", "value": false}})
        ));
        assert!(shows_secret(
            &json!({"result": {"type": "boolean", "value": true}})
        ));
        assert!(shows_secret(&json!({"exceptionDetails": {}})));
        assert!(shows_secret(&json!({})));
    }

    #[test]
    fn the_check_returns_its_value() {
        let p = secret_check();
        assert_eq!(p["returnByValue"], true);
        assert!(
            p["expression"]
                .as_str()
                .is_some_and(|s| s.contains("password"))
        );
    }
}
