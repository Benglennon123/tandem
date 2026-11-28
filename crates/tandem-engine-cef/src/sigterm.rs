//! Quitting on SIGTERM the way Cmd+Q does.
//!
//! Chromium installs its own SIGTERM handler while it starts. It ends the process
//! on its own path, with exit code 0, before the app's quit hooks run, so nothing
//! is saved and AppKit records a crash. [`quit_on_sigterm`] puts SIGTERM back to
//! its default and then handles it here, through [`crate::runtime::request_quit`].

/// Takes SIGTERM back from Chromium and quits the way Cmd+Q does on the first one.
/// Call on the UI thread once Chromium is ready, so its handler is already in place
/// to be replaced. A run that cannot quit is still stopped by SIGKILL.
pub(crate) fn quit_on_sigterm() {
    // SAFETY: setting a standard signal to its default action has no preconditions.
    // Tokio installs its handler right after, from this same call.
    let previous = unsafe { libc::signal(libc::SIGTERM, libc::SIG_DFL) };
    if previous == libc::SIG_ERR {
        tracing::warn!("sigterm will not quit cleanly: could not reset its handler");
        return;
    }
    let rt = match tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .build()
    {
        Ok(rt) => rt,
        Err(error) => {
            tracing::warn!(%error, "sigterm will not quit cleanly");
            return;
        }
    };
    // Register on this thread, so SIGTERM is caught from the moment this returns.
    let registered = rt.block_on(async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
    });
    let mut term = match registered {
        Ok(term) => term,
        Err(error) => {
            tracing::warn!(%error, "sigterm will not quit cleanly");
            return;
        }
    };
    let spawned = std::thread::Builder::new()
        .name("tandem-sigterm".to_owned())
        .spawn(move || {
            rt.block_on(async {
                if term.recv().await.is_some() {
                    tracing::info!("sigterm. quitting");
                    crate::runtime::request_quit();
                }
            });
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "sigterm will not quit cleanly");
    }
}
