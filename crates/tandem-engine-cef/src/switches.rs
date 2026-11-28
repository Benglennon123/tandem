//! Extra Chromium switches from the environment, for performance experiments.
//!
//! `TANDEM_CHROMIUM_SWITCHES="--show-fps-counter --enable-gpu-benchmarking"` adds
//! those switches to the browser process, and Chromium passes them on to its
//! helpers. It lets the human or an agent try a switch without a rebuild. Nothing
//! sets it by default.
#![cfg_attr(not(feature = "cef"), allow(dead_code))]

/// The environment variable that holds extra switches.
pub(crate) const ENV: &str = "TANDEM_CHROMIUM_SWITCHES";

/// One switch: its name without the leading dashes, and its value if it has one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Switch {
    /// Name, such as `show-fps-counter`.
    pub name: String,
    /// Value after `=`, if any.
    pub value: Option<String>,
}

/// Reads switches separated by white space. Words that do not start with `--`
/// are skipped, so a stray value never turns into a switch.
#[must_use]
pub(crate) fn parse(text: &str) -> Vec<Switch> {
    text.split_whitespace()
        .filter_map(|word| word.strip_prefix("--"))
        .filter(|word| !word.is_empty() && !word.starts_with('='))
        .map(|word| match word.split_once('=') {
            Some((name, value)) => Switch {
                name: name.to_owned(),
                value: Some(value.to_owned()),
            },
            None => Switch {
                name: word.to_owned(),
                value: None,
            },
        })
        .collect()
}

/// The switches set in [`ENV`], if any.
#[must_use]
pub(crate) fn from_env() -> Vec<Switch> {
    std::env::var(ENV).map(|v| parse(&v)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_names_and_values() {
        let s = parse("  --show-fps-counter --enable-features=A,B ");
        assert_eq!(
            s,
            vec![
                Switch {
                    name: "show-fps-counter".into(),
                    value: None
                },
                Switch {
                    name: "enable-features".into(),
                    value: Some("A,B".into())
                },
            ]
        );
    }

    #[test]
    fn skips_words_that_are_not_switches() {
        assert!(parse("show-fps-counter - -- --=x").is_empty());
        assert!(parse("").is_empty());
    }
}
