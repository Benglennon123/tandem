//! Browsers left running by a bench that died before it could quit them.
//!
//! Browsers start through Launch Services, so they outlive the bench when it is
//! killed. A killed bench's Chrome stays on screen with the "unsupported flag"
//! bar and a dead replay proxy, so every page shows an error. Each start notes
//! the bench and the browser in its profile folder, and the next bench quits the
//! browser of any bench that is gone.

use std::path::Path;

use tandem_memstat::launch;

/// The note in a profile folder naming who owns it.
const OWNER: &str = "owner";
/// The prefix of every profile folder the bench makes.
pub(crate) const PREFIX: &str = "instantbench";

/// Notes in `dir` that this bench owns the browser `pid` named `name`.
pub(crate) fn mark(dir: &Path, pid: i32, name: &str) {
    let note = format!("{}\n{pid}\n{name}\n", std::process::id());
    if let Err(error) = std::fs::write(dir.join(OWNER), note) {
        tracing::warn!(%error, "could not note the browser's owner");
    }
}

/// Quits every browser whose bench is gone and removes its profile folder.
pub(crate) fn sweep() {
    let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) else {
        return;
    };
    let Ok(running) = tandem_memory::processes() else {
        return;
    };
    let alive = |pid: i32, name: Option<&str>| {
        running
            .iter()
            .any(|p| p.pid == pid && name.is_none_or(|n| p.name == n))
    };
    for entry in entries.flatten() {
        if !entry.file_name().to_string_lossy().starts_with(PREFIX) {
            continue;
        }
        let dir = entry.path();
        let Ok(note) = std::fs::read_to_string(dir.join(OWNER)) else {
            continue;
        };
        let Some(owner) = parse(&note) else {
            continue;
        };
        if alive(owner.bench, None) {
            continue;
        }
        if alive(owner.browser, Some(&owner.name)) {
            tracing::warn!(pid = owner.browser, "quitting a browser a dead bench left");
            let tree: Vec<(i32, String)> = tandem_memory::measure(owner.browser)
                .map(|r| {
                    r.processes
                        .iter()
                        .map(|p| (p.pid, p.name.clone()))
                        .collect()
                })
                .unwrap_or_default();
            launch::quit(owner.browser, &owner.name, &tree);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// Who owns a profile folder.
#[derive(Debug, PartialEq)]
struct Owner {
    bench: i32,
    browser: i32,
    name: String,
}

fn parse(note: &str) -> Option<Owner> {
    let mut lines = note.lines();
    let bench = lines.next()?.parse().ok()?;
    let browser = lines.next()?.parse().ok()?;
    let name = lines.next()?.to_owned();
    Some(Owner {
        bench,
        browser,
        name,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_note_it_writes() {
        let dir = tempfile::tempdir().unwrap();
        mark(dir.path(), 42, "Google Chrome");
        let note = std::fs::read_to_string(dir.path().join(OWNER)).unwrap();
        let owner = parse(&note).unwrap();
        assert_eq!(owner.bench, std::process::id() as i32);
        assert_eq!(owner.browser, 42);
        assert_eq!(owner.name, "Google Chrome");
    }

    #[test]
    fn a_broken_note_names_no_owner() {
        assert_eq!(parse(""), None);
        assert_eq!(parse("1\nx\nChrome\n"), None);
        assert_eq!(parse("1\n2\n"), None);
    }
}
