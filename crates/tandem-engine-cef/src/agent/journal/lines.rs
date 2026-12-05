//! How the journal's entries read: one short line each, with URLs shortened against
//! the page so the agent's context holds as little as it can.

use url::Url;

use super::{Console, Level, Outcome, Request};

/// The longest URL a line keeps. Longer ones lose their middle.
const MAX_URL: usize = 120;

/// The longest console text a line keeps.
const MAX_TEXT: usize = 400;

/// The most lines of a multi-line console message kept, such as an error and the
/// top of its stack.
const MAX_TEXT_LINES: usize = 4;

/// `url` as short as it reads unambiguously from `page`: a path on the page's own
/// origin, the host and path on another, the start of a `data:` URL.
pub(super) fn short_url(url: &str, page: Option<&Url>) -> String {
    let Ok(parsed) = Url::parse(url) else {
        return cut(url, MAX_URL);
    };
    let short = match parsed.scheme() {
        "data" => return format!("{}…", cut_plain(url, 30)),
        "http" | "https" | "ws" | "wss" => {
            let same = page.is_some_and(|p| p.origin() == parsed.origin());
            let mut path = parsed.path().to_owned();
            if let Some(query) = parsed.query() {
                path.push('?');
                path.push_str(query);
            }
            if same {
                path
            } else {
                let mut host = parsed.host_str().unwrap_or_default().to_owned();
                if let Some(port) = parsed.port() {
                    host = format!("{host}:{port}");
                }
                format!("{host}{path}")
            }
        }
        _ => url.to_owned(),
    };
    cut(&short, MAX_URL)
}

/// One console line: `error: text (source:line)`.
pub(super) fn console(entry: &Console, page: Option<&Url>) -> String {
    let level = match entry.level {
        Level::Debug => "debug",
        Level::Info => "log",
        Level::Warning => "warning",
        Level::Error => "error",
    };
    let text: Vec<&str> = entry
        .text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .take(MAX_TEXT_LINES)
        .collect();
    let mut line = format!("{level}: {}", cut(&text.join(" | "), MAX_TEXT));
    if !entry.source.is_empty() {
        let source = short_url(&entry.source, page);
        if entry.line > 0 {
            line.push_str(&format!(" ({source}:{})", entry.line));
        } else {
            line.push_str(&format!(" ({source})"));
        }
    }
    times(&mut line, entry.times);
    line
}

/// One request line: `404 GET /api/user (fetch, 12 ms, 1.2 kB)`.
pub(super) fn request(entry: &Request, page: Option<&Url>) -> String {
    let url = short_url(&entry.url, page);
    let method = &entry.method;
    let mut line = match &entry.outcome {
        Outcome::Status(status) => format!("{status} {method} {url}"),
        Outcome::Failed(reason) => format!("failed {method} {url}: {reason}"),
        Outcome::Blocked(reason) => format!("blocked {method} {url}: {reason}"),
        Outcome::Canceled => format!("canceled {method} {url}"),
    };
    let mut about = vec![entry.kind.clone()];
    if let Some(ms) = entry.ms {
        about.push(format!("{ms} ms"));
    }
    if let Some(bytes) = entry.bytes.filter(|b| *b > 0) {
        about.push(size(bytes));
    }
    line.push_str(&format!(" ({})", about.join(", ")));
    times(&mut line, entry.times);
    line
}

fn times(line: &mut String, times: u32) {
    if times > 1 {
        line.push_str(&format!(" x{times}"));
    }
}

/// Bytes as `812 B`, `3.4 kB` or `1.2 MB`.
fn size(bytes: u64) -> String {
    #[allow(clippy::cast_precision_loss)]
    let b = bytes as f64;
    if bytes < 1000 {
        format!("{bytes} B")
    } else if bytes < 1_000_000 {
        format!("{:.1} kB", b / 1000.0)
    } else {
        format!("{:.1} MB", b / 1_000_000.0)
    }
}

/// `text` within `max` characters, its middle cut out.
fn cut(text: &str, max: usize) -> String {
    let count = text.chars().count();
    if count <= max {
        return text.to_owned();
    }
    let head = max * 2 / 3;
    let tail = max - head - 1;
    let start: String = text.chars().take(head).collect();
    let end: String = text.chars().skip(count - tail).collect();
    format!("{start}…{end}")
}

/// The first `max` characters of `text`.
fn cut_plain(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page() -> Url {
        Url::parse("http://localhost:3000/app").unwrap()
    }

    #[test]
    fn urls_read_against_the_page() {
        let page = page();
        let page = Some(&page);
        assert_eq!(
            short_url("http://localhost:3000/api/user?id=3#x", page),
            "/api/user?id=3"
        );
        assert_eq!(
            short_url("https://api.example.com/v1/data", page),
            "api.example.com/v1/data"
        );
        assert_eq!(
            short_url("http://localhost:9999/x", page),
            "localhost:9999/x"
        );
        assert!(
            short_url(
                "data:image/png;base64,AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
                page
            )
            .ends_with('…')
        );
        let long = format!("http://localhost:3000/{}", "a".repeat(300));
        assert_eq!(short_url(&long, page).chars().count(), MAX_URL);
    }

    #[test]
    fn console_lines_keep_the_top_of_a_stack() {
        let entry = Console {
            seq: 1,
            level: Level::Error,
            text: "TypeError: x is undefined\n    at load (app.js:3:9)\n    at a (b.js:1:1)\n    at c (d.js:1:1)\n    at e (f.js:1:1)".to_owned(),
            source: "http://localhost:3000/app.js".to_owned(),
            line: 3,
            times: 2,
        };
        assert_eq!(
            console(&entry, Some(&page())),
            "error: TypeError: x is undefined | at load (app.js:3:9) | at a (b.js:1:1) | at c (d.js:1:1) (/app.js:3) x2"
        );
    }

    #[test]
    fn request_lines_say_what_happened() {
        let mut entry = Request {
            seq: 1,
            method: "GET".to_owned(),
            url: "http://localhost:3000/api/user".to_owned(),
            kind: "fetch".to_owned(),
            outcome: Outcome::Status(404),
            ms: Some(12),
            bytes: Some(1234),
            times: 1,
        };
        assert_eq!(
            request(&entry, Some(&page())),
            "404 GET /api/user (fetch, 12 ms, 1.2 kB)"
        );
        entry.outcome = Outcome::Failed("ERR_CONNECTION_REFUSED".to_owned());
        entry.url = "http://localhost:9999/x".to_owned();
        entry.ms = None;
        entry.bytes = None;
        assert_eq!(
            request(&entry, Some(&page())),
            "failed GET localhost:9999/x: ERR_CONNECTION_REFUSED (fetch)"
        );
    }
}
