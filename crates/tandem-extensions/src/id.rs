//! Extension IDs, and the Chrome Web Store pages that name them.

use std::fmt;

use serde::{Deserialize, Serialize};

/// Length of every extension ID.
const LEN: usize = 32;

/// A Chrome extension ID: 32 letters from `a` to `p`, such as
/// `dbepggeogbaibhgnhhndojpepiihcmeb`. The same ID in the store and once installed.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ExtensionId(String);

impl ExtensionId {
    /// The ID if `text` is one.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        (text.len() == LEN && text.bytes().all(|b| (b'a'..=b'p').contains(&b)))
            .then(|| Self(text.to_owned()))
    }

    /// The ID as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The extension a Chrome Web Store page is about, if `url` is one, such as
    /// `https://chromewebstore.google.com/detail/vimium/dbepggeogbaibhgnhhndojpepiihcmeb`.
    /// The older `chrome.google.com/webstore/detail/…` pages count too.
    #[must_use]
    pub fn from_store_url(url: &str) -> Option<Self> {
        let url = url::Url::parse(url).ok()?;
        if url.scheme() != "https" {
            return None;
        }
        let mut segments = url.path_segments()?;
        match url.host_str()? {
            "chromewebstore.google.com" => {}
            "chrome.google.com" if segments.next() == Some("webstore") => {}
            _ => return None,
        }
        if segments.next() != Some("detail") {
            return None;
        }
        // `detail/<slug>/<id>`, or `detail/<id>` with no slug.
        segments.take(2).find_map(Self::parse)
    }
}

impl fmt::Display for ExtensionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl TryFrom<String> for ExtensionId {
    type Error = String;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::parse(&text).ok_or_else(|| format!("not an extension id: {text}"))
    }
}

impl From<ExtensionId> for String {
    fn from(id: ExtensionId) -> Self {
        id.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIMIUM: &str = "dbepggeogbaibhgnhhndojpepiihcmeb";

    #[test]
    fn ids_are_32_letters_from_a_to_p() {
        assert!(ExtensionId::parse(VIMIUM).is_some());
        assert!(ExtensionId::parse("dbepggeogbaibhgnhhndojpepiihcme").is_none());
        assert!(ExtensionId::parse("zbepggeogbaibhgnhhndojpepiihcmeb").is_none());
        assert!(ExtensionId::parse("DBEPGGEOGBAIBHGNHHNDOJPEPIIHCMEB").is_none());
    }

    #[test]
    fn reads_store_pages() {
        let id = |u: &str| ExtensionId::from_store_url(u).map(|i| i.to_string());
        let want = Some(VIMIUM.to_owned());
        assert_eq!(
            id("https://chromewebstore.google.com/detail/vimium/dbepggeogbaibhgnhhndojpepiihcmeb"),
            want
        );
        assert_eq!(
            id(
                "https://chromewebstore.google.com/detail/vimium/dbepggeogbaibhgnhhndojpepiihcmeb?hl=en&pli=1"
            ),
            want
        );
        assert_eq!(
            id("https://chromewebstore.google.com/detail/dbepggeogbaibhgnhhndojpepiihcmeb"),
            want
        );
        assert_eq!(
            id("https://chrome.google.com/webstore/detail/vimium/dbepggeogbaibhgnhhndojpepiihcmeb"),
            want
        );
    }

    #[test]
    fn other_pages_are_not_store_pages() {
        let none = |u: &str| assert_eq!(ExtensionId::from_store_url(u), None, "{u}");
        none("https://chromewebstore.google.com/");
        none("https://chromewebstore.google.com/category/extensions");
        none("http://chromewebstore.google.com/detail/vimium/dbepggeogbaibhgnhhndojpepiihcmeb");
        none("https://example.com/detail/vimium/dbepggeogbaibhgnhhndojpepiihcmeb");
        none("https://chrome.google.com/detail/vimium/dbepggeogbaibhgnhhndojpepiihcmeb");
        none("not a url");
    }

    #[test]
    fn serializes_as_text_and_refuses_bad_ids() {
        let id = ExtensionId::parse(VIMIUM).unwrap();
        let json = serde_json::to_string(&id).unwrap();
        assert_eq!(json, format!("\"{VIMIUM}\""));
        assert_eq!(serde_json::from_str::<ExtensionId>(&json).unwrap(), id);
        assert!(serde_json::from_str::<ExtensionId>("\"nope\"").is_err());
    }
}
