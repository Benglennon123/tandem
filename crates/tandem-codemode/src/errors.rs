//! Turning what V8 threw into a short error the agent can act on. Pure, so it is
//! tested without V8.
//!
//! A raw error is a message plus a stack whose frames are mostly the sandbox's own,
//! such as `tandem:prelude`. The agent needs the message and the line of its own code
//! that failed, quoted, so it can fix that line instead of retrying blind.

/// The name syntax errors and stacks give the agent's code.
pub(crate) const SCRIPT_NAME: &str = "agent.js";

/// Most characters of the agent's line quoted in an error.
const QUOTE_MAX: usize = 120;

/// The first line of `raw`, without a plain `Error: ` prefix, then the first line of
/// the agent's `code` the stack names, quoted. Frames of the sandbox itself are dropped.
pub(crate) fn explain(raw: &str, code: &str) -> String {
    let explained = locate(raw, code);
    match missing_global_hint(raw) {
        Some(hint) => format!("{explained}\n{hint}"),
        None => explained,
    }
}

/// A page global agents reach for in the sandbox, and the one line that says where it
/// lives. The sandbox has no page, network or timers, and gets no copies of them.
const MISSING_GLOBALS: &[(&[&str], &str)] = &[
    (
        &["fetch", "XMLHttpRequest"],
        "Requests run in the page: await tandem.evaluate(async u => (await fetch(u)).text(), \"/path\")",
    ),
    (
        &[
            "document",
            "window",
            "DOMParser",
            "location",
            "localStorage",
        ],
        "The page runs in tandem.evaluate: tandem.evaluate(() => document.title)",
    ),
    (
        &["setTimeout", "setInterval", "sleep"],
        "No timers here. Wait with tandem.waitFor({ text }), or inside tandem.evaluate",
    ),
    (
        &["require", "process"],
        "No modules here. Only plain JavaScript and tandem",
    ),
];

/// The hint for a `ReferenceError` on a global the sandbox does not have, if it is one
/// agents commonly reach for.
fn missing_global_hint(raw: &str) -> Option<&'static str> {
    let first = raw.lines().next()?.trim();
    let name = first
        .strip_prefix("ReferenceError: ")?
        .strip_suffix(" is not defined")?;
    MISSING_GLOBALS
        .iter()
        .find(|(names, _)| names.contains(&name))
        .map(|(_, hint)| *hint)
}

/// The message and the agent's failing line, quoted.
fn locate(raw: &str, code: &str) -> String {
    let mut lines = raw.lines();
    let first = lines.next().unwrap_or_default().trim();
    let message = first.strip_prefix("Error: ").unwrap_or(first);
    let Some((line, column)) = lines.find_map(agent_frame) else {
        return message.to_owned();
    };
    let source = line
        .checked_sub(1)
        .and_then(|i| code.lines().nth(i))
        .filter(|s| !s.trim().is_empty());
    match source {
        Some(source) => format!("{message}, at line {line}: {}", quote(source, column)),
        None => format!("{message}, at line {line}"),
    }
}

/// The line and column in a stack frame of the agent's code, such as
/// `    at agent.js:5:44` or `    at visit (agent.js:5:44)`. A syntax error has no
/// column.
fn agent_frame(frame: &str) -> Option<(usize, Option<usize>)> {
    let at = frame.find(SCRIPT_NAME)? + SCRIPT_NAME.len();
    let mut parts = frame[at..].strip_prefix(':')?.split(':');
    let number = |part: Option<&str>| -> Option<usize> {
        let digits: String = part?.chars().take_while(char::is_ascii_digit).collect();
        digits.parse().ok()
    };
    Some((number(parts.next())?, number(parts.next())))
}

/// `source`, trimmed, cut to [`QUOTE_MAX`] characters around `column` (from 1), so a
/// long one-line script still shows the call that failed.
fn quote(source: &str, column: Option<usize>) -> String {
    let chars: Vec<char> = source.chars().collect();
    let start = chars.iter().take_while(|c| c.is_whitespace()).count();
    let end = chars.len() - chars.iter().rev().take_while(|c| c.is_whitespace()).count();
    if end - start <= QUOTE_MAX {
        return chars[start..end].iter().collect();
    }
    let at = column.map_or(start, |c| c.saturating_sub(1).clamp(start, end));
    let from = at.saturating_sub(QUOTE_MAX / 4).max(start);
    let to = (from + QUOTE_MAX).min(end);
    let from = to.saturating_sub(QUOTE_MAX).max(start);
    let mut out = String::new();
    if from > start {
        out.push('…');
    }
    out.extend(&chars[from..to]);
    if to < end {
        out.push('…');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const CODE: &str = "const t = tandem.openTab();\nconst row = rows[0];\n  tandem.click(t, row.children[0].ref);\n";

    #[test]
    fn a_type_error_names_and_quotes_the_agents_line() {
        let raw =
            "TypeError: Cannot read properties of undefined (reading '0')\n    at agent.js:3:44";
        assert_eq!(
            explain(raw, CODE),
            "TypeError: Cannot read properties of undefined (reading '0'), at line 3: \
             tandem.click(t, row.children[0].ref);"
        );
    }

    #[test]
    fn sandbox_frames_are_dropped_and_a_plain_error_loses_its_prefix() {
        let raw = "Error: click: the target is covered by listitem \"\"\n    at Object.call (tandem:prelude:40:37)\n    at call (tandem:bindings:5:44)\n    at Object.click (tandem:bindings:33:40)\n    at visit (agent.js:2:12)\n    at agent.js:3:1";
        assert_eq!(
            explain(raw, CODE),
            "click: the target is covered by listitem \"\", at line 2: const row = rows[0];"
        );
    }

    #[test]
    fn without_a_frame_of_the_agents_code_only_the_message_stays() {
        assert_eq!(explain("Error: boom", CODE), "boom");
        assert_eq!(
            explain("SyntaxError: Unexpected token '='\n    at agent.js:9", CODE),
            "SyntaxError: Unexpected token '=', at line 9"
        );
    }

    #[test]
    fn a_missing_page_global_says_where_it_lives() {
        let raw = "ReferenceError: fetch is not defined\n    at agent.js:2:12";
        let out = explain(raw, CODE);
        let (first, hint) = out.split_once('\n').unwrap();
        assert_eq!(
            first,
            "ReferenceError: fetch is not defined, at line 2: const row = rows[0];"
        );
        assert!(hint.contains("tandem.evaluate"), "{hint}");
        for name in ["document", "window", "setTimeout", "require"] {
            let raw = format!("ReferenceError: {name} is not defined\n    at agent.js:1:1");
            assert!(explain(&raw, CODE).contains('\n'), "{name}");
        }
    }

    #[test]
    fn other_reference_errors_get_no_hint() {
        let raw = "ReferenceError: rows is not defined\n    at agent.js:2:12";
        assert!(!explain(raw, CODE).contains('\n'));
        assert!(!explain("Error: fetch is not defined", CODE).contains('\n'));
    }

    #[test]
    fn long_lines_are_cut_around_the_failing_call() {
        let code = "x".repeat(300);
        let out = explain("Error: e\n    at agent.js:1:1", &code);
        assert!(out.ends_with('…'));
        assert!(out.chars().count() < 160, "{out}");
        let code = format!(
            "{}tandem.click(t, b.ref);{}",
            "a".repeat(200),
            "z".repeat(200)
        );
        let out = explain("Error: covered\n    at agent.js:1:201", &code);
        assert!(out.contains("tandem.click(t, b.ref);"), "{out}");
        assert!(out.starts_with("covered, at line 1: …a"), "{out}");
    }
}
