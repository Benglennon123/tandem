//! Pages files: one URL per line, with blank lines and `#` comments.

use std::path::Path;

use anyhow::{Context as _, bail};

/// The URLs in a pages file, skipping blank lines and `#` comments.
pub fn read_pages(path: &Path) -> anyhow::Result<Vec<String>> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let pages = parse_pages(&text);
    if let Some(bad) = pages.iter().find(|p| !p.starts_with("http")) {
        bail!("{}: not a URL: {bad}", path.display());
    }
    if pages.is_empty() {
        bail!("{}: no pages", path.display());
    }
    Ok(pages)
}

/// The lines of a pages file that are not blank or `#` comments.
pub fn parse_pages(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_skip_comments_and_blanks() {
        let text = "# list\n\nhttps://a.example/\n  https://b.example/x  \n#https://c.example/\n";
        assert_eq!(
            parse_pages(text),
            ["https://a.example/", "https://b.example/x"]
        );
    }
}
