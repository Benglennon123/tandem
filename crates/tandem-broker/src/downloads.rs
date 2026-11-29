//! Agent downloads: which agent owns each, where it stands, and `read_download`.
//!
//! Engines save an agent's downloads in the profile's agent downloads folder and
//! report them through the tab's [`tandem_engine::PageOwner`]. The broker gives each
//! one a short ID, such as `d1`, that the tab's next action result names.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

use tandem_core::action::Download;
use tandem_core::{AgentId, TabId};
use tandem_engine::{DownloadNews, DownloadProgress};

use crate::download_text::{self, DownloadText, TextError};
use crate::{Broker, BrokerError, State, lock_state};

/// Every agent download since the app started.
#[derive(Debug, Default)]
pub(crate) struct Downloads {
    by_id: HashMap<String, Entry>,
    /// Broker IDs by the engine's key.
    by_key: HashMap<u32, String>,
}

#[derive(Debug, Clone)]
struct Entry {
    agent: AgentId,
    path: PathBuf,
    progress: DownloadProgress,
}

impl Broker {
    /// Reads one of the agent's downloads as text, up to 64 KB.
    ///
    /// # Errors
    /// [`BrokerError::UnknownDownload`] for an ID that is not the agent's,
    /// [`BrokerError::DownloadPending`] or [`BrokerError::DownloadFailed`] for a file
    /// that is not complete, and [`BrokerError::NotText`] for a binary file.
    pub fn read_download(&self, agent: AgentId, id: &str) -> Result<DownloadText, BrokerError> {
        let entry = self
            .state()
            .downloads
            .by_id
            .get(id)
            .filter(|e| e.agent == agent)
            .cloned()
            .ok_or_else(|| BrokerError::UnknownDownload(id.to_owned()))?;
        match entry.progress {
            DownloadProgress::Running => return Err(BrokerError::DownloadPending(id.to_owned())),
            DownloadProgress::Failed => return Err(BrokerError::DownloadFailed(id.to_owned())),
            DownloadProgress::Done => {}
        }
        download_text::read_text(&entry.path).map_err(|e| match e {
            TextError::Binary => BrokerError::NotText {
                id: id.to_owned(),
                path: entry.path.clone(),
            },
            TextError::Io(source) => BrokerError::DownloadIo {
                id: id.to_owned(),
                source,
            },
        })
    }
}

/// Applies a page's download report to the tab that started it.
pub(crate) fn news(state: &Mutex<State>, tab: TabId, news: DownloadNews) {
    let mut state = lock_state(state);
    let State {
        tabs, downloads, ..
    } = &mut *state;
    if let Some(id) = downloads.by_key.get(&news.key) {
        if let Some(entry) = downloads.by_id.get_mut(id) {
            entry.progress = news.progress;
            tracing::info!(download = %id, progress = ?news.progress, "agent download moved on");
        }
        return;
    }
    let Some(tab_entry) = tabs.get_mut(&tab) else {
        return;
    };
    let id = format!("d{}", downloads.by_id.len() + 1);
    let name = news
        .path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    tracing::info!(download = %id, %tab, "agent download started");
    tab_entry.downloads.push(Download {
        id: id.clone(),
        name,
    });
    downloads.by_key.insert(news.key, id.clone());
    downloads.by_id.insert(
        id,
        Entry {
            agent: tab_entry.owner,
            path: news.path,
            progress: news.progress,
        },
    );
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use tandem_core::{Action, EngineKind};

    use super::*;
    use crate::test_engine::Recorder;

    fn report(key: u32, path: &std::path::Path, progress: DownloadProgress) -> DownloadNews {
        DownloadNews {
            key,
            path: path.to_owned(),
            progress,
        }
    }

    #[tokio::test]
    async fn a_download_gets_an_id_and_reads_once_done() {
        let recorder = Recorder::default();
        let b = Broker::new(Arc::default()).with_backend(Arc::new(recorder.clone()));
        let agent = AgentId::new();
        let tab = b.open_tab(agent, EngineKind::Cef).await.unwrap();
        let dir = std::env::temp_dir().join(format!("tandem-broker-dl-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("statement-2026-10.csv");
        std::fs::write(&path, "reference,RX-1042\n").unwrap();

        recorder.download(0, report(7, &path, DownloadProgress::Running));
        let result = b.act(agent, tab, Action::Reload).await.unwrap();
        assert_eq!(
            result.downloads,
            [Download {
                id: "d1".into(),
                name: "statement-2026-10.csv".into()
            }]
        );
        assert!(matches!(
            b.read_download(agent, "d1"),
            Err(BrokerError::DownloadPending(_))
        ));

        recorder.download(0, report(7, &path, DownloadProgress::Done));
        let text = b.read_download(agent, "d1").unwrap();
        assert_eq!(text.text, "reference,RX-1042\n");
        // Named in one result only.
        let result = b.act(agent, tab, Action::Reload).await.unwrap();
        assert!(result.downloads.is_empty());

        // Another agent cannot read it.
        assert!(matches!(
            b.read_download(AgentId::new(), "d1"),
            Err(BrokerError::UnknownDownload(_))
        ));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn a_binary_download_says_to_upload_it_instead() {
        let recorder = Recorder::default();
        let b = Broker::new(Arc::default()).with_backend(Arc::new(recorder.clone()));
        let agent = AgentId::new();
        b.open_tab(agent, EngineKind::Cef).await.unwrap();
        let dir = std::env::temp_dir().join(format!("tandem-broker-bin-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("report.pdf");
        std::fs::write(&path, b"%PDF-1.7\n\0\x01").unwrap();
        recorder.download(0, report(1, &path, DownloadProgress::Done));
        let err = b.read_download(agent, "d1").unwrap_err();
        assert!(matches!(err, BrokerError::NotText { .. }));
        assert!(err.to_string().contains("upload_file"), "{err}");
        recorder.download(0, report(2, &path, DownloadProgress::Failed));
        assert!(matches!(
            b.read_download(agent, "d2"),
            Err(BrokerError::DownloadFailed(_))
        ));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
