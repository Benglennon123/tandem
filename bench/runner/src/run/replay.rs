//! Replay pairs, for `--replay`: a first run with recipes on, the scripted human
//! approving what it saved, then a replay run on a fresh run with the same recipes.
//! See `docs/adr/0029-recipes-replay-a-task-without-the-model.md`.

use std::path::Path;

use tandem_recipes::RecipeStore;

use crate::error::AgentbenchError;

/// Which run of a task this is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// A plain run, without recipes.
    Only,
    /// The first of a replay pair. It may save a recipe.
    First,
    /// The second of a replay pair, with the first run's recipes approved.
    Replay,
}

impl Phase {
    /// The name in results, or none for a plain run.
    pub fn name(self) -> Option<&'static str> {
        match self {
            Self::Only => None,
            Self::First => Some("first"),
            Self::Replay => Some("replay"),
        }
    }

    /// Whether recipes are on.
    pub fn recipes(self) -> bool {
        self != Self::Only
    }
}

/// What both runs of a pair are told, after the task. The same words for both, so the
/// only difference is the recipe the first one left.
pub const NOTE: &str = "Recipes are on in this browser. First check list_recipes for \
the site. If one fits the task, run it with run_recipe and the task's inputs. If none \
fits, look at the page as you need, then do the whole task in one execute call that \
works in `tab`, reads the task's inputs from `params` and finds targets with \
tandem.locate, and once it worked keep it with save_recipe.";

/// Copies the recipes a run saved in `profile` to `keep`, then approves them all, as
/// the human would. Returns how many there were.
pub fn keep_and_approve(profile: &Path, keep: &Path) -> Result<usize, AgentbenchError> {
    let from = profile.join(tandem_recipes::store::DIR);
    if !from.is_dir() {
        return Ok(0);
    }
    copy_dir(&from, keep)?;
    let at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let store = RecipeStore::open(keep.parent().unwrap_or(keep));
    store
        .approve_all(at)
        .map_err(|e| AgentbenchError::Runner(e.to_string()))?;
    let saved = store
        .list(None)
        .map_err(|e| AgentbenchError::Runner(e.to_string()))?;
    Ok(saved.len())
}

/// Copies the files directly inside `from` to `to`.
pub fn copy_dir(from: &Path, to: &Path) -> Result<(), AgentbenchError> {
    let io = |path: &Path, source| AgentbenchError::Io {
        path: path.to_owned(),
        source,
    };
    std::fs::create_dir_all(to).map_err(|e| io(to, e))?;
    for entry in std::fs::read_dir(from).map_err(|e| io(from, e))?.flatten() {
        let path = entry.path();
        if path.is_file() {
            let target = to.join(entry.file_name());
            std::fs::copy(&path, &target).map_err(|e| io(&path, e))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tandem_recipes::{Recipe, Stats, VERSION};

    #[test]
    fn saved_recipes_are_kept_and_approved() {
        let dir = tempfile::tempdir().unwrap();
        let profile = dir.path().join("profile");
        assert_eq!(
            keep_and_approve(&profile, &dir.path().join("none")).unwrap(),
            0
        );
        RecipeStore::open(&profile)
            .save(Recipe {
                version: VERSION,
                name: "ship".to_owned(),
                site: "http://127.0.0.1:1".to_owned(),
                description: "d".to_owned(),
                starts_at: "/".to_owned(),
                params: Vec::new(),
                code: "return 1".to_owned(),
                targets: Vec::new(),
                saved_at: 1,
                approved: None,
                stats: Stats::default(),
            })
            .unwrap();
        let keep = dir.path().join("kept").join(tandem_recipes::store::DIR);
        assert_eq!(keep_and_approve(&profile, &keep).unwrap(), 1);
        let kept = RecipeStore::open(keep.parent().unwrap())
            .list(None)
            .unwrap();
        assert!(kept[0].is_approved());
        assert_eq!(Phase::Replay.name(), Some("replay"));
        assert!(!Phase::Only.recipes());
    }
}
