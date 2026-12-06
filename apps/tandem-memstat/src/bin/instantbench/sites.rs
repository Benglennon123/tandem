//! The sites the benchmark visits: a start page and the link to click on it.

use std::path::Path;

use anyhow::{Context as _, bail};

/// One site.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Site {
    /// The page the visit starts on.
    pub(crate) start: String,
    /// A CSS selector for the link to click on it.
    pub(crate) link: String,
}

impl Site {
    /// Its host, without `www.`.
    pub(crate) fn host(&self) -> String {
        let rest = self
            .start
            .split_once("://")
            .map_or(&*self.start, |(_, r)| r);
        let host = rest.split(['/', '?', '#', ':']).next().unwrap_or_default();
        host.strip_prefix("www.").unwrap_or(host).to_owned()
    }
}

/// The sites in `text`: one per line, the start page, then the selector after
/// whitespace. Blank lines and lines starting `#` are skipped.
pub(crate) fn parse(text: &str) -> anyhow::Result<Vec<Site>> {
    let mut sites = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((start, link)) = line.split_once(char::is_whitespace) else {
            bail!("line {}: no link selector after the page", i + 1);
        };
        if !start.starts_with("http") {
            bail!("line {}: {start} is not a web address", i + 1);
        }
        sites.push(Site {
            start: start.to_owned(),
            link: link.trim().to_owned(),
        });
    }
    Ok(sites)
}

/// The sites in the file at `path`.
pub(crate) fn read(path: &Path) -> anyhow::Result<Vec<Site>> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    parse(&text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_give_a_page_and_a_selector() -> anyhow::Result<()> {
        let sites = parse("# c\n\nhttps://www.a.org/x  main a[href^=\"/y\"]\n")?;
        assert_eq!(
            sites,
            [Site {
                start: "https://www.a.org/x".into(),
                link: "main a[href^=\"/y\"]".into()
            }]
        );
        assert_eq!(sites[0].host(), "a.org");
        assert!(parse("https://a.org/").is_err());
        assert!(parse("a.org/ a").is_err());
        Ok(())
    }

    #[test]
    fn the_kept_list_parses() -> anyhow::Result<()> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("bench/instant-sites.txt");
        assert!(read(&path)?.len() >= 10);
        Ok(())
    }
}
