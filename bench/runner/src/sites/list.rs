//! The site list, `bench/sites/sites.toml`: which pages the suite opens and what each
//! must show.

use std::collections::HashSet;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::AgentbenchError;

/// What a site's media should do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Media {
    /// A `<video>` should play, muted.
    Video,
    /// The site needs Widevine. Only whether a key system is offered is checked.
    Drm,
}

/// Something the runner does in the page before the probe reads it, for features a
/// page cannot check alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Step {
    /// Click the link named "Download the file" and check the saved file's text.
    Download,
    /// Put `bench/files/cv-ada-lovelace.txt` in the file input named "Pick a file".
    Upload,
}

/// One step of a journey, run in the page by `bench/sites/journey.js`. Exactly one of
/// `click`, `scroll`, `press`, `expect` and `play` is set.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Action {
    /// Click the first visible element this selector matches, with the page's `click()`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub click: Option<String>,
    /// Scroll down this many screens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scroll: Option<u32>,
    /// Press this key, such as `ArrowRight`, on `on`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub press: Option<String>,
    /// Where to press: a selector, or the focused element.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<String>,
    /// How many times to press.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub times: Option<u32>,
    /// These selectors must each match a visible element.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expect: Option<Vec<String>>,
    /// Play the largest visible element this selector matches, muted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub play: Option<String>,
    /// The page's address must change after this step, as a click to a new page or a
    /// map that pans does.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub navigates: bool,
}

impl Action {
    /// How many kinds of step it sets. A valid step sets one.
    fn kinds(&self) -> usize {
        [
            self.click.is_some(),
            self.scroll.is_some(),
            self.press.is_some(),
            self.expect.is_some(),
            self.play.is_some(),
        ]
        .iter()
        .filter(|k| **k)
        .count()
    }

    /// A short name for reports.
    pub fn label(&self) -> String {
        if let Some(c) = &self.click {
            format!("click {c}")
        } else if let Some(n) = self.scroll {
            format!("scroll {n}")
        } else if let Some(k) = &self.press {
            format!("press {k}")
        } else if let Some(e) = &self.expect {
            format!("expect {}", e.join(", "))
        } else if let Some(p) = &self.play {
            format!("play {p}")
        } else {
            "nothing".to_owned()
        }
    }
}

/// The file the upload step puts in the page, in `bench/files/`.
pub const UPLOAD_FILE: &str = "cv-ada-lovelace.txt";

/// The text the download step's file holds, `bench/fixtures/features/download.txt`.
pub const DOWNLOAD_TEXT: &str = "tandem feature download";

/// Where a local list's addresses start. The runner serves the bench fixtures on
/// 127.0.0.1 and puts that run's address in its place.
pub const LOCAL: &str = "{{BASE}}";

/// One site.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Site {
    /// Short id, used in reports.
    pub name: String,
    /// Search, mail, office and so on.
    pub kind: String,
    /// The page to open.
    pub url: String,
    /// CSS selectors. Each must match a visible element.
    #[serde(default)]
    pub expect: Vec<String>,
    /// What its media should do, if it has any.
    #[serde(default)]
    pub media: Option<Media>,
    /// True when the page is a sign-in page whose form must render.
    #[serde(default)]
    pub signin: bool,
    /// A known limit, shown in the report instead of counted against tandem.
    #[serde(default)]
    pub known: Option<String>,
    /// What the runner does in the page before the probe reads it.
    #[serde(default)]
    pub step: Option<Step>,
    /// Checked only for crashes, hangs, error pages, bot checks and blank pages, as
    /// the wide pass over many sites is. Needs no `expect`.
    #[serde(default)]
    pub shallow: bool,
    /// Steps a person takes after the page opens, in order. `expect` is then checked
    /// on the page the journey ends on.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub journey: Vec<Action>,
}

