//! The engine: whether a request is blocked, and what a page hides.

use adblock::Engine;
use adblock::lists::{FilterSet, ParseOptions};
use adblock::request::Request;
use tandem_core::ResourceKind;

use crate::AdblockError;

/// EasyList, EasyPrivacy and `lists/tandem.txt`, compiled by `build.rs`.
pub(crate) const BUILTIN: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/engine.dat"));

/// A compiled set of filter lists. Read only once made, and shared across threads.
pub struct Blocker {
    engine: Engine,
}

impl std::fmt::Debug for Blocker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Blocker").finish_non_exhaustive()
    }
}

impl Blocker {
    /// Compiles filter list text, such as a few test rules.
    #[must_use]
    pub fn from_rules(rules: &str) -> Self {
        let mut set = FilterSet::new(false);
        set.add_filter_list(rules.to_owned(), ParseOptions::default());
        Self {
            engine: Engine::new_with_filter_set(set),
        }
    }

    /// Reads back an engine `build.rs` serialized.
    ///
    /// # Errors
    /// [`AdblockError::Load`] if the bytes are not a compiled engine of this version.
    pub fn from_compiled(bytes: &[u8]) -> Result<Self, AdblockError> {
        let mut engine = Engine::default();
        engine
            .deserialize(bytes)
            .map_err(|e| AdblockError::Load(format!("{e:?}")))?;
        Ok(Self { engine })
    }

    /// The lists built into the app: EasyList, EasyPrivacy and tandem's exceptions.
    ///
    /// # Errors
    /// Same as [`Blocker::from_compiled`].
    pub fn builtin() -> Result<Self, AdblockError> {
        Self::from_compiled(BUILTIN)
    }

    /// True if a page at `page_url` should not load `url`. A top-level page is never
    /// blocked, and neither is anything that is not a web URL.
    #[must_use]
    pub fn blocks(&self, url: &str, kind: ResourceKind, method: &str, page_url: &str) -> bool {
        if kind == ResourceKind::Document {
            return false;
        }
        let Ok(request) = Request::new(url, page_url, kind.filter_name(), method) else {
            return false;
        };
        self.engine.check_network_request(&request).should_block()
    }

