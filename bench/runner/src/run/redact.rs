//! Takes the home folder out of a results file before it is written.
//!
//! An agent's answer or a failure can quote a path, such as a download under the
//! driver's scratchpad. Results files are kept in the repo as baselines, so the home
//! folder becomes `~`, and its dashed form in folder names becomes `-Users-me`.

/// `text` with the current user's home folder replaced.
pub fn home(text: &str) -> String {
    match std::env::var("HOME") {
        Ok(home) => with_home(text, &home),
        Err(_) => text.to_owned(),
    }
}

/// `text` with `home`, and the dashed form of it, replaced.
fn with_home(text: &str, home: &str) -> String {
    let home = home.trim_end_matches('/');
    // A root or one-level home, such as `/root`, names no person.
    if home.matches('/').count() < 2 {
        return text.to_owned();
    }
    let dashed = home.replace('/', "-");
    let user_root = home.rsplit_once('/').map_or("", |(root, _)| root);
    text.replace(home, "~")
        .replace(&dashed, &format!("{}-me", user_root.replace('/', "-")))
}

#[cfg(test)]
mod tests {
    use super::with_home;

    #[test]
    fn the_home_folder_becomes_a_tilde() {
        let text = r#"{"answer":"Saved to /Users/someone/Downloads/a.pdf"}"#;
        assert_eq!(
            with_home(text, "/Users/someone"),
            r#"{"answer":"Saved to ~/Downloads/a.pdf"}"#
        );
    }

    #[test]
    fn a_dashed_home_in_a_folder_name_is_replaced() {
        let text = "/private/tmp/claude-501/-Users-someone--code-x/file";
        assert_eq!(
            with_home(text, "/Users/someone/"),
            "/private/tmp/claude-501/-Users-me--code-x/file"
        );
    }

    #[test]
    fn a_short_home_is_left_alone() {
        assert_eq!(with_home("/root/a", "/root"), "/root/a");
    }
}
