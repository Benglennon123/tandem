//! The typing probe: types into the command bar from a script, for timing
//! loading ahead in a background run with nobody at the Mac.
//!
//! With `TANDEM_TYPE_SCRIPT` naming a file, the first window waits a few
//! seconds, then for each line opens the command bar, types the line one
//! character at a time, waits, and presses Return. It then leaves the page up a
//! while and closes its tab. A line starting `!` is typed and then dismissed
//! with Escape, as a change of mind. A line `gap=130 think=400 dwell=8000` sets
//! the pace in ms from there on. Lines starting `#` are skipped.
//!
//! It works the bar the way the text field does, through the model, so it never
//! simulates a key press or takes focus. The times land in the log as
//! `what=command open`. See docs/performance.md.

use std::path::Path;
use std::time::Duration;

use super::*;

/// The variable naming the script.
const TYPE_SCRIPT_VAR: &str = "TANDEM_TYPE_SCRIPT";

/// How long after launch the probe waits, so restored pages settle.
const SETTLE: Duration = Duration::from_secs(4);

/// One thing the probe does.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Act {
    /// Open the command bar for a new tab.
    Open,
    /// Set the bar's input to this.
    Type(String),
    /// Choose the highlighted row.
    Return,
    /// Close the bar.
    Escape,
    /// Close the active tab.
    CloseTab,
}

/// The pace, in ms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Pace {
    /// Between characters.
    gap: u64,
    /// After the last character, before Return.
    think: u64,
    /// On the page before its tab closes.
    dwell: u64,
    /// At a `|`.
    pause: u64,
}

const DEFAULT_PACE: Pace = Pace {
    gap: 130,
    think: 400,
    dwell: 8000,
    pause: 600,
};

/// Wait before each line's command bar opens, in ms.
const BEFORE_OPEN: u64 = 1000;

/// The pace a line such as `gap=130 think=400` sets, or `None` if it is not one.
fn pace_line(line: &str, mut pace: Pace) -> Option<Pace> {
    for word in line.split_whitespace() {
        let (key, value) = word.split_once('=')?;
        let ms = value.parse().ok()?;
        match key {
            "gap" => pace.gap = ms,
            "think" => pace.think = ms,
            "dwell" => pace.dwell = ms,
            "pause" => pace.pause = ms,
            _ => return None,
        }
    }
    Some(pace)
}

/// The script as acts, each after a wait in ms.
fn plan(script: &str) -> Vec<(u64, Act)> {
    let mut pace = DEFAULT_PACE;
    let mut acts = Vec::new();
    for line in script.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(new) = pace_line(line, pace) {
            pace = new;
            continue;
        }
        let (dismiss, text) = match line.strip_prefix('!') {
            Some(rest) => (true, rest),
            None => (false, line),
        };
        acts.push((BEFORE_OPEN, Act::Open));
        let mut typed = String::new();
        let mut wait = pace.gap;
        for c in text.chars() {
            if c == '|' {
                wait = pace.pause;
                continue;
            }
            typed.push(c);
            acts.push((wait, Act::Type(typed.clone())));
            wait = pace.gap;
        }
        if dismiss {
            acts.push((pace.think, Act::Escape));
        } else {
            acts.push((pace.think, Act::Return));
            acts.push((pace.dwell, Act::CloseTab));
        }
    }
    acts
}

/// Starts the probe for `controller`'s window if `TANDEM_TYPE_SCRIPT` is set.
pub(crate) fn schedule_from_env(controller: &ChromeController) {
    let Some(path) = std::env::var_os(TYPE_SCRIPT_VAR) else {
        return;
    };
    let script = match std::fs::read_to_string(Path::new(&path)) {
        Ok(s) => s,
        Err(error) => {
            tracing::warn!(%error, "typing probe script unreadable");
            return;
        }
    };
    let acts = plan(&script);
    tracing::info!(acts = acts.len(), "typing probe armed");
    let weak = Weak::from(controller);
    crate::mac::main_queue::spawn(
        "tandem-type-probe",
        move || std::thread::sleep(SETTLE),
        move |()| run(weak, acts, 0),
    );
}

/// Does act `index`, then waits for the next one off the main thread.
fn run(controller: Weak<ChromeController>, acts: Vec<(u64, Act)>, index: usize) {
    let Some(this) = controller.load() else {
        return;
    };
    let Some((_, act)) = acts.get(index) else {
        tracing::info!("typing probe done");
        return;
    };
    tracing::debug!(?act, "typing probe");
    match act {
        Act::Open => this.with_state(|s| s.perform(Command::NewTab)),
        Act::Type(text) => this.with_state(|s| s.probe_type(text)),
        Act::Return => this.with_state(|s| {
            s.command_key(sel!(insertNewline:));
        }),
        Act::Escape => this.with_state(|s| {
            s.command_key(sel!(cancelOperation:));
        }),
        Act::CloseTab => this.with_state(|s| s.perform(Command::CloseTab)),
    };
    this.flush_requests();
    this.feed_command();
    let wait = acts.get(index + 1).map_or(0, |(ms, _)| *ms);
    crate::mac::main_queue::spawn(
        "tandem-type-probe",
        move || std::thread::sleep(Duration::from_millis(wait)),
        move |()| run(controller, acts, index + 1),
    );
}

impl State {
    /// Sets the command bar's input as typing would, replacing any completion.
    fn probe_type(&mut self, text: &str) {
        if !self.command.is_open() {
            return;
        }
        self.ui
            .command
            .field
            .setStringValue(&NSString::from_str(text));
        self.command_text_changed();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_script_types_each_line_then_returns_or_dismisses() {
        let acts = plan("# comment\ngap=10 think=20 dwell=30 pause=50\ng|h\n!x\n");
        let want = vec![
            (BEFORE_OPEN, Act::Open),
            (10, Act::Type("g".into())),
            (50, Act::Type("gh".into())),
            (20, Act::Return),
            (30, Act::CloseTab),
            (BEFORE_OPEN, Act::Open),
            (10, Act::Type("x".into())),
            (20, Act::Escape),
        ];
        assert_eq!(acts, want);
    }
}
