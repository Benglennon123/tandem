//! The Chrome Web Store's update check: the URL that asks about some extensions,
//! and its XML answer.
//!
//! This is the same request Chrome's own updater sends. Chromium's updater starts
//! it in tandem too, but its CRX download never finishes (ADR 0047), so tandem asks
//! itself.

use url::Url;

use crate::ExtensionId;

/// Where Chrome asks about Web Store extensions.
pub const UPDATE_URL: &str = "https://clients2.google.com/service/update2/crx";

/// What the store said about one extension.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// A version to download, newer than the one asked about.
    Available(Available),
    /// The version asked about is the newest.
    NoUpdate,
    /// The store does not have it, or refused, with the store's status.
    Error(String),
}

/// A version the store offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Available {
    /// Its version, such as `2.4.2`.
    pub version: String,
    /// Where to download its CRX.
    pub codebase: String,
    /// Its size in bytes, when the store says.
    pub size: Option<u64>,
}

/// The update check URL for `ids`, each with the version installed, if any.
/// `chromium` is the Chromium version, such as `156.0.8078.100`, since the store
/// answers with a version that runs on it. `None` only if [`UPDATE_URL`] is broken.
#[must_use]
pub fn check_url(ids: &[(ExtensionId, Option<String>)], chromium: &str) -> Option<Url> {
    let mut url = Url::parse(UPDATE_URL).ok()?;
    {
        let mut query = url.query_pairs_mut();
        query
            .append_pair("os", "mac")
            .append_pair("arch", arch())
            .append_pair("prod", "chromiumcrx")
            .append_pair("prodversion", chromium)
            .append_pair("acceptformat", "crx3");
        for (id, version) in ids {
            let x = match version {
                Some(v) => format!("id={id}&v={v}&uc"),
                None => format!("id={id}&uc"),
            };
            query.append_pair("x", &x);
        }
    }
    Some(url)
}

/// The store's name for this Mac's processor.
fn arch() -> &'static str {
    if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "x86-64"
    }
}

/// Reads the store's answer, one entry per `<app>` it names.
#[must_use]
pub fn parse_answer(xml: &str) -> Vec<(ExtensionId, Answer)> {
    xml.split("<app ")
        .skip(1)
        .filter_map(|app| {
            let id = ExtensionId::parse(&attr(app, "appid")?)?;
            let app_status = attr(app, "status").unwrap_or_default();
            let Some(check) = tag(app, "updatecheck") else {
                return Some((id, Answer::Error(app_status)));
            };
            let status = attr(check, "status").unwrap_or_default();
            let answer = match status.as_str() {
                "ok" => match (attr(check, "version"), attr(check, "codebase")) {
                    (Some(version), Some(codebase)) => Answer::Available(Available {
                        version,
                        codebase,
                        size: attr(check, "size").and_then(|s| s.parse().ok()),
                    }),
                    _ => Answer::Error("no version or codebase".to_owned()),
                },
                "noupdate" => Answer::NoUpdate,
                other => Answer::Error(other.to_owned()),
            };
            Some((id, answer))
        })
        .collect()
}

/// The text of the first `<name …>` tag in `xml`, up to its end.
fn tag<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let start = xml.find(&format!("<{name} "))?;
    let rest = &xml[start..];
    Some(&rest[..rest.find('>')?])
}

/// The value of `name="…"` in the tag that starts `text`, with `&amp;` and the
/// like turned back into characters.
fn attr(text: &str, name: &str) -> Option<String> {
    // A space in front, so the first attribute matches like the others.
    let head = format!(" {}", &text[..text.find('>').unwrap_or(text.len())]);
    let key = format!(" {name}=\"");
    let start = head.find(&key)? + key.len();
    let end = head[start..].find('"')? + start;
    Some(unescape(&head[start..end]))
}

/// Undoes XML's character escapes.
fn unescape(text: &str) -> String {
    text.replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIMIUM: &str = "dbepggeogbaibhgnhhndojpepiihcmeb";
    const UBOL: &str = "ddkjiahejlhfcafbddmgiahcphecmpfh";

    /// A real answer, trimmed, for Vimium, uBlock Origin Lite and a made-up ID.
    const ANSWER: &str = r#"<?xml version="1.0" encoding="UTF-8"?><gupdate xmlns="http://www.google.com/update2/response" protocol="2.0" server="prod"><daystart elapsed_days="7275" elapsed_seconds="46794"/><app appid="dbepggeogbaibhgnhhndojpepiihcmeb" cohort="1::" cohortname="" status="ok"><updatecheck _esbAllowlist="true" codebase="https://clients2.googleusercontent.com/crx/blobs/ARGa/DBEPGGEOGBAIBHGNHHNDOJPEPIIHCMEB_2_4_2_0.crx?a=1&amp;b=2" fp="1.3198" hash_sha256="3198" protected="0" size="209213" status="ok" version="2.4.2"/></app><app appid="ddkjiahejlhfcafbddmgiahcphecmpfh" cohort="1::" cohortname="" status="ok"><updatecheck _esbAllowlist="true" status="noupdate"/></app><app appid="aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa" status="error-unknownApplication"/></gupdate>"#;

    fn id(text: &str) -> ExtensionId {
        ExtensionId::parse(text).unwrap()
    }

    #[test]
    fn reads_each_answer() {
        let answers = parse_answer(ANSWER);
        assert_eq!(
            answers,
            vec![
                (
                    id(VIMIUM),
                    Answer::Available(Available {
                        version: "2.4.2".into(),
                        codebase: "https://clients2.googleusercontent.com/crx/blobs/ARGa/DBEPGGEOGBAIBHGNHHNDOJPEPIIHCMEB_2_4_2_0.crx?a=1&b=2".into(),
                        size: Some(209_213),
                    })
                ),
                (id(UBOL), Answer::NoUpdate),
                (
                    id("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
                    Answer::Error("error-unknownApplication".into())
                ),
            ]
        );
    }

    #[test]
    fn junk_reads_as_nothing() {
        assert!(parse_answer("").is_empty());
        assert!(parse_answer("<html>not found</html>").is_empty());
        assert!(parse_answer(r#"<app appid="nope" status="ok">"#).is_empty());
    }

    #[test]
    fn asks_about_each_extension_with_its_version() {
        let url = check_url(
            &[
                (id(VIMIUM), None),
                (id(UBOL), Some("2026.1127.1828".into())),
            ],
            "156.0.8078.100",
        )
        .unwrap();
        let text = url.as_str();
        assert!(text.starts_with(UPDATE_URL), "{text}");
        assert!(text.contains("prod=chromiumcrx"), "{text}");
        assert!(text.contains("prodversion=156.0.8078.100"), "{text}");
        assert!(text.contains("acceptformat=crx3"), "{text}");
        assert!(text.contains(&format!("x=id%3D{VIMIUM}%26uc")), "{text}");
        assert!(
            text.contains(&format!("x=id%3D{UBOL}%26v%3D2026.1127.1828%26uc")),
            "{text}"
        );
    }
}
