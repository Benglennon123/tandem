//! An agent's mark, shown beside its name in the agent panel.
//!
//! An agent is named after the MCP client it connects with, such as
//! `claude-code`, `cursor-vscode` or `gemini-cli-mcp-client`. A known maker's
//! word in that name picks its mark, drawn as a vector in the maker's color. A
//! color too dark to read on the charcoal panel is drawn in ink instead. Any
//! other agent gets the placeholder: tandem's open ring, the agent's half of the
//! logo, with the name's first letter in it.

mod marks;
mod path;

pub use self::marks::*;
pub use self::path::{PathStep, parse};
use crate::tokens::{Color, Rgb};

/// A known agent's mark.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgentMark {
    /// SVG path data in a square of [`AgentMark::view_box`] units.
    pub path: &'static str,
    /// The side of the square the path is drawn in.
    pub view_box: u32,
    /// The maker's color for it.
    pub color: Rgb,
}

/// What shows beside an agent's name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// A known maker's mark.
    Known(AgentMark),
    /// The open ring, with the name's first letter, if it has one.
    Placeholder(Option<char>),
}

/// Words in an agent's name, the maker's name for it, and its mark. The first match wins,
/// so a word that also appears in another's name goes first: `cursor-vscode` is
/// Cursor, not Copilot.
const MAKERS: &[(&[&str], &str, AgentMark)] = &[
    (&["claude", "anthropic"], "Claude", CLAUDE),
    (&["cursor"], "Cursor", CURSOR),
    (&["windsurf", "codeium"], "Windsurf", WINDSURF),
    (&["gemini"], "Gemini", GEMINI),
    (
        &["copilot", "vscode", "visual studio code"],
        "Copilot",
        COPILOT,
    ),
    (&["mistral", "le chat"], "Mistral", MISTRAL),
    (&["perplexity"], "Perplexity", PERPLEXITY),
    (&["ollama"], "Ollama", OLLAMA),
    (&["zed"], "Zed", ZED),
    (&["deepseek"], "DeepSeek", DEEPSEEK),
    (&["cline"], "Cline", CLINE),
    (&["opencode"], "OpenCode", OPENCODE),
    (&["warp"], "Warp", WARP),
    (&["qwen"], "Qwen", QWEN),
    (&["kimi", "moonshot"], "Kimi", KIMI),
];

/// The mark for the agent named `name`.
#[must_use]
pub fn mark_for(name: &str) -> Mark {
    maker(name).map_or_else(
        || Mark::Placeholder(name.chars().find(|c| c.is_alphanumeric())),
        |(_, mark)| Mark::Known(mark),
    )
}

/// How the panel names the agent called `name`: its maker's name when tandem
/// knows it, else its own name without the words clients add, such as
/// `my-agent-mcp-client` as "my agent".
#[must_use]
pub fn title_for(name: &str) -> String {
    if let Some((title, _)) = maker(name) {
        return title.to_owned();
    }
    let words: Vec<&str> = name
        .split(|c: char| c == '-' || c == '_' || c.is_whitespace())
        .filter(|w| !w.is_empty())
        .collect();
    let kept: Vec<&str> = words
        .iter()
        .copied()
        .filter(|w| !NOISE.contains(&w.to_lowercase().as_str()))
        .collect();
    let chosen = if kept.is_empty() { words } else { kept };
    if chosen.is_empty() {
        name.trim().to_owned()
    } else {
        chosen.join(" ")
    }
}

/// Words clients add to their names that say nothing about the agent.
const NOISE: &[&str] = &["mcp", "client", "server"];

/// The maker of the agent named `name`, if tandem knows it.
fn maker(name: &str) -> Option<(&'static str, AgentMark)> {
    // Whole words only, so "zed" never matches "authorized".
    let words: Vec<String> = name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect();
    let spaced = format!(" {} ", words.join(" "));
    MAKERS
        .iter()
        .find(|(keys, ..)| keys.iter().any(|k| spaced.contains(&format!(" {k} "))))
        .map(|&(_, title, mark)| (title, mark))
}

