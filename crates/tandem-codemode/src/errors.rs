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
    let mut lines = raw.lines();
    let first = lines.next().unwrap_or_default().trim();
    let message = first.strip_prefix("Error: ").unwrap_or(first);
    let Some(line) = lines.find_map(agent_line) else {
        return message.to_owned();
    };
    let source = line
        .checked_sub(1)
        .and_then(|i| code.lines().nth(i))
        .map(str::trim)
        .filter(|s| !s.is_empty());
    match source {
        Some(source) => format!("{message}, at line {line}: {}", quote(source)),
        None => format!("{message}, at line {line}"),
    }
}

/// The line number in a stack frame of the agent's code, such as
/// `    at agent.js:5:44` or `    at visit (agent.js:5:44)`.
fn agent_line(frame: &str) -> Option<usize> {
    let at = frame.find(SCRIPT_NAME)? + SCRIPT_NAME.len();
    let rest = frame[at..].strip_prefix(':')?;
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

/// `source` cut to [`QUOTE_MAX`] characters.
fn quote(source: &str) -> String {
    if source.chars().count() <= QUOTE_MAX {
        return source.to_owned();
    }
    let cut: String = source.chars().take(QUOTE_MAX).collect();
    format!("{cut}…")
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
    fn long_lines_are_cut() {
        let code = "x".repeat(300);
        let out = explain("Error: e\n    at agent.js:1:1", &code);
        assert!(out.ends_with('…'));
        assert!(out.chars().count() < 160, "{out}");
    }
}