impl Site {
    /// Whether it is a local fixture page, served by the runner.
    pub fn is_local(&self) -> bool {
        self.url.starts_with(LOCAL)
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    site: Vec<Site>,
}

/// Reads the list at `path`.
pub fn load(path: &Path) -> Result<Vec<Site>, AgentbenchError> {
    let text = std::fs::read_to_string(path).map_err(|source| AgentbenchError::Io {
        path: path.to_owned(),
        source,
    })?;
    parse(&text).map_err(|e| AgentbenchError::Runner(format!("{}: {e}", path.display())))
}

/// Reads a list from TOML text. Names must be unique, URLs https or local fixture
/// pages, and every site but a shallow one must expect something.
pub fn parse(text: &str) -> Result<Vec<Site>, String> {
    let file: File = toml::from_str(text).map_err(|e| e.to_string())?;
    let mut names = HashSet::new();
    for site in &file.site {
        if !names.insert(site.name.as_str()) {
            return Err(format!("{} is listed twice", site.name));
        }
        if !site.url.starts_with("https://") && !site.is_local() {
            return Err(format!(
                "{}: the url must be https or start {LOCAL}",
                site.name
            ));
        }
        if (site.expect.is_empty() && !site.shallow)
            || site.expect.iter().any(|s| s.trim().is_empty())
        {
            return Err(format!("{}: expect needs at least one selector", site.name));
        }
        if let Some(i) = site.journey.iter().position(|a| a.kinds() != 1) {
            return Err(format!(
                "{}: journey step {} needs exactly one of click, scroll, press, expect or play",
                site.name,
                i + 1
            ));
        }
    }
    Ok(file.site)
}

/// The sites whose names are in `only`, or all of them when it is empty.
pub fn only(sites: Vec<Site>, only: &[String]) -> Result<Vec<Site>, String> {
    if let Some(missing) = only.iter().find(|n| !sites.iter().any(|s| &s.name == *n)) {
        return Err(format!("no site named {missing}"));
    }
    Ok(sites
        .into_iter()
        .filter(|s| only.is_empty() || only.contains(&s.name))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = r#"
[[site]]
name = "search"
kind = "search"
url = "https://search.example/"
expect = ["input[name=q]"]

[[site]]
name = "tube"
kind = "video"
url = "https://tube.example/watch"
media = "video"
expect = ["video"]
known = "needs codecs"
"#;

    #[test]
    fn a_list_reads() {
        let sites = parse(LIST).unwrap();
        assert_eq!(sites.len(), 2);
        assert_eq!(sites[1].media, Some(Media::Video));
        assert!(!sites[0].signin);
        assert_eq!(sites[1].known.as_deref(), Some("needs codecs"));
    }

    #[test]
    fn bad_lists_are_refused() {
        let twice = format!(
            "{LIST}{}",
            &LIST[..LIST.find("[[site]]\nname = \"tube\"").unwrap()]
        );
        assert!(parse(&twice).unwrap_err().contains("twice"));
        let http = LIST.replace("https://search", "http://search");
        assert!(parse(&http).unwrap_err().contains("https"));
        let empty = LIST.replace(r#"expect = ["video"]"#, "expect = []");
        assert!(parse(&empty).unwrap_err().contains("expect"));
        let typo = LIST.replace("signin", "x").replace("known", "knwn");
        assert!(parse(&typo).is_err());
    }

    #[test]
    fn only_picks_by_name() {
        let sites = parse(LIST).unwrap();
        assert_eq!(only(sites.clone(), &[]).unwrap().len(), 2);
        let tube = only(sites.clone(), &["tube".to_owned()]).unwrap();
        assert_eq!(tube[0].name, "tube");
        assert!(only(sites, &["nope".to_owned()]).is_err());
    }

    #[test]
    fn the_kept_list_reads() {
        let sites = load(&crate::bench_dir().join("sites/sites.toml")).unwrap();
        assert!(sites.len() >= 40, "{} sites", sites.len());
    }

    #[test]
    fn the_journeys_read_and_each_step_does_one_thing() {
        let sites = load(&crate::bench_dir().join("sites/journeys.toml")).unwrap();
        assert!(sites.len() >= 12, "{} journeys", sites.len());
        assert!(sites.iter().all(|s| !s.journey.is_empty()));
        let two = LIST.replace(
            "media = \"video\"",
            "media = \"video\"\njourney = [{ click = \"a\", scroll = 2 }]",
        );
        assert!(parse(&two).unwrap_err().contains("exactly one"));
    }

    #[test]
    fn the_wide_list_reads() {
        let sites = load(&crate::bench_dir().join("sites/wide.toml")).unwrap();
        assert!(sites.len() >= 300, "{} sites", sites.len());
        assert!(sites.iter().all(|s| s.shallow && s.expect.is_empty()));
    }

    #[test]
    fn the_feature_list_reads_and_its_pages_exist() {
        let sites = load(&crate::bench_dir().join("sites/features.toml")).unwrap();
        assert!(sites.len() >= 15, "{} features", sites.len());
        for site in &sites {
            assert!(site.is_local(), "{}", site.name);
            let page = site.url.trim_start_matches(LOCAL).trim_start_matches('/');
            let path = crate::bench_dir().join("fixtures").join(page);
            assert!(
                path.is_file(),
                "{} has no page at {}",
                site.name,
                path.display()
            );
        }
        assert!(sites.iter().any(|s| s.step == Some(Step::Download)));
        assert!(sites.iter().any(|s| s.step == Some(Step::Upload)));
        let text =
            std::fs::read_to_string(crate::bench_dir().join("fixtures/features/download.txt"))
                .unwrap();
        assert_eq!(text.trim(), DOWNLOAD_TEXT);
        assert!(crate::bench_dir().join("files").join(UPLOAD_FILE).is_file());
    }
}
