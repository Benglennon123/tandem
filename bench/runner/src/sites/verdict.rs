//! Turns one visit into works, degraded or broken, with the reasons.

use serde::{Deserialize, Serialize};

use super::list::{Media, Site, Step};
use super::observe::{Observation, Origin};

/// How a site did, best first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    /// Everything the site should show, showed.
    Works,
    /// The site loaded but something it should do did not.
    Degraded,
    /// The site did not load, crashed, hung, refused the browser or showed none of
    /// what it should.
    Broken,
}

impl Verdict {
    /// Its name in reports.
    pub fn label(self) -> &'static str {
        match self {
            Self::Works => "works",
            Self::Degraded => "degraded",
            Self::Broken => "broken",
        }
    }
}

/// A verdict and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Assessment {
    /// The verdict.
    pub verdict: Verdict,
    /// Why, one short line each. Empty when it works.
    pub reasons: Vec<String>,
    /// Whether every reason is the site's known limit.
    pub known: bool,
}

/// Fewer visible characters than this, with expectations missing, reads as an empty page.
const EMPTY_PAGE: u32 = 200;

/// Judges one visit to `site`.
pub fn assess(site: &Site, obs: &Observation) -> Assessment {
    let mut broken = Vec::new();
    let mut degraded = Vec::new();
    if obs.crashed {
        broken.push("the page's renderer crashed".to_owned());
    }
    if obs.hung {
        broken.push("the page stopped responding".to_owned());
    }
    let Some(probe) = &obs.probe else {
        let why = obs
            .nav_error
            .as_deref()
            .or(obs.probe_error.as_deref())
            .unwrap_or("no answer from the page");
        broken.push(format!("could not read the page: {why}"));
        return finish(site, broken, degraded);
    };
    if let Some(nav) = &obs.nav_error {
        degraded.push(format!("opening it said: {nav}"));
    }
    if let Some(problem) = &probe.problem {
        broken.push(format!("error page: {problem}"));
    }
    if let Some(wall) = &probe.wall {
        broken.push(format!("the site showed a bot check ({wall})"));
    }
    if let Some(step) = obs.step.as_ref().filter(|s| !s.ok) {
        broken.push(format!(
            "the {} step failed: {}",
            step_name(site),
            step.detail
        ));
    }
    if let Some(i) = obs.journey.iter().position(|c| !c.ok) {
        let what = site
            .journey
            .get(i)
            .map(super::list::Action::label)
            .unwrap_or_default();
        broken.push(format!(
            "journey step {} ({what}) failed: {}",
            i + 1,
            obs.journey[i].detail
        ));
    } else if !site.journey.is_empty() && obs.journey.len() < site.journey.len() {
        broken.push(format!(
            "the journey stopped after {} of {} steps",
            obs.journey.len(),
            site.journey.len()
        ));
    }
    match (&probe.feature, site.is_local()) {
        (Some(f), _) if !f.ok => broken.push(format!("the feature failed: {}", f.detail)),
        (None, true) => broken.push("the feature check did not run".to_owned()),
        _ => {}
    }
    if let Some(said) = &probe.unsupported {
        degraded.push(format!("says the browser is unsupported: \"{said}\""));
    }
    if site.shallow {
        if broken.is_empty() && probe.text_chars == 0 && probe.visuals == 0 && probe.frames == 0 {
            broken.push("a blank page".to_owned());
        }
        if obs.console_from(Origin::Injected) > 0 {
            degraded.push("console errors from script tandem injects".to_owned());
        }
        return finish(site, broken, degraded);
    }
    let missing: Vec<&str> = probe
        .expect
        .iter()
        .filter(|e| !e.visible)
        .map(|e| e.selector.as_str())
        .collect();
    let none_showed = !probe.expect.is_empty() && missing.len() == probe.expect.len();
    if broken.is_empty() && none_showed {
        broken.push(format!(
            "none of the expected content showed: {}",
            missing.join(" | ")
        ));
    } else if broken.is_empty() && !missing.is_empty() {
        degraded.push(format!("missing: {}", missing.join(" | ")));
    }
    if broken.is_empty() && probe.text_chars < EMPTY_PAGE && !missing.is_empty() {
        degraded.push(format!("almost no text ({} characters)", probe.text_chars));
    }
    if site.signin && broken.is_empty() && probe.inputs == 0 && probe.frames == 0 {
        broken.push("the sign-in form did not render".to_owned());
    }
    if let Some(hidden) = &probe.hidden {
        // An expected element in a hidden one matters only if it then shows nowhere.
        let lost = !hidden.expect_without.is_empty();
        for e in hidden
            .flagged
            .iter()
            .filter(|e| e.landmark || (e.expected && lost))
        {
            degraded.push(format!(
                "the hiding stylesheet hid {} with `{}`",
                e.tag, e.selector
            ));
        }
        if !hidden.expect_without.is_empty() {
            degraded.push(format!(
                "shows only with the hiding stylesheet off: {}",
                hidden.expect_without.join(" | ")
            ));
        }
    }
    let injected = obs.console_from(Origin::Injected);
    if injected > 0 {
        degraded.push(format!(
            "{injected} console errors from script tandem injects"
        ));
    }
    if probe.loaders > 0 && none_showed {
        degraded.push(format!("{} loaders still showing", probe.loaders));
    }
    match (site.media, &probe.media) {
        (Some(Media::Video), Some(media)) if !media.advanced => {
            let why = media
                .play_error
                .as_deref()
                .or(media.error.as_deref())
                .map(str::to_owned)
                .unwrap_or_else(|| match media.videos {
                    0 => "no video element".to_owned(),
                    _ => format!("still at ready state {}", media.ready_state),
                });
            let codecs = if media.h264 {
                ""
            } else {
                ", and this build has no H.264"
            };
            degraded.push(format!("the video did not play: {why}{codecs}"));
        }
        (Some(Media::Drm), Some(media)) => match media.widevine.as_deref() {
            Some("available") | None => {}
            Some(why) => degraded.push(format!("Widevine is not offered: {why}")),
        },
        (Some(_), None) => degraded.push("the media check did not run".to_owned()),
        _ => {}
    }
    finish(site, broken, degraded)
}

