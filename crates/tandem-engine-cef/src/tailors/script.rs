//! The JavaScript that puts tailors on a page. Pure, so its tests run without CEF.
//!
//! Each tailor's script is its own snippet, so one with a syntax error cannot stop the
//! rest. All of them share one state object on the page, under a symbol, which holds
//! the style sheet and the IDs whose scripts already ran. That makes every snippet safe
//! to run twice: once when the page's context is made, and again when the browser
//! sends a newer set.

use serde_json::json;
use tandem_core::tailor::{ActiveTailor, RunAt};

/// The state key for tailors the human approved.
pub(crate) const PAGE_KEY: &str = "tandem.tailors";

/// The state key for an agent's preview, kept apart so the two never touch.
pub(crate) const PREVIEW_KEY: &str = "tandem.tailors.preview";

/// Gets or makes the state object under `key` as `s`.
fn state(key: &str) -> String {
    let key = json!(key);
    format!(
        "const K = Symbol.for({key}); \
         const s = globalThis[K] || (globalThis[K] = {{ sheet: null, ran: new Set(), errors: [] }});"
    )
}

/// Sets the page's tailor style sheet to `css`, kept in `document.adoptedStyleSheets`.
/// A constructed sheet is not blocked by the page's Content Security Policy. It is
/// added again once the markup is in and at load, in case the page replaced the list.
#[must_use]
pub(crate) fn style(key: &str, css: &str) -> String {
    let state = state(key);
    let css = json!(css);
    format!(
        "(() => {{ {state} const css = {css}; if (!s.sheet && !css) return; \
         try {{ \
           if (!s.sheet) s.sheet = new CSSStyleSheet(); \
           s.sheet.replaceSync(css); \
           const add = () => {{ try {{ const d = document; \
             if (!d.adoptedStyleSheets.includes(s.sheet)) d.adoptedStyleSheets = [...d.adoptedStyleSheets, s.sheet]; \
           }} catch (e) {{}} }}; \
           add(); \
           if (!s.hooked) {{ s.hooked = true; document.addEventListener('DOMContentLoaded', add); addEventListener('load', add); }} \
         }} catch (e) {{ s.errors.push('css: ' + e); console.warn('tandem tailors: the CSS did not apply', e); }} \
         }})();"
    )
}

/// Runs `tailor`'s script once per page, at its `run_at`. An error goes to the console
/// with the tailor's name and never stops the page. `None` when it has no script.
#[must_use]
pub(crate) fn run(key: &str, tailor: &ActiveTailor) -> Option<String> {
    let js = tailor.js.as_deref()?;
    let state = state(key);
    let id = json!(tailor.id);
    let name = json!(tailor.name);
    let at = json!(match tailor.run_at {
        RunAt::Ready => "ready",
        RunAt::Start => "start",
    });
    Some(format!(
        "(() => {{ {state} const id = {id}; const name = {name}; \
         if (s.ran.has(id)) return; s.ran.add(id); \
         const go = () => {{ try {{ (function () {{\n{js}\n}}).call(globalThis); }} \
           catch (e) {{ s.errors.push(name + ': ' + e); console.error('tailor \"' + name + '\" failed:', e); }} }}; \
         if ({at} === 'start' || document.readyState !== 'loading') go(); \
         else document.addEventListener('DOMContentLoaded', go, {{ once: true }}); \
         }})();"
    ))
}

/// Every snippet for a page with `tailors` on it: the style sheet, then each script.
/// With no tailors and `always_style` false there is nothing to run. `always_style`
/// clears the sheet on a page whose tailors were all turned off.
#[must_use]
pub(crate) fn for_page(key: &str, tailors: &[&ActiveTailor], always_style: bool) -> Vec<String> {
    if tailors.is_empty() && !always_style {
        return Vec::new();
    }
    let mut css = String::new();
    for tailor in tailors.iter().filter(|t| !t.css.trim().is_empty()) {
        let name = tailor.name.replace("*/", "* /");
        css.push_str(&format!("/* {name} */\n{}\n", tailor.css));
    }
    let mut out = vec![style(key, &css)];
    out.extend(tailors.iter().filter_map(|t| run(key, t)));
    out
}

/// An expression that returns the errors so far and forgets them.
#[must_use]
pub(crate) fn take_errors(key: &str) -> String {
    let state = state(key);
    format!("(() => {{ {state} const e = s.errors; s.errors = []; return e; }})()")
}

/// Takes the sheet off the page and forgets which scripts ran, so a new preview runs
/// its script again. A script that ran cannot be undone.
#[must_use]
pub(crate) fn clear(key: &str) -> String {
    let state = state(key);
    format!(
        "(() => {{ {state} if (s.sheet) s.sheet.replaceSync(''); s.ran = new Set(); s.errors = []; }})();"
    )
}

#[cfg(test)]
mod tests {
    use tandem_core::tailor::SitePattern;

    use super::*;

    fn tailor(id: &str, css: &str, js: Option<&str>) -> ActiveTailor {
        ActiveTailor {
            id: id.to_owned(),
            name: format!("Tailor {id} */"),
            sites: vec![SitePattern::parse("example.com").unwrap()],
            css: css.to_owned(),
            js: js.map(str::to_owned),
            run_at: RunAt::Ready,
        }
    }

    #[test]
    fn a_page_gets_one_sheet_then_one_snippet_per_script() {
        let (a, b) = (
            tailor("a", "p{color:red}", None),
            tailor("b", "", Some("x()")),
        );
        let out = for_page(PAGE_KEY, &[&a, &b], false);
        assert_eq!(out.len(), 2);
        assert!(out[0].contains("p{color:red}"));
        assert!(
            out[0].contains("/* Tailor a * / */"),
            "a name cannot end the comment"
        );
        assert!(!out[0].contains("Tailor b"), "no CSS, no comment");
        assert!(out[1].contains("\nx()\n"));
        assert!(out[1].contains(r#"const id = "b";"#));
    }

    #[test]
    fn nothing_runs_without_tailors_unless_the_sheet_must_clear() {
        assert!(for_page(PAGE_KEY, &[], false).is_empty());
        let clear = for_page(PAGE_KEY, &[], true);
        assert_eq!(clear.len(), 1);
        assert!(clear[0].contains(r#"const css = "";"#));
    }

    #[test]
    fn code_is_quoted_not_pasted() {
        let evil = tailor("a\"); alert(1); (\"", "</style>\"`${x}`", None);
        let out = for_page(PAGE_KEY, &[&evil], false);
        assert!(
            out[0].contains(
                r#"const css = "/* Tailor a\"); alert(1); (\" * / */\n</style>\"`${x}`\n";"#
            ),
            "{}",
            out[0]
        );
    }

    #[test]
    fn page_and_preview_keep_apart() {
        assert!(style(PAGE_KEY, "").contains(r#"Symbol.for("tandem.tailors")"#));
        assert!(clear(PREVIEW_KEY).contains(r#"Symbol.for("tandem.tailors.preview")"#));
        assert!(take_errors(PREVIEW_KEY).ends_with("})()"));
    }
}
