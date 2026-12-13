//! What a run measured, as typed records written to JSON.

use serde::{Deserialize, Serialize};

/// What the human did to ask for a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Source {
    /// A link clicked in a page: pointer move, hover, mouse down, mouse up.
    Link,
    /// The back button.
    Back,
    /// The forward button.
    Forward,
    /// The same link clicked again, after reading its page and going back.
    LinkAgain,
    /// An address typed in the command bar, or omnibox, of a new tab, then
    /// Return. The first visit.
    Typed,
    /// The same, on the second visit, in a new tab after the first closed.
    TypedRevisit,
    /// The same, on the third visit, once tandem may load the page ahead.
    TypedAgain,
    /// Returning to a tab still loaded.
    TabReturn,
    /// Returning to a tab the browser unloaded.
    UnloadedReturn,
    /// The back button, just after an unloaded return. Only a tab that kept
    /// its history goes back.
    BackAfterReturn,
    /// A back step in the history walk, one of many in a row.
    WalkBack,
    /// A forward step in the history walk.
    WalkForward,
    /// The open benchmark's first visit to a page, to its largest paint.
    OpenCold,
    /// Back to it in its live tab.
    OpenBack,
    /// Typed again in a fresh renderer, the disk caches warm.
    OpenReturn,
}

impl Source {
    /// Every source, in the order the table lists them.
    pub(crate) const ALL: [Source; 15] = [
        Source::Link,
        Source::Back,
        Source::Forward,
        Source::LinkAgain,
        Source::Typed,
        Source::TypedRevisit,
        Source::TypedAgain,
        Source::TabReturn,
        Source::UnloadedReturn,
        Source::BackAfterReturn,
        Source::WalkBack,
        Source::WalkForward,
        Source::OpenCold,
        Source::OpenBack,
        Source::OpenReturn,
    ];

    /// The sources of one page's link, back and forward.
    pub(crate) const PAGE: [Source; 3] = [Source::Link, Source::Back, Source::Forward];

    /// Its name in the table.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Source::Link => "link click",
            Source::Back => "back",
            Source::Forward => "forward",
            Source::LinkAgain => "link again",
            Source::Typed => "typed",
            Source::TypedRevisit => "typed revisit",
            Source::TypedAgain => "typed again",
            Source::TabReturn => "tab return",
            Source::UnloadedReturn => "unloaded return",
            Source::BackAfterReturn => "back after return",
            Source::WalkBack => "walk back",
            Source::WalkForward => "walk forward",
            Source::OpenCold => "open cold",
            Source::OpenBack => "open back",
            Source::OpenReturn => "open return",
        }
    }
}

/// How the page that showed was served.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Served {
    /// Loaded ahead, then shown: a prerendered page activated.
    Ahead,
    /// Restored from the back/forward cache.
    BackForwardCache,
    /// The document was fetched ahead, then loaded.
    Prefetch,
    /// A page still loaded, shown again: a tab returned to.
    Live,
    /// The tab's last frame, shown while its page loads again.
    LastFrame,
    /// The page's frame from an earlier visit, shown while it loads.
    SeenFrame,
    /// The document came from the HTTP cache.
    HttpCache,
    /// Fetched over a connection that was already open, or opened ahead.
    Warm,
    /// Fetched over a new connection.
    Cold,
}

impl Served {
    /// A short name for the table.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Served::Ahead => "ahead",
            Served::BackForwardCache => "bfcache",
            Served::Prefetch => "prefetch",
            Served::Live => "live",
            Served::LastFrame => "frame",
            Served::SeenFrame => "seen",
            Served::HttpCache => "cache",
            Served::Warm => "warm",
            Served::Cold => "cold",
        }
    }
}

/// One navigation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Nav {
    /// The site, such as `en.wikipedia.org`.
    pub(crate) site: String,
    /// What asked for the page.
    pub(crate) source: Source,
    /// Where the page ended up.
    pub(crate) url: String,
    /// From the input to the first frame of the new page, in ms. `None` if it
    /// never showed in time.
    pub(crate) ms: Option<f64>,
    /// How it was served, when it showed.
    pub(crate) served: Option<Served>,
    /// Whether the page said it was `visible` when read.
    pub(crate) visible: bool,
    /// The page clock minus the benchmark's, in ms, as read with the result.
    pub(crate) clock_offset_ms: f64,
    /// What went wrong, if anything.
    pub(crate) error: Option<String>,
    /// For a page shown first as a frame kept by tandem, when the live page painted,
    /// from the input, in ms.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) live_ms: Option<f64>,
    /// Whether the input was sent. A link the page lacks sends none, and the
    /// navigation does not count.
    pub(crate) sent: bool,
    /// For a step of the history walk, how deep it went and why the
    /// back/forward cache did not serve it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) walk: Option<Walk>,
}

