//! Downloads for `--demo downloads` and `downloads-list`.

/// One of your downloads part way, one done and one that failed.
pub(crate) fn add(chrome: &tandem_ui_mac::mac::BrowserChrome) {
    use std::path::PathBuf;
    use tandem_ui_mac::model::downloads::{DownloadId, DownloadStatus, DownloadUpdate};
    const MB: u64 = 1024 * 1024;
    let update = |id, name: &str, received, status| DownloadUpdate {
        id: DownloadId(id),
        path: PathBuf::from("/Users/me/Downloads").join(name),
        received,
        total: Some(10 * MB),
        status,
    };
    chrome.download_changed(
        None,
        update(3, "dataset-2026.csv", 0, DownloadStatus::Failed),
    );
    chrome.download_changed(
        None,
        update(1, "invoice-2026-11.pdf", 10 * MB, DownloadStatus::Done),
    );
    chrome.download_changed(
        None,
        update(
            2,
            "quarterly-report.pdf",
            4 * MB,
            DownloadStatus::InProgress,
        ),
    );
}
