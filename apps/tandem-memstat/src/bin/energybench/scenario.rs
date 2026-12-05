//! The scenarios the energy benchmark measures. Each is a set of pages, opened one
//! by one, and whether the window stays shown or goes to the Dock.

use anyhow::bail;
use tandem_memstat::fixtures;

/// What happens to the window once the tabs are open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum WindowState {
    /// It stays on screen, the front tab visible.
    Shown,
    /// It is minimized to the Dock, as a person leaves a browser in the
    /// background.
    Minimized,
}

/// One thing a person does with a browser, measured the same way in each.
#[derive(Debug, Clone, serde::Serialize)]
pub(crate) struct Scenario {
    /// Short name, such as `idle`.
    pub(crate) name: &'static str,
    /// One line for people.
    pub(crate) about: &'static str,
    /// The pages, in order. The last stays in front. `{port}` is the fixture
    /// server's.
    pub(crate) pages: Vec<String>,
    /// What the window does once the tabs are open.
    pub(crate) window: WindowState,
}

/// Every scenario, in run order.
pub(crate) const NAMES: [&str; 5] = ["idle", "background", "video", "scroll", "news"];

/// The scenario called `name`. `news` takes a live page in place of the fixture
/// when given one.
pub(crate) fn scenario(name: &str, news: Option<&str>) -> anyhow::Result<Scenario> {
    let tabs = || tandem_memstat::pages::read_pages(&fixtures::dir().join("energy-tabs.txt"));
    let one = |path: &str| vec![format!("http://{path}")];
    Ok(match name {
        "idle" => Scenario {
            name: "idle",
            about: "20 tabs open, a still page in front, nobody using it",
            pages: tabs()?,
            window: WindowState::Shown,
        },
        "background" => Scenario {
            name: "background",
            about: "the same 20 tabs, the window minimized to the Dock",
            pages: tabs()?,
            window: WindowState::Minimized,
        },
        "video" => Scenario {
            name: "video",
            about: "a 720p video playing, muted, in the front tab",
            pages: one("video.localhost:{port}/video.html"),
            window: WindowState::Shown,
        },
        "scroll" => Scenario {
            name: "scroll",
            about: "a long article scrolling without pause, 600 px a second",
            pages: one("wiki.localhost:{port}/article.html?scroll=smooth"),
            window: WindowState::Shown,
        },
        "news" => Scenario {
            name: "news",
            about: if news.is_some() {
                "a live news front page left open"
            } else {
                "a news page with animated ads in frames, left open"
            },
            pages: news.map_or_else(
                || one("news.localhost:{port}/feed.html?still=1"),
                |url| vec![url.to_owned()],
            ),
            window: WindowState::Shown,
        },
        other => bail!("unknown scenario {other}. Use {}", NAMES.join(", ")),
    })
}

/// Whether every page of the scenario is a fixture, served locally.
pub(crate) fn uses_fixtures(scenario: &Scenario) -> bool {
    fixtures::uses_fixtures(&scenario.pages)
}

/// The host a page reports from, such as `news.localhost:8080`, once its port is
/// filled in.
pub(crate) fn host(url: &str) -> Option<&str> {
    let rest = url.split_once("://")?.1;
    Some(rest.split(['/', '?']).next().unwrap_or(rest))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether a fixture page's file is there.
    fn exists(page: &str) -> bool {
        let path = page.split(fixtures::PORT).nth(1).unwrap_or("");
        let file = path.split('?').next().unwrap_or("").trim_start_matches('/');
        fixtures::dir().join(file).is_file()
    }

    #[test]
    fn every_scenario_has_its_pages() -> anyhow::Result<()> {
        for name in NAMES {
            let s = scenario(name, None)?;
            assert!(!s.pages.is_empty());
            assert!(uses_fixtures(&s));
            for page in &s.pages {
                assert!(exists(page), "{page} is missing");
            }
        }
        Ok(())
    }

    #[test]
    fn idle_opens_twenty_tabs_with_a_still_page_in_front_and_no_video() -> anyhow::Result<()> {
        let idle = scenario("idle", None)?;
        assert_eq!(idle.pages.len(), 20);
        assert!(idle.pages.last().is_some_and(|p| p.contains("still=1")));
        assert!(!idle.pages.iter().any(|p| p.contains("video")));
        assert_eq!(scenario("background", None)?.pages, idle.pages);
        Ok(())
    }

    #[test]
    fn news_can_be_a_live_page() -> anyhow::Result<()> {
        let live = scenario("news", Some("https://example.com/"))?;
        assert_eq!(live.pages, ["https://example.com/"]);
        assert!(!uses_fixtures(&live));
        assert!(scenario("nope", None).is_err());
        Ok(())
    }

    #[test]
    fn hosts_keep_the_port() {
        assert_eq!(
            host("http://a.localhost:81/x.html?y=1"),
            Some("a.localhost:81")
        );
        assert_eq!(host("https://example.com"), Some("example.com"));
        assert_eq!(host("nope"), None);
    }
}
