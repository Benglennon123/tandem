//! Which files an agent may upload: only files inside the allowed folders.
//!
//! The allowed folders are the profile's agent downloads folder, the folders in the
//! uploads settings, and any the launch environment adds. Paths are resolved first, so
//! `..` and symlinks can't reach outside a folder.

use std::path::{Path, PathBuf};

/// The folders `upload_file` may read from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UploadPolicy {
    folders: Vec<PathBuf>,
}

/// Why an upload was refused, as one short line for the agent.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum UploadRefused {
    /// No paths were given.
    #[error("upload_file needs at least one path")]
    NoPaths,
    /// The path is relative.
    #[error("{0} is not an absolute path")]
    Relative(PathBuf),
    /// Nothing is there, or it is a folder.
    #[error("no file at {0}")]
    Missing(PathBuf),
    /// The file is outside every allowed folder.
    #[error("{path} is outside the upload folders. Use a file in {allowed}")]
    Outside {
        /// The path asked for.
        path: PathBuf,
        /// The allowed folders, joined for reading.
        allowed: String,
    },
}

impl UploadPolicy {
    /// A policy that allows these folders and everything under them.
    #[must_use]
    pub fn new(folders: impl IntoIterator<Item = PathBuf>) -> Self {
        let mut list: Vec<PathBuf> = Vec::new();
        for folder in folders {
            if !list.contains(&folder) {
                list.push(folder);
            }
        }
        Self { folders: list }
    }

    /// The allowed folders, in order.
    #[must_use]
    pub fn folders(&self) -> &[PathBuf] {
        &self.folders
    }

    /// Resolves each path and checks it is a file inside an allowed folder. Returns the
    /// resolved paths, which are what the page gets.
    ///
    /// # Errors
    ///
    /// [`UploadRefused`] for the first path that is not allowed.
    pub fn check(&self, paths: &[PathBuf]) -> Result<Vec<PathBuf>, UploadRefused> {
        if paths.is_empty() {
            return Err(UploadRefused::NoPaths);
        }
        let roots: Vec<PathBuf> = self
            .folders
            .iter()
            .filter_map(|f| f.canonicalize().ok())
            .collect();
        paths.iter().map(|p| self.check_one(p, &roots)).collect()
    }

    fn check_one(&self, path: &Path, roots: &[PathBuf]) -> Result<PathBuf, UploadRefused> {
        if !path.is_absolute() {
            return Err(UploadRefused::Relative(path.to_owned()));
        }
        let resolved = path
            .canonicalize()
            .ok()
            .filter(|p| p.is_file())
            .ok_or_else(|| UploadRefused::Missing(path.to_owned()))?;
        if roots.iter().any(|root| resolved.starts_with(root)) {
            return Ok(resolved);
        }
        Err(UploadRefused::Outside {
            path: path.to_owned(),
            allowed: self.allowed_list(),
        })
    }