/// The color to draw `mark` in on the charcoal panel: the maker's own, or ink
/// when the maker's color is too dark to read there.
#[must_use]
pub fn tint(mark: AgentMark) -> Option<Rgb> {
    let panel = Color::Paper.pair().dark;
    (contrast(mark.color, panel) >= MIN_CONTRAST).then_some(mark.color)
}

/// The least contrast a mark's color needs against the panel, as for icons and
/// large text.
const MIN_CONTRAST: f64 = 3.0;

/// The WCAG contrast ratio of two colors, from 1 to 21.
fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// The WCAG relative luminance of a color.
fn luminance(c: Rgb) -> f64 {
    let lin = |v: f64| {
        if v <= 0.040_45 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let (r, g, b) = c.unit();
    0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(name: &str) -> Option<AgentMark> {
        match mark_for(name) {
            Mark::Known(mark) => Some(mark),
            Mark::Placeholder(_) => None,
        }
    }

    #[test]
    fn makers_are_found_by_a_word_in_the_client_name() {
        assert_eq!(known("claude"), Some(CLAUDE));
        assert_eq!(known("claude-code"), Some(CLAUDE));
        assert_eq!(known("Claude Desktop"), Some(CLAUDE));
        assert_eq!(known("gemini-cli-mcp-client"), Some(GEMINI));
        assert_eq!(known("cursor-vscode"), Some(CURSOR));
        assert_eq!(known("Visual Studio Code"), Some(COPILOT));
        assert_eq!(known("Zed"), Some(ZED));
        assert_eq!(known("windsurf-client"), Some(WINDSURF));
    }

    #[test]
    fn anyone_else_gets_the_ring_with_their_initial() {
        assert_eq!(mark_for("codex-mcp-client"), Mark::Placeholder(Some('c')));
        assert_eq!(mark_for("my-agent"), Mark::Placeholder(Some('m')));
        assert_eq!(mark_for("-- 9lives"), Mark::Placeholder(Some('9')));
        assert_eq!(mark_for(""), Mark::Placeholder(None));
        // Part of a word is not the word.
        assert_eq!(known("authorized-bot"), None);
        assert_eq!(known("claudette"), None);
    }

    #[test]
    fn the_panel_names_known_agents_by_their_maker_and_tidies_the_rest() {
        assert_eq!(title_for("claude-code"), "Claude");
        assert_eq!(title_for("gemini-cli-mcp-client"), "Gemini");
        assert_eq!(title_for("codex-mcp-client"), "codex");
        assert_eq!(title_for("my_agent server"), "my agent");
        assert_eq!(title_for("mcp-client"), "mcp client");
        assert_eq!(title_for("  "), "");
    }

    #[test]
    fn dark_marks_are_drawn_in_ink_on_the_panel() {
        assert_eq!(tint(CLAUDE), Some(CLAUDE.color));
        assert_eq!(tint(CURSOR), None);
        assert_eq!(tint(COPILOT), None);
        assert!(contrast(Rgb::hex(0xFF_FF_FF), Rgb::hex(0)) > 20.9);
        assert!((contrast(Rgb::hex(0x12_34_56), Rgb::hex(0x12_34_56)) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn every_mark_parses_and_closes_inside_its_box() {
        for (_, _, mark) in MAKERS {
            let steps = parse(mark.path).unwrap_or_else(|| panic!("{} does not parse", mark.path));
            assert!(steps.len() > 1);
            let size = f64::from(mark.view_box);
            for step in &steps {
                if let PathStep::Move(x, y) | PathStep::Line(x, y) | PathStep::Curve(.., x, y) =
                    *step
                {
                    let inside = |v: f64| (-0.5..=size + 0.5).contains(&v);
                    assert!(inside(x) && inside(y), "{x},{y} outside {size}");
                }
            }
        }
    }
}