fn step_name(site: &Site) -> &'static str {
    match site.step {
        Some(Step::Download) => "download",
        Some(Step::Upload) => "upload",
        None => "page's",
    }
}

fn finish(site: &Site, broken: Vec<String>, degraded: Vec<String>) -> Assessment {
    let verdict = if !broken.is_empty() {
        Verdict::Broken
    } else if !degraded.is_empty() {
        Verdict::Degraded
    } else {
        Verdict::Works
    };
    let mut reasons = broken;
    reasons.extend(degraded);
    let known = verdict != Verdict::Works && site.known.is_some();
    Assessment {
        verdict,
        reasons,
        known,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::sites::observe::{
        ConsoleError, Expected, Hidden, HiddenElement, MediaSeen, Mode, Probe,
    };

    pub(crate) fn site(media: Option<Media>) -> Site {
        Site {
            name: "news".to_owned(),
            kind: "news".to_owned(),
            url: "https://news.example/".to_owned(),
            expect: vec!["main".to_owned(), "h1".to_owned()],
            media,
            signin: false,
            known: None,
            step: None,
            shallow: false,
            journey: Vec::new(),
        }
    }

    pub(crate) fn seen(visible: [bool; 2]) -> Observation {
        let mut obs = Observation::new("news", Mode::On);
        obs.probe = Some(Probe {
            text_chars: 5000,
            expect: ["main", "h1"]
                .iter()
                .zip(visible)
                .map(|(s, v)| Expected {
                    selector: (*s).to_owned(),
                    found: 1,
                    visible: v,
                    invalid: false,
                })
                .collect(),
            ..Probe::default()
        });
        obs
    }

    fn probe(obs: &mut Observation) -> &mut Probe {
        obs.probe.as_mut().unwrap()
    }

    #[test]
    fn a_page_showing_everything_works() {
        let a = assess(&site(None), &seen([true, true]));
        assert_eq!(a.verdict, Verdict::Works);
        assert!(a.reasons.is_empty());
    }

    #[test]
    fn some_missing_is_degraded_and_all_missing_is_broken() {
        let a = assess(&site(None), &seen([true, false]));
        assert_eq!(a.verdict, Verdict::Degraded);
        assert_eq!(a.reasons, vec!["missing: h1".to_owned()]);
        let a = assess(&site(None), &seen([false, false]));
        assert_eq!(a.verdict, Verdict::Broken);
        assert!(
            a.reasons[0].starts_with("none of the expected"),
            "{:?}",
            a.reasons
        );
    }

    #[test]
    fn crashes_errors_and_bot_checks_are_broken() {
        let mut obs = seen([true, true]);
        obs.crashed = true;
        assert_eq!(assess(&site(None), &obs).verdict, Verdict::Broken);

        let mut obs = seen([true, true]);
        probe(&mut obs).wall = Some("#px-captcha".to_owned());
        let a = assess(&site(None), &obs);
        assert_eq!(a.verdict, Verdict::Broken);
        assert!(a.reasons[0].contains("bot check"));

        let mut obs = Observation::new("news", Mode::On);
        obs.nav_error = Some("ERR_NAME_NOT_RESOLVED".to_owned());
        let a = assess(&site(None), &obs);
        assert_eq!(a.verdict, Verdict::Broken);
        assert!(a.reasons[0].contains("ERR_NAME_NOT_RESOLVED"));
    }

    #[test]
    fn a_sign_in_page_needs_its_fields() {
        let mut s = site(None);
        s.signin = true;
        assert_eq!(assess(&s, &seen([true, true])).verdict, Verdict::Broken);
        let mut obs = seen([true, true]);
        probe(&mut obs).inputs = 2;
        assert_eq!(assess(&s, &obs).verdict, Verdict::Works);
    }

    #[test]
    fn hiding_main_content_is_degraded() {
        let mut obs = seen([true, true]);
        probe(&mut obs).hidden = Some(Hidden {
            rules: 900,
            elements: 12,
            shown_without: 3,
            text_chars: 0,
            flagged: vec![
                HiddenElement {
                    selector: ".ad-wrapper".to_owned(),
                    tag: "div".to_owned(),
                    area_pct: 50,
                    ..HiddenElement::default()
                },
                HiddenElement {
                    selector: "#sponsored".to_owned(),
                    tag: "main".to_owned(),
                    landmark: true,
                    ..HiddenElement::default()
                },
            ],
            expect_without: Vec::new(),
        });
        let a = assess(&site(None), &obs);
        assert_eq!(a.verdict, Verdict::Degraded);
        assert_eq!(
            a.reasons,
            vec!["the hiding stylesheet hid main with `#sponsored`".to_owned()]
        );
    }

    #[test]
    fn only_injected_console_errors_count_against_tandem() {
        let mut obs = seen([true, true]);
        for origin in [Origin::Site, Origin::Blocking] {
            obs.console.push(ConsoleError {
                origin,
                source: "https://news.example/a.js".to_owned(),
                text: "boom".to_owned(),
            });
        }
        assert_eq!(assess(&site(None), &obs).verdict, Verdict::Works);
        obs.console.push(ConsoleError {
            origin: Origin::Injected,
            source: String::new(),
            text: "Uncaught".to_owned(),
        });
        assert_eq!(assess(&site(None), &obs).verdict, Verdict::Degraded);
    }

    #[test]
    fn a_video_that_does_not_play_is_degraded_and_says_why() {
        let mut obs = seen([true, true]);
        probe(&mut obs).media = Some(MediaSeen {
            videos: 1,
            play_error: Some("NotSupportedError: no source".to_owned()),
            ..MediaSeen::default()
        });
        let a = assess(&site(Some(Media::Video)), &obs);
        assert_eq!(a.verdict, Verdict::Degraded);
        assert_eq!(
            a.reasons,
            vec![
                "the video did not play: NotSupportedError: no source, and this build has no H.264"
                    .to_owned()
            ]
        );
        probe(&mut obs).media = Some(MediaSeen {
            h264: true,
            videos: 1,
            advanced: true,
            ..MediaSeen::default()
        });
        assert_eq!(
            assess(&site(Some(Media::Video)), &obs).verdict,
            Verdict::Works
        );
    }

    #[test]
    fn unsupported_browser_text_is_degraded() {
        let mut obs = seen([true, true]);
        probe(&mut obs).unsupported = Some("This browser is not supported".to_owned());
        let a = assess(&site(None), &obs);
        assert_eq!(a.verdict, Verdict::Degraded);
        assert!(a.reasons[0].contains("unsupported"), "{:?}", a.reasons);
    }

    #[test]
    fn a_known_limit_is_marked() {
        let mut s = site(Some(Media::Drm));
        s.known = Some("Widevine VMP".to_owned());
        let mut obs = seen([true, true]);
        probe(&mut obs).media = Some(MediaSeen {
            widevine: Some("NotSupportedError: no key system".to_owned()),
            ..MediaSeen::default()
        });
        let a = assess(&s, &obs);
        assert_eq!(a.verdict, Verdict::Degraded);
        assert!(a.known);
        probe(&mut obs).media = Some(MediaSeen {
            widevine: Some("available".to_owned()),
            ..MediaSeen::default()
        });
        let a = assess(&s, &obs);
        assert_eq!(a.verdict, Verdict::Works);
        assert!(!a.known);
    }

    #[test]
    fn a_feature_page_is_judged_by_its_own_check_and_step() {
        use crate::sites::list::LOCAL;
        use crate::sites::observe::Check;
        let mut local = site(None);
        local.url = format!("{LOCAL}/features/webgl.html");
        local.step = Some(Step::Download);
        let mut obs = seen([true, true]);
        assert_eq!(assess(&local, &obs).verdict, Verdict::Broken);
        let probe = obs.probe.as_mut().unwrap();
        probe.feature = Some(Check {
            ok: true,
            detail: "drawn".to_owned(),
        });
        assert_eq!(assess(&local, &obs).verdict, Verdict::Works);
        obs.step = Some(Check {
            ok: false,
            detail: "no download reported".to_owned(),
        });
        let a = assess(&local, &obs);
        assert_eq!(a.verdict, Verdict::Broken);
        assert_eq!(
            a.reasons,
            ["the download step failed: no download reported"]
        );
        obs.step = None;
        obs.probe.as_mut().unwrap().feature = Some(Check {
            ok: false,
            detail: "no WebGL 2 context".to_owned(),
        });
        assert_eq!(
            assess(&local, &obs).reasons,
            ["the feature failed: no WebGL 2 context"]
        );
    }

    #[test]
    fn a_shallow_site_breaks_only_on_errors_and_blank_pages() {
        let mut wide = site(None);
        wide.shallow = true;
        wide.expect.clear();
        let mut obs = seen([true, true]);
        obs.probe.as_mut().unwrap().expect.clear();
        assert_eq!(assess(&wide, &obs).verdict, Verdict::Works);
        let probe = obs.probe.as_mut().unwrap();
        probe.text_chars = 0;
        assert_eq!(assess(&wide, &obs).reasons, ["a blank page"]);
        obs.probe.as_mut().unwrap().visuals = 1;
        assert_eq!(assess(&wide, &obs).verdict, Verdict::Works);
        obs.probe.as_mut().unwrap().problem = Some("ERR_NAME_NOT_RESOLVED".to_owned());
        assert_eq!(assess(&wide, &obs).verdict, Verdict::Broken);
    }
}
