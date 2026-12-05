//! The A/B check: the same site with blocking on and off. What the site lost with
//! blocking on points at a blocking false positive.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::observe::{Observation, Origin};
use super::verdict::Assessment;

/// Visible text this much shorter with blocking on counts as lost content.
const TEXT_DROP: f64 = 0.6;
/// Pages shorter than this with blocking off are too small to compare text on.
const TEXT_FLOOR: u32 = 1000;

/// What blocking changed on one site.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Difference {
    /// Each change, one short line.
    pub findings: Vec<String>,
    /// True when blocking on looks worse than off: a likely false positive.
    pub suspect: bool,
}

/// Compares a visit with blocking on to one with it off.
pub fn compare(on: (&Observation, &Assessment), off: (&Observation, &Assessment)) -> Difference {
    let mut d = Difference::default();
    let (on_obs, on_a) = on;
    let (off_obs, off_a) = off;
    if on_a.verdict > off_a.verdict {
        d.suspect = true;
        d.findings.push(format!(
            "{} with blocking on, {} with it off",
            on_a.verdict.label(),
            off_a.verdict.label()
        ));
    }
    if let (Some(on_p), Some(off_p)) = (&on_obs.probe, &off_obs.probe) {
        let lost: Vec<&str> = on_p
            .expect
            .iter()
            .zip(&off_p.expect)
            .filter(|(a, b)| !a.visible && b.visible)
            .map(|(a, _)| a.selector.as_str())
            .collect();
        if !lost.is_empty() {
            d.suspect = true;
            d.findings.push(format!(
                "shows only with blocking off: {}",
                lost.join(" | ")
            ));
        }
        if off_p.text_chars >= TEXT_FLOOR
            && f64::from(on_p.text_chars) < f64::from(off_p.text_chars) * TEXT_DROP
        {
            // Text the hiding stylesheet took out is the ads it was meant to hide.
            let hid = on_p.hidden.as_ref().map_or(0, |h| h.text_chars);
            let explained =
                f64::from(on_p.text_chars + hid) >= f64::from(off_p.text_chars) * TEXT_DROP;
            d.suspect |= !explained;
            d.findings.push(format!(
                "text fell from {} to {} characters with blocking on{}",
                off_p.text_chars,
                on_p.text_chars,
                if explained {
                    format!(", {hid} of them in what the hiding stylesheet hid")
                } else {
                    String::new()
                }
            ));
        }
        if let (Some(a), Some(b)) = (&on_p.media, &off_p.media)
            && !a.advanced
            && b.advanced
        {
            d.suspect = true;
            d.findings
                .push("the video plays only with blocking off".to_owned());
        }
        if on_p.inputs < off_p.inputs && on_p.inputs == 0 {
            d.suspect = true;
            d.findings
                .push("form fields show only with blocking off".to_owned());
        }
        if on_p.loaders > off_p.loaders {
            d.findings.push(format!(
                "{} loaders still showing with blocking on, {} off",
                on_p.loaders, off_p.loaders
            ));
        }
        if let Some(hidden) = &on_p.hidden
            && hidden.shown_without > 0
        {
            d.findings.push(format!(
                "the hiding stylesheet hid {} elements that would show",
                hidden.shown_without
            ));
        }
    }
    let new_errors = new_site_errors(on_obs, off_obs);
    if !new_errors.is_empty() {
        d.findings.push(format!(
            "{} script errors only with blocking on, such as: {}",
            new_errors.len(),
            new_errors[0]
        ));
    }
    let blocked = on_obs.console_from(Origin::Blocking);
    if !on_obs.blocked.is_empty() {
        d.findings.push(format!(
            "{} requests blocked, {blocked} console errors from them",
            on_obs.blocked.len()
        ));
    }
    d
}

