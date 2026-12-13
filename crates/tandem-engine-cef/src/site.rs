//! Plain logic behind dialogs and permission prompts: CEF permission bits to
//! [`SitePermission`]s, and the copy the human reads. No CEF types, so it is tested
//! in every build.
#![cfg_attr(
    not(all(feature = "cef", target_os = "macos")),
    allow(dead_code, unreachable_pub)
)]

use tandem_core::SitePermission;
use url::Url;

/// `cef_media_access_permission_types_t` bits.
pub(crate) mod media {
    /// Microphone.
    pub(crate) const AUDIO: u32 = 1 << 0;
    /// Camera.
    pub(crate) const VIDEO: u32 = 1 << 1;
    /// A captured screen, window or tab.
    pub(crate) const DESKTOP_VIDEO: u32 = 1 << 3;
}

/// `cef_permission_request_types_t` bits tandem asks the human about.
pub(crate) mod request {
    /// Camera stream.
    pub(crate) const CAMERA: u32 = 1 << 2;
    /// Clipboard read.
    pub(crate) const CLIPBOARD: u32 = 1 << 4;
    /// Geolocation.
    pub(crate) const GEOLOCATION: u32 = 1 << 8;
    /// Microphone stream.
    pub(crate) const MICROPHONE: u32 = 1 << 12;
    /// Notifications.
    pub(crate) const NOTIFICATIONS: u32 = 1 << 15;
    /// Local network access, the older single bit for local and loopback.
    pub(crate) const LOCAL_NETWORK_ACCESS: u32 = 1 << 25;
    /// Devices on the local network.
    pub(crate) const LOCAL_NETWORK: u32 = 1 << 26;
    /// Apps on this device, through loopback addresses.
    pub(crate) const LOOPBACK_NETWORK: u32 = 1 << 27;
}

/// Splits media access bits into permissions, each with the bits it grants.
/// Unknown bits are dropped, and so is screen audio.
///
/// Screen audio is the whole system's output, the call's own included, so
/// granting it with a share echoes the other side's voice back to them.
/// Chrome on macOS shares no system audio by default either. A screen share
/// still goes ahead without it.
#[must_use]
pub(crate) fn media_permissions(bits: u32) -> Vec<(SitePermission, u32)> {
    let mut out = Vec::new();
    if bits & media::VIDEO != 0 {
        out.push((SitePermission::Camera, media::VIDEO));
    }
    if bits & media::AUDIO != 0 {
        out.push((SitePermission::Microphone, media::AUDIO));
    }
    if bits & media::DESKTOP_VIDEO != 0 {
        out.push((SitePermission::ScreenShare, media::DESKTOP_VIDEO));
    }
    out
}

/// The permissions in a prompt's request bits, and any bits tandem does not handle.
#[must_use]
pub(crate) fn prompt_permissions(bits: u32) -> (Vec<SitePermission>, u32) {
    let known = [
        (request::CAMERA, SitePermission::Camera),
        (request::MICROPHONE, SitePermission::Microphone),
        (request::GEOLOCATION, SitePermission::Location),
        (request::NOTIFICATIONS, SitePermission::Notifications),
        (request::CLIPBOARD, SitePermission::Clipboard),
        (request::LOCAL_NETWORK_ACCESS, SitePermission::LocalNetwork),
        (request::LOCAL_NETWORK, SitePermission::LocalNetwork),
        (request::LOOPBACK_NETWORK, SitePermission::LocalNetwork),
    ];
    let mut rest = bits;
    let mut out = Vec::new();
    for (bit, permission) in known {
        if bits & bit != 0 {
            out.push(permission);
            rest &= !bit;
        }
    }
    out.sort();
    out.dedup();
    (out, rest)
}

/// How a site is named to the human: its host, such as `meet.google.com`.
#[must_use]
pub(crate) fn display_host(url: &str) -> String {
    Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
        .filter(|h| !h.is_empty())
        .unwrap_or_else(|| "This page".to_owned())
}

