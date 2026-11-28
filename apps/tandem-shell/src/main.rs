//! `tandem-shell`: the visible browser the human uses.
//!
//! With the `cef` feature it starts Chromium and loads the URLs given as arguments,
//! if any. On macOS that opens the native chrome (`tandem-ui-mac`) with a Chromium
//! browser in each tab. The chrome restores the last session from the profile, and
//! opens each URL in a new tab only when given. Off macOS only the first URL opens. A fresh profile
//! with no URL opens no tab: the welcome covers the window, then the command bar
//! opens. Elsewhere it opens one plain CEF window, on `about:blank` by default. The app quits when the window closes. On macOS run it from the app
//! bundle built by `just shell`.
//!
//! The shell also hosts the broker and the MCP server (see `agents`). Agents connect
//! while the browser is open, through the socket or the `tandem-mcp` bridge that ships
//! in the same app bundle. Only one shell runs per socket. A second launch exits.
//!
//! When the human clicks or types in an agent's tab, or uses the control pill, the
//! shell reports it to the broker as a takeover or hand back (see `control`). Showing
//! every broker tab in the chrome comes later.

use tracing_subscriber::layer::SubscriberExt as _;
use tracing_subscriber::util::SubscriberInitExt as _;
use tracing_subscriber::{EnvFilter, Layer as _};

#[cfg(feature = "cef")]
mod agents;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod chrome;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod control;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod imports;
#[cfg(any(test, feature = "cef"))]
mod launch;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod notifications;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod page_tools;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod passkeys;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod problems;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod profiles;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod prompts;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod settings;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod telemetry;
#[cfg(any(test, all(feature = "cef", target_os = "macos")))]
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
mod unattended;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod veils;

/// Loaded by the plain CEF window off macOS when no URL is given. The macOS
/// chrome opens nothing instead: a fresh profile starts on the welcome, then the
/// command bar.
#[cfg(all(feature = "cef", not(target_os = "macos")))]
const BLANK_URL: &str = "about:blank";

fn main() -> anyhow::Result<()> {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into());
    // The error layer sees every error, whatever the log filter shows. It records
    // only where each was logged, and only while crash reports are on.
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::fmt::layer()
                .with_writer(std::io::stderr)
                .with_filter(filter),
        )
        .with(tandem_telemetry::ErrorLayer::new())
        .init();
    run()
}

#[cfg(not(feature = "cef"))]
fn run() -> anyhow::Result<()> {
    let _engine = tandem_engine_cef::CefEngine::new();
    tracing::warn!("tandem-shell was built without the `cef` feature. Use `just shell`.");
    Ok(())
}

