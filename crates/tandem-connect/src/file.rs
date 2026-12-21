//! Reading an agent app's config and replacing it without losing anything: not half
//! written, not over a change the app made meanwhile, with its permissions and any
//! symlink to it kept.

use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write as _};
use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};

use super::ConnectError;

/// How often to start over when the app writes its config at the same moment.
const TRIES: usize = 5;

/// The config at `path`, empty when there is none.
pub(crate) fn read(path: &Path) -> Result<String, ConnectError> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(String::new()),
        Err(source) => Err(io("reading", path, source)),
    }
}

/// Replaces the config at `path` with what `change` makes of it. The error of `change`
/// says what is wrong with the file, which is then left alone.
pub(crate) fn edit(
    path: &Path,
    change: impl Fn(&str) -> Result<String, String>,
) -> Result<(), ConnectError> {
    // People keep these files in a dotfiles folder and link to them. Write the real one.
    let real = match fs::canonicalize(path) {
        Ok(real) => real,
        Err(error) if error.kind() == ErrorKind::NotFound && !path.is_symlink() => path.to_owned(),
        Err(source) => return Err(io("reading", path, source)),
    };
    for _ in 0..TRIES {
        let before = read(&real)?;
        let after = change(&before).map_err(|reason| ConnectError::Unreadable {
            path: path.to_owned(),
            reason,
        })?;
        if after == before {
            return Ok(());
        }
        if replace(&real, &before, &after)? {
            return Ok(());
        }
    }
    Err(ConnectError::NotKept {
        path: path.to_owned(),
    })
}

/// Swaps the file in one step. False, with nothing changed, when it no longer holds
/// `before`.
fn replace(path: &Path, before: &str, after: &str) -> Result<bool, ConnectError> {
    let dir = path.parent().unwrap_or(Path::new("/"));
    fs::create_dir_all(dir).map_err(|e| io("creating", dir, e))?;
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(format!(".tandem-{}", std::process::id()));
    let temp = Temp(dir.join(name));
    let write = || -> std::io::Result<()> {
        // These files hold tokens. Private from the first byte, then as the old one was.
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&temp.0)?;
        file.write_all(after.as_bytes())?;
        if let Ok(old) = fs::metadata(path) {
            let mode = old.permissions().mode();
            file.set_permissions(fs::Permissions::from_mode(mode))?;
        }
        file.sync_all()
    };
    write().map_err(|e| io("writing", path, e))?;
    if read(path)? != before {
        return Ok(false);
    }
    fs::rename(&temp.0, path).map_err(|e| io("replacing", path, e))?;
    Ok(true)
}

/// A temp file that goes when dropped, unless it was renamed away.
struct Temp(PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        // Already gone after a rename.
        let _ = fs::remove_file(&self.0);
    }
}

fn io(action: &'static str, path: &Path, source: std::io::Error) -> ConnectError {
    ConnectError::Io {
        action,
        path: path.to_owned(),
        source,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn append(text: &str) -> Result<String, String> {
        Ok(format!("{text}!"))
    }

    #[test]
    fn a_new_file_gets_its_folders_and_is_private() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a/b/mcp.json");
        edit(&path, append).unwrap();
        assert_eq!(read(&path).unwrap(), "!");
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
    }

    #[test]
    fn permissions_and_symlinks_stay() {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("dotfiles.json");
        fs::write(&real, "x").unwrap();
        fs::set_permissions(&real, fs::Permissions::from_mode(0o640)).unwrap();
        let link = dir.path().join("link.json");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        edit(&link, append).unwrap();
        assert!(link.is_symlink());
        assert_eq!(read(&real).unwrap(), "x!");
        let mode = fs::metadata(&real).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o640);
    }

    #[test]
    fn a_change_made_meanwhile_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("c");
        fs::write(&path, "one").unwrap();
        let first = std::cell::Cell::new(true);
        edit(&path, |text| {
            // The app writes its config while tandem works out the first edit.
            if first.replace(false) {
                fs::write(&path, "two").unwrap();
            }
            append(text)
        })
        .unwrap();
        assert_eq!(read(&path).unwrap(), "two!");
    }

    #[test]
    fn a_file_that_never_settles_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("c");
        let n = std::cell::Cell::new(0);
        let result = edit(&path, |text| {
            n.set(n.get() + 1);
            fs::write(&path, n.get().to_string()).unwrap();
            append(text)
        });
        assert!(matches!(result, Err(ConnectError::NotKept { .. })));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn a_refused_change_leaves_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("c");
        fs::write(&path, "x").unwrap();
        let result = edit(&path, |_| Err("no".into()));
        assert!(matches!(result, Err(ConnectError::Unreadable { .. })));
        assert_eq!(read(&path).unwrap(), "x");
    }
}
