//! The Chromium switches the browser process starts with.
//!
//! tandem turns off the Chromium features in [`DISABLED_FEATURES`] and turns on
//! those in [`ENABLED_FEATURES`]. On top of that,
//! `TANDEM_CHROMIUM_SWITCHES="--show-fps-counter --enable-gpu-benchmarking"` adds
//! those switches to the browser process, and Chromium passes them on to its
//! helpers. It lets the human or an agent try a switch without a rebuild. Nothing
//! sets it by default. A build that keeps real passwords ignores it: see
//! [`crate::keychain::real`].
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
///
/// `UserMediaElement`, `UserMediaElementLegacy`, `GeolocationElement` and
/// `WebAppInstallation` turn off the in-page permission elements and their follow-up
/// prompts. After a grant from one, Chromium shows its prompt again for the same
/// requests, for steps such as asking macOS. CEF hands that to tandem as a new
/// prompt, a second grant follows, and a CHECK in `PermissionRequest::PermissionGranted`
/// ends the app. Google Meet hit it on every camera grant. Without the elements,
/// pages fall back to `getUserMedia` and the Geolocation API.
///
/// `FedCm` turns off the browser's own "Sign in with Google" prompt. CEF 158 has
/// no FedCM dialog in Alloy style, and the browser process reads a null pointer
/// when a page asks for one. claude.ai's sign-in page did, with Google signed in,
/// and tandem crashed on every launch that restored it. Without FedCM, Google's
/// sign-in script falls back to its own iframe and popup.
///
/// `ClearUndecryptablePasswords` deletes every saved login Chromium's key does not
/// open when it reads the store, passwords on or off. So one launch of a build on the
/// mock keychain would wipe the logins of a signed build's profile.
/// `SkipUndecryptablePasswords` below leaves them and reads the rest.
///
/// `ContextualCueing` and `GlicZeroStateSuggestions` are Gemini in Chrome's page
/// suggestions. Unless set on the command line, both follow whether Gemini in
/// Chrome could run, and on a Mac it can. `ContextualCueing` then asks for an AI
/// copy of every page about a second after it loads: Blink walks the whole page on
/// its main thread and sends it to the browser. That took 0.2 to 5 ms on most
/// sites and about 20 ms and 1.3 MB on a long Wikipedia article. tandem has no
/// Gemini panel, so nothing reads the copy. Turning a feature off counts as setting
/// it, so both stay off.
pub(crate) const DISABLED_FEATURES: &[&str] = &[
    "MacAppCodeSignClone",
    "UserMediaElement",
    "UserMediaElementLegacy",
    "GeolocationElement",
    "WebAppInstallation",
    "FedCm",
    "ClearUndecryptablePasswords",
    "ContextualCueing",
    "GlicZeroStateSuggestions",
];

/// Chromium features the browser process always turns on, with their parameters.
///
/// `BackForwardCacheSize` keeps at most two pages per tab in the back/forward cache,
/// not Chromium's six. A cached page keeps its renderer, its script heap and its
/// last frame's tiles on the GPU for up to ten minutes. Going back once or twice
/// stays instant. Going back further loads the page again. On one tab that walked
/// through six fixture sites, it freed about 280 MB of 1160 MB. See
/// docs/performance.md.
///
/// `UseSCContentSharingPicker` and `SCContentSharingPickerAnySource` make
/// `getDisplayMedia` show macOS's own screen sharing picker, with every display
/// and window in it, rather than capturing the whole main display. Both need
/// tandem's CEF patch 0006. Without it they change nothing. See
///
/// `SkipUndecryptablePasswords` lets the logins the key opens be read and filled when
/// the store also holds some it does not. Without it, one such login fails them all.
pub(crate) const ENABLED_FEATURES: &[&str] = &[
    "BackForwardCacheSize:cache_size/2",
    "UseSCContentSharingPicker",
    "SCContentSharingPickerAnySource",
    "SkipUndecryptablePasswords",
];

/// Hands a trackpad history swipe to the app as notifications, in place of
/// Chromium's arrow and navigation. Needs tandem's CEF patch 0008; Chromium
/// without it ignores the switch.
pub(crate) const HISTORY_SWIPE: &str = "tandem-history-swipe";