/// What a site wants, as the end of "meet.google.com wants to ...".
fn wants(permissions: &[SitePermission]) -> String {
    let camera = permissions.contains(&SitePermission::Camera);
    let mic = permissions.contains(&SitePermission::Microphone);
    let mut parts = Vec::new();
    match (camera, mic) {
        (true, true) => parts.push("use your camera and microphone"),
        (true, false) => parts.push("use your camera"),
        (false, true) => parts.push("use your microphone"),
        (false, false) => {}
    }
    for permission in permissions {
        parts.push(match permission {
            SitePermission::Camera | SitePermission::Microphone => continue,
            SitePermission::ScreenShare => "share your screen",
            SitePermission::Location => "know your location",
            SitePermission::LocalNetwork => "connect to apps and devices on your local network",
            SitePermission::Notifications => "show notifications",
            SitePermission::Clipboard => "see what you copy",
            SitePermission::AgentScripts => "run an agent's scripts",
            SitePermission::Ads => "show ads",
        });
    }
    match parts.as_slice() {
        [] => "use a feature of this device".to_owned(),
        [one] => (*one).to_owned(),
        [init @ .., last] => format!("{} and {last}", init.join(", ")),
    }
}

/// The prompt title for a permission request: "meet.google.com wants to use your camera".
#[must_use]
pub(crate) fn permission_title(host: &str, permissions: &[SitePermission]) -> String {
    format!("{host} wants to {}", wants(permissions))
}

/// A JavaScript dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Dialog {
    /// `alert()`.
    Alert {
        /// The page's message.
        message: String,
    },
    /// `confirm()`.
    Confirm {
        /// The page's message.
        message: String,
    },
    /// `prompt()`.
    Prompt {
        /// The page's message.
        message: String,
        /// Text the field starts with.
        default_text: String,
    },
    /// `onbeforeunload`: the page has unsaved changes.
    BeforeUnload {
        /// The human is reloading, not leaving.
        is_reload: bool,
    },
}

/// One text field on a prompt.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Field {
    /// Grey text shown while the field is empty.
    pub placeholder: String,
    /// Text the field starts with.
    pub initial: String,
    /// Hides what is typed, for passwords.
    pub secret: bool,
}

impl Field {
    /// A plain field that starts with `initial`.
    #[must_use]
    pub(crate) fn text(initial: &str) -> Self {
        Self {
            initial: initial.to_owned(),
            ..Self::default()
        }
    }
}

/// One row of a prompt, chosen as its answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// The main line, such as an account's name.
    pub name: String,
    /// The line under it, such as the account's email. May be empty.
    pub detail: String,
    /// A picture beside it, such as the account's profile picture, as image bytes.
    pub picture: Option<std::sync::Arc<[u8]>>,
    /// A way to more choices, such as "Use another account", rather than a choice.
    pub more: bool,
}

/// What the human sees for a prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Copy {
    /// One line, in the title style.
    pub title: String,
    /// Body text. May be empty.
    pub message: String,
    /// Text fields, in order. `prompt()` has one, a login two, most prompts none.
    pub fields: Vec<Field>,
    /// The button that accepts.
    pub accept: String,
    /// The button that declines, if there is a choice.
    pub decline: Option<String>,
    /// The short line an agent sees while its tab waits on the human.
    pub reason: String,
}

impl Dialog {
    /// The copy for this dialog from `host`.
    #[must_use]
    pub(crate) fn copy(&self, host: &str) -> Copy {
        let says = format!("{host} says");
        let ok_cancel = |message: &str, fields| Copy {
            title: says.clone(),
            message: message.to_owned(),
            fields,
            accept: "OK".to_owned(),
            decline: Some("Cancel".to_owned()),
            reason: format!("{host} opened a dialog"),
        };
        match self {
            Self::Alert { message } => Copy {
                decline: None,
                ..ok_cancel(message, Vec::new())
            },
            Self::Confirm { message } => ok_cancel(message, Vec::new()),
            Self::Prompt {
                message,
                default_text,
            } => ok_cancel(message, vec![Field::text(default_text)]),
            Self::BeforeUnload { is_reload } => {
                let (title, accept) = if *is_reload {
                    ("Reload site?", "Reload")
                } else {
                    ("Leave site?", "Leave")
                };
                Copy {
                    title: title.to_owned(),
                    message: "Changes you made may not be saved.".to_owned(),
                    fields: Vec::new(),
                    accept: accept.to_owned(),
                    decline: Some("Cancel".to_owned()),
                    reason: format!("{host} asks before leaving the page"),
                }
            }
        }
    }
}

/// The copy for a permission request from `host`.
#[must_use]
pub(crate) fn permission_copy(host: &str, permissions: &[SitePermission]) -> Copy {
    let title = permission_title(host, permissions);
    Copy {
        reason: title.clone(),
        title,
        message: String::new(),
        fields: Vec::new(),
        accept: "Allow".to_owned(),
        decline: Some("Don't allow".to_owned()),
    }
}

