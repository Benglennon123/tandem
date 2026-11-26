//! Fetching and classifying page scripts.

use super::*;

pub(super) fn fetch_script(
    host: &tokio::sync::mpsc::UnboundedSender<HostRequest>,
    url: &Url,
) -> Result<String, LiteError> {
    let (reply, answer) = mpsc::channel();
    host.send(HostRequest::FetchScript {
        url: url.clone(),
        reply,
    })
    .map_err(|_| LiteError::Script("page closed while fetching a script".into()))?;
    answer
        .recv_timeout(SCRIPT_TIME_LIMIT)
        .map_err(|_| LiteError::unsupported("script fetch timed out"))?
}

/// What to do with a `script` element.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptKind {
    /// A classic script. Run it.
    Classic,
    /// A module script. Not supported yet, so the page escalates.
    Module,
    /// A data block or a `nomodule` fallback. Never run.
    Skip,
}

/// Classifies a script by its `type` attribute and whether it has `nomodule`.
///
/// Like a browser that supports modules, `nomodule` scripts are skipped.
#[must_use]
pub fn classify_script(kind: Option<&str>, nomodule: bool) -> ScriptKind {
    let kind = kind.map(|k| k.trim().to_ascii_lowercase());
    match kind.as_deref() {
        Some("module") => ScriptKind::Module,
        _ if nomodule => ScriptKind::Skip,
        None
        | Some(
            ""
            | "text/javascript"
            | "application/javascript"
            | "text/ecmascript"
            | "application/ecmascript"
            | "application/x-javascript"
            | "text/jscript",
        ) => ScriptKind::Classic,
        Some(_) => ScriptKind::Skip,
    }
}