/// The switch that turns features off.
const DISABLE_FEATURES: &str = "disable-features";

/// The switch that turns features on.
const ENABLE_FEATURES: &str = "enable-features";

/// A feature's name, without the parameters or field trial after it.
fn feature_name(feature: &str) -> &str {
    feature.split([':', '<']).next().unwrap_or(feature)
}

/// Adds each feature in a comma separated `value` to `list`, in place of one of
/// the same name.
fn merge_features(list: &mut Vec<String>, value: Option<String>) {
    for feature in value
        .unwrap_or_default()
        .split(',')
        .filter(|f| !f.is_empty())
    {
        let name = feature_name(feature);
        match list.iter_mut().find(|f| feature_name(f) == name) {
            Some(existing) => *existing = feature.to_owned(),
            None => list.push(feature.to_owned()),
        }
    }
}

/// The switches whose features [`for_browser`] merges, so the caller reads their
/// values from the command line first and passes them as `present`.
pub(crate) const FEATURE_SWITCHES: [&str; 2] = [DISABLE_FEATURES, ENABLE_FEATURES];

/// The switches for the browser process: the features in `present`, then
/// [`DISABLED_FEATURES`] and [`ENABLED_FEATURES`], then `extra`.
///
/// A command line keeps one value per switch, and setting it again replaces the
/// last. So every list is merged into one instead. `present` holds the feature
/// switches already on the command line: CEF turns features off there before
/// tandem adds its own, such as `AperitifHelpers` since CEF 158, whose helper apps
/// the bundle does not have. Dropping CEF's list made every helper fail to launch.
/// A later feature takes the place of an earlier one of the same name, and one
/// turned off is no longer turned on. Only feature switches in `present` count.
#[must_use]
pub(crate) fn for_browser(present: Vec<Switch>, extra: Vec<Switch>) -> Vec<Switch> {
    let mut disabled: Vec<String> = Vec::new();
    let mut enabled: Vec<String> = Vec::new();
    for switch in present {
        match switch.name.as_str() {
            DISABLE_FEATURES => merge_features(&mut disabled, switch.value),
            ENABLE_FEATURES => merge_features(&mut enabled, switch.value),
            _ => {}
        }
    }
    merge_features(&mut disabled, Some(DISABLED_FEATURES.join(",")));
    merge_features(&mut enabled, Some(ENABLED_FEATURES.join(",")));
    let mut rest = Vec::with_capacity(extra.len());
    for switch in extra {
        match switch.name.as_str() {
            DISABLE_FEATURES => merge_features(&mut disabled, switch.value),
            ENABLE_FEATURES => merge_features(&mut enabled, switch.value),
            _ => rest.push(switch),
        }
    }
    enabled.retain(|f| !disabled.iter().any(|d| feature_name(d) == feature_name(f)));
    let mut switches = vec![Switch {
        name: DISABLE_FEATURES.to_owned(),
        value: Some(disabled.join(",")),
    }];
    if !enabled.is_empty() {
        switches.push(Switch {
            name: ENABLE_FEATURES.to_owned(),
            value: Some(enabled.join(",")),
        });
    }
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

/// The back/forward cache's size per tab that `switches` give Chromium: the
/// last `BackForwardCacheSize:cache_size/N` turned on, or Chromium's 6 when the
/// feature is on without it. 0 when the cache is turned off.
#[must_use]
pub(crate) fn back_forward_cache_size(switches: &[Switch]) -> usize {
    const FEATURE: &str = "BackForwardCacheSize";
    fn features<'a>(switches: &'a [Switch], name: &'a str) -> impl Iterator<Item = &'a str> {
        switches
            .iter()
            .filter(move |s| s.name == name)
            .flat_map(|s| s.value.as_deref().unwrap_or_default().split(','))
    }
    if features(switches, DISABLE_FEATURES).any(|f| feature_name(f) == "BackForwardCache") {
        return 0;
    }
    features(switches, ENABLE_FEATURES)
        .filter(|f| feature_name(f) == FEATURE)
        .filter_map(|f| {
            let params = f.split_once(':')?.1;
            params
                .split('/')
                .collect::<Vec<_>>()
                .chunks(2)
                .find(|kv| kv[0] == "cache_size")
                .and_then(|kv| kv.get(1)?.parse().ok())
        })
        .last()
        .unwrap_or(6)
}

/// The back/forward cache's size per tab in this process, from the switches
/// tandem starts Chromium with and [`ENV`].
#[must_use]
pub fn back_forward_cache_size_now() -> usize {
    back_forward_cache_size(&for_browser(Vec::new(), from_env()))
}

/// The switches set in [`ENV`], if any. None in a build with a real key.
#[must_use]
pub(crate) fn from_env() -> Vec<Switch> {
    allowed(crate::keychain::real(), std::env::var(ENV).ok().as_deref())
}

/// The switches in `text` this build takes. With `real_key` the profile holds secrets
/// that a switch such as `--remote-debugging-port` would open to any process on the
/// Mac, so it takes none.
fn allowed(real_key: bool, text: Option<&str>) -> Vec<Switch> {
    match text {
        Some(text) if !real_key => parse(text),
        _ => Vec::new(),
    }
}

/// Whether `args` ask for one of Chromium's helper processes, as `--type=renderer` does.
/// Chromium takes a switch with one dash or two.
#[must_use]
pub(crate) fn names_a_process_type(args: impl IntoIterator<Item = std::ffi::OsString>) -> bool {
    args.into_iter().any(|arg| {
        let arg = arg.to_string_lossy();
        let name = arg.split('=').next().unwrap_or_default();
        name == "--type" || name == "-type"
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_build_with_a_real_key_keeps_its_sandbox() {
        let off = "--no-sandbox --disable-gpu-sandbox --renderer-cmd-prefix=/tmp/x";
        assert!(allowed(true, Some(off)).is_empty());
    }

    #[test]
    fn a_process_type_is_seen_with_one_dash_or_two() {
        let asks = |args: &[&str]| names_a_process_type(args.iter().map(|a| (*a).into()));
        assert!(asks(&["--no-sandbox", "--type=renderer"]));
        assert!(asks(&["-type=utility"]));
        assert!(asks(&["--type"]));
        assert!(!asks(&[]));
        assert!(!asks(&[
            "https://example.com/?--type=renderer",
            "--typed=1"
        ]));
    }

    #[test]
    fn a_build_with_a_real_key_takes_no_extra_switches() {
        let text = Some("--remote-debugging-port=9222 --use-mock-keychain");
        assert!(allowed(true, text).is_empty());
        assert_eq!(allowed(false, text).len(), 2);
        assert!(allowed(false, None).is_empty());
    }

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
    fn browser_turns_off_fedcm_which_crashes_alloy() {
        let s = for_browser(Vec::new(), Vec::new());
        let disabled = s
            .iter()
            .find(|s| s.name == "disable-features")
            .and_then(|s| s.value.as_deref())
            .unwrap_or_default();
        assert!(disabled.split(',').any(|f| f == "FedCm"));
    }

    #[test]
    fn browser_turns_off_the_code_sign_clone_and_caps_the_back_forward_cache() {
        let s = for_browser(Vec::new(), Vec::new());
        assert_eq!(
            s,
            vec![
                Switch {
                    name: "disable-features".into(),
                    value: Some(DISABLED_FEATURES.join(","))
                },
                Switch {
                    name: "enable-features".into(),
                    value: Some(ENABLED_FEATURES.join(","))
                },
            ]
        );
    }

    #[test]
    fn features_cef_already_turned_off_stay_off() {
        let present =
            parse("--disable-features=AperitifHelpers,MacAppCodeSignClone --enable-features=Cef");
        let s = for_browser(present, parse("--disable-features=Foo"));
        assert_eq!(
            s[0].value.as_deref(),
            Some(
                format!(
                    "AperitifHelpers,MacAppCodeSignClone,{},Foo",
                    DISABLED_FEATURES[1..].join(",")
                )
                .as_str()
            )
        );
        assert_eq!(
            s[1].value.as_deref(),
            Some(format!("Cef,{}", ENABLED_FEATURES.join(",")).as_str())
        );
    }

    #[test]
    fn only_feature_switches_count_as_present() {
        let s = for_browser(parse("--show-fps-counter"), Vec::new());
        assert_eq!(s, for_browser(Vec::new(), Vec::new()));
    }

    #[test]
    fn enabled_features_from_the_environment_merge_by_name() {
        let s = for_browser(
            Vec::new(),
            parse("--enable-features=Foo,BackForwardCacheSize:cache_size/1,,Bar<Trial"),
        );
        assert_eq!(
            s[1].value.as_deref(),
            Some(
                "BackForwardCacheSize:cache_size/1,UseSCContentSharingPicker,\
                 SCContentSharingPickerAnySource,SkipUndecryptablePasswords,Foo,Bar<Trial"
            )
        );
    }

    #[test]
    fn a_feature_turned_off_is_not_turned_on() {
        let s = for_browser(
            Vec::new(),
            parse(
                "--disable-features=BackForwardCacheSize,UseSCContentSharingPicker,\
                 SCContentSharingPickerAnySource,SkipUndecryptablePasswords",
            ),
        );
        assert_eq!(
            s,
            vec![Switch {
                name: "disable-features".into(),
                value: Some(format!(
                    "{},BackForwardCacheSize,UseSCContentSharingPicker,\
                     SCContentSharingPickerAnySource,SkipUndecryptablePasswords",
                    DISABLED_FEATURES.join(",")
                ))
            }]
        );
    }

    #[test]
    fn browser_merges_disabled_features_from_the_environment() {
        let s = for_browser(
            Vec::new(),
            parse("--show-fps-counter --disable-features=Foo,MacAppCodeSignClone,,Bar"),
        );
        assert_eq!(
            s,
            vec![
                Switch {
                    name: "disable-features".into(),
                    value: Some(format!("{},Foo,Bar", DISABLED_FEATURES.join(",")))
                },
                Switch {
                    name: "enable-features".into(),
                    value: Some(ENABLED_FEATURES.join(","))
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
        let s = for_browser(Vec::new(), Vec::new());
        assert_eq!(with_extensions(s.clone(), &[]), s);
    }

    #[test]
    fn extensions_load_unpacked_past_chromiums_gate() {
        let s = with_extensions(
            for_browser(
                Vec::new(),
                parse("--load-extension=/tmp/mine --show-fps-counter"),
            ),
            &["/p/helper".to_owned()],
        );
        assert_eq!(
            s,
            vec![
                Switch {
                    name: "disable-features".into(),
                    value: Some(format!(
                        "{},DisableLoadExtensionCommandLineSwitch",
                        DISABLED_FEATURES.join(",")
                    ))
                },
                Switch {
                    name: "enable-features".into(),
                    value: Some(ENABLED_FEATURES.join(","))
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
            for_browser(
                Vec::new(),
                parse("--disable-features=DisableLoadExtensionCommandLineSwitch"),
            ),
            &["/p/helper".to_owned()],
        );
        assert_eq!(
            s[0].value.as_deref(),
            Some(
                format!(
                    "{},DisableLoadExtensionCommandLineSwitch",
                    DISABLED_FEATURES.join(",")
                )
                .as_str()
            )
        );
    }

    #[test]
    fn the_cache_size_is_read_from_the_switches() {
        assert_eq!(
            back_forward_cache_size(&for_browser(Vec::new(), Vec::new())),
            2
        );
        let wider = parse("--enable-features=BackForwardCacheSize:cache_size/4");
        assert_eq!(back_forward_cache_size(&for_browser(Vec::new(), wider)), 4);
        let both =
            parse("--enable-features=BackForwardCacheSize:foreground_cache_size/1/cache_size/3");
        assert_eq!(back_forward_cache_size(&both), 3);
        assert_eq!(
            back_forward_cache_size(&parse("--enable-features=BackForwardCacheSize")),
            6
        );
        let off = parse("--disable-features=BackForwardCache");
        assert_eq!(back_forward_cache_size(&for_browser(Vec::new(), off)), 0);
    }

    #[test]
    fn skips_words_that_are_not_switches() {
        assert!(parse("show-fps-counter - -- --=x").is_empty());
        assert!(parse("").is_empty());
    }
}
