//! `tandem-mcp recipes`: the human's side of recipes until Settings has a pane for them.
//! List them, read one in full, approve it or delete it.

use std::io::Write as _;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::Context as _;
use clap::Subcommand;
use tandem_recipes::{Recipe, RecipeStore, site};

/// What to do with the profile's recipes.
#[derive(Debug, Subcommand)]
pub(crate) enum Action {
    /// List every recipe, or one site's.
    List {
        /// A URL on the site.
        url: Option<String>,
    },
    /// Print one recipe in full: inputs, targets and script.
    Show {
        /// A URL on its site.
        url: String,
        /// Its name.
        name: String,
    },
    /// Approve a recipe as it is now, so agents may run it.
    Approve {
        /// A URL on its site.
        url: String,
        /// Its name.
        name: String,
    },
    /// Delete a recipe.
    Delete {
        /// A URL on its site.
        url: String,
        /// Its name.
        name: String,
    },
}

fn site_of(url: &str) -> anyhow::Result<String> {
    site::of(url).with_context(|| format!("{url} is not an http or https URL"))
}

fn status(r: &Recipe) -> &'static str {
    if r.is_approved() {
        "approved"
    } else {
        "waiting for approval"
    }
}

/// Runs one action on the recipes in `profile`.
pub(crate) fn run(action: Action, profile: &Path) -> anyhow::Result<()> {
    let store = RecipeStore::open(profile);
    let mut out = std::io::stdout().lock();
    match action {
        Action::List { url } => {
            let site = url.as_deref().map(site_of).transpose()?;
            let recipes = store.list(site.as_deref()).context("reading recipes")?;
            for r in &recipes {
                writeln!(
                    out,
                    "{}  {}  {}  ({}, {} of {} runs passed)",
                    r.site,
                    r.name,
                    r.description,
                    status(r),
                    r.stats.passed,
                    r.stats.runs
                )?;
            }
            if recipes.is_empty() {
                writeln!(out, "No recipes yet.")?;
            }
        }
        Action::Show { url, name } => {
            let r = store.get(&site_of(&url)?, &name)?;
            writeln!(out, "{} on {}, {}", r.name, r.site, status(&r))?;
            writeln!(out, "{}", r.description)?;
            writeln!(out, "Starts at {}", r.starts_at)?;
            for p in &r.params {
                writeln!(out, "Input {}: {}", p.name, p.description)?;
            }
            for t in &r.targets {
                writeln!(out, "Finds {}, seen as {}", t.locator.describe(), t.seen)?;
            }
            writeln!(out, "\n{}", r.code.trim())?;
        }
        Action::Approve { url, name } => {
            let at = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            let r = store.approve(&site_of(&url)?, &name, at)?;
            writeln!(out, "Approved {} on {}.", r.name, r.site)?;
        }
        Action::Delete { url, name } => {
            store.delete(&site_of(&url)?, &name)?;
            writeln!(out, "Deleted {name}.")?;
        }
    }
    Ok(())
}
