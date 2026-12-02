//! `tandem-mcp tailors`: the human's side of tailors from a terminal. List them, read
//! one in full with what the lint flags, approve what waits, discard it, turn one on or
//! off, or delete it. The running app picks changes up within a few seconds.

use std::io::Write as _;
use std::path::Path;

use anyhow::Context as _;
use clap::Subcommand;
use tandem_tailors::{MadeBy, Tailor, TailorStore, lint};

/// What to do with the profile's tailors.
#[derive(Debug, Subcommand)]
pub(crate) enum Action {
    /// List every tailor, or the ones on a page.
    List {
        /// A URL on the site.
        url: Option<String>,
    },
    /// Print one tailor in full: sites, CSS, JS and what to read closely.
    Show {
        /// Its ID, from `list`.
        id: String,
    },
    /// Approve what waits on a tailor, so it runs on every visit.
    Approve {
        /// Its ID.
        id: String,
    },
    /// Drop what waits on a tailor. A tailor that never ran goes with it.
    Discard {
        /// Its ID.
        id: String,
    },
    /// Turn a tailor on.
    On {
        /// Its ID.
        id: String,
    },
    /// Turn a tailor off.
    Off {
        /// Its ID.
        id: String,
    },
    /// Delete a tailor.
    Delete {
        /// Its ID.
        id: String,
    },
}

fn status(t: &Tailor) -> &'static str {
    match (t.is_waiting(), t.live.is_some(), t.active().is_some()) {
        (true, false, _) => "new, waiting for review",
        (true, true, _) => "change waiting for review",
        (false, _, true) => "on",
        (false, _, false) => "off",
    }
}

fn who(made_by: &MadeBy) -> String {
    match made_by {
        MadeBy::You => "you".to_owned(),
        MadeBy::Agent { name } => name.clone(),
    }
}

/// Runs one action on the tailors in `profile`.
pub(crate) fn run(action: Action, profile: &Path) -> anyhow::Result<()> {
    let store = TailorStore::open(profile);
    let mut out = std::io::stdout().lock();
    match action {
        Action::List { url } => {
            let tailors = match &url {
                Some(url) => store.for_page(url),
                None => store.list(),
            }
            .context("reading tailors")?;
            for t in &tailors {
                let sites: Vec<String> = t
                    .body()
                    .map(|b| b.sites.iter().map(ToString::to_string).collect())
                    .unwrap_or_default();
                writeln!(
                    out,
                    "{}  {}  {}  ({})",
                    t.id,
                    sites.join(" "),
                    t.name(),
                    status(t)
                )?;
            }
            if tailors.is_empty() {
                writeln!(out, "No tailors yet.")?;
            }
        }
        Action::Show { id } => {
            let t = store.get(&id)?;
            let made_by = t.waiting.as_ref().map_or(&t.made_by, |w| &w.made_by);
            writeln!(out, "{}, {}, by {}", t.name(), status(&t), who(made_by))?;
            if let Some(body) = t.body() {
                let sites: Vec<String> = body.sites.iter().map(ToString::to_string).collect();
                writeln!(out, "Sites: {}", sites.join(", "))?;
                for flag in lint(body) {
                    writeln!(
                        out,
                        "Read closely: {} line {}, {}",
                        flag.part, flag.line, flag.what
                    )?;
                }
                if !body.css.trim().is_empty() {
                    writeln!(out, "\nCSS:\n{}", body.css.trim())?;
                }
                if let Some(js) = &body.js {
                    writeln!(out, "\nJS, run at {:?}:\n{}", body.run_at, js.trim())?;
                }
            }
        }
        Action::Approve { id } => {
            let t = store.approve(&id)?;
            writeln!(out, "Approved {}. It is on.", t.name())?;
        }
        Action::Discard { id } => match store.discard(&id)? {
            Some(t) => writeln!(
                out,
                "Discarded the change. {} keeps its approved code.",
                t.name()
            )?,
            None => writeln!(out, "Discarded the new tailor.")?,
        },
        Action::On { id } => {
            let t = store.set_on(&id, true)?;
            writeln!(out, "{} is on.", t.name())?;
        }
        Action::Off { id } => {
            let t = store.set_on(&id, false)?;
            writeln!(out, "{} is off.", t.name())?;
        }
        Action::Delete { id } => {
            store.delete(&id)?;
            writeln!(out, "Deleted {id}.")?;
        }
    }
    Ok(())
}
