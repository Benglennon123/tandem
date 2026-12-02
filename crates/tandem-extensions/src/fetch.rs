//! Asks the Chrome Web Store about extensions and downloads their CRX files.
//!
//! Blocking. Run it on a thread of its own, never the main thread.

use std::io::Read as _;
use std::path::Path;
use std::time::Duration;

use crate::update::{Answer, Available, check_url, parse_answer};
use crate::{ExtensionId, ExtensionsError, Installed, crx};

/// How long to wait to connect.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// How long a whole request may take. A large CRX on a slow line needs a while.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(120);
/// Largest update check answer read.
const ANSWER_MAX_BYTES: u64 = 256 * 1024;
/// Hosts a CRX may come from.
const CRX_HOSTS: &[&str] = &["clients2.googleusercontent.com", "clients2.google.com"];

/// A client for the Web Store.
#[derive(Debug, Clone)]
pub struct WebStore {
    client: reqwest::blocking::Client,
    chromium: String,
}

impl WebStore {
    /// Builds the client. `chromium` is the running Chromium version, such as
    /// `156.0.8078.100`, so the store offers versions that run on it.
    ///
    /// # Errors
    ///
    /// When the TLS setup fails.
    pub fn new(chromium: &str) -> Result<Self, ExtensionsError> {
        let client = reqwest::blocking::Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(REQUEST_TIMEOUT)
            .user_agent(concat!("tandem/", env!("CARGO_PKG_VERSION")))
            .build()?;
        Ok(Self {
            client,
            chromium: chromium.to_owned(),
        })
    }

    /// What the store says about each of `ids`, each with its installed version.
    ///
    /// # Errors
    ///
    /// When the request fails.
    pub fn check(
        &self,
        ids: &[(ExtensionId, Option<String>)],
    ) -> Result<Vec<(ExtensionId, Answer)>, ExtensionsError> {
        let url = check_url(ids, &self.chromium)
            .ok_or_else(|| ExtensionsError::Store("bad update url".to_owned()))?;
        let body = self.get(url.as_str(), ANSWER_MAX_BYTES)?;
        Ok(parse_answer(&String::from_utf8_lossy(&body)))
    }

    /// Downloads and checks the CRX of `available`.
    ///
    /// # Errors
    ///
    /// When it comes from somewhere else, the download fails, or it is not a CRX3 file.
    pub fn download(&self, available: &Available) -> Result<Vec<u8>, ExtensionsError> {
        let url = url::Url::parse(&available.codebase)
            .map_err(|_| ExtensionsError::Store("bad download url".to_owned()))?;
        let trusted =
            url.scheme() == "https" && url.host_str().is_some_and(|h| CRX_HOSTS.contains(&h));
        if !trusted {
            return Err(ExtensionsError::Store(format!(
                "download from an unknown host: {}",
                url.host_str().unwrap_or_default()
            )));
        }
        let bytes = self.get(url.as_str(), crx::MAX_BYTES)?;
        if let Some(size) = available.size
            && size != bytes.len() as u64
        {
            return Err(ExtensionsError::BadCrx("size differs from the store's"));
        }
        crx::check(&bytes)?;
        Ok(bytes)
    }

    /// The body of `url`, at most `max` bytes.
    fn get(&self, url: &str, max: u64) -> Result<Vec<u8>, ExtensionsError> {
        let response = self.client.get(url).send()?.error_for_status()?;
        let mut body = Vec::new();
        response
            .take(max + 1)
            .read_to_end(&mut body)
            .map_err(|e| ExtensionsError::Store(format!("download cut off: {e}")))?;
        if body.len() as u64 > max {
            return Err(ExtensionsError::Store("download too large".to_owned()));
        }
        Ok(body)
    }
}

/// What [`add`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Added {
    /// Downloaded this version. It installs at the next launch.
    New(String),
    /// Already installed at the store's newest version.
    AlreadyThere(String),
}

/// Downloads the newest version of `id` into `profile`, for the next launch.
///
/// # Errors
///
/// When the store does not offer it, or a download or write fails.
pub fn add(profile: &Path, store: &WebStore, id: &ExtensionId) -> Result<Added, ExtensionsError> {
    let mut installed = Installed::open(profile)?;
    let have = installed.version_of(id).map(str::to_owned);
    let answers = store.check(&[(id.clone(), have.clone())])?;
    let answer = answers
        .into_iter()
        .find(|(i, _)| i == id)
        .map(|(_, a)| a)
        .ok_or_else(|| ExtensionsError::Store("no answer for it".to_owned()))?;
    match (answer, have) {
        (Answer::Available(available), _) => {
            let bytes = store.download(&available)?;
            installed.put(id.clone(), &available.version, &bytes)?;
            tracing::info!(%id, version = %available.version, "extension downloaded for next launch");
            Ok(Added::New(available.version))
        }
        (Answer::NoUpdate, Some(version)) => Ok(Added::AlreadyThere(version)),
        (Answer::NoUpdate, None) => Err(ExtensionsError::Store("nothing to download".to_owned())),
        (Answer::Error(status), _) => Err(ExtensionsError::Store(status)),
    }
}

/// Downloads a newer version of every installed extension that has one. Each
/// installs at the next launch. Returns the ones updated, with their new version.
/// One that fails is logged and skipped.
///
/// # Errors
///
/// When the list cannot be read or the update check fails.
pub fn update_all(
    profile: &Path,
    store: &WebStore,
) -> Result<Vec<(ExtensionId, String)>, ExtensionsError> {
    let mut installed = Installed::open(profile)?;
    let ids: Vec<(ExtensionId, Option<String>)> = installed
        .list()
        .iter()
        .map(|e| (e.id.clone(), Some(e.version.clone())))
        .collect();
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut updated = Vec::new();
    for (id, answer) in store.check(&ids)? {
        let Answer::Available(available) = answer else {
            continue;
        };
        // The store answers only for what was asked, but check anyway.
        if installed.version_of(&id).is_none() {
            continue;
        }
        match store
            .download(&available)
            .and_then(|bytes| installed.put(id.clone(), &available.version, &bytes))
        {
            Ok(()) => {
                tracing::info!(%id, version = %available.version, "extension update downloaded");
                updated.push((id, available.version));
            }
            Err(error) => tracing::warn!(%id, %error, "extension update failed"),
        }
    }
    Ok(updated)
}