    /// A stylesheet hiding what the lists hide on a page at `page_url`: the rules
    /// written for its site, and the generic ones its exceptions leave on. `None` when
    /// nothing is hidden. Generic rules that need the page's classes and ids are not
    /// included.
    #[must_use]
    pub fn hiding_css(&self, page_url: &str) -> Option<String> {
        crate::style::stylesheet(self.engine.url_cosmetic_resources(page_url).hide_selectors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RULES: &str = "\
||ads.example^
/banner/*$image
||tracker.example^$third-party
@@||ads.example/allowed.js
news.example##.sponsored
##div[data-ad-slot]
news.example#@#div[data-ad-slot]
##.class-only
";

    fn blocker() -> Blocker {
        Blocker::from_rules(RULES)
    }

    const PAGE: &str = "https://news.example/story";

    #[test]
    fn a_listed_host_is_blocked() {
        let b = blocker();
        assert!(b.blocks(
            "https://ads.example/x.js",
            ResourceKind::Script,
            "GET",
            PAGE
        ));
        assert!(!b.blocks(
            "https://cdn.example/x.js",
            ResourceKind::Script,
            "GET",
            PAGE
        ));
    }

    #[test]
    fn exceptions_let_a_request_through() {
        let b = blocker();
        let url = "https://ads.example/allowed.js";
        assert!(!b.blocks(url, ResourceKind::Script, "GET", PAGE));
    }

    #[test]
    fn type_options_match_the_kind() {
        let b = blocker();
        let url = "https://cdn.example/banner/top.png";
        assert!(b.blocks(url, ResourceKind::Image, "GET", PAGE));
        assert!(!b.blocks(url, ResourceKind::Script, "GET", PAGE));
    }

    #[test]
    fn third_party_rules_spare_the_site_itself() {
        let b = blocker();
        let url = "https://tracker.example/pixel";
        assert!(b.blocks(url, ResourceKind::Image, "GET", PAGE));
        let own = "https://tracker.example/home";
        assert!(!b.blocks(url, ResourceKind::Image, "GET", own));
    }

    #[test]
    fn a_top_level_page_is_never_blocked() {
        let b = blocker();
        assert!(!b.blocks("https://ads.example/", ResourceKind::Document, "GET", ""));
        assert!(b.blocks(
            "https://ads.example/",
            ResourceKind::Subdocument,
            "GET",
            PAGE
        ));
    }

    #[test]
    fn urls_that_are_not_web_urls_pass() {
        let b = blocker();
        assert!(!b.blocks("data:text/plain,hi", ResourceKind::Image, "GET", PAGE));
    }

    #[test]
    fn a_site_hides_its_own_rules_and_generic_ones_it_does_not_except() {
        let b = blocker();
        let css = b.hiding_css(PAGE).unwrap_or_default();
        assert!(css.contains(".sponsored{display:none!important}"), "{css}");
        assert!(!css.contains("data-ad-slot"), "{css}");
        let other = b.hiding_css("https://other.example/").unwrap_or_default();
        assert!(
            other.contains("div[data-ad-slot]{display:none!important}"),
            "{other}"
        );
        assert!(!other.contains(".sponsored"), "{other}");
    }

    /// EasyList turns generic hiding off on loopback hosts, so the fixture server's
    /// pages hide nothing unless they load on another name, such as `news.localhost`.
    #[test]
    fn loopback_hosts_get_no_generic_hiding() {
        let b = Blocker::builtin().unwrap();
        let generic = "[data-ad-module]{display:none!important}";
        let on = |url: &str| b.hiding_css(url).unwrap_or_default().contains(generic);
        assert!(!on("http://127.0.0.1:8740/r/x/read/news/"));
        assert!(!on("http://localhost:8740/r/x/read/news/"));
        assert!(on("http://news.localhost:8740/r/x/read/news/"));
        assert!(on("https://news.example/story"));
    }

    /// Generic rules that hide by class or id alone need the page's classes and ids,
    /// so they wait for a later step.
    #[test]
    fn class_only_generic_rules_are_not_in_the_page_stylesheet() {
        let css = blocker().hiding_css(PAGE).unwrap_or_default();
        assert!(!css.contains(".class-only"), "{css}");
    }

    #[test]
    fn a_compiled_engine_reads_back() {
        let bytes = blocker().engine.serialize();
        let b = Blocker::from_compiled(&bytes).unwrap();
        assert!(b.blocks(
            "https://ads.example/x.js",
            ResourceKind::Script,
            "GET",
            PAGE
        ));
    }

    #[test]
    fn garbage_is_not_an_engine() {
        assert!(Blocker::from_compiled(b"not an engine").is_err());
    }

    #[test]
    fn the_builtin_lists_load_and_block_a_known_ad_host() {
        let b = Blocker::builtin().unwrap();
        let url = "https://securepubads.g.doubleclick.net/tag/js/gpt.js";
        assert!(b.blocks(url, ResourceKind::Script, "GET", PAGE));
        assert!(!b.blocks(
            "https://news.example/app.js",
            ResourceKind::Script,
            "GET",
            PAGE
        ));
    }

    #[test]
    fn bot_protection_runs_and_trackers_stay_blocked() {
        let b = Blocker::builtin().unwrap();
        let nyt = "https://www.nytimes.com/";
        for (url, kind) in [
            ("https://js.datadome.co/tags.js", ResourceKind::Script),
            ("https://api-js.datadome.co/js/", ResourceKind::Xhr),
            ("https://dd.nytimes.com/js/", ResourceKind::Xhr),
            (
                "https://geo.captcha-delivery.com/captcha/",
                ResourceKind::Subdocument,
            ),
            (
                "https://client.perimeterx.net/PXabc/main.min.js",
                ResourceKind::Script,
            ),
            (
                "https://collector-pxabc.px-cloud.net/api/v2/collector",
                ResourceKind::Xhr,
            ),
        ] {
            assert!(!b.blocks(url, kind, "GET", nyt), "{url} is blocked");
        }
        assert!(b.blocks(
            "https://www.google-analytics.com/analytics.js",
            ResourceKind::Script,
            "GET",
            nyt
        ));
        assert!(b.blocks(
            "https://securepubads.g.doubleclick.net/tag/js/gpt.js",
            ResourceKind::Script,
            "GET",
            nyt
        ));
    }

    #[test]
    fn apple_tv_gets_its_config_and_its_reports_stay_blocked() {
        let b = Blocker::builtin().unwrap();
        let tv = "https://tv.apple.com/";
        assert!(!b.blocks(
            "https://xp.apple.com/config/1/report/xp_amp_tv_main",
            ResourceKind::Xhr,
            "GET",
            tv
        ));
        assert!(b.blocks(
            "https://xp.apple.com/report/2/xp_amp_tv_main",
            ResourceKind::Xhr,
            "POST",
            tv
        ));
    }
}