/// The note an agent reads when its page asks the human for `permissions`. The tab
/// stays with the agent: the prompt waits for the human, who alone can allow it.
#[must_use]
pub(crate) fn permission_note(host: &str, permissions: &[SitePermission]) -> String {
    format!(
        "{}. The prompt waits for the human and the page keeps running. \
         Call requestHuman if the task needs it",
        permission_title(host, permissions)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use SitePermission::*;

    /// Audio of a captured screen or tab, which tandem never grants.
    const DESKTOP_AUDIO: u32 = 1 << 2;

    #[test]
    fn media_bits_map_to_permissions() {
        assert_eq!(
            media_permissions(media::AUDIO | media::VIDEO),
            [(Camera, media::VIDEO), (Microphone, media::AUDIO)]
        );
        assert_eq!(
            media_permissions(media::DESKTOP_VIDEO | DESKTOP_AUDIO | 1 << 9),
            [(ScreenShare, media::DESKTOP_VIDEO)]
        );
        assert!(media_permissions(DESKTOP_AUDIO).is_empty());
        assert!(media_permissions(0).is_empty());
    }

    #[test]
    fn prompt_bits_keep_unknown_ones_apart() {
        let (perms, rest) = prompt_permissions(request::GEOLOCATION | request::NOTIFICATIONS);
        assert_eq!(perms, [Location, Notifications]);
        assert_eq!(rest, 0);
        // MIDI sysex: not something tandem asks about.
        let (perms, rest) = prompt_permissions(request::CLIPBOARD | 1 << 13);
        assert_eq!(perms, [Clipboard]);
        assert_eq!(rest, 1 << 13);
    }

    #[test]
    fn local_and_loopback_bits_ask_once() {
        // Okta FastPass probes Okta Verify on loopback ports.
        let (perms, rest) = prompt_permissions(request::LOOPBACK_NETWORK);
        assert_eq!(perms, [LocalNetwork]);
        assert_eq!(rest, 0);
        let bits =
            request::LOCAL_NETWORK_ACCESS | request::LOCAL_NETWORK | request::LOOPBACK_NETWORK;
        assert_eq!(prompt_permissions(bits), (vec![LocalNetwork], 0));
        assert_eq!(
            permission_title("okta.okta.com", &[LocalNetwork]),
            "okta.okta.com wants to connect to apps and devices on your local network"
        );
    }

    #[test]
    fn titles_read_as_one_sentence() {
        let host = "meet.google.com";
        assert_eq!(
            permission_title(host, &[Camera]),
            "meet.google.com wants to use your camera"
        );
        assert_eq!(
            permission_title(host, &[Camera, Microphone]),
            "meet.google.com wants to use your camera and microphone"
        );
        assert_eq!(
            permission_title(host, &[Microphone, Location, Notifications]),
            "meet.google.com wants to use your microphone, know your location and show notifications"
        );
    }

    #[test]
    fn hosts_fall_back_for_pages_without_one() {
        assert_eq!(display_host("https://meet.google.com/x"), "meet.google.com");
        assert_eq!(display_host("http://localhost:8080"), "localhost");
        assert_eq!(display_host("data:text/html,hi"), "This page");
        assert_eq!(display_host(""), "This page");
    }

    #[test]
    fn dialog_copy() {
        let alert = Dialog::Alert {
            message: "Saved".to_owned(),
        }
        .copy("a.example");
        assert_eq!(alert.title, "a.example says");
        assert_eq!(alert.decline, None);
        let prompt = Dialog::Prompt {
            message: "Name?".to_owned(),
            default_text: "Ada".to_owned(),
        }
        .copy("a.example");
        assert_eq!(prompt.fields, [Field::text("Ada")]);
        let leave = Dialog::BeforeUnload { is_reload: false }.copy("a.example");
        assert_eq!(leave.title, "Leave site?");
        assert_eq!(leave.accept, "Leave");
        // Copy is calm: no exclamation marks anywhere.
        for copy in [
            alert,
            prompt,
            leave,
            permission_copy("a.example", &[Camera]),
        ] {
            assert!(!format!("{copy:?}").contains('!'));
        }
    }

    #[test]
    fn a_permission_note_names_the_ask_and_the_way_to_the_human() {
        assert_eq!(
            permission_note("app.zoom.us", &[Notifications]),
            "app.zoom.us wants to show notifications. The prompt waits for the human \
             and the page keeps running. Call requestHuman if the task needs it"
        );
    }
}
