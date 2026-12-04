//! What tells you a download is happening when the list is out of sight: the
//! progress ring on the downloads button, and the notice at the top of the page
//! when one of yours starts or ends.

use super::{Download, DownloadStatus, Downloads};

/// Longest file name a notice shows whole. Longer ones lose their middle.
const NOTICE_NAME: usize = 36;

/// What the downloads button's ring shows while downloads run.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ring {
    /// Share of the running downloads' bytes received, from 0 to 1. `None` when
    /// no running download knows its size, and the ring shows only its track.
    pub fraction: Option<f64>,
    /// True when every running download is an agent's, so the ring takes the accent.
    pub agent: bool,
}

impl Downloads {
    /// The ring for the downloads button. `None` when nothing is running.
    #[must_use]
    pub fn ring(&self) -> Option<Ring> {
        let running: Vec<&Download> = self
            .all()
            .iter()
            .filter(|d| d.status == DownloadStatus::InProgress)
            .collect();
        if running.is_empty() {
            return None;
        }
        let (received, total) = running
            .iter()
            .filter_map(|d| d.total.filter(|t| *t > 0).map(|t| (d.received.min(t), t)))
            .fold((0u64, 0u64), |(r, t), (dr, dt)| {
                (r.saturating_add(dr), t.saturating_add(dt))
            });
        // Byte counts far below 2^52, so the casts are exact enough for a ring.
        #[allow(clippy::cast_precision_loss)]
        let fraction = (total > 0).then(|| received as f64 / total as f64);
        Some(Ring {
            fraction,
            agent: running.iter().all(|d| d.agent.is_some()),
        })
    }
}

/// The notice for a download that moved from `before` to `now`, if it is worth
/// one. Yours only: an agent's download shows on its own row, in its voice.
#[must_use]
pub fn notice(before: Option<DownloadStatus>, now: &Download) -> Option<String> {
    if now.agent.is_some() || before == Some(now.status) {
        return None;
    }
    let name = short_name(&now.name());
    let message = match (before, now.status) {
        (None, DownloadStatus::InProgress) => format!("Downloading {name}"),
        (_, DownloadStatus::Done) => format!("Downloaded {name}"),
        (_, DownloadStatus::Failed) => format!("Couldn't download {name}"),
        _ => return None,
    };
    Some(message.trim_end().to_owned())
}

/// `name` cut to [`NOTICE_NAME`] characters, keeping its start and its end, so
/// the extension still shows.
fn short_name(name: &str) -> String {
    let chars: Vec<char> = name.chars().collect();
    if chars.len() <= NOTICE_NAME {
        return name.to_owned();
    }
    let tail = NOTICE_NAME / 3;
    let head = NOTICE_NAME - tail - 1;
    let start: String = chars[..head].iter().collect();
    let end: String = chars[chars.len() - tail..].iter().collect();
    format!("{start}\u{2026}{end}")
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::model::downloads::{DownloadId, DownloadUpdate};

    fn update(
        id: u32,
        received: u64,
        total: Option<u64>,
        status: DownloadStatus,
    ) -> DownloadUpdate {
        DownloadUpdate {
            id: DownloadId(id),
            path: PathBuf::from(format!("/Users/me/Downloads/file{id}.zip")),
            received,
            total,
            status,
        }
    }

    fn download(status: DownloadStatus, agent: Option<&str>) -> Download {
        Download {
            id: DownloadId(1),
            path: PathBuf::from("/Users/me/Downloads/report.pdf"),
            received: 0,
            total: None,
            status,
            agent: agent.map(str::to_owned),
            finished: None,
        }
    }

    fn put(d: &mut Downloads, update: DownloadUpdate, agent: Option<&str>) {
        d.apply(update, agent, std::time::SystemTime::UNIX_EPOCH);
    }

    #[test]
    fn no_ring_while_nothing_runs() {
        let mut d = Downloads::default();
        assert_eq!(d.ring(), None);
        put(&mut d, update(1, 10, Some(10), DownloadStatus::Done), None);
        assert_eq!(d.ring(), None);
    }

    #[test]
    fn ring_sums_the_running_downloads() {
        let mut d = Downloads::default();
        put(
            &mut d,
            update(1, 25, Some(100), DownloadStatus::InProgress),
            None,
        );
        put(
            &mut d,
            update(2, 75, Some(100), DownloadStatus::InProgress),
            None,
        );
        put(&mut d, update(3, 9, Some(9), DownloadStatus::Done), None);
        let ring = d.ring().expect("running");
        assert_eq!(ring.fraction, Some(0.5));
        assert!(!ring.agent);
    }

    #[test]
    fn ring_with_no_known_size_has_no_fraction() {
        let mut d = Downloads::default();
        put(
            &mut d,
            update(1, 25, None, DownloadStatus::InProgress),
            None,
        );
        assert_eq!(d.ring().and_then(|r| r.fraction), None);
    }

    #[test]
    fn ring_takes_the_accent_only_when_every_download_is_an_agents() {
        let mut d = Downloads::default();
        put(
            &mut d,
            update(1, 0, None, DownloadStatus::InProgress),
            Some("Claude"),
        );
        assert!(d.ring().expect("running").agent);
        put(&mut d, update(2, 0, None, DownloadStatus::InProgress), None);
        assert!(!d.ring().expect("running").agent);
    }

    #[test]
    fn notices_say_when_yours_start_and_end() {
        let running = download(DownloadStatus::InProgress, None);
        assert_eq!(
            notice(None, &running).as_deref(),
            Some("Downloading report.pdf")
        );
        // Progress alone says nothing.
        assert_eq!(notice(Some(DownloadStatus::InProgress), &running), None);
        let done = download(DownloadStatus::Done, None);
        assert_eq!(
            notice(Some(DownloadStatus::InProgress), &done).as_deref(),
            Some("Downloaded report.pdf")
        );
        let failed = download(DownloadStatus::Failed, None);
        assert_eq!(
            notice(Some(DownloadStatus::InProgress), &failed).as_deref(),
            Some("Couldn't download report.pdf")
        );
        // You cancelled it, so you know.
        let cancelled = download(DownloadStatus::Cancelled, None);
        assert_eq!(notice(Some(DownloadStatus::InProgress), &cancelled), None);
    }

    #[test]
    fn agents_downloads_get_no_notice() {
        let running = download(DownloadStatus::InProgress, Some("Claude"));
        assert_eq!(notice(None, &running), None);
    }

    #[test]
    fn long_names_keep_their_extension() {
        let short = short_name("a-very-long-file-name-that-goes-on-and-on-forever.tar.gz");
        assert_eq!(short.chars().count(), NOTICE_NAME);
        assert!(short.ends_with(".tar.gz"));
        assert!(short.contains('\u{2026}'));
        assert_eq!(short_name("report.pdf"), "report.pdf");
    }
}
