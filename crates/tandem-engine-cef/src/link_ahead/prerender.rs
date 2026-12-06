//! Prerendering links, an experiment behind `TANDEM_LINK_PRERENDER`.
//!
//! On a CEF built with `prerender-behind-a-switch.patch`, link ahead asks for a
//! prerender of the link once the pointer has rested on it for a while, or on
//! press. Prefetch on a short hover and on press stays as it is. A page whose
//! Content-Security-Policy refuses the inline rule sends the link to the
//! browser process instead, where the patched CEF adds the speculation
//! candidate itself (`SPECULATION_MESSAGE`). See
//! `docs/research/instant-experiments.md`.

/// The switch a CEF with `prerender-behind-a-switch.patch` reads.
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
pub(crate) const SWITCH: &str = "enable-cef-prerender";

/// Extra info key holding the prerender delay, in ms, for a flagged tab.
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
pub(crate) const EXTRA_KEY: &str = "tandem.link_ahead.prerender";

/// Process message the patched CEF reads in the browser process: the link to
/// load ahead, empty to drop it, and whether to prerender it.
#[cfg_attr(not(feature = "cef"), allow(dead_code))]
pub(crate) const SPECULATION_MESSAGE: &str = "cef-speculation";

/// The hover before a prerender for `1` or `hover`, in ms.
const DEFAULT_HOVER_MS: u32 = 120;
/// The longest hover a value may ask for, in ms.
const MAX_HOVER_MS: u32 = 2000;

/// When a link is prerendered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    /// On press only.
    Press,
    /// After the pointer rests this many ms on the link, or on press.
    Hover(u32),
}

impl Mode {
    /// The script's `PRERENDER_MS`: 0 for press only, else the hover.
    pub(crate) fn script_ms(self) -> u32 {
        match self {
            Mode::Press => 0,
            Mode::Hover(ms) => ms,
        }
    }

    /// The mode from the script's `PRERENDER_MS`.
    #[cfg_attr(not(feature = "cef"), allow(dead_code))]
    pub(crate) fn from_script_ms(ms: u32) -> Mode {
        if ms == 0 {
            Mode::Press
        } else {
            Mode::Hover(ms)
        }
    }
}

/// Reads a `TANDEM_LINK_PRERENDER` value. Anything it does not know is off.
pub(crate) fn parse(value: Option<&str>) -> Option<Mode> {
    match value?.trim() {
        "1" | "hover" => Some(Mode::Hover(DEFAULT_HOVER_MS)),
        "press" => Some(Mode::Press),
        other => {
            let ms: u32 = other.strip_prefix("hover:")?.trim().parse().ok()?;
            Some(Mode::Hover(ms.clamp(1, MAX_HOVER_MS)))
        }
    }
}

/// The mode from `TANDEM_LINK_PRERENDER`, or `None` when off.
#[cfg(feature = "cef")]
pub(crate) fn mode() -> Option<Mode> {
    let mode = parse(tandem_core::flags::LINK_PRERENDER.value().as_deref());
    if mode.is_none()
        && let Some(value) = tandem_core::flags::LINK_PRERENDER.value()
    {
        tracing::warn!(%value, "TANDEM_LINK_PRERENDER not understood, prerender off");
    }
    mode
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_parse() {
        assert_eq!(parse(None), None);
        assert_eq!(parse(Some("0")), None);
        assert_eq!(parse(Some("yes")), None);
        assert_eq!(parse(Some("1")), Some(Mode::Hover(120)));
        assert_eq!(parse(Some("hover")), Some(Mode::Hover(120)));
        assert_eq!(parse(Some(" press ")), Some(Mode::Press));
        assert_eq!(parse(Some("hover:80")), Some(Mode::Hover(80)));
        assert_eq!(parse(Some("hover:0")), Some(Mode::Hover(1)));
        assert_eq!(parse(Some("hover:99999")), Some(Mode::Hover(2000)));
        assert_eq!(parse(Some("hover:x")), None);
    }

    #[test]
    fn script_ms_round_trips() {
        for mode in [Mode::Press, Mode::Hover(1), Mode::Hover(150)] {
            assert_eq!(Mode::from_script_ms(mode.script_ms()), mode);
        }
    }
}
