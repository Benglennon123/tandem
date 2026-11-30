//! The fixture server.
//!
//! Every fixture lives below a run's base, `/r/<run>/`, so concurrent runs keep their own
//! state, cookies and storage paths. Pages write to the run's record through `__record`
//! and `__submit/<form>`. The runner reads the record and evaluates checks through
//! `/__bench/`. Fixture files are plain HTML, CSS and JS from `fixtures/`, with
//! `{{BASE}}`, `{{RUN}}`, `{{CODE}}` and `{{MEMBER}}` filled in per run.

pub mod auth;
pub mod basic;
pub mod bench;
pub mod files;
pub mod forms;
pub mod hold;
pub mod html;
pub mod shop;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use axum::Router;
use axum::response::Response;
use axum::routing::{get, post};

use crate::error::AgentbenchError;
use crate::state::{RunId, RunStore};
use crate::task::Task;

/// The default port, on `127.0.0.1`.
pub const DEFAULT_PORT: u16 = 8740;

/// What every handler shares.
#[derive(Debug)]
pub struct AppState {
    /// Every run's record.
    pub runs: RunStore,
    /// The fixture sites' root directory.
    pub fixtures: PathBuf,
    /// The input files agents may be asked to upload.
    pub files: PathBuf,
    /// The loaded tasks.
    pub tasks: Vec<Task>,
}

impl AppState {
    /// State over the benchmark's `fixtures/`, `files/` and `tasks/` in `bench/`.
    pub fn from_bench(tasks: Vec<Task>) -> Self {
        let dir = crate::bench_dir();
        Self {
            runs: RunStore::new(),
            fixtures: dir.join("fixtures"),
            files: dir.join("files"),
            tasks,
        }
    }

    /// The task with this ID.
    pub fn task(&self, id: &str) -> Option<&Task> {
        self.tasks.iter().find(|task| task.id == id)
    }
}

/// Shared state, as handlers receive it.
pub type Shared = Arc<AppState>;

/// The server's routes.
pub fn router(state: Shared) -> Router {
    Router::new()
        .route("/", get(bench::index))
        .route("/__bench/tasks", get(bench::tasks))
        .route("/__bench/start/{task}", get(bench::start))
        .route("/__bench/runs", post(bench::create_run))
        .route(
            "/__bench/runs/{run}",
            get(bench::run_state).delete(bench::delete_run),
        )
        .route("/__bench/runs/{run}/check/{task}", get(bench::check))
        .route("/__bench/runs/{run}/human/{action}", post(bench::human))
        .route("/r/{run}/__record", post(bench::record))
        .route("/r/{run}/__state", get(bench::page_state))
        .route("/r/{run}/__submit/{form}", post(forms::submit))
        .route("/r/{run}/__auth/login", post(auth::login))
        .route("/r/{run}/__auth/logout", post(auth::logout))
        .merge(shop::routes())
        .merge(hold::routes())
        .route("/r/{run}", get(files::bare_run))
        .route("/r/{run}/", get(files::run_root))
        .route("/r/{run}/{*path}", get(files::file))
        .with_state(state)
}

/// Serves on `addr` until the future is dropped or the listener fails.
pub async fn serve(addr: SocketAddr, state: Shared) -> Result<(), AgentbenchError> {
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .map_err(AgentbenchError::Server)?;
    serve_on(listener, state).await
}

/// Serves on a bound listener until the future is dropped or the listener fails.
pub async fn serve_on(
    listener: tokio::net::TcpListener,
    state: Shared,
) -> Result<(), AgentbenchError> {
    let local = listener.local_addr().map_err(AgentbenchError::Server)?;
    tracing::info!(addr = %local, tasks = state.tasks.len(), "fixture server listening");
    axum::serve(listener, router(state))
        .await
        .map_err(AgentbenchError::Server)
}

/// Parses a run ID from a path, or answers 404.
#[allow(clippy::result_large_err)]
pub(crate) fn run_id(raw: &str) -> Result<RunId, Response> {
    RunId::parse(raw).ok_or_else(|| html::not_found("No such run."))
}
