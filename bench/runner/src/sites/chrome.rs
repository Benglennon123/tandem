//! The Chrome baseline: runs `bench/sites/chrome.mjs`, which visits each site in stock
//! Chrome with the same probe, and reads back its observations.

use std::path::Path;
use std::time::Duration;

use serde_json::json;

use super::list::Site;
use super::observe::Observation;
use crate::error::AgentbenchError;

/// Visits every site in `sites` with the Chrome app at `chrome`. `work` holds the
/// script's input and output, named by `tag`, so several can run at once.
pub async fn visit(
    chrome: &Path,
    sites: &[Site],
    settle: Duration,
    work: &Path,
    tag: &str,
) -> Result<Vec<Observation>, AgentbenchError> {
    if !chrome.exists() {
        return Err(AgentbenchError::Runner(format!(
            "no Chrome at {}",
            chrome.display()
        )));
    }
    let input = work.join(format!("{tag}-sites.json"));
    let output = work.join(format!("{tag}-observations.json"));
    let list: Vec<_> = sites
        .iter()
        .map(|s| {
            json!({
                "name": s.name, "url": s.url, "expect": s.expect, "media": s.media,
                "step": s.step,
                "journey": s.journey,
                "upload": crate::bench_dir().join("files").join(super::list::UPLOAD_FILE),
                "want": super::list::DOWNLOAD_TEXT,
            })
        })
        .collect();
    write(&input, &serde_json::to_string(&list).unwrap_or_default())?;
    let script = crate::bench_dir().join("sites/chrome.mjs");
    let status = tokio::process::Command::new("node")
        .arg(&script)
        .arg("--sites")
        .arg(&input)
        .arg("--out")
        .arg(&output)
        .arg("--settle")
        .arg(settle.as_millis().to_string())
        .arg("--chrome")
        .arg(chrome)
        .status()
        .await
        .map_err(|source| AgentbenchError::Io {
            path: script.clone(),
            source,
        })?;
    if !status.success() {
        return Err(AgentbenchError::Runner(format!(
            "the Chrome baseline failed with {status}"
        )));
    }
    let text = std::fs::read_to_string(&output).map_err(|source| AgentbenchError::Io {
        path: output.clone(),
        source,
    })?;
    serde_json::from_str(&text)
        .map_err(|e| AgentbenchError::Runner(format!("{}: {e}", output.display())))
}

fn write(path: &Path, text: &str) -> Result<(), AgentbenchError> {
    std::fs::write(path, text).map_err(|source| AgentbenchError::Io {
        path: path.to_owned(),
        source,
    })
}

#[cfg(test)]
mod tests {
    use crate::sites::observe::{Mode, Observation};

    /// The shape `chrome.mjs` writes reads as observations.
    #[test]
    fn the_scripts_shape_reads() {
        let text = r#"[{"site":"x","mode":"chrome","nav_error":null,"load_ms":812,
            "probe":{"url":"https://x.example/","expect":[{"selector":"h1","found":1,"visible":true}],
            "text_chars":900,"consent":false,"loaders":0,"inputs":0,"frames":0},
            "probe_error":null,"snapshot_lines":null,
            "console":[{"origin":"site","source":"","text":"boom"}],
            "blocked":[],"crashed":false,"hung":false}]"#;
        let obs: Vec<Observation> = serde_json::from_str(text).unwrap();
        assert_eq!(obs[0].mode, Mode::Chrome);
        assert_eq!(obs[0].load_ms, 812);
        assert!(obs[0].probe.as_ref().unwrap().expect[0].visible);
    }
}
