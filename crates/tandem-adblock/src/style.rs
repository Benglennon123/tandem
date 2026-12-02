//! Turns hiding rules into a stylesheet.
//!
//! Each selector gets its own rule. One selector a browser does not know makes it drop
//! the whole rule it sits in, so a shared rule would let one bad line undo the rest.

use std::fmt::Write;

/// A stylesheet that hides every element `selectors` match, or `None` for none.
/// Selectors that could end the rule early are left out.
pub(crate) fn stylesheet(selectors: impl IntoIterator<Item = String>) -> Option<String> {
    let mut selectors: Vec<String> = selectors.into_iter().filter(|s| is_safe(s)).collect();
    if selectors.is_empty() {
        return None;
    }
    selectors.sort_unstable();
    let mut css = String::with_capacity(selectors.iter().map(|s| s.len() + 28).sum());
    for selector in selectors {
        let _ = writeln!(css, "{selector}{{display:none!important}}");
    }
    Some(css)
}

/// False for a selector that could close the rule or open a comment.
fn is_safe(selector: &str) -> bool {
    let selector = selector.trim();
    !selector.is_empty()
        && !selector.contains(['{', '}', '\n', '\r', ';'])
        && !selector.contains("/*")
        && !selector.contains("</")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_selector_gets_its_own_rule() {
        let css = stylesheet([".ad".to_owned(), "#banner".to_owned()]);
        assert_eq!(
            css.as_deref(),
            Some("#banner{display:none!important}\n.ad{display:none!important}\n")
        );
    }

    #[test]
    fn nothing_to_hide_is_no_stylesheet() {
        assert_eq!(stylesheet(Vec::new()), None);
    }

    #[test]
    fn selectors_that_break_out_are_dropped() {
        let css = stylesheet([
            ".a{}body".to_owned(),
            ".b/*".to_owned(),
            "</style><script>".to_owned(),
            ".ok".to_owned(),
        ]);
        assert_eq!(css.as_deref(), Some(".ok{display:none!important}\n"));
    }
}
