//! Guards against chrome that is invisible but still catches clicks.
//!
//! AppKit sends clicks to a view at alpha zero. Only a hidden, removed or
//! passive view lets them through. A pill that fades out and keeps its frame
//! over the page silently eats every click under it. That once stopped menus
//! opening at the bottom left of claude.ai.
//!
//! Unit tests here run off the main thread, so they cannot build AppKit views
//! and hit test them. These tests read the sources instead and fail on the
//! patterns that cause the bug.

use std::fs;
use std::path::{Path, PathBuf};

/// The view a call is made on: the last name before `.method`, so
/// `self.pill.animator()` gives `pill`.
fn receiver(before: &str) -> &str {
    let before = before.strip_suffix(".animator()").unwrap_or(before);
    let start = before
        .rfind(|c: char| !(c.is_alphanumeric() || c == '_'))
        .map_or(0, |i| i + 1);
    &before[start..]
}

/// True when `view` cannot catch clicks once faded: it is built as a
/// decoration, it is hidden somewhere, it is a window that ignores the mouse,
/// or the fade at `line` removes it when done.
fn lets_clicks_through(view: &str, lines: &[&str], line: usize) -> bool {
    let src = lines.join("\n");
    let decoration = [
        format!("let {view} = Surface::decoration("),
        format!("{view}: Surface::decoration("),
    ];
    if decoration.iter().any(|d| src.contains(d.as_str()))
        || src.contains(&format!("{view}.setHidden(true)"))
        || src.contains(&format!("{view}.setIgnoresMouseEvents(true)"))
        || src.contains(&format!("{view}.set_passive(true)"))
    {
        return true;
    }
    // `animate_then` with a completion closure, right after the fade, that
    // removes the view. A bare removal elsewhere may add it straight back.
    lines
        .iter()
        .skip(line)
        .take(3)
        .any(|l| l.contains("move ||") && l.contains("removeFromSuperview"))
}

/// Problems in one source file, as `file:line: why` strings.
fn offenders(name: &str, src: &str) -> Vec<String> {
    let lines: Vec<&str> = src.lines().collect();
    let mut found = Vec::new();
    let mut prev = "";
    for (i, line) in lines.iter().enumerate() {
        let code = line.trim();
        if code.starts_with("//") {
            continue;
        }
        let at = format!("{name}:{}", i + 1);
        // `flash` leaves its view at alpha zero for good.
        if let Some((_, rest)) = code.split_once("flash(&") {
            let arg = rest.split([',', ')']).next().unwrap_or(rest);
            let view = receiver(arg).to_owned();
            if !lets_clicks_through(&view, &lines, usize::MAX) {
                found.push(format!(
                    "{at}: flashes `{view}`, which is not a Surface::decoration"
                ));
            }
        }
        // Fading to zero inside an animation, on one line or the closure's first.
        if let Some((before, _)) = code.split_once(".setAlphaValue(0.0)") {
            let animated =
                code.contains("||") || prev.ends_with("|| {") || before.ends_with(".animator()");
            let view = receiver(before);
            if animated && !lets_clicks_through(view, &lines, i) {
                found.push(format!(
                    "{at}: fades `{view}` to alpha zero but never hides, removes or makes it a decoration"
                ));
            }
        }
        if !code.is_empty() {
            prev = code;
        }
    }
    found
}

/// Every `.rs` file under `dir`, recursively.
fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_invisible_view_catches_clicks() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/mac");
        let mut files = Vec::new();
        sources(&root, &mut files);
        assert!(files.len() > 20, "found too few sources under {root:?}");
        let mut found = Vec::new();
        for path in files {
            // The guard and the helper that defines `flash` are not callers.
            let name = path
                .strip_prefix(&root)
                .unwrap_or(&path)
                .display()
                .to_string();
            if name == "pointer_guard.rs" || name == "style.rs" {
                continue;
            }
            let src = fs::read_to_string(&path).unwrap_or_default();
            found.extend(offenders(&name, &src));
        }
        assert!(
            found.is_empty(),
            "views that stay over the page at alpha zero still catch clicks. Build them \
             with Surface::decoration, or hide or remove them once faded:\n{}",
            found.join("\n")
        );
    }

    #[test]
    fn a_pill_left_faded_out_is_caught() {
        let src = "let pill = Surface::new(mtm, Fill::Sheet, 4.0);\n\
                   animate(FADE, || pill.setAlphaValue(0.0));\n";
        assert_eq!(offenders("pill.rs", src).len(), 1);
    }

    #[test]
    fn a_pill_removed_only_to_be_added_back_is_caught() {
        // The original bug: the pill is re-added to stay on top, then faded out
        // and left in place.
        let src = "let pill = Surface::new(mtm, Fill::Sheet, 4.0);\n\
                   animate(FADE, || pill.setAlphaValue(0.0));\n\
                   return;\n\
                   }\n\
                   self.pill.removeFromSuperview();\n\
                   self.root.addSubview(&self.pill);\n";
        assert_eq!(offenders("link_hover.rs", src).len(), 1);
    }

    #[test]
    fn a_multi_line_fade_out_is_caught() {
        let src = "animate(FADE, || {\n    host.setAlphaValue(0.0);\n});\n";
        assert_eq!(offenders("host.rs", src).len(), 1);
    }

    #[test]
    fn a_flashed_plain_surface_is_caught() {
        let src = "let pill = Surface::new(mtm, Fill::Sheet, 4.0);\n\
                   flash(&self.pill, KEY, 1.0);\n";
        assert_eq!(offenders("toast.rs", src).len(), 1);
    }

    #[test]
    fn a_decoration_or_a_hidden_view_passes() {
        let decoration = "let pill = Surface::decoration(mtm, Fill::Sheet, 4.0);\n\
                          flash(&self.pill, KEY, 1.0);\n\
                          animate(FADE, || pill.setAlphaValue(0.0));\n";
        assert!(offenders("toast.rs", decoration).is_empty());
        let removed = "animate_then(D, E, || view.setAlphaValue(0.0), \
                       move || gone.removeFromSuperview());\n";
        assert!(offenders("welcome.rs", removed).is_empty());
    }

    #[test]
    fn a_fade_in_from_zero_passes() {
        let src = "host.setAlphaValue(0.0);\nanimate(FADE, || host.setAlphaValue(1.0));\n";
        assert!(offenders("find.rs", src).is_empty());
    }
}
