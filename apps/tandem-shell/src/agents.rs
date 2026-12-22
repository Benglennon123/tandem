//! Hosts the broker and the MCP server inside the browser process.
//!
//! The browser and the MCP server are one process, so agents can reach tandem exactly
//! while the browser is open. CEF owns the main thread, so the broker and the MCP
//! server run on their own thread with a multi-threaded tokio runtime. Agent tabs open
//! in the chrome, see [`crate::agent_tabs`]. Their pages post work to the UI thread
//! themselves.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Context as _;
use tandem_broker::{Broker, UploadPolicy};
use tandem_connect::{Bridge, Env, Setup};
use tandem_engine_cef::embed::post_to_ui;

/// The MCP socket this process will own.
pub(crate) fn socket_path() -> PathBuf {
    tandem_core::paths::default_socket_path()
}

/// How agent apps on this Mac connect to this app: through the `tandem-mcp` beside it.
/// Reads nothing of theirs and writes nothing.
pub(crate) fn connect_setup() -> Setup {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    let socket = tandem_core::paths::own_socket_path();
    Setup {
        env: Env::new(home),
        bridge: Bridge::of_this_app(socket.as_deref()),
    }
}

/// Fails if another tandem already serves MCP on `socket`.
///
/// Call before CEF starts, so a second launch exits instead of opening a second browser
/// that agents cannot reach.
pub(crate) fn ensure_single_instance(socket: &Path) -> anyhow::Result<()> {
    if tandem_mcp::server_running(socket) {
        anyhow::bail!(
            "tandem is already running and serving agents at {}",
            socket.display()
        );
    }
    Ok(())
}

/// Starts the broker and the MCP server on a background thread. Does not block.
///
/// Call once from CEF's ready hook. `on_broker` gets the broker as soon as it exists,
/// so the chrome can report takeover and hand back. If the server cannot start, the
/// browser keeps running and the error is logged.
pub(crate) fn start(socket: PathBuf, on_broker: impl FnOnce(Arc<Broker>) + Send + 'static) {
    let spawned = std::thread::Builder::new()
        .name("tandem-mcp".to_owned())
        .spawn(move || {
            if let Err(error) = serve(&socket, on_broker) {
                crate::launch::mcp_failed();
                tracing::error!(
                    error = %format!("{error:#}"),
                    "agents cannot connect. the mcp server stopped"
                );
            }
        });
    if let Err(error) = spawned {
        crate::launch::mcp_failed();
        tracing::error!(%error, "could not spawn the mcp thread");
    }
}

fn serve(socket: &Path, on_broker: impl FnOnce(Arc<Broker>)) -> anyhow::Result<()> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .thread_name("tandem-mcp-worker")
        .enable_all()
        .build()
        .context("building the mcp runtime")?;
    rt.block_on(async {
        let broker = Broker::new()
            .with_backend(Arc::new(crate::agent_tabs::AgentTabs))
            .with_uploads(upload_policy())
            .with_approvals(approvals_on())
            .with_site_permissions(crate::prompts::store())
            .with_site_rules(site_rules()?)
            .with_control_hook(Arc::new(|tab, control| {
                // The chrome shows what the broker enforces, whoever changed it.
                post_to_ui(move || {
                    crate::agent_center::control(tab, &control);
                    crate::chrome::set_control(tab, control);
                });
            }))
            .with_trail_hook(Arc::new(|tab, step| {
                // Each step lands in the tab's trail, for the human to read back.
                post_to_ui(move || {
                    crate::agent_center::step(tab, &step);
                    crate::chrome::agent_step(tab, step);
                });
            }))
            .with_frames(crate::replay::hook(), crate::replay::switch())
            .with_agent_hook(Arc::new(|news| {
                // The agents page hears what the broker does to each agent.
                post_to_ui(move || crate::agent_center::news(news));
            }));
        let broker = with_recipes(broker);
        // Tailors, when `TANDEM_TAILORS` turns them on.
        let broker = match crate::tailors::store() {
            Some(store) => broker.with_tailors(store),
            None => broker,
        };
        let broker = Arc::new(broker);
        on_broker(Arc::clone(&broker));
        tandem_mcp::serve_unix_then(socket, broker, crate::launch::mcp_ready)
            .await
            .context("mcp server")
    })
}

/// The profile's site rules, which agents are told and may add to. In memory only if
/// the file cannot be opened, so agents still work.
fn site_rules() -> anyhow::Result<Arc<tandem_site_rules::SiteRuleStore>> {
    let profile = tandem_core::paths::default_profile_dir();
    let store = tandem_site_rules::SiteRuleStore::open(&profile)
        .or_else(|error| {
            tracing::warn!(%error, "site rules will not persist");
            tandem_site_rules::SiteRuleStore::in_memory()
        })
        .context("opening site rules")?;
    Ok(Arc::new(store))
}

/// Approvals are on unless `TANDEM_APPROVALS=0`, which test runs on fixture sites
/// set with a temp profile.
fn approvals_on() -> bool {
    let off = !tandem_core::flags::APPROVALS.is_on();
    if off {
        tracing::warn!("approvals are off. agents act without asking");
    }
    !off
}

/// Recipes, when `TANDEM_RECIPES` turns them on, kept in the profile. See
fn with_recipes(broker: Broker) -> Broker {
    if !tandem_recipes::enabled_by_env() {
        return broker;
    }
    let store = tandem_recipes::RecipeStore::open(&tandem_core::paths::default_profile_dir());
    tracing::info!(dir = %store.dir().display(), "recipes on");
    broker.with_recipes(Arc::new(store))
}

/// The folders agents may upload from: the agent downloads folder, the uploads
/// settings, and `$TANDEM_UPLOAD_DIRS`. Read once at launch.
fn upload_policy() -> UploadPolicy {
    let profile = tandem_core::paths::default_profile_dir();
    let settings = tandem_settings::SettingsStore::open(&profile).get().clone();
    let folders = std::iter::once(tandem_core::paths::agent_downloads_dir(&profile))
        .chain(settings.uploads.folders)
        .chain(tandem_core::paths::upload_dirs_from_env());
    UploadPolicy::new(folders)
}

/// Removes the socket file on exit, so the bridge sees tandem is gone at once.
///
/// Only call when this process started the server.
pub(crate) fn cleanup(socket: &Path) {
    if let Err(error) = std::fs::remove_file(socket)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!(%error, socket = %socket.display(), "could not remove the mcp socket");
    }
}
