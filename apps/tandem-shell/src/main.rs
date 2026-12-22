//! `tandem-shell`: the visible browser the human uses.
//!
//! With the `cef` feature, on macOS, it starts Chromium and opens the native chrome
//! (`tandem-ui-mac`) with a Chromium browser in each tab. The chrome restores the last
//! session from the profile, and opens each URL given as an argument in a new tab. A
//! fresh profile with no URL opens no tab: the welcome shows on the page sheet, then the
//! command bar opens. Run it from the app bundle built by `just shell`.
//!
//! The shell also hosts the broker and the MCP server (see `agents`). Agents connect
//! while the browser is open, through the socket or the `tandem-mcp` bridge that ships
//! in the same app bundle. Only one shell runs per socket. A second launch exits.
//! Every agent tab opens in the chrome, in the agent group of the window the human
//! used last (see `agent_tabs`).
//!
//! When the human clicks or types in an agent's tab, or uses the control pill, the
//! shell reports it to the broker as a takeover or hand back (see `control`).

use tracing_subscriber::layer::SubscriberExt as _;
use tracing_subscriber::util::SubscriberInitExt as _;
use tracing_subscriber::{EnvFilter, Layer as _};

#[cfg(all(feature = "cef", target_os = "macos"))]
mod access_first;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod access_off;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod account;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod agent_center;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod agent_tabs;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod agents;
#[cfg(all(feature = "cef", target_os = "macos"))]
#[cfg(all(feature = "cef", target_os = "macos"))]
mod blocking;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod chrome;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod control;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod devtools;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod extensions;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod ghost_history;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod history_swipe;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod imports;
#[cfg(any(test, all(feature = "cef", target_os = "macos")))]
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
mod installer;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod key_gate;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod last_frames;
#[cfg(any(test, all(feature = "cef", target_os = "macos")))]
mod launch;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod login_book;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod nearby_sign_in;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod notifications;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod page_tools;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod passkeys;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod passwords;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod picture_book;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod places;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod problems;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod profiles;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod prompts;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod protected_media;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod reliability;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod replay;
#[cfg(any(test, all(feature = "cef", target_os = "macos")))]
mod responsiveness;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod settings;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod tailor_menu;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod tailor_review;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod tailors;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod telemetry;
#[cfg(any(test, all(feature = "cef", target_os = "macos")))]
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
mod unattended;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod veils;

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
    for (name, value) in tandem_core::flags::misread() {
        tracing::warn!(name, value, "ignored. on-off flags take 1 or 0");
    }
    run()
}

#[cfg(not(feature = "cef"))]
fn run() -> anyhow::Result<()> {
    tracing::warn!("tandem-shell was built without the `cef` feature. Use `just shell`.");
    Ok(())
}

#[cfg(all(feature = "cef", not(target_os = "macos")))]
fn run() -> anyhow::Result<()> {
    anyhow::bail!("the tandem browser runs on macOS only")
}

