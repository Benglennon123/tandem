//! What the replay answers one request with, and when: the status, headers
//! and body from the recording, the wait before the first byte, and when each
//! piece of the body goes out. Pure apart from reading the body's file, so the
//! pacing is tested without a browser.

use std::path::Path;
use std::time::Duration;

use super::Pace;
use super::archive::{Archive, Entry};

/// One answer, ready to send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Answer {
    /// The status.
    pub(crate) status: u16,
    /// The headers, without `content-length`, which the sender adds.
    pub(crate) headers: Vec<(String, String)>,
    /// The body.
    pub(crate) body: Vec<u8>,
    /// The wait from the request to the first byte.
    pub(crate) wait: Duration,
    /// When the body goes out after the first byte: the bytes sent by then,
    /// in order, the last holding the whole body. Empty sends it at once.
    pub(crate) pieces: Vec<(usize, Duration)>,
    /// The recording lacked the request.
    pub(crate) missed: bool,
}

/// The answer to a `method` request for `url`, whose body hashed to `body`.
/// `https` says whether it came through a tunnel: a plain `http` address the
/// recording lacks is sent to `https`, as live sites do.
pub(crate) fn answer(
    archive: &Archive,
    bodies: &Path,
    pace: Pace,
    method: &str,
    url: &str,
    body: Option<u64>,
    https: bool,
) -> Answer {
    let found = archive.find(method, url, body);
    let Some(entry) = found else {
        let (status, headers) = if !https && method == "GET" {
            let to = url.replacen("http://", "https://", 1);
            (301, vec![("location".to_owned(), to)])
        } else {
            (404, Vec::new())
        };
        return Answer {
            status,
            headers,
            body: Vec::new(),
            wait: pace.rtt(),
            pieces: Vec::new(),
            missed: true,
        };
    };
    let bytes = match &entry.body {
        Some(file) => std::fs::read(bodies.join(file)).unwrap_or_default(),
        None => Vec::new(),
    };
    let (wait, pieces) = schedule(entry, pace, bytes.len());
    Answer {
        status: entry.status,
        headers: entry.headers.clone(),
        body: if method == "HEAD" { Vec::new() } else { bytes },
        wait,
        pieces,
        missed: false,
    }
}

/// The answer to a CORS preflight, which the recording never holds: allow
/// what was asked, from the origin that asked, after one round trip.
pub(crate) fn preflight(
    pace: Pace,
    origin: Option<&str>,
    method: Option<&str>,
    headers: Option<&str>,
) -> Answer {
    let mut allow = vec![
        (
            "access-control-allow-origin".to_owned(),
            origin.unwrap_or("*").to_owned(),
        ),
        (
            "access-control-allow-methods".to_owned(),
            method.unwrap_or("GET, POST, PUT, PATCH, DELETE").to_owned(),
        ),
        ("access-control-max-age".to_owned(), "600".to_owned()),
    ];
    if origin.is_some() {
        allow.push((
            "access-control-allow-credentials".to_owned(),
            "true".to_owned(),
        ));
    }
    if let Some(headers) = headers {
        allow.push((
            "access-control-allow-headers".to_owned(),
            headers.to_owned(),
        ));
    }
    Answer {
        status: 204,
        headers: allow,
        body: Vec::new(),
        wait: pace.rtt(),
        pieces: Vec::new(),
        missed: false,
    }
}

/// The wait for the first byte, and the body's pieces, for `entry` under
/// `pace`, with a body of `len` bytes.
fn schedule(entry: &Entry, pace: Pace, len: usize) -> (Duration, Vec<(usize, Duration)>) {
    let recorded = match super::first_visit() {
        true => entry.first.as_ref().or(entry.timing.as_ref()),
        false => entry.timing.as_ref(),
    };
    let timing = match (pace, recorded) {
        (Pace::Recorded { .. }, Some(timing)) => timing,
        _ => return (pace.rtt(), Vec::new()),
    };
    let ms = |v: f64| Duration::from_secs_f64(v.max(0.0) / 1000.0);
    let mut pieces: Vec<(usize, Duration)> = Vec::new();
    for &(bytes, at) in &timing.chunks {
        let bytes = usize::try_from(bytes).unwrap_or(usize::MAX).min(len);
        let at = ms(at);
        let after = pieces.last().map_or((0, Duration::ZERO), |p| *p);
        if bytes > after.0 {
            pieces.push((bytes, at.max(after.1)));
        }
    }
    // The recording counts decoded bytes, which may fall short of the body.
    if let Some(last) = pieces.last_mut() {
        last.0 = len;
    }
    (ms(timing.ttfb_ms), pieces)
}

