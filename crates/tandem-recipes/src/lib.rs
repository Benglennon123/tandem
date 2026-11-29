//! Recipes: a code mode script that worked once, kept per site with named inputs, so a
//! repeat of the task runs without the model.
//!
//! This crate owns the recipe format ([`Recipe`]), its files in the profile
//! ([`RecipeStore`]), finding a target again by role, name and surrounding text
//! ([`locate()`]), the checks a save must pass ([`lint`]) and what a run may do
//! ([`Trace`]). It is plain data: no async, no engine, no V8. `tandem-mcp` runs the
//! scripts. See `docs/adr/0029-recipes-replay-a-task-without-the-model.md`.

pub mod lint;
pub mod locate;
mod recipe;
pub mod site;
pub mod store;
mod trace;

pub use locate::{Found, Locator, Miss, locate};
pub use recipe::{Approval, Param, Recipe, Stats, Target, VERSION};
pub use store::RecipeStore;
pub use trace::{Mode, Proven, Trace};

/// The environment variable that turns recipes on, for the prototype.
pub const FLAG: &str = "TANDEM_RECIPES";

/// Whether `TANDEM_RECIPES` asks for recipes: `1`, `true` or `on`.
#[must_use]
pub fn enabled_by_env() -> bool {
    std::env::var(FLAG).is_ok_and(|v| matches!(v.trim(), "1" | "true" | "on"))
}

/// Errors from recipes.
#[derive(Debug, thiserror::Error)]
pub enum RecipesError {
    /// Reading or writing a recipe file failed.
    #[error("recipe file {path}: {source}")]
    Io {
        /// The file.
        path: String,
        /// What went wrong.
        source: std::io::Error,
    },
    /// A recipe file did not parse.
    #[error("recipe file {path} does not parse: {message}")]
    Parse {
        /// The file.
        path: String,
        /// What the parser said.
        message: String,
    },
    /// No recipe has this name on this site.
    #[error("no recipe `{name}` for {site}")]
    Unknown {
        /// The site.
        site: String,
        /// The name.
        name: String,
    },
    /// The save broke a rule, such as a ref literal or a secret input.
    #[error("{0}")]
    Refused(String),
}
