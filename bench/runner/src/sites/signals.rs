//! What sites say about the browser itself, tandem against Chrome: text saying it is
//! unsupported, permissions a page asked for, web APIs tandem lacks and Chrome has,
//! and the client hint brands each sent.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use super::observe::{Mode, Observation, Probe};
use super::report::Results;

/// The report's section, or nothing when no visit says anything.
pub fn section(results: &Results) -> String {
    let mut out = String::new();

    let mut said = Vec::new();
    let mut asks = Vec::new();
    for s in &results.sites {
        let tandem = s.visit(Mode::On).and_then(|v| probe(&v.observation));
        let chrome = s.visit(Mode::Chrome).and_then(|v| probe(&v.observation));
        if let Some(text) = tandem.and_then(|p| p.unsupported.as_ref()) {
            let in_chrome = match chrome {
                Some(c) if c.unsupported.is_some() => " Chrome got the same.",
                Some(_) => " Chrome did not.",
                None => "",
            };
            said.push(format!("- **{}**: \"{text}\".{in_chrome}", s.site.name));
        }
        let t_asks = s.visit(Mode::On).map(|v| &v.observation.asks);
        let c_asks = s.visit(Mode::Chrome).map(|v| &v.observation.asks);
        if t_asks.is_some_and(|a| !a.is_empty()) || c_asks.is_some_and(|a| !a.is_empty()) {
            let list = |a: Option<&Vec<String>>| match a {
                None => "not run".to_owned(),
                Some(a) if a.is_empty() => "nothing".to_owned(),
                Some(a) => a.join(", "),
            };
            asks.push(format!(
                "| {} | {} | {} |",
                s.site.name,
                list(t_asks),
                list(c_asks)
            ));
        }
    }

    let missing = |mode: Mode| -> BTreeSet<String> {
        results
            .sites
            .iter()
            .filter_map(|s| s.visit(mode)?.observation.probe.as_ref())
            .flat_map(|p| p.apis_missing.iter().cloned())
            .collect()
    };
    let lacks: Vec<String> = missing(Mode::On)
        .difference(&missing(Mode::Chrome))
        .cloned()
        .collect();
    let has_chrome = results
        .sites
        .iter()
        .any(|s| s.visit(Mode::Chrome).is_some());

    if said.is_empty() && asks.is_empty() && (lacks.is_empty() || !has_chrome) {
        return out;
    }
    out.push_str("## What sites ask of the browser\n\n");
    if !said.is_empty() {
        out.push_str("Says the browser is unsupported or out of date, in tandem:\n\n");
        for line in said {
            let _ = writeln!(out, "{line}");
        }
        out.push('\n');
    }
    if has_chrome {
        if lacks.is_empty() {
            out.push_str("tandem has every web API on the probe's list that Chrome has.\n\n");
        } else {
            let _ = writeln!(
                out,
                "Web APIs Chrome has and tandem lacks on some page: {}.\n",
                lacks.join(", ")
            );
        }
    }
    if !asks.is_empty() {
        out.push_str(
            "Permissions asked for. None is granted. tandem's prompts go unanswered, and \
             Chrome's recorder refuses each ask before a prompt shows. `refused` is one \
             tandem turns down without asking.\n\n| Site | tandem | Chrome |\n|---|---|---|\n",
        );
        for row in asks {
            let _ = writeln!(out, "{row}");
        }
        out.push('\n');
    }
    for mode in [Mode::On, Mode::Chrome] {
        let brands = results
            .sites
            .iter()
            .filter_map(|s| s.visit(mode)?.observation.probe.as_ref()?.brands.clone())
            .next();
        if let Some(b) = brands {
            let _ = writeln!(out, "{} sent the brands `{b}`.", mode.label());
        }
    }
    out.push('\n');
    out
}

fn probe(o: &Observation) -> Option<&Probe> {
    o.probe.as_ref()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::report::assemble;
    use crate::sites::verdict::tests::{seen, site};

    #[test]
    fn differences_from_chrome_are_listed() {
        let mut on = seen([true, true]);
        on.mode = Mode::On;
        on.asks = vec!["camera".to_owned()];
        let p = on.probe.as_mut().unwrap();
        p.unsupported = Some("Your browser is not supported".to_owned());
        p.apis_missing = vec!["gpu".to_owned(), "usb".to_owned()];
        let mut chrome = seen([true, true]);
        chrome.mode = Mode::Chrome;
        chrome.probe.as_mut().unwrap().apis_missing = vec!["usb".to_owned()];
        let results = assemble("t", &[site(None)], vec![on, chrome]);
        let md = section(&results);
        assert!(
            md.contains("\"Your browser is not supported\". Chrome did not."),
            "{md}"
        );
        assert!(md.contains("tandem lacks on some page: gpu."), "{md}");
        assert!(md.contains("| news | camera | nothing |"), "{md}");
    }

    #[test]
    fn nothing_to_say_is_no_section() {
        let mut on = seen([true, true]);
        on.mode = Mode::On;
        let results = assemble("t", &[site(None)], vec![on]);
        assert_eq!(section(&results), "");
    }
}
