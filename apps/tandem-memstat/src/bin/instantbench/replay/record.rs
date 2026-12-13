//! Records the live sites once: Chrome visits each in the background, as a run
//! does, while [`Capture`] keeps every response the browser fetched, with how
//! long it took.

use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::Context as _;
use tandem_memstat::browser::Browser;
use tandem_memstat::cdp::Page;

use super::archive::Archive;
use super::capture::Capture;
use crate::drive;
use crate::run;
use crate::sites::Site;

/// How long a page gets to load while recording, and the wait after, for late
/// requests.
const LOAD_WAIT: Duration = Duration::from_secs(15);
const LATE: Duration = Duration::from_secs(2);
/// The wait after an app's page loads, for its data calls, its service
/// worker's install and what that fetches.
const APP_LATE: Duration = Duration::from_secs(6);

/// Records every site's start page and the pages its link leads to, into the
/// archive in `dir`, keeping what it held for other sites.
pub(crate) fn record(chrome: &Browser, sites: &[Site], dir: &Path) -> anyhow::Result<()> {
    let first = sites.first().context("no sites")?;
    with_capture(chrome, &first.start, dir, &[], |page| {
        for site in sites {
            tracing::info!(site = site.start, "recording");
            drive::open(page, &site.start)?;
            wait_loaded(page, LATE);
            // The human pointer may click another link than the straight one.
            let human = drive::human_href(page, &site.link).ok().flatten();
            match drive::click_link(page, &site.link) {
                Ok((href, _)) => {
                    tracing::info!(href, "clicked");
                    wait_loaded(page, LATE);
                    if let Some(other) = human.filter(|h| *h != href) {
                        tracing::info!(href = other, "opened, as the human pointer clicks it");
                        drive::open(page, &other)?;
                        wait_loaded(page, LATE);
                    }
                }
                Err(error) => tracing::warn!(site = site.start, %error, "no link to record"),
            }
        }
        Ok(())
    })
}

/// Records each of the open benchmark's pages twice, a first visit and a
/// return, each waited on until its late requests are done, into the archive
/// in `dir`. `cookies` are set first, as runs set them.
pub(crate) fn record_open(
    chrome: &Browser,
    pages: &[String],
    dir: &Path,
    cookies: &[(&str, &str, &str)],
) -> anyhow::Result<()> {
    let first = pages.first().context("no sites")?;
    with_capture(chrome, first, dir, cookies, |page| {
        for url in pages {
            tracing::info!(site = %crate::open::host(url), "recording");
            for _ in 0..2 {
                drive::open(page, "about:blank")?;
                std::thread::sleep(Duration::from_millis(500));
                drive::open(page, url)?;
                wait_loaded(page, APP_LATE);
            }
        }
        Ok(())
    })
}

/// Launches Chrome on `start`, captures its network while `visit` drives it,
/// then adds what it kept to the archive in `dir`.
fn with_capture(
    chrome: &Browser,
    start: &str,
    dir: &Path,
    cookies: &[(&str, &str, &str)],
    visit: impl FnOnce(&mut Page) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let bodies = dir.join("bodies");
    std::fs::create_dir_all(&bodies)?;
    let mut archive = Archive::read(dir).unwrap_or_default();
    let started = run::start(chrome, start, &[], None)?;
    let result = (|| -> anyhow::Result<()> {
        let mut page = run::first_page(started.port)?;
        crate::open::set_cookies(&mut page, cookies);
        let capture = Capture::start(
            started.port,
            &bodies,
            format!("{}-", drive::now_ms() as u64),
        )?;
        let visited = visit(&mut page);
        let entries = capture.finish()?;
        visited?;
        let kept = entries.len();
        for entry in entries {
            archive.add(entry);
        }
        tracing::info!(kept, "captured");
        Ok(())
    })();
    run::stop(&started);
    result?;
    archive.write(dir)?;
    tracing::info!(responses = archive.len(), dir = %dir.display(), "recorded");
    Ok(())
}

/// Waits for the page to load, then `late` more for late requests.
fn wait_loaded(page: &mut Page, late: Duration) {
    let deadline = Instant::now() + LOAD_WAIT;
    while Instant::now() < deadline {
        let done = page
            .evaluate("location.href.startsWith('http') && document.readyState === 'complete'")
            .is_ok_and(|v| v.as_bool() == Some(true));
        if done {
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    std::thread::sleep(late);
}
