//! Takes local paths out of a results file before it is written.
//!
//! An agent's answer or a failure can quote a path, such as a run's folder or a
//! download under the driver's scratchpad. Results files are kept in the repo as
//! baselines, so a path inside the checkout becomes relative to the repo root, such as
//! `target/agentbench/...`. Any other path under the home folder starts with `~`, in
//! its plain form and in the dashed form folder names use.

use std::path::Path;

/// `text` with the repo root and the current user's home folder taken out.
pub fn paths(text: &str) -> String {
    let bench = crate::bench_dir();
    let repo = bench.parent().and_then(Path::to_str).unwrap_or_default();
    let home = std::env::var("HOME").unwrap_or_default();
    with_paths(text, repo, &home)
}

/// `text` with paths under `repo` made relative, then `home` replaced.
fn with_paths(text: &str, repo: &str, home: &str) -> String {
    let mut out = text.to_owned();
    let repo = repo.trim_end_matches('/');
    // A root or one-level folder, such as `/root`, is too short to replace safely.
    if repo.matches('/').count() >= 2 {
        out = out.replace(&format!("{repo}/"), "").replace(repo, ".");
    }
    let home = home.trim_end_matches('/');
    if home.matches('/').count() >= 2 {
        out = out.replace(home, "~").replace(&home.replace('/', "-"), "~");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::with_paths;

    const REPO: &str = "/Users/someone/code/tandem";
    const HOME: &str = "/Users/someone/";

    #[test]
    fn a_path_in_the_repo_becomes_relative() {
        let text = r#"{"cwd":"/Users/someone/code/tandem/target/agentbench/x/cwd"}"#;
        assert_eq!(
            with_paths(text, REPO, HOME),
            r#"{"cwd":"target/agentbench/x/cwd"}"#
        );
        assert_eq!(
            with_paths("in /Users/someone/code/tandem", REPO, HOME),
            "in ."
        );
    }

    #[test]
    fn another_path_under_home_starts_with_a_tilde() {
        let text = "Saved to /Users/someone/Downloads/a.pdf";
        assert_eq!(with_paths(text, REPO, HOME), "Saved to ~/Downloads/a.pdf");
    }

    #[test]
    fn a_dashed_home_in_a_folder_name_is_replaced() {
        let text = "/private/tmp/claude-501/-Users-someone--code-x/file";
        assert_eq!(
            with_paths(text, REPO, HOME),
            "/private/tmp/claude-501/~--code-x/file"
        );
    }

    #[test]
    fn short_folders_are_left_alone() {
        assert_eq!(with_paths("/root/a", "/root", "/root"), "/root/a");
    }
}
