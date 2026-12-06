//! The languages pages see, in `Accept-Language` and `navigator.languages`, and the
//! locale they format in.
//!
//! The app ships only English locale files, to keep the download small. Chromium takes
//! its default language list from the locale file it loads, so without this every page
//! would see English. Instead the list comes from the languages set in macOS.
//!
//! Chromium's locale also sets the page's default `Intl` locale, which formats dates and
//! numbers with `toLocaleString`. Left at `en-US`, a British page shows 1/31/2026 and a
//! German one 1,234.5. So the locale is the first macOS language, resolved to a locale
//! Chromium has, as Chrome does. Each locale folder in the bundle holds the English
//! strings, so tandem's few Chromium strings stay English.

/// Turns macOS preferred languages, such as `fr-FR` or `zh-Hans-CN`, into the comma
/// list Chromium takes, as Chrome builds its own: each tag is followed by its bare
/// language, and `en-US` and `en` close the list. So `fr-FR` gives
/// `fr-FR,fr,en-US,en` and `en-GB` gives `en-GB,en-US,en`, as in Chrome. An empty
/// result leaves Chromium's own default.
pub(crate) fn accept_list<S: AsRef<str>>(preferred: &[S]) -> String {
    let mut out: Vec<String> = Vec::new();
    for tag in preferred {
        let Some(tag) = chromium_tag(tag.as_ref()) else {
            continue;
        };
        let base = tag.split('-').next().unwrap_or_default().to_string();
        // Bare English waits for the end, after en-US, as in Chrome's lists.
        let codes = if base == "en" {
            vec![tag]
        } else {
            vec![tag, base]
        };
        for code in codes {
            if !out.contains(&code) {
                out.push(code);
            }
        }
    }
    if out.is_empty() {
        return String::new();
    }
    for code in ["en-US", "en"] {
        if !out.iter().any(|c| c == code) {
            out.push(code.to_owned());
        }
    }
    out.join(",")
}

/// One macOS language tag as Chromium spells it, or `None` if it is not one.
/// Chromium has no script subtags, so `zh-Hans` reads as `zh-CN` and `zh-Hant` as
/// `zh-TW` when no region follows.
fn chromium_tag(tag: &str) -> Option<String> {
    let parts: Vec<&str> = tag
        .split(['-', '_'])
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    let language = parts.first()?.to_ascii_lowercase();
    if !(2..=3).contains(&language.len()) || !language.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    let script = parts
        .iter()
        .skip(1)
        .find(|p| p.len() == 4)
        .map(|s| s.to_ascii_lowercase());
    let region = parts
        .iter()
        .skip(1)
        .find(|p| p.len() == 2 && p.bytes().all(|b| b.is_ascii_alphabetic()))
        .map(|r| r.to_ascii_uppercase())
        .or_else(|| match (language.as_str(), script.as_deref()) {
            ("zh", Some("hans")) => Some("CN".to_string()),
            ("zh", Some("hant")) => Some("TW".to_string()),
            _ => None,
        });
    Some(match region {
        Some(region) => format!("{language}-{region}"),
        None => language,
    })
}

/// The Chromium locale for a macOS language, such as `en-GB` for `en-AU` or `fr` for
/// `fr-CA`, as Chrome resolves its own. `has` says whether the bundle has a locale.
/// `None` leaves Chromium's default, `en-US`.
pub(crate) fn chromium_locale(preferred: &str, has: impl Fn(&str) -> bool) -> Option<String> {
    let lower = preferred.to_ascii_lowercase().replace('_', "-");
    let tag = chromium_tag(preferred)?;
    let mut parts = tag.split('-');
    let language = parts.next()?.to_owned();
    let region = parts.next();
    let script = |s: &str| lower.split('-').any(|p| p == s);
    let locale = match (language.as_str(), region) {
        ("en", None | Some("US")) => return None,
        ("en", Some("AU" | "CA" | "GB" | "IE" | "IN" | "NZ" | "ZA")) => "en-GB".to_owned(),
        ("en", Some(_)) => return None,
        ("es", None | Some("ES")) if !script("419") => "es".to_owned(),
        ("es", None) => "es-419".to_owned(),
        ("es", Some(_)) => "es-419".to_owned(),
        ("pt", Some("PT")) => "pt-PT".to_owned(),
        ("pt", _) => "pt-BR".to_owned(),
        ("zh", Some("TW" | "HK" | "MO")) => "zh-TW".to_owned(),
        ("zh", _) if script("hant") => "zh-TW".to_owned(),
        ("zh", _) => "zh-CN".to_owned(),
        ("nb" | "nn" | "no", _) => "nb".to_owned(),
        ("tl", _) => "fil".to_owned(),
        ("iw", _) => "he".to_owned(),
        _ => language,
    };
    has(&locale).then_some(locale)
}

