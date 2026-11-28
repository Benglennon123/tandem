//! Suggested file names for saving a page as PDF or saving an image.
#![cfg_attr(not(all(feature = "cef", target_os = "macos")), allow(dead_code))]

use url::Url;

/// Characters that cannot appear in a macOS file name, or are awkward in one.
fn clean(name: &str) -> String {
    name.chars()
        .map(|c| {
            if matches!(c, '/' | ':' | '\\') {
                '-'
            } else {
                c
            }
        })
        .collect::<String>()
        .trim()
        .trim_start_matches('.')
        .to_owned()
}

/// The last path segment of a URL, decoded. `None` when the path is empty.
fn last_segment(url: &Url) -> Option<String> {
    url.path_segments()
        .and_then(|mut s| s.next_back())
        .filter(|s| !s.is_empty())
        .map(|s| {
            url::form_urlencoded::parse(s.as_bytes())
                .map(|(k, v)| if v.is_empty() { k } else { v })
                .next()
                .map_or_else(|| s.to_owned(), |c| c.into_owned())
        })
}

/// Replaces a name's extension, or adds one.
fn with_extension(name: &str, ext: &str) -> String {
    let stem = match name.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem,
        _ => name,
    };
    format!("{stem}.{ext}")
}

/// A name for a page saved as PDF: the host, or `page.pdf`.
#[must_use]
pub(crate) fn pdf_name(page_url: &str) -> String {
    let base = Url::parse(page_url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
        .map(|h| clean(h.trim_start_matches("www.")))
        .filter(|h| !h.is_empty())
        .unwrap_or_else(|| "page".to_owned());
    format!("{base}.pdf")
}

/// A name for a saved image. Images are written as PNG, so the extension is `.png`.
#[must_use]
pub(crate) fn image_name(image_url: &str) -> String {
    let url = Url::parse(image_url).ok().filter(|u| u.scheme() != "data");
    let named = |s: String| Some(clean(&s)).filter(|s| !s.is_empty());
    if let Some(file) = url.as_ref().and_then(last_segment).and_then(named) {
        return with_extension(&file, "png");
    }
    // No file name in the path: use the host, keeping its dots.
    let host = url.as_ref().and_then(|u| u.host_str().map(str::to_owned));
    format!(
        "{}.png",
        host.and_then(named).unwrap_or_else(|| "image".to_owned())
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pdf_names_use_the_host() {
        assert_eq!(pdf_name("https://www.example.com/a/b"), "example.com.pdf");
        assert_eq!(pdf_name("about:blank"), "page.pdf");
        assert_eq!(pdf_name("not a url"), "page.pdf");
    }

    #[test]
    fn image_names_use_the_file() {
        assert_eq!(image_name("https://a.com/img/cat.jpg?w=200"), "cat.png");
        assert_eq!(image_name("https://a.com/img/my%20cat.webp"), "my cat.png");
        assert_eq!(image_name("https://a.com/"), "a.com.png");
        assert_eq!(image_name("data:image/png;base64,AAAA"), "image.png");
        assert_eq!(image_name("https://a.com/.hidden"), "hidden.png");
    }
}
