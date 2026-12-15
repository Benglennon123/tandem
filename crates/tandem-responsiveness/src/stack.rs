//! What a hung main thread was doing: a stack sample, where it sits, and what to
//! blame. Plain data, so it is tested without a thread to sample.
//!
//! The hang watcher samples the main thread once a ping passes [`crate::HANG`]
//! (see [`crate::sampler`]). Each frame is an image and an offset into it, with a
//! symbol where the image has one. tandem keeps its Rust symbols. Chromium's
//! framework ships without symbols, so its frames keep only the offset, which
//! `atos` can name against a symbols build of the same CEF.

use serde::{Deserialize, Serialize};

/// Chromium's framework, as its image is named.
pub const CHROMIUM_IMAGE: &str = "Chromium Embedded Framework";

/// Frames kept from one sample, innermost first.
pub const MAX_FRAMES: usize = 48;

/// One frame of a stack sample.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Frame {
    /// The image's file name, such as `AppKit` or `tandem`, never its path.
    pub image: String,
    /// The address less the image's load address.
    pub offset: u64,
    /// The nearest symbol, demangled, if the image has one worth keeping.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,
}

/// Where the main thread was while a hang went on.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    /// Idle in the run loop. The main thread was free, but the ping, a Chromium
    /// task, waited, so Chromium's task queue was held up or throttled.
    Waiting,
    /// In tandem's own code.
    Tandem,
    /// In Chromium.
    Chromium,
    /// In macOS's drawing and window frameworks, such as AppKit or Core Animation.
    Appkit,
    /// In another macOS library.
    System,
    /// No sample: the hang ended before the watcher looked, or sampling failed.
    #[default]
    Unsampled,
    /// No sample, and the hang outlasted the watcher's next looks, so the watcher
    /// thread was held up too. The whole app was stopped, by App Nap, memory
    /// pressure or the system, not by its main thread's own work.
    Stalled,
}

impl Place {
    /// Every place, in report order.
    pub const ALL: [Place; 7] = [
        Place::Waiting,
        Place::Tandem,
        Place::Chromium,
        Place::Appkit,
        Place::System,
        Place::Unsampled,
        Place::Stalled,
    ];

    /// The name in files, reports and telemetry.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Place::Waiting => "waiting",
            Place::Tandem => "tandem",
            Place::Chromium => "chromium",
            Place::Appkit => "appkit",
            Place::System => "system",
            Place::Unsampled => "unsampled",
            Place::Stalled => "stalled",
        }
    }
}

/// Libraries that only pass work along, such as the run loop, locks and the
/// Objective-C runtime. A frame in one says little, so the frame that called it
/// decides.
const PLUMBING: [&str; 9] = [
    "libsystem_",
    "libdyld",
    "libobjc",
    "libc++",
    "libdispatch",
    "libxpc",
    "dyld",
    "CoreFoundation",
    "Foundation",
];

/// macOS's drawing and window frameworks.
const APPKIT: [&str; 8] = [
    "AppKit",
    "QuartzCore",
    "SkyLight",
    "CoreGraphics",
    "HIToolbox",
    "UIFoundation",
    "CoreText",
    "Metal",
];

fn is_plumbing(image: &str) -> bool {
    PLUMBING.iter().any(|p| image.starts_with(p))
}

/// Whether the innermost frames show the thread waiting for work in its run loop.
fn waiting(frames: &[Frame]) -> bool {
    let Some(top) = frames.first() else {
        return false;
    };
    let in_wait = top
        .symbol
        .as_deref()
        .is_some_and(|s| s.starts_with("mach_msg"));
    in_wait
        && frames.iter().take(8).any(|f| {
            f.symbol
                .as_deref()
                .is_some_and(|s| s.contains("CFRunLoopServiceMachPort"))
        })
}

/// The innermost frame that is not plumbing, and the place it is in. `own` is
/// tandem's executable name.
fn deciding<'a>(frames: &'a [Frame], own: &str) -> Option<(&'a Frame, Place)> {
    frames.iter().find_map(|f| {
        let place = if f.image == own {
            Place::Tandem
        } else if f.image == CHROMIUM_IMAGE {
            Place::Chromium
        } else if APPKIT.contains(&f.image.as_str()) {
            Place::Appkit
        } else if is_plumbing(&f.image) {
            return None;
        } else {
            Place::System
        };
        Some((f, place))
    })
}