/// A step of the history walk.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Walk {
    /// Entries between the page shown and the newest one in the tab: 1 for the
    /// first step back. For a forward step, the depth of the page it left.
    pub(crate) depth: usize,
    /// Why Chromium's back/forward cache did not serve the page, as
    /// `Page.backForwardCacheNotUsed` explained it: `type: reason`, such as
    /// `Circumstantial: CacheLimit`. Empty when it served it.
    pub(crate) not_cached: Vec<String>,
    /// tandem covered the step with the entry's picture, its ghost, so the
    /// step's time is the frame that showed it and `live_ms` the page's paint.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) ghost: bool,
}

/// Memory of the browser's whole process tree, in MB.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct Memory {
    /// At the end of the run, before quitting.
    pub(crate) end_mb: f64,
    /// The most seen during the run, sampled every 250 ms.
    pub(crate) peak_mb: f64,
    /// CPU time the tree used, user and system, in seconds, from launch to the
    /// end of the run. A process that exited before the end is left out.
    #[serde(default)]
    pub(crate) cpu_s: f64,
    /// At the end of the run, by process role, in MB.
    #[serde(default)]
    pub(crate) end_by_role_mb: std::collections::BTreeMap<String, f64>,
    /// CPU time by process role, in seconds, as [`Memory::cpu_s`] counts it.
    #[serde(default)]
    pub(crate) cpu_by_role_s: std::collections::BTreeMap<String, f64>,
}

/// One run of one browser, or one variant of tandem.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Run {
    /// `tandem`, `chrome`, or an A/B label such as `A`.
    pub(crate) label: String,
    /// The browser it ran.
    pub(crate) browser: String,
    /// The environment the variant set, if any.
    pub(crate) env: Vec<String>,
    /// From 1.
    pub(crate) round: usize,
    /// From the launch to the first page's first paint, in ms.
    pub(crate) launch_ms: Option<f64>,
    /// How long the run took, launch to quit, in ms.
    pub(crate) wall_ms: f64,
    /// Every navigation, in order.
    pub(crate) navs: Vec<Nav>,
    /// The whole process tree's memory.
    pub(crate) memory: Memory,
    /// Pages the browser loaded ahead, as Chromium reports them.
    #[serde(default)]
    pub(crate) ahead: Ahead,
    /// Clicks of the app phase, which stay in their document. See `app.rs`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) app: Vec<crate::app::AppNav>,
    /// Visits of the open benchmark. See `open/`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) open: Vec<crate::open::Visit>,
}

/// Pages loaded ahead in a run: prefetched or prerendered before an input.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Ahead {
    /// Pages loaded ahead, as Chromium reports them.
    pub(crate) loaded: usize,
    /// Of those, pages a navigation used.
    pub(crate) opened: usize,
    /// Links clicked, as the replay counted them.
    #[serde(default)]
    pub(crate) clicks: usize,
    /// Requests the site got from the start of each click to the end of its
    /// back and forward.
    #[serde(default)]
    pub(crate) requests: usize,
    /// Of those, prefetches: `Sec-Purpose: prefetch`.
    #[serde(default)]
    pub(crate) prefetches: usize,
    /// Prefetches of anything but the clicked link, and repeats of it.
    #[serde(default)]
    pub(crate) wasted: usize,
    /// Prerenders started, as Chromium reports them.
    #[serde(default)]
    pub(crate) prerenders: usize,
    /// Link clicks shown from a page loaded ahead, which with prerendering on
    /// is a prerender activated.
    #[serde(default)]
    pub(crate) prerenders_shown: usize,
}

impl Ahead {
    /// Adds one click's requests: `urls` with whether each was a prefetch,
    /// and the clicked address.
    pub(crate) fn add_click<'a>(
        &mut self,
        requests: impl IntoIterator<Item = (&'a str, bool)>,
        clicked: &str,
    ) {
        let clicked = clicked.split('#').next().unwrap_or_default();
        let mut used = false;
        self.clicks += 1;
        for (url, prefetch) in requests {
            self.requests += 1;
            if !prefetch {
                continue;
            }
            self.prefetches += 1;
            if !used && url == clicked {
                used = true;
            } else {
                self.wasted += 1;
            }
        }
    }

    /// Both added up.
    pub(crate) fn plus(self, other: Ahead) -> Ahead {
        Ahead {
            loaded: self.loaded + other.loaded,
            opened: self.opened + other.opened,
            clicks: self.clicks + other.clicks,
            requests: self.requests + other.requests,
            prefetches: self.prefetches + other.prefetches,
            wasted: self.wasted + other.wasted,
            prerenders: self.prerenders + other.prerenders,
            prerenders_shown: self.prerenders_shown + other.prerenders_shown,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_prefetch_of_anything_but_the_click_is_wasted() {
        let mut ahead = Ahead::default();
        ahead.add_click(
            [
                ("https://a.test/other", true),
                ("https://a.test/next", true),
                ("https://a.test/next", true),
                ("https://a.test/style.css", false),
            ],
            "https://a.test/next#part",
        );
        assert_eq!(
            ahead,
            Ahead {
                clicks: 1,
                requests: 4,
                prefetches: 3,
                wasted: 2,
                ..Ahead::default()
            }
        );
        ahead.add_click([], "https://a.test/x");
        assert_eq!(ahead.clicks, 2);
        assert_eq!(ahead.plus(ahead).wasted, 4);
    }
}
