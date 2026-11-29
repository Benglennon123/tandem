//! Recipes on disk: one JSON file each in `<profile>/recipes/`.
//!
//! Files are small and change only on a save, an approval or a run, so writes are
//! synchronous. Each goes to a temporary file first and is renamed into place.

use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use crate::recipe::Recipe;
use crate::{RecipesError, site};

/// The folder inside the profile.
pub const DIR: &str = "recipes";

/// The recipes in one profile.
#[derive(Debug)]
pub struct RecipeStore {
    dir: PathBuf,
    /// Serialises read-modify-write, such as recording a run.
    lock: Mutex<()>,
}

impl RecipeStore {
    /// The store in `<profile>/recipes/`. Nothing is read or made until it is used.
    #[must_use]
    pub fn open(profile: &Path) -> Self {
        Self {
            dir: profile.join(DIR),
            lock: Mutex::new(()),
        }
    }

    /// The folder the files live in.
    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn path(&self, site: &str, name: &str) -> PathBuf {
        self.dir.join(format!("{}--{name}.json", site::slug(site)))
    }

    /// Every recipe, or only `site`'s, sorted by site and name. A file that does not
    /// parse is skipped with a warning.
    ///
    /// # Errors
    /// The folder cannot be read.
    pub fn list(&self, site: Option<&str>) -> Result<Vec<Recipe>, RecipesError> {
        let entries = match fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(source) => return Err(io(&self.dir, source)),
        };
        let mut out = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|e| e != "json") {
                continue;
            }
            match read(&path) {
                Ok(recipe) if site.is_none_or(|s| s == recipe.site) => out.push(recipe),
                Ok(_) => {}
                Err(error) => tracing::warn!(%error, "skipping a recipe file"),
            }
        }
        out.sort_by(|a, b| (&a.site, &a.name).cmp(&(&b.site, &b.name)));
        Ok(out)
    }

    /// One recipe.
    ///
    /// # Errors
    /// [`RecipesError::Unknown`] if there is none, or the file cannot be read.
    pub fn get(&self, site: &str, name: &str) -> Result<Recipe, RecipesError> {
        let path = self.path(site, name);
        match read(&path) {
            Err(RecipesError::Io { source, .. }) if source.kind() == ErrorKind::NotFound => {
                Err(RecipesError::Unknown {
                    site: site.to_owned(),
                    name: name.to_owned(),
                })
            }
            other => other,
        }
    }

    /// Saves `recipe`, replacing one with its site and name. It waits for approval
    /// again, and its run counts start over.
    ///
    /// # Errors
    /// The file cannot be written.
    pub fn save(&self, mut recipe: Recipe) -> Result<Recipe, RecipesError> {
        let _guard = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        recipe.approved = None;
        recipe.stats = crate::Stats::default();
        self.write(&recipe)?;
        Ok(recipe)
    }

    /// Approves a recipe as it is now. `at` is seconds since the Unix epoch.
    ///
    /// # Errors
    /// As [`RecipeStore::get`], or the file cannot be written.
    pub fn approve(&self, site: &str, name: &str, at: u64) -> Result<Recipe, RecipesError> {
        self.update(site, name, |r| r.approve(at))
    }

    /// Approves every recipe waiting. Returns how many. The benchmark plays the human
    /// with it.
    ///
    /// # Errors
    /// As [`RecipeStore::list`], or a file cannot be written.
    pub fn approve_all(&self, at: u64) -> Result<usize, RecipesError> {
        let waiting: Vec<Recipe> = self
            .list(None)?
            .into_iter()
            .filter(|r| !r.is_approved())
            .collect();
        for r in &waiting {
            self.approve(&r.site, &r.name, at)?;
        }
        Ok(waiting.len())
    }

    /// Deletes a recipe.
    ///
    /// # Errors
    /// As [`RecipeStore::get`].
    pub fn delete(&self, site: &str, name: &str) -> Result<(), RecipesError> {
        let _guard = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        self.get(site, name)?;
        let path = self.path(site, name);
        fs::remove_file(&path).map_err(|e| io(&path, e))
    }

    /// Counts a run, and why it stopped if it did.
    ///
    /// # Errors
    /// As [`RecipeStore::get`], or the file cannot be written.
    pub fn record_run(
        &self,
        site: &str,
        name: &str,
        stop: Option<String>,
    ) -> Result<Recipe, RecipesError> {
        self.update(site, name, |r| {
            r.stats.runs += 1;
            if stop.is_none() {
                r.stats.passed += 1;
            }
            r.stats.last_stop = stop;
        })
    }

    fn update(
        &self,
        site: &str,
        name: &str,
        change: impl FnOnce(&mut Recipe),
    ) -> Result<Recipe, RecipesError> {
        let _guard = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        let mut recipe = self.get(site, name)?;
        change(&mut recipe);
        self.write(&recipe)?;
        Ok(recipe)
    }

    fn write(&self, recipe: &Recipe) -> Result<(), RecipesError> {
        if !self.dir.exists() {
            fs::create_dir_all(&self.dir).map_err(|e| io(&self.dir, e))?;
            fs::set_permissions(&self.dir, fs::Permissions::from_mode(0o700))
                .map_err(|e| io(&self.dir, e))?;
        }
        let path = self.path(&recipe.site, &recipe.name);
        let tmp = path.with_extension("json.tmp");
        let text = serde_json::to_string_pretty(recipe).map_err(|e| RecipesError::Parse {
            path: path.display().to_string(),
            message: e.to_string(),
        })?;
        fs::write(&tmp, text).map_err(|e| io(&tmp, e))?;
        fs::rename(&tmp, &path).map_err(|e| io(&path, e))
    }
}

