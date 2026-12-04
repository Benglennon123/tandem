//! Checks the app bundle's checked-in Info.plist template, entitlements and update key.
//!
//! macOS kills an app that reaches a privacy-guarded device without a usage string in
//! its Info.plist. Commit aa2d38b fixed one such crash: Google sign-in reached for
//! Bluetooth and the app had no `NSBluetoothAlwaysUsageDescription`. These tests read
//! the source files, not a built bundle, so they run fast and need no CEF.

use std::collections::BTreeSet;
use std::path::PathBuf;

use plist::{Dictionary, Value};

/// Every privacy usage key Chromium on macOS can make the system check, with the
/// entitlement the hardened runtime wants for the same device, if any.
///
/// This is the one list of required keys. Sources:
/// - Google Chrome's shipped `Contents/Resources/en.lproj/InfoPlist.strings`, which holds
///   the Bluetooth (always and peripheral), camera, microphone, audio capture, location,
///   local network and web browser passkey keys.
/// - Chrome's signing entitlements (`codesign -d --entitlements -`), which pair the
///   devices with `com.apple.security.device.*` and `personal-information.location`.
/// - `NSLocationWhenInUseUsageDescription` is not in Chrome's list. Core Location reads
///   it on newer macOS alongside the older `NSLocationUsageDescription`, so we keep both.
///
/// CEF links nothing for contacts, photos, calendars or speech recognition, so those keys
/// are not required.
const REQUIRED: &[(&str, Option<&str>)] = &[
    (
        "NSBluetoothAlwaysUsageDescription",
        Some("com.apple.security.device.bluetooth"),
    ),
    ("NSBluetoothPeripheralUsageDescription", None),
    (
        "NSCameraUsageDescription",
        Some("com.apple.security.device.camera"),
    ),
    (
        "NSMicrophoneUsageDescription",
        Some("com.apple.security.device.audio-input"),
    ),
    ("NSAudioCaptureUsageDescription", None),
    (
        "NSLocationUsageDescription",
        Some("com.apple.security.personal-information.location"),
    ),
    (
        "NSLocationWhenInUseUsageDescription",
        Some("com.apple.security.personal-information.location"),
    ),
    ("NSLocalNetworkUsageDescription", None),
    ("NSWebBrowserPublicKeyCredentialUsageDescription", None),
];

/// The longest usage copy we allow. macOS shows it in a small alert.
const MAX_COPY_LEN: usize = 90;

fn bundle_file(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("bundle")
        .join(name)
}

fn read_dict(name: &str) -> Dictionary {
    let path = bundle_file(name);
    match Value::from_file(&path) {
        Ok(Value::Dictionary(dict)) => dict,
        Ok(other) => panic!("{} is not a dictionary: {other:?}", path.display()),
        Err(err) => panic!("cannot parse {}: {err}", path.display()),
    }
}

fn bundle_script() -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../scripts/release/bundle-shell-macos.sh");
    std::fs::read_to_string(&path)
        .unwrap_or_else(|err| panic!("cannot read {}: {err}", path.display()))
}

#[test]
fn every_privacy_key_has_copy() {
    let plist = read_dict("Info.plist");
    let mut missing = Vec::new();
    for (key, _) in REQUIRED {
        match plist.get(key).and_then(Value::as_string) {
            Some(copy) if !copy.trim().is_empty() => {}
            _ => missing.push(*key),
        }
    }
    assert!(
        missing.is_empty(),
        "Info.plist needs non-empty copy for {missing:?}. macOS kills the app without it."
    );
}

#[test]
fn every_usage_key_in_the_plist_is_known() {
    let plist = read_dict("Info.plist");
    let known: BTreeSet<&str> = REQUIRED.iter().map(|(key, _)| *key).collect();
    let unknown: Vec<&String> = plist
        .keys()
        .filter(|key| key.ends_with("UsageDescription") && !known.contains(key.as_str()))
        .collect();
    assert!(
        unknown.is_empty(),
        "add {unknown:?} to REQUIRED so the test guards it"
    );
}

#[test]
fn usage_copy_follows_the_brand_voice() {
    let plist = read_dict("Info.plist");
    for (key, _) in REQUIRED {
        let Some(copy) = plist.get(key).and_then(Value::as_string) else {
            continue;
        };
        let first = copy.chars().next().unwrap_or(' ');
        assert!(
            first.is_uppercase(),
            "{key}: start with a capital: {copy:?}"
        );
        assert!(copy.ends_with('.'), "{key}: end with a full stop: {copy:?}");
        assert!(!copy.contains('!'), "{key}: no exclamation marks: {copy:?}");
        assert!(
            copy.is_ascii(),
            "{key}: plain text only, no emoji: {copy:?}"
        );
        assert!(
            copy.len() <= MAX_COPY_LEN,
            "{key}: keep it under {MAX_COPY_LEN} characters: {copy:?}"
        );
        // Sentence case: no capital after the first word, save "I".
        let shouting: Vec<&str> = copy
            .split_whitespace()
            .skip(1)
            .filter(|word| *word != "I" && word.starts_with(|c: char| c.is_uppercase()))
            .collect();
        assert!(
            shouting.is_empty(),
            "{key}: use sentence case, found {shouting:?}"
        );
    }
}