#[cfg(test)]
mod tests {
    use super::super::archive::Timing;
    use super::*;

    fn archive(dir: &Path, timing: Option<Timing>) -> anyhow::Result<Archive> {
        std::fs::create_dir_all(dir.join("bodies"))?;
        std::fs::write(dir.join("bodies/0"), "hello world")?;
        Ok(Archive::new(vec![Entry {
            url: "http://a.org/x".into(),
            method: "GET".into(),
            body_key: None,
            status: 200,
            headers: vec![("content-type".into(), "text/plain".into())],
            body: Some("0".into()),
            timing,
            first: None,
        }]))
    }

    #[test]
    fn a_fixed_pace_waits_one_round_trip_and_sends_at_once() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let archive = archive(dir.path(), None)?;
        let pace = Pace::Fixed {
            rtt: Duration::from_millis(5),
        };
        let bodies = dir.path().join("bodies");
        let a = answer(
            &archive,
            &bodies,
            pace,
            "GET",
            "http://a.org/x?t=1",
            None,
            false,
        );
        assert_eq!(
            (a.status, a.wait, a.missed),
            (200, Duration::from_millis(5), false)
        );
        assert_eq!(a.body, b"hello world");
        assert!(a.pieces.is_empty());
        let head = answer(
            &archive,
            &bodies,
            pace,
            "HEAD",
            "http://a.org/x",
            None,
            false,
        );
        assert!(head.body.is_empty() && head.status == 200);
        let miss = answer(&archive, &bodies, pace, "GET", "http://b.org/", None, false);
        assert!(miss.missed);
        assert_eq!(miss.status, 301);
        assert_eq!(miss.headers[0].1, "https://b.org/");
        let tunnelled = answer(&archive, &bodies, pace, "GET", "https://b.org/", None, true);
        assert_eq!(tunnelled.status, 404);
        Ok(())
    }

    #[test]
    fn a_preflight_allows_what_was_asked() {
        let pace = Pace::Fixed {
            rtt: Duration::from_millis(5),
        };
        let a = preflight(pace, Some("https://a.org"), Some("POST"), Some("client-id"));
        assert_eq!(a.status, 204);
        assert!(
            a.headers
                .contains(&("access-control-allow-origin".into(), "https://a.org".into()))
        );
        assert!(
            a.headers
                .contains(&("access-control-allow-headers".into(), "client-id".into()))
        );
        assert!(
            a.headers
                .contains(&("access-control-allow-credentials".into(), "true".into()))
        );
    }

    #[test]
    fn a_recorded_pace_keeps_the_servers_time_and_the_pieces() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let timing = Timing {
            ttfb_ms: 180.0,
            connect_ms: None,
            chunks: vec![(4, 0.0), (4, 5.0), (9, 120.0), (10, 90.0)],
        };
        let archive = archive(dir.path(), Some(timing))?;
        let pace = Pace::Recorded {
            rtt: Duration::from_millis(5),
        };
        let a = answer(
            &archive,
            &dir.path().join("bodies"),
            pace,
            "GET",
            "http://a.org/x",
            None,
            false,
        );
        assert_eq!(a.wait, Duration::from_millis(180));
        // A piece that adds nothing is dropped, times never go back, and the
        // last piece holds the rest of the body.
        assert_eq!(
            a.pieces,
            [
                (4, Duration::ZERO),
                (9, Duration::from_millis(120)),
                (11, Duration::from_millis(120)),
            ]
        );
        Ok(())
    }
}