/// Where a sample of the main thread sits. `own` is tandem's executable name.
#[must_use]
pub fn place(frames: &[Frame], own: &str) -> Place {
    if frames.is_empty() {
        return Place::Unsampled;
    }
    if waiting(frames) {
        return Place::Waiting;
    }
    deciding(frames, own).map_or(Place::System, |(_, place)| place)
}

/// What to blame for a hang: in tandem, the innermost function of tandem's own
/// crates, past the standard library and bindings. Elsewhere, the deciding
/// frame's symbol, or its image and offset. None for a wait or no sample.
#[must_use]
pub fn culprit(frames: &[Frame], own: &str) -> Option<String> {
    if waiting(frames) {
        return None;
    }
    let (frame, place) = deciding(frames, own)?;
    if place == Place::Tandem {
        let ours = frames.iter().filter(|f| f.image == own).find_map(|f| {
            f.symbol
                .as_deref()
                .filter(|s| s.starts_with("tandem_") || s.starts_with("<tandem_"))
        });
        if let Some(symbol) = ours {
            return Some(symbol.to_owned());
        }
    }
    Some(match &frame.symbol {
        Some(symbol) => symbol.clone(),
        None => format!("{}+{:#x}", frame.image, frame.offset),
    })
}

/// The module part of a culprit, such as `tandem_ui_mac::mac::controller` for a
/// method of a type there: the leading lowercase path segments. None when it is
/// not a Rust path of tandem's.
#[must_use]
pub fn module_of(culprit: &str) -> Option<String> {
    let path = culprit.trim_start_matches('<');
    if !path.starts_with("tandem_") {
        return None;
    }
    let segments: Vec<&str> = path
        .split("::")
        .take_while(|s| {
            !s.is_empty()
                && s.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        })
        .collect();
    (!segments.is_empty()).then(|| segments.join("::"))
}

/// A Rust symbol in the legacy mangling, such as `_ZN3foo3bar17h0123456789abcdefE`,
/// as a path without its hash: `foo::bar`. Anything else comes back as it was.
#[must_use]
pub fn demangle(symbol: &str) -> String {
    let Some(rest) = symbol
        .strip_prefix("__ZN")
        .or_else(|| symbol.strip_prefix("_ZN"))
    else {
        return symbol.to_owned();
    };
    let mut segments: Vec<String> = Vec::new();
    let mut s = rest;
    while s.starts_with(|c: char| c.is_ascii_digit()) {
        let digits = s.chars().take_while(char::is_ascii_digit).count();
        let Ok(len) = s[..digits].parse::<usize>() else {
            return symbol.to_owned();
        };
        let Some(name) = s.get(digits..digits + len) else {
            return symbol.to_owned();
        };
        segments.push(unescape(name));
        s = &s[digits + len..];
    }
    if !s.starts_with('E') || segments.is_empty() {
        return symbol.to_owned();
    }
    let hashed = segments.last().is_some_and(|last| {
        last.len() == 17
            && last.starts_with('h')
            && last[1..].chars().all(|c| c.is_ascii_hexdigit())
    });
    if hashed {
        segments.pop();
    }
    segments.join("::")
}

