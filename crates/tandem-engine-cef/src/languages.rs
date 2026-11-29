//! The languages pages see, in `Accept-Language` and `navigator.languages`.
//!
//! The app ships only English locale files, to keep the download small. Chromium takes
//! its default language list from the locale file it loads, so without this every page
//! would see English. Instead the list comes from the languages set in macOS.

/// Turns macOS preferred languages, such as `fr-FR` or `zh-Hans-CN`, into the comma
/// list Chromium takes. Each tag is followed by its bare language, as Chrome does, so
/// `fr-FR` gives `fr-FR,fr`. An empty result leaves Chromium's own default.
pub(crate) fn accept_list<S: AsRef<str>>(preferred: &[S]) -> String {
    let mut out: Vec<String> = Vec::new();
    for tag in preferred {
        let Some(tag) = chromium_tag(tag.as_ref()) else {
            continue;
        };
        let base = tag.split('-').next().unwrap_or_default().to_string();
        for code in [tag, base] {
            if !out.contains(&code) {
                out.push(code);
            }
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
    fn region_tags_are_followed_by_their_language() {
        assert_eq!(accept_list(&["fr-FR", "en-GB"]), "fr-FR,fr,en-GB,en");
    }

    #[test]
    fn repeated_languages_appear_once() {
        assert_eq!(accept_list(&["en-GB", "en-US", "en"]), "en-GB,en,en-US");
    }

    #[test]
    fn script_subtags_drop_and_chinese_gets_a_region() {
        assert_eq!(accept_list(&["zh-Hans-CN"]), "zh-CN,zh");
        assert_eq!(accept_list(&["zh-Hant"]), "zh-TW,zh");
        assert_eq!(accept_list(&["sr-Latn"]), "sr");
    }

    #[test]
    fn underscores_and_case_are_normalized() {
        assert_eq!(accept_list(&["pt_br"]), "pt-BR,pt");
    }

    #[test]
    fn numeric_regions_are_dropped() {
        assert_eq!(accept_list(&["es-419"]), "es");
    }

    #[test]
    fn junk_is_skipped_and_nothing_gives_an_empty_list() {
        assert_eq!(accept_list(&["", "1234", "x"]), "");
        assert_eq!(accept_list::<&str>(&[]), "");
    }
}
