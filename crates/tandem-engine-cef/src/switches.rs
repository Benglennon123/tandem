//! The Chromium switches the browser process starts with.
//!
//! tandem turns off the Chromium features in [`DISABLED_FEATURES`]. On top of that,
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

/// Chromium features the browser process always turns off.
///
/// `MacAppCodeSignClone` hard links the app's executable into a temporary folder
/// at every launch, so an update in place cannot break a running browser. tandem
/// does not update in place. Each new link changes the executable's metadata,
/// which makes macOS check the whole executable again at the next launch: about
/// 400 ms before `main`. See docs/performance.md.
pub(crate) const DISABLED_FEATURES: &[&str] = &["MacAppCodeSignClone"];

/// The switch that turns features off.
const DISABLE_FEATURES: &str = "disable-features";

/// The switches for the browser process: [`DISABLED_FEATURES`], then `extra`.
///
/// Chromium keeps only the last `--disable-features`, so one in `extra` is merged
/// into tandem's list instead of replacing it.
#[must_use]
pub(crate) fn for_browser(extra: Vec<Switch>) -> Vec<Switch> {
    let mut disabled: Vec<String> = DISABLED_FEATURES.iter().map(|&f| f.to_owned()).collect();
    let mut rest = Vec::with_capacity(extra.len());
    for switch in extra {
        if switch.name != DISABLE_FEATURES {
            rest.push(switch);
            continue;
        }
        let features = switch.value.unwrap_or_default();
        for feature in features.split(',').filter(|f| !f.is_empty()) {
            if !disabled.iter().any(|d| d == feature) {
                disabled.push(feature.to_owned());
            }
        }
    }
    let mut switches = vec![Switch {
        name: DISABLE_FEATURES.to_owned(),
        value: Some(disabled.join(",")),
    }];
    switches.extend(rest);
    switches
}

/// Chromium ignores `--load-extension` unless this feature is off.
const LOAD_EXTENSION_GATE: &str = "DisableLoadExtensionCommandLineSwitch";

/// The switch that loads unpacked extensions, comma separated.
const LOAD_EXTENSION: &str = "load-extension";

/// Adds `dirs` to `switches` as unpacked extensions, with any `--load-extension`
/// already there, and turns off the feature that would ignore them. Nothing
/// changes when there are none. Expects the output of [`for_browser`], which
/// leads with the one `--disable-features`.
#[must_use]
pub(crate) fn with_extensions(mut switches: Vec<Switch>, dirs: &[String]) -> Vec<Switch> {
    if dirs.is_empty() {
        return switches;
    }
    let mut load: Vec<String> = dirs.to_vec();
    switches.retain(|switch| {
        if switch.name != LOAD_EXTENSION {
            return true;
        }
        let given = switch.value.as_deref().unwrap_or_default();
        load.extend(
            given
                .split(',')
                .filter(|d| !d.is_empty())
                .map(str::to_owned),
        );
        false
    });
    if let Some(disable) = switches.iter_mut().find(|s| s.name == DISABLE_FEATURES) {
        let value = disable.value.get_or_insert_with(String::new);
        if !value.split(',').any(|f| f == LOAD_EXTENSION_GATE) {
            if !value.is_empty() {
                value.push(',');
            }
            value.push_str(LOAD_EXTENSION_GATE);
        }
    }
    switches.push(Switch {
        name: LOAD_EXTENSION.to_owned(),
        value: Some(load.join(",")),
    });
    switches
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
    fn browser_turns_off_the_code_sign_clone() {
        let s = for_browser(Vec::new());
        assert_eq!(
            s,
            vec![Switch {
                name: "disable-features".into(),
                value: Some("MacAppCodeSignClone".into())
            }]
        );
    }

    #[test]
    fn browser_merges_disabled_features_from_the_environment() {
        let s = for_browser(parse(
            "--show-fps-counter --disable-features=Foo,MacAppCodeSignClone,,Bar",
        ));
        assert_eq!(
            s,
            vec![
                Switch {
                    name: "disable-features".into(),
                    value: Some("MacAppCodeSignClone,Foo,Bar".into())
                },
                Switch {
                    name: "show-fps-counter".into(),
                    value: None
                },
            ]
        );
    }

    #[test]
    fn no_extensions_change_nothing() {
        let s = for_browser(Vec::new());
        assert_eq!(with_extensions(s.clone(), &[]), s);
    }

    #[test]
    fn extensions_load_unpacked_past_chromiums_gate() {
        let s = with_extensions(
            for_browser(parse("--load-extension=/tmp/mine --show-fps-counter")),
            &["/p/helper".to_owned()],
        );
        assert_eq!(
            s,
            vec![
                Switch {
                    name: "disable-features".into(),
                    value: Some("MacAppCodeSignClone,DisableLoadExtensionCommandLineSwitch".into())
                },
                Switch {
                    name: "show-fps-counter".into(),
                    value: None
                },
                Switch {
                    name: "load-extension".into(),
                    value: Some("/p/helper,/tmp/mine".into())
                },
            ]
        );
    }

    #[test]
    fn the_gate_is_turned_off_once() {
        let s = with_extensions(
            for_browser(parse(
                "--disable-features=DisableLoadExtensionCommandLineSwitch",
            )),
            &["/p/helper".to_owned()],
        );
        assert_eq!(
            s[0].value.as_deref(),
            Some("MacAppCodeSignClone,DisableLoadExtensionCommandLineSwitch")
        );
    }

    #[test]
    fn skips_words_that_are_not_switches() {
        assert!(parse("show-fps-counter - -- --=x").is_empty());
        assert!(parse("").is_empty());
    }
}