    fn allowed_list(&self) -> String {
        if self.folders.is_empty() {
            return "no folder: none is allowed".into();
        }
        self.folders
            .iter()
            .map(|f| f.display().to_string())
            .collect::<Vec<_>>()
            .join(", ")
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    struct Dirs {
        _tmp: tempfile::TempDir,
        allowed: PathBuf,
        other: PathBuf,
    }

    fn dirs() -> std::io::Result<Dirs> {
        let tmp = tempfile::tempdir()?;
        let allowed = tmp.path().join("allowed");
        let other = tmp.path().join("other");
        fs::create_dir_all(allowed.join("sub"))?;
        fs::create_dir_all(&other)?;
        fs::write(allowed.join("a.txt"), "a")?;
        fs::write(allowed.join("sub/b.txt"), "b")?;
        fs::write(other.join("secret.txt"), "s")?;
        Ok(Dirs {
            _tmp: tmp,
            allowed,
            other,
        })
    }

    #[test]
    fn files_in_an_allowed_folder_or_below_pass() -> std::io::Result<()> {
        let d = dirs()?;
        let policy = UploadPolicy::new([d.allowed.clone()]);
        let got = policy.check(&[d.allowed.join("a.txt"), d.allowed.join("sub/b.txt")]);
        let want = vec![
            d.allowed.join("a.txt").canonicalize()?,
            d.allowed.join("sub/b.txt").canonicalize()?,
        ];
        assert_eq!(got, Ok(want));
        Ok(())
    }

    #[test]
    fn a_file_elsewhere_is_refused_naming_the_folders() -> std::io::Result<()> {
        let d = dirs()?;
        let policy = UploadPolicy::new([d.allowed.clone()]);
        let secret = d.other.join("secret.txt");
        let err = policy
            .check(&[d.allowed.join("a.txt"), secret.clone()])
            .err();
        assert_eq!(
            err,
            Some(UploadRefused::Outside {
                path: secret,
                allowed: d.allowed.display().to_string(),
            })
        );
        Ok(())
    }

    #[test]
    fn dot_dot_and_symlinks_cannot_leave_the_folder() -> std::io::Result<()> {
        let d = dirs()?;
        let policy = UploadPolicy::new([d.allowed.clone()]);
        let climb = d.allowed.join("../other/secret.txt");
        assert!(matches!(
            policy.check(&[climb]),
            Err(UploadRefused::Outside { .. })
        ));
        let link = d.allowed.join("link.txt");
        std::os::unix::fs::symlink(d.other.join("secret.txt"), &link)?;
        assert!(matches!(
            policy.check(&[link]),
            Err(UploadRefused::Outside { .. })
        ));
        Ok(())
    }

    #[test]
    fn missing_relative_and_empty_are_refused() -> std::io::Result<()> {
        let d = dirs()?;
        let policy = UploadPolicy::new([d.allowed.clone()]);
        assert_eq!(policy.check(&[]), Err(UploadRefused::NoPaths));
        let rel = PathBuf::from("a.txt");
        assert_eq!(
            policy.check(std::slice::from_ref(&rel)),
            Err(UploadRefused::Relative(rel))
        );
        let gone = d.allowed.join("gone.txt");
        assert_eq!(
            policy.check(std::slice::from_ref(&gone)),
            Err(UploadRefused::Missing(gone))
        );
        let folder = d.allowed.join("sub");
        assert_eq!(
            policy.check(std::slice::from_ref(&folder)),
            Err(UploadRefused::Missing(folder))
        );
        Ok(())
    }

    #[tokio::test]
    async fn the_broker_hands_the_page_only_resolved_allowed_files() -> std::io::Result<()> {
        use std::sync::Arc;

        use tandem_core::{Action, AgentId, EngineKind};

        use crate::test_engine::Recorder;
        use crate::{Broker, BrokerError};

        let d = dirs()?;
        let engine = Recorder::default();
        let calls = engine.calls();
        let b = Broker::new(Arc::default())
            .with_backend(Arc::new(engine))
            .with_uploads(UploadPolicy::new([d.allowed.clone()]));
        let agent = AgentId::new();
        let tab = b
            .open_tab(agent, EngineKind::Cef)
            .await
            .map_err(std::io::Error::other)?;
        let upload = |path: PathBuf| Action::Upload {
            target: "e1".into(),
            paths: vec![path],
        };
        let refused = b.act(agent, tab, upload(d.other.join("secret.txt"))).await;
        assert!(matches!(
            refused,
            Err(BrokerError::Upload(UploadRefused::Outside { .. }))
        ));
        let climb = d.allowed.join("sub/../a.txt");
        b.act(agent, tab, upload(climb))
            .await
            .map_err(std::io::Error::other)?;
        let want = format!(
            "upload {}",
            d.allowed.join("a.txt").canonicalize()?.display()
        );
        let seen = calls.lock().map(|c| c.clone()).unwrap_or_default();
        assert_eq!(
            seen.iter()
                .filter(|c| c.starts_with("upload"))
                .collect::<Vec<_>>(),
            [&want]
        );
        Ok(())
    }

    #[test]
    fn no_folders_allows_nothing() -> std::io::Result<()> {
        let d = dirs()?;
        let err = UploadPolicy::default()
            .check(&[d.allowed.join("a.txt")])
            .err();
        assert!(err.is_some_and(|e| e.to_string().ends_with("none is allowed")));
        assert_eq!(
            UploadPolicy::new([d.other.clone(), d.other.clone()])
                .folders()
                .len(),
            1
        );
        Ok(())
    }
}