fn read(path: &Path) -> Result<Recipe, RecipesError> {
    let bytes = fs::read(path).map_err(|e| io(path, e))?;
    serde_json::from_slice(&bytes).map_err(|e| RecipesError::Parse {
        path: path.display().to_string(),
        message: e.to_string(),
    })
}

fn io(path: &Path, source: std::io::Error) -> RecipesError {
    RecipesError::Io {
        path: path.display().to_string(),
        source,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Stats, VERSION};

    fn recipe(site: &str, name: &str) -> Recipe {
        Recipe {
            version: VERSION,
            name: name.to_owned(),
            site: site.to_owned(),
            description: "d".to_owned(),
            starts_at: "/".to_owned(),
            params: Vec::new(),
            code: "return 1".to_owned(),
            targets: Vec::new(),
            saved_at: 1,
            approved: None,
            stats: Stats::default(),
        }
    }

    #[test]
    fn saves_list_approve_run_and_delete() {
        let dir = tempfile::tempdir().unwrap();
        let store = RecipeStore::open(dir.path());
        assert!(store.list(None).unwrap().is_empty());
        store.save(recipe("https://a.com", "one")).unwrap();
        store.save(recipe("https://b.com", "two")).unwrap();
        assert_eq!(store.list(None).unwrap().len(), 2);
        assert_eq!(store.list(Some("https://a.com")).unwrap()[0].name, "one");
        let mode = fs::metadata(store.dir()).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700);

        assert!(!store.get("https://a.com", "one").unwrap().is_approved());
        assert_eq!(store.approve_all(7).unwrap(), 2);
        assert!(store.get("https://a.com", "one").unwrap().is_approved());

        store.record_run("https://a.com", "one", None).unwrap();
        let r = store
            .record_run("https://a.com", "one", Some("target gone".to_owned()))
            .unwrap();
        assert_eq!((r.stats.runs, r.stats.passed), (2, 1));
        assert_eq!(r.stats.last_stop.as_deref(), Some("target gone"));
        assert!(r.is_approved(), "runs do not undo approval");

        // A new save waits again.
        let again = store.save(recipe("https://a.com", "one")).unwrap();
        assert!(!again.is_approved());
        assert_eq!(again.stats.runs, 0);

        store.delete("https://a.com", "one").unwrap();
        assert!(matches!(
            store.get("https://a.com", "one"),
            Err(RecipesError::Unknown { .. })
        ));
    }

    #[test]
    fn a_bad_file_is_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let store = RecipeStore::open(dir.path());
        store.save(recipe("https://a.com", "one")).unwrap();
        fs::write(store.dir().join("junk.json"), "{").unwrap();
        assert_eq!(store.list(None).unwrap().len(), 1);
    }
}