#[cfg(all(feature = "cef", target_os = "macos"))]
fn run() -> anyhow::Result<()> {
    use anyhow::Context as _;

    // An earlier tandem runs a staged update this way, so macOS checks the new bundle
    // before the relaunch. See `updater/warm.rs` in tandem-ui-mac.
    if std::env::args().nth(1).as_deref() == Some(tandem_ui_mac::mac::WARM_UP_ARG) {
        return Ok(());
    }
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
    let more: Vec<String> = urls.map(String::from).collect();

    let socket = agents::socket_path();
    // Off macOS, CEF runs its subprocesses from this same executable with `--type=`.
    // Only the browser process owns the socket.
    if !std::env::args().any(|a| a.starts_with("--type=")) {
        agents::ensure_single_instance(&socket)?;
        // A run that crashed may have left replay videos. None outlives a run.
        replay::remove_videos();
    }

    let cache = cache_dir()?;
    std::fs::create_dir_all(&cache)
        .with_context(|| format!("creating cef cache dir {}", cache.display()))?;
    tracing::info!(cache = %cache.display(), "cef profile");
    // Runs beside the steps below. Its answer is read just before Chromium starts.
    let key = tandem_engine_cef::keychain::check::Check::begin(&cache);
    extensions::prepare(&cache);

    telemetry::start();

    let mcp_socket = socket.clone();
    let key_root = cache.clone();
    let mut started = false;
    let may_start = || {
        started = key_gate::may_start(key);
        started
    };
    let result = tandem_engine_cef::runtime::run_browser(&cache, may_start, move || {
        launch::cef_ready();
        tandem_engine_cef::keychain::check::note_use(&key_root);
        tandem_engine_cef::runtime::quit_on_sigterm();
        // The last writes go before `CefShutdown`, which a slow disk can stretch
        // past Chromium's 10 s teardown watchdog. See docs/performance.md.
        tandem_engine_cef::runtime::before_shutdown(move || {
            // Declines open prompts while CEF still runs. See `prompts::close_all`.
            prompts::close_all();
            chrome::flush_session();
            tandem_engine_cef::keychain::check::note_use_now(&key_root);
            tracing::info!(
                elapsed_ms = tandem_engine_cef::runtime::quit_elapsed_ms(),
                "final session flush done"
            );
            replay::remove_videos();
            telemetry::shutdown();
            tracing::info!(
                elapsed_ms = tandem_engine_cef::runtime::quit_elapsed_ms(),
                "telemetry sent for quit"
            );
        });
        // Opened straight from its disk image, tandem offers to move to Applications
        // first. When it moves, the copy opens once this run quits.
        if installer::offer_move() {
            tandem_engine_cef::runtime::request_quit();
            return;
        }
        let reporter = control::ControlReporter::default();
        let attach = reporter.clone();
        launch::step("startup agents", || {
            agents::start(mcp_socket, move |broker| attach.attach(broker));
        });
        launch::step("startup memory logger", || {
            let history =
                tandem_memory::history::dir_in(&tandem_core::paths::default_profile_dir());
            tandem_memory::history::set_site_source(|| {
                tandem_engine_cef::renderer_sites::renderer_sites()
                    .into_iter()
                    .map(|(pid, s)| {
                        let hosted = tandem_memory::history::Hosted {
                            pages: s.pages,
                            frames: s.frames,
                        };
                        (pid, hosted)
                    })
                    .collect()
            });
            if let Err(error) = tandem_memory::spawn_logger(memory_sample(), Some(history)) {
                tracing::warn!(%error, "memory will not be logged");
            }
        });
        // CEF calls this on its UI thread, which is the main thread on macOS.
        launch::step("startup prompts", prompts::install);
        launch::step("startup blocking", blocking::install);
        launch::step("startup passkeys", passkeys::install);
        launch::step("startup tailors", tailors::start);
        launch::step("startup account", account::start);
        extensions::check_updates_in_background();
        installer::eject_in_background();
        if let Err(error) = chrome::open(given.as_ref().map(url::Url::as_str), reporter) {
            tracing::error!(error = %format!("{error:#}"), "could not open the browser window");
            tandem_engine_cef::runtime::request_quit();
        }
        // Each further URL opens and shows, as a link from another app does, so
        // every one of them loads. The memory benchmark relies on this.
        chrome::open_launch_urls(more);
        // From the message loop's first task, so its start is not counted as a hang.
        tandem_engine_cef::embed::post_to_ui(responsiveness::start_watcher);
        responsiveness::start_session_from_env();
        chrome::bench_day::start();
    });

    if result.is_ok() && !started {
        // Nothing opened, so there is no session to save and no socket of ours.
        telemetry::shutdown();
        tracing::info!("quit before chromium started. the profile was not opened");
        return Ok(());
    }
    agents::cleanup(&socket);
    result.context("cef runtime failed")?;
    tracing::info!(
        elapsed_ms = tandem_engine_cef::runtime::quit_elapsed_ms(),
        "tandem-shell exited cleanly"
    );
    Ok(())
}

/// How often the browser logs the memory of its process tree. See docs/performance.md.
/// `TANDEM_MEMORY_SAMPLE_SECS` overrides it, so a short benchmark run gets samples.
#[cfg(all(feature = "cef", target_os = "macos"))]
fn memory_sample() -> std::time::Duration {
    let secs = std::env::var("TANDEM_MEMORY_SAMPLE_SECS")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .filter(|&s| s > 0)
        .unwrap_or(60);
    std::time::Duration::from_secs(secs)
}

/// CEF's profile directory. `TANDEM_CEF_CACHE` overrides the default.
#[cfg(all(feature = "cef", target_os = "macos"))]
fn cache_dir() -> anyhow::Result<std::path::PathBuf> {
    use anyhow::Context as _;

    if let Some(dir) = std::env::var_os("TANDEM_CEF_CACHE") {
        return Ok(dir.into());
    }
    let home = std::env::var_os("HOME").context("HOME is not set")?;
    let base = std::path::PathBuf::from(home);
    Ok(base.join("Library/Application Support/tandem/cef"))
}