/// Undoes the legacy mangling's escapes in one path segment.
fn unescape(segment: &str) -> String {
    const ESCAPES: [(&str, &str); 12] = [
        ("$LT$", "<"),
        ("$GT$", ">"),
        ("$RF$", "&"),
        ("$BP$", "*"),
        ("$C$", ","),
        ("$SP$", "@"),
        ("$u20$", " "),
        ("$u27$", "'"),
        ("$u5b$", "["),
        ("$u5d$", "]"),
        ("$u7b$", "{"),
        ("$u7d$", "}"),
    ];
    let mut out = segment
        .strip_prefix("_$")
        .map_or_else(|| segment.to_owned(), |rest| format!("${rest}"));
    for (from, to) in ESCAPES {
        out = out.replace(from, to);
    }
    out.replace("..", "::")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(image: &str, symbol: Option<&str>) -> Frame {
        Frame {
            image: image.to_owned(),
            offset: 0x10,
            symbol: symbol.map(str::to_owned),
        }
    }

    fn idle() -> Vec<Frame> {
        vec![
            f("libsystem_kernel.dylib", Some("mach_msg2_trap")),
            f("libsystem_kernel.dylib", Some("mach_msg2_internal")),
            f("libsystem_kernel.dylib", Some("mach_msg_overwrite")),
            f("libsystem_kernel.dylib", Some("mach_msg")),
            f("CoreFoundation", Some("__CFRunLoopServiceMachPort")),
            f("CoreFoundation", Some("__CFRunLoopRun")),
            f(CHROMIUM_IMAGE, None),
            f("tandem", Some("main")),
        ]
    }

    #[test]
    fn a_thread_waiting_in_its_run_loop_is_waiting() {
        assert_eq!(place(&idle(), "tandem"), Place::Waiting);
        assert_eq!(culprit(&idle(), "tandem"), None);
    }

    #[test]
    fn a_mach_message_outside_the_run_loop_is_not_a_wait() {
        let frames = vec![
            f("libsystem_kernel.dylib", Some("mach_msg2_trap")),
            f("SkyLight", Some("SLSGetWindowLevel")),
            f("AppKit", Some("-[NSWindow level]")),
            f("tandem", Some("main")),
        ];
        assert_eq!(place(&frames, "tandem"), Place::Appkit);
        assert_eq!(
            culprit(&frames, "tandem").as_deref(),
            Some("SLSGetWindowLevel")
        );
    }

    #[test]
    fn the_innermost_frame_past_plumbing_decides() {
        let frames = vec![
            f("libsystem_kernel.dylib", Some("read")),
            f("libsystem_c.dylib", Some("fread")),
            f("tandem", Some("std::fs::read")),
            f("tandem", Some("tandem_history::store::Store::top")),
            f(CHROMIUM_IMAGE, None),
            f("tandem", Some("main")),
        ];
        assert_eq!(place(&frames, "tandem"), Place::Tandem);
        // The blame skips the standard library to tandem's own function.
        assert_eq!(
            culprit(&frames, "tandem").as_deref(),
            Some("tandem_history::store::Store::top")
        );
    }

    #[test]
    fn chromium_frames_are_blamed_by_offset() {
        let frames = vec![
            f("libsystem_malloc.dylib", Some("free")),
            f(CHROMIUM_IMAGE, None),
            f("tandem", Some("main")),
        ];
        assert_eq!(place(&frames, "tandem"), Place::Chromium);
        assert_eq!(
            culprit(&frames, "tandem").as_deref(),
            Some("Chromium Embedded Framework+0x10")
        );
    }

    #[test]
    fn only_plumbing_is_system_and_nothing_is_unsampled() {
        let frames = vec![f("libsystem_kernel.dylib", Some("__psynch_mutexwait"))];
        assert_eq!(place(&frames, "tandem"), Place::System);
        assert_eq!(place(&[], "tandem"), Place::Unsampled);
    }

    #[test]
    fn a_module_is_the_lowercase_path_of_a_tandem_culprit() {
        assert_eq!(
            module_of("tandem_ui_mac::mac::controller::State::render").as_deref(),
            Some("tandem_ui_mac::mac::controller")
        );
        assert_eq!(
            module_of("<tandem_history::store::Store as core::Drop>::drop").as_deref(),
            Some("tandem_history::store")
        );
        assert_eq!(module_of("Chromium Embedded Framework+0x10"), None);
        assert_eq!(module_of("-[NSView layout]"), None);
    }

    #[test]
    fn legacy_rust_symbols_demangle_without_their_hash() {
        assert_eq!(
            demangle("_ZN13tandem_ui_mac3mac10controller5State6render17h0123456789abcdefE"),
            "tandem_ui_mac::mac::controller::State::render"
        );
        assert_eq!(
            demangle(
                "__ZN4core3ptr42drop_in_place$LT$tandem_history..Store$GT$17h0123456789abcdefE"
            ),
            "core::ptr::drop_in_place<tandem_history::Store>"
        );
        assert_eq!(demangle("-[NSView layout]"), "-[NSView layout]");
        assert_eq!(demangle("_ZN3fooX"), "_ZN3fooX");
    }
}
