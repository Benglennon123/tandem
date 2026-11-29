//! The rules a recipe must pass before it is saved.
//!
//! A recipe keeps no refs, no tab IDs and no secrets. Refs and tab IDs die with their
//! page and tab, so a script that holds one cannot replay. Secrets stay with the human.

use crate::RecipesError;
use crate::recipe::Param;

/// The longest script a recipe keeps.
pub const MAX_CODE_BYTES: usize = 32 * 1024;
/// The longest recipe name.
pub const MAX_NAME_CHARS: usize = 64;

/// Words that mark a field or input as a secret.
const SECRET_WORDS: &[&str] = &[
    "password",
    "passwd",
    "passcode",
    "passphrase",
    "one-time",
    "one time",
    "otp",
    "2fa",
    "verification code",
    "security code",
    "cvv",
    "cvc",
    "card number",
    "token",
    "secret",
    "api key",
    "apikey",
];

/// Whether a field or input named `name` looks like it holds a secret.
#[must_use]
pub fn secret_like(name: &str) -> bool {
    let name = name.to_lowercase().replace(['_', '-'], " ");
    if SECRET_WORDS
        .iter()
        .any(|w| name.contains(&w.replace('-', " ")))
    {
        return true;
    }
    // "PIN" only as a word, so "shipping" and "pink" are fine.
    name.split(|c: char| !c.is_ascii_alphanumeric())
        .any(|word| word == "pin")
}

/// Checks a recipe before it is saved.
///
/// # Errors
/// [`RecipesError::Refused`] with what to change.
pub fn check(name: &str, params: &[Param], code: &str) -> Result<(), RecipesError> {
    let refuse = |m: String| Err(RecipesError::Refused(m));
    let good_name = !name.is_empty()
        && name.chars().count() <= MAX_NAME_CHARS
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if !good_name {
        return refuse(format!(
            "name a recipe with lowercase letters, digits and dashes, at most {MAX_NAME_CHARS}, such as `ship-orders`"
        ));
    }
    if code.trim().is_empty() {
        return refuse("the script is empty".to_owned());
    }
    if code.len() > MAX_CODE_BYTES {
        return refuse(format!("the script is over {} KB", MAX_CODE_BYTES / 1024));
    }
    for p in params {
        let ident = p
            .name
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
            && p.name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_');
        if !ident {
            return refuse(format!(
                "input `{}` must be a plain identifier, such as `customer`",
                p.name
            ));
        }
        if secret_like(&p.name) || secret_like(&p.description) {
            return refuse(format!(
                "input `{}` looks like a secret. Recipes never take passwords or codes: start the recipe after the sign-in",
                p.name
            ));
        }
    }
    let literals = strings(code);
    if let Some(r) = literals.iter().find(|s| is_ref(s)) {
        return refuse(format!(
            "the script holds the ref '{r}', which dies with its page. Find it with tandem.locate(tab, {{ role, name, near }}) instead"
        ));
    }
    if let Some(id) = literals.iter().find(|s| is_tab_id(s)) {
        return refuse(format!(
            "the script holds the tab ID '{id}'. Use `tab`, the tab the recipe runs in"
        ));
    }
    Ok(())
}

/// Whether `s` reads as a node ref, such as `e123` or `f2e45`.
fn is_ref(s: &str) -> bool {
    let rest = match s.strip_prefix('f') {
        Some(after) => {
            let digits = after.chars().take_while(char::is_ascii_digit).count();
            if digits == 0 {
                return false;
            }
            &after[digits..]
        }
        None => s,
    };
    rest.strip_prefix('e')
        .is_some_and(|d| !d.is_empty() && d.chars().all(|c| c.is_ascii_digit()))
}

/// Whether `s` reads as a tab ID, a UUID.
fn is_tab_id(s: &str) -> bool {
    let parts: Vec<&str> = s.split('-').collect();
    parts.iter().map(|p| p.len()).eq([8, 4, 4, 4, 12])
        && parts
            .iter()
            .all(|p| p.chars().all(|c| c.is_ascii_hexdigit()))
}

/// The string literals in a script, skipping comments. Template literals count as one
/// string each, holes and all.
#[must_use]
pub fn strings(code: &str) -> Vec<String> {
    let chars: Vec<char> = code.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        match c {
            '/' if next == Some('/') => {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
            }
            '/' if next == Some('*') => {
                i += 2;
                while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                    i += 1;
                }
                i += 2;
            }
            '\'' | '"' | '`' => {
                let mut s = String::new();
                i += 1;
                while i < chars.len() && chars[i] != c {
                    if chars[i] == '\\' && i + 1 < chars.len() {
                        i += 1;
                    }
                    s.push(chars[i]);
                    i += 1;
                }
                out.push(s);
                i += 1;
            }
            _ => i += 1,
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(name: &str) -> Param {
        Param {
            name: name.to_owned(),
            description: String::new(),
        }
    }

    #[test]
    fn secrets_are_spotted_by_name() {
        for name in [
            "Password",
            "new_password",
            "PIN",
            "Card number",
            "One-time code",
            "api_key",
        ] {
            assert!(secret_like(name), "{name}");
        }
        for name in ["Shipping address", "Pink", "Customer", "Email"] {
            assert!(!secret_like(name), "{name}");
        }
    }

    #[test]
    fn a_good_recipe_passes() {
        let code = "const row = tandem.locate(tab, { role: 'row', name: params.customer });\nreturn row.name;";
        check("ship-orders", &[p("customer")], code).unwrap();
    }

    #[test]
    fn refs_tab_ids_and_secret_inputs_are_refused() {
        let refused = |name: &str, params: &[Param], code: &str| match check(name, params, code) {
            Err(RecipesError::Refused(m)) => m,
            other => panic!("{other:?}"),
        };
        assert!(refused("ship", &[], "tandem.click(tab, 'e123')").contains("ref 'e123'"));
        assert!(refused("ship", &[], "tandem.click(tab, \"f2e45\")").contains("ref 'f2e45'"));
        assert!(
            refused(
                "ship",
                &[],
                "tandem.snapshot('6f1c2a7e-1b2c-4d3e-8f90-1234567890ab')"
            )
            .contains("tab ID")
        );
        assert!(refused("ship", &[p("password")], "return 1").contains("looks like a secret"));
        assert!(refused("Ship Orders", &[], "return 1").contains("lowercase"));
        assert!(refused("ship", &[p("a b")], "return 1").contains("plain identifier"));
        assert!(refused("ship", &[], "  ").contains("empty"));
        // Comments and names that only look like refs are fine.
        check("ship", &[], "// was 'e12'\nreturn ['edit', 'e', 'e1x'];").unwrap();
    }

    #[test]
    fn strings_skip_comments_and_keep_escapes() {
        let code = r#"a('x\'y'); /* 'no' */ b("z"); // 'no'
c(`t ${1}`)"#;
        assert_eq!(strings(code), ["x'y", "z", "t ${1}"]);
    }
}