/// The Chromium locale for the first language set in macOS, if the framework at
/// `resources` has its folder.
#[cfg(all(feature = "cef", target_os = "macos"))]
pub(crate) fn system_locale(resources: &std::path::Path) -> Option<String> {
    let first = objc2_foundation::NSLocale::preferredLanguages()
        .iter()
        .next()?
        .to_string();
    chromium_locale(&first, |locale| {
        resources
            .join(format!("{}.lproj", locale.replace('-', "_")))
            .join("locale.pak")
            .exists()
    })
}

/// The languages set in macOS, most preferred first, as [`accept_list`] gives them.
#[cfg(all(feature = "cef", target_os = "macos"))]
pub(crate) fn system_accept_list() -> String {
    let preferred: Vec<String> = objc2_foundation::NSLocale::preferredLanguages()
        .iter()
        .map(|tag| tag.to_string())
        .collect();
    accept_list(&preferred)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_ends_the_list_as_in_chrome() {
        assert_eq!(accept_list(&["en-GB"]), "en-GB,en-US,en");
        assert_eq!(accept_list(&["en-US"]), "en-US,en");
        assert_eq!(accept_list(&["en"]), "en,en-US");
        assert_eq!(accept_list(&["de-DE"]), "de-DE,de,en-US,en");
    }

    #[test]
    fn region_tags_are_followed_by_their_language() {
        assert_eq!(accept_list(&["fr-FR", "en-GB"]), "fr-FR,fr,en-GB,en-US,en");
    }

    #[test]
    fn repeated_languages_appear_once() {
        assert_eq!(accept_list(&["en-GB", "en-US", "en"]), "en-GB,en-US,en");
    }

    #[test]
    fn script_subtags_drop_and_chinese_gets_a_region() {
        assert_eq!(accept_list(&["zh-Hans-CN"]), "zh-CN,zh,en-US,en");
        assert_eq!(accept_list(&["zh-Hant"]), "zh-TW,zh,en-US,en");
        assert_eq!(accept_list(&["sr-Latn"]), "sr,en-US,en");
    }

    #[test]
    fn underscores_and_case_are_normalized() {
        assert_eq!(accept_list(&["pt_br"]), "pt-BR,pt,en-US,en");
    }

    #[test]
    fn numeric_regions_are_dropped() {
        assert_eq!(accept_list(&["es-419"]), "es,en-US,en");
    }

    #[test]
    fn locales_resolve_as_chrome_resolves_them() {
        let all = |_: &str| true;
        let locale = |tag| chromium_locale(tag, all);
        assert_eq!(locale("en-GB").as_deref(), Some("en-GB"));
        assert_eq!(locale("en-AU").as_deref(), Some("en-GB"));
        assert_eq!(locale("en-US"), None);
        assert_eq!(locale("en"), None);
        assert_eq!(locale("fr-FR").as_deref(), Some("fr"));
        assert_eq!(locale("fr-CA").as_deref(), Some("fr"));
        assert_eq!(locale("de").as_deref(), Some("de"));
        assert_eq!(locale("es-MX").as_deref(), Some("es-419"));
        assert_eq!(locale("es-ES").as_deref(), Some("es"));
        assert_eq!(locale("es-419").as_deref(), Some("es-419"));
        assert_eq!(locale("pt-PT").as_deref(), Some("pt-PT"));
        assert_eq!(locale("pt").as_deref(), Some("pt-BR"));
        assert_eq!(locale("zh-Hant-HK").as_deref(), Some("zh-TW"));
        assert_eq!(locale("zh-Hant").as_deref(), Some("zh-TW"));
        assert_eq!(locale("zh-Hans-CN").as_deref(), Some("zh-CN"));
        assert_eq!(locale("nb-NO").as_deref(), Some("nb"));
        assert_eq!(locale("1234"), None);
    }

    #[test]
    fn a_locale_the_bundle_lacks_is_left_to_chromium() {
        assert_eq!(chromium_locale("fr-FR", |l| l == "de"), None);
    }

    #[test]
    fn junk_is_skipped_and_nothing_gives_an_empty_list() {
        assert_eq!(accept_list(&["", "1234", "x"]), "");
        assert_eq!(accept_list::<&str>(&[]), "");
    }
}