#[cfg(feature = "cef")]
fn run() -> anyhow::Result<()> {
    use anyhow::Context as _;

    let _ = launch::start();
    launch::main_reached();
    // CEF passes its own `--switches` to the browser process. URLs are the
    // arguments that are not one of them.
    let urls = std::env::args()
        .skip(1)
        .filter(|a| !a.starts_with('-'))
        .map(|a| url::Url::parse(&a).with_context(|| format!("invalid url: {a}")))
        .collect::<anyhow::Result<Vec<_>>>()?;
    let mut urls = urls.into_iter();
    let given = urls.next();
    #[cfg(target_os = "macos")]
    let more: Vec<String> = urls.map(String::from).collect();

    let socket = agents::socket_path();
    // Off macOS, CEF runs its subprocesses from this same executable with `--type=`.
    // Only the browser process owns the socket.
    if !std::env::args().any(|a| a.starts_with("--type=")) {
        agents::ensure_single_instance(&socket)?;
    }

    let cache = cache_dir()?;
    std::fs::create_dir_all(&cache)
        .with_context(|| format!("creating cef cache dir {}", cache.display()))?;
    tracing::info!(cache = %cache.display(), "cef profile");

    #[cfg(target_os = "macos")]
    telemetry::start();

    let mcp_socket = socket.clone();
    #[cfg(target_os = "macos")]
    let result = tandem_engine_cef::runtime::run_browser(&cache, move |engine| {
        launch::cef_ready();
        tandem_engine_cef::runtime::quit_on_sigterm();
        // The last writes go before `CefShutdown`, which a slow disk can stretch
        // past Chromium's 10 s teardown watchdog. See docs/performance.md.
        tandem_engine_cef::runtime::before_shutdown(|| {
            chrome::flush_session();
            tracing::info!(
                elapsed_ms = tandem_engine_cef::runtime::quit_elapsed_ms(),
                "final session flush done"
            );
            telemetry::shutdown();
            tracing::info!(
                elapsed_ms = tandem_engine_cef::runtime::quit_elapsed_ms(),
                "telemetry sent for quit"
            );
        });
        let reporter = control::ControlReporter::default();
        let attach = reporter.clone();
        let sessions = launch::step("startup cookies", agents::sessions);
        launch::step("startup agents", || {
            agents::start(
                engine,
                mcp_socket,
                std::sync::Arc::clone(&sessions),
                move |broker| {
                    attach.attach(broker);
                },
            );
        });
        launch::step("startup memory logger", || {
            if let Err(error) = tandem_memory::spawn_logger(MEMORY_SAMPLE) {
                tracing::warn!(%error, "memory will not be logged");
            }
        });
        // CEF calls this on its UI thread, which is the main thread on macOS.
        launch::step("startup prompts", prompts::install);
        launch::step("startup passkeys", passkeys::install);
        if let Err(error) = chrome::open(given.as_ref().map(url::Url::as_str), reporter, sessions) {
            tracing::error!(error = %format!("{error:#}"), "could not open the browser window");
            tandem_engine_cef::runtime::request_quit();
        }
        // Each further URL opens and shows, as a link from another app does, so
        // every one of them loads. The memory benchmark relies on this.
        chrome::open_launch_urls(more);
    });

    #[cfg(not(target_os = "macos"))]
    let url = match given {
        Some(url) => url,
        None => url::Url::parse(BLANK_URL).context("invalid default url")?,
    };
    #[cfg(not(target_os = "macos"))]
    let result = tandem_engine_cef::runtime::run_browser(&cache, move |engine| {
        launch::cef_ready();
        agents::start(engine.clone(), mcp_socket, agents::sessions(), |_| {});
        // CEF calls this on its UI thread, which must not block. Drive pages from a
        // separate thread with its own async runtime.
        let spawned = std::thread::Builder::new()
            .name("tandem-shell-pages".to_owned())
            .spawn(move || {
                if let Err(error) = open_window(engine, url) {
                    tracing::error!(error = %format!("{error:#}"), "could not open the window");
                    tandem_engine_cef::runtime::request_quit();
                }
            });
        if let Err(error) = spawned {
            tracing::error!(%error, "could not spawn the page thread");
            tandem_engine_cef::runtime::request_quit();
        }
    });

    agents::cleanup(&socket);
    result.context("cef runtime failed")?;
    tracing::info!(
        elapsed_ms = tandem_engine_cef::runtime::quit_elapsed_ms(),
        "tandem-shell exited cleanly"
    );
    Ok(())
}

/// How often the browser logs the memory of its process tree. See docs/performance.md.
#[cfg(all(feature = "cef", target_os = "macos"))]
const MEMORY_SAMPLE: std::time::Duration = std::time::Duration::from_secs(60);

/// CEF's profile directory. `TANDEM_CEF_CACHE` overrides the default.
#[cfg(feature = "cef")]
fn cache_dir() -> anyhow::Result<std::path::PathBuf> {
    use anyhow::Context as _;

    if let Some(dir) = std::env::var_os("TANDEM_CEF_CACHE") {
        return Ok(dir.into());
    }
    let home = std::env::var_os("HOME").context("HOME is not set")?;
    let base = std::path::PathBuf::from(home);
    Ok(if cfg!(target_os = "macos") {
        base.join("Library/Application Support/tandem/cef")
    } else {
        base.join(".local/share/tandem/cef")
    })
}

/// Opens one window, loads `url`, and waits until the human closes it or presses Ctrl+C.
#[cfg(all(feature = "cef", not(target_os = "macos")))]
fn open_window(engine: tandem_engine_cef::CefEngine, url: url::Url) -> anyhow::Result<()> {
    use anyhow::Context as _;
    use tandem_engine::Page as _;

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .context("building the page runtime")?;
    rt.block_on(async move {
        let mut page = engine
            .open(tandem_core::SessionId::new())
            .await
            .context("opening a cef page")?;
        tracing::info!(%url, "loading");
        if let Err(error) = page.navigate(&url).await {
            // Chromium shows its own error page. Keep the window open.
            tracing::warn!(%error, "navigation failed");
        } else if let Some(landed) = page.url() {
            tracing::info!(url = %landed, "loaded");
        }
        tokio::select! {
            () = page.closed() => {}
            _ = tokio::signal::ctrl_c() => {
                tracing::info!("ctrl+c. closing windows");
                tandem_engine_cef::runtime::request_quit();
                page.closed().await;
            }
        }
        anyhow::Ok(())
    })
}