#[test]
fn entitlements_match_the_devices() {
    let entitlements = read_dict("tandem-shell.entitlements");
    let missing: BTreeSet<&str> = REQUIRED
        .iter()
        .filter_map(|(_, entitlement)| *entitlement)
        .filter(|entitlement| {
            entitlements.get(entitlement).and_then(Value::as_boolean) != Some(true)
        })
        .collect();
    assert!(
        missing.is_empty(),
        "the hardened runtime refuses these devices without {missing:?}"
    );
}

#[test]
fn the_bundle_script_uses_these_files() {
    let script = bundle_script();
    assert!(
        script.contains("apps/tandem-shell/bundle/Info.plist"),
        "bundle-shell-macos.sh must copy the Info.plist template"
    );
    assert!(
        script.contains("apps/tandem-shell/bundle/tandem-shell.entitlements"),
        "bundle-shell-macos.sh must sign with the checked-in entitlements"
    );
    assert!(
        !script.contains("UsageDescription"),
        "usage strings belong in apps/tandem-shell/bundle/Info.plist, not the script"
    );
}

#[test]
fn the_bundle_script_fills_every_placeholder() {
    let template = std::fs::read_to_string(bundle_file("Info.plist"))
        .unwrap_or_else(|err| panic!("cannot read Info.plist: {err}"));
    let script = bundle_script();
    let mut placeholders = BTreeSet::new();
    let mut rest = template.as_str();
    while let Some(start) = rest.find('@') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('@') else { break };
        let name = &after[..end];
        if !name.is_empty() && name.chars().all(|c| c.is_ascii_uppercase() || c == '_') {
            placeholders.insert(format!("@{name}@"));
            rest = &after[end + 1..];
        } else {
            rest = after;
        }
    }
    assert!(!placeholders.is_empty(), "the template has no placeholders");
    for placeholder in &placeholders {
        assert!(
            script.contains(&format!("s|{placeholder}|")),
            "bundle-shell-macos.sh never fills {placeholder}"
        );
    }
}

fn sign_script() -> String {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scripts/release/sign-macos.sh");
    std::fs::read_to_string(&path)
        .unwrap_or_else(|err| panic!("cannot read {}: {err}", path.display()))
}

/// The runtime exceptions in an entitlements file, by key.
fn runtime_exceptions(name: &str) -> BTreeSet<String> {
    read_dict(name)
        .iter()
        .filter(|(key, value)| {
            key.starts_with("com.apple.security.cs.") && value.as_boolean() == Some(true)
        })
        .map(|(key, _)| key.clone())
        .collect()
}

#[test]
fn helpers_get_only_the_runtime_exceptions_they_need() {
    // ADR 0053: renderers JIT and load only our code. The plain helper also hosts the
    // Google-signed Widevine CDM. No process needs unsigned executable memory.
    let jit = "com.apple.security.cs.allow-jit".to_string();
    let no_validation = "com.apple.security.cs.disable-library-validation".to_string();
    assert_eq!(
        runtime_exceptions("helper-renderer.entitlements"),
        BTreeSet::from([jit.clone()])
    );
    assert_eq!(
        runtime_exceptions("helper.entitlements"),
        BTreeSet::from([jit, no_validation])
    );
    assert!(
        runtime_exceptions("tandem-shell.entitlements").is_empty(),
        "the sign script adds allow-jit to the app. Library validation stays on there"
    );
}

#[test]
fn the_sign_script_uses_these_files() {
    let script = sign_script();
    for file in [
        "tandem-shell.entitlements",
        "helper.entitlements",
        "helper-renderer.entitlements",
    ] {
        assert!(script.contains(file), "sign-macos.sh must sign with {file}");
    }
    for key in [
        "allow-unsigned-executable-memory",
        "disable-library-validation",
    ] {
        assert!(
            !script.contains(key),
            "sign-macos.sh must not add {key} itself. Keep it in a checked-in file with its reason"
        );
    }
}

/// Copies out there trust only this key. A lost or changed file would ship builds that
/// take no updates, or reject every update signed by the key in the keychain.
#[test]
fn the_update_public_key_is_an_ed25519_key() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("sparkle-public-key");
    let key = std::fs::read_to_string(&path).expect("read sparkle-public-key");
    let key = key.trim();
    // 32 bytes in base64 is 43 characters and one `=` of padding.
    assert_eq!(key.len(), 44, "{key:?} is not a base64 Ed25519 public key");
    assert!(
        key.ends_with('=') && !key.ends_with("=="),
        "{key:?} has the wrong padding"
    );
    assert!(
        key[..43]
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '/'),
        "{key:?} is not base64"
    );
}
