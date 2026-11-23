//! `tandem-shell`: the visible browser the human uses.
//!
//! Stub. The real shell will embed Chromium through `tandem-engine-cef`, host the broker
//! in-process, show every agent tab live, and report human input on agent tabs to the
//! broker as takeover events. Until then, use `tandemd` for headless work.

use tracing_subscriber::EnvFilter;

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .with_writer(std::io::stderr)
        .init();

    let _engine = tandem_engine_cef::CefEngine::new();
    tracing::warn!("tandem-shell is a stub. CEF is not wired in yet. Run tandemd instead.");
    Ok(())
}