/// The site's own console errors with blocking on that never showed with it off.
/// Messages are compared with addresses and numbers taken out, since those change
/// from load to load.
fn new_site_errors(on: &Observation, off: &Observation) -> Vec<String> {
    let seen: BTreeSet<String> = off.console.iter().map(|c| shape(&c.text)).collect();
    let mut out: Vec<String> = Vec::new();
    for c in on.console.iter().filter(|c| c.origin == Origin::Site) {
        if !seen.contains(&shape(&c.text)) && !out.contains(&c.text) {
            out.push(c.text.clone());
        }
    }
    out
}

/// A message with its addresses and numbers taken out.
pub fn shape(text: &str) -> String {
    text.split_whitespace()
        .filter(|w| !w.contains("://"))
        .map(|w| {
            w.chars()
                .filter(|c| !c.is_ascii_digit())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sites::observe::{ConsoleError, MediaSeen};
    use crate::sites::verdict::tests::{seen, site};
    use crate::sites::verdict::{Verdict, assess};

    fn pair(on: &Observation, off: &Observation) -> Difference {
        let s = site(None);
        let (a, b) = (assess(&s, on), assess(&s, off));
        compare((on, &a), (off, &b))
    }

    #[test]
    fn the_same_page_both_ways_is_no_difference() {
        let d = pair(&seen([true, true]), &seen([true, true]));
        assert_eq!(d, Difference::default());
    }

    #[test]
    fn content_lost_with_blocking_on_is_suspect() {
        let d = pair(&seen([true, false]), &seen([true, true]));
        assert!(d.suspect);
        assert_eq!(
            d.findings,
            vec![
                "degraded with blocking on, works with it off".to_owned(),
                "shows only with blocking off: h1".to_owned()
            ]
        );
        // Worse with blocking off is not blocking's fault.
        assert!(!pair(&seen([true, true]), &seen([true, false])).suspect);
    }

    #[test]
    fn much_less_text_or_a_stopped_video_is_suspect() {
        let mut on = seen([true, true]);
        on.probe.as_mut().unwrap().text_chars = 900;
        let d = pair(&on, &seen([true, true]));
        assert!(d.suspect);
        assert!(d.findings[0].contains("5000 to 900"), "{:?}", d.findings);

        let mut on = seen([true, true]);
        let mut off = seen([true, true]);
        on.probe.as_mut().unwrap().media = Some(MediaSeen::default());
        off.probe.as_mut().unwrap().media = Some(MediaSeen {
            advanced: true,
            ..MediaSeen::default()
        });
        assert!(pair(&on, &off).suspect);
    }

    #[test]
    fn text_the_hiding_stylesheet_took_out_is_not_suspect() {
        let mut on = seen([true, true]);
        let p = on.probe.as_mut().unwrap();
        p.text_chars = 1900;
        p.hidden = Some(crate::sites::observe::Hidden {
            text_chars: 3100,
            ..Default::default()
        });
        let d = pair(&on, &seen([true, true]));
        assert!(!d.suspect, "{d:?}");
        assert_eq!(
            d.findings,
            vec!["text fell from 5000 to 1900 characters with blocking on, 3100 of them in what the hiding stylesheet hid".to_owned()]
        );
    }

    #[test]
    fn new_script_errors_and_blocked_requests_are_reported_but_not_suspect() {
        let mut on = seen([true, true]);
        let mut off = seen([true, true]);
        let err = |text: &str| ConsoleError {
            origin: Origin::Site,
            source: "https://news.example/a.js".to_owned(),
            text: text.to_owned(),
        };
        off.console
            .push(err("Uncaught at line 12 https://x.example/1"));
        on.console
            .push(err("Uncaught at line 99 https://x.example/2"));
        on.console
            .push(err("ReferenceError: googletag is not defined"));
        on.blocked.push("https://ads.example/gpt.js".to_owned());
        let d = pair(&on, &off);
        assert!(!d.suspect);
        assert_eq!(
            d.findings,
            vec![
                "1 script errors only with blocking on, such as: ReferenceError: googletag is not defined".to_owned(),
                "1 requests blocked, 0 console errors from them".to_owned(),
            ]
        );
        assert_eq!(assess(&site(None), &on).verdict, Verdict::Works);
    }
}
