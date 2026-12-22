//! Brand tokens from `docs/brand.md`, as plain data.
//!
//! Colors, type, space, radii, the floating shadow and motion live here so
//! every view reads the same numbers. This module is platform independent: the
//! geometry in [`crate::model::layout`] uses it on every platform, and the AppKit
//! layer turns colors and type into `NSColor` and `NSFont`.
//!
//! Change a value in `docs/brand.md` first, then here.

/// An sRGB color, one byte per channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb {
    /// Red.
    pub r: u8,
    /// Green.
    pub g: u8,
    /// Blue.
    pub b: u8,
}

impl Rgb {
    /// A color from a `0xRRGGBB` hex value, as written in the brand guide.
    #[must_use]
    pub const fn hex(value: u32) -> Self {
        Self {
            r: ((value >> 16) & 0xFF) as u8,
            g: ((value >> 8) & 0xFF) as u8,
            b: (value & 0xFF) as u8,
        }
    }

    /// The color as opaque `0xAARRGGBB`, the form CEF takes for a browser background.
    #[must_use]
    pub const fn argb(self) -> u32 {
        0xFF00_0000 | (self.r as u32) << 16 | (self.g as u32) << 8 | self.b as u32
    }

    /// The channels as fractions from 0 to 1, for AppKit and Core Graphics.
    #[must_use]
    pub fn unit(self) -> (f64, f64, f64) {
        (
            f64::from(self.r) / 255.0,
            f64::from(self.g) / 255.0,
            f64::from(self.b) / 255.0,
        )
    }

    /// The WCAG contrast ratio against `other`, from 1 to 21.
    #[must_use]
    pub fn contrast(self, other: Self) -> f64 {
        let (a, b) = (self.luminance(), other.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// The WCAG relative luminance.
    fn luminance(self) -> f64 {
        let lin = |v: f64| {
            if v <= 0.040_45 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        let (r, g, b) = self.unit();
        0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
    }
}

/// A color with a value for Paper (light) and one for Ink (dark).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pair {
    /// The Paper value.
    pub light: Rgb,
    /// The Ink value.
    pub dark: Rgb,
}

impl Pair {
    /// The value for an appearance.
    #[must_use]
    pub const fn pick(self, dark: bool) -> Rgb {
        if dark { self.dark } else { self.light }
    }
}

const fn pair(light: u32, dark: u32) -> Pair {
    Pair {
        light: Rgb::hex(light),
        dark: Rgb::hex(dark),
    }
}

/// Every named color in the brand guide.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Color {
    /// Window and sidebar background.
    Paper,
    /// Window and sidebar background of a private window. A shade deeper than paper.
    PrivatePaper,
    /// Raised surfaces: command bar, menus, cards, the page sheet, and a page before
    /// it first paints.
    Sheet,
    /// Hover rows and controls. Selected rows are sheet.
    Wash,
    /// Hairlines and dividers.
    Rule,
    /// Primary text and icons.
    Ink,
    /// Secondary text.
    Ink2,
    /// Placeholders, disabled, hints.
    Ink3,
    /// The agent accent. Only for agent activity.
    Accent,
    /// An agent is waiting for you.
    NeedsYou,
    /// Errors and destructive actions.
    Danger,
}

impl Color {
    /// The light and dark values.
    #[must_use]
    pub const fn pair(self) -> Pair {
        match self {
            Self::Paper => pair(0xF4F1EA, 0x1A1917),
            Self::PrivatePaper => pair(0xE6E1D6, 0x121110),
            Self::Sheet => pair(0xFBFAF6, 0x2B2A26),
            Self::Wash => pair(0xECE8DF, 0x252420),
            Self::Rule => pair(0xE2DDD2, 0x3A3833),
            Self::Ink => pair(0x22201C, 0xF2EEE6),
            Self::Ink2 => pair(0x6B665D, 0xB4AFA5),
            Self::Ink3 => pair(0x857F74, 0x7E786F),
            Self::Accent => AGENT_ACCENT.pair(),
            Self::NeedsYou => pair(0x95610F, 0xF6B95A),
            Self::Danger => pair(0xB4443A, 0xF59A90),
        }
    }

    /// The values with Increase Contrast on. The quiet tokens step up. The rest
    /// keep [`Color::pair`].
    #[must_use]
    pub const fn contrast_pair(self) -> Pair {
        match self {
            Self::Ink2 => pair(0x4A463F, 0xD6D1C7),
            Self::Ink3 => pair(0x5C574F, 0xABA59A),
            Self::Rule => pair(0x8F897D, 0x7A766E),
            other => other.pair(),
        }
    }

    /// The values for the current contrast setting.
    #[must_use]
    pub const fn pair_for(self, increase_contrast: bool) -> Pair {
        if increase_contrast {
            self.contrast_pair()
        } else {
            self.pair()
        }
    }
}

/// The five agent accents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Accent {
    /// The default.
    InkBlue,
    /// A warm grey.
    Graphite,
    /// Green.
    Moss,
    /// Terracotta.
    Clay,
    /// Purple.
    Plum,
}

impl Accent {
    /// Every accent, in the order the guide lists them.
    pub const ALL: [Self; 5] = [
        Self::InkBlue,
        Self::Graphite,
        Self::Moss,
        Self::Clay,
        Self::Plum,
    ];

    /// The light and dark values.
    #[must_use]
    pub const fn pair(self) -> Pair {
        match self {
            Self::InkBlue => pair(0x3A5BB8, 0xA4B9FF),
            Self::Graphite => pair(0x55524C, 0xC8C3B9),
            Self::Moss => pair(0x44703F, 0xA3D69B),
            Self::Clay => pair(0x9E5233, 0xF4A783),
            Self::Plum => pair(0x7A4E8C, 0xD6A9EC),
        }
    }
}

/// The default agent accent. The human can pick another in Settings, which
/// `mac::style` applies at draw time.
pub const AGENT_ACCENT: Accent = Accent::InkBlue;

/// A font weight from the type scale. The guide allows two in one view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Weight {
    /// 400.
    Regular,
    /// 500.
    Medium,
}

/// Which family a piece of text uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Face {
    /// Geist, else the system UI font. All interface text.
    Ui,
    /// Geist Mono, else SF Mono. The agent's voice.
    Mono,
    /// Newsreader, else Georgia. Only for onboarding and empty states.
    Display,
}

/// One step of the type scale.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TypeStyle {
    /// Point size.
    pub size: f64,
    /// Line height in points.
    pub line: f64,
    /// Weight.
    pub weight: Weight,
}

/// The type scale.
pub mod text {
    use super::{TypeStyle, Weight};

    /// Group headers, badges, shortcuts.
    pub const CAPTION: TypeStyle = TypeStyle {
        size: 11.0,
        line: 14.0,
        weight: Weight::Medium,
    };
    /// Secondary labels, hints.
    pub const SMALL: TypeStyle = TypeStyle {
        size: 12.0,
        line: 16.0,
        weight: Weight::Regular,
    };
    /// Tab titles, menus, most UI text.
    pub const BODY: TypeStyle = TypeStyle {
        size: 13.0,
        line: 18.0,
        weight: Weight::Regular,
    };
    /// Panel titles, command bar input.
    pub const TITLE: TypeStyle = TypeStyle {
        size: 15.0,
        line: 20.0,
        weight: Weight::Medium,
    };
    /// Settings sections.
    pub const HEADING: TypeStyle = TypeStyle {
        size: 20.0,
        line: 26.0,
        weight: Weight::Medium,
    };
    /// An agent's name at the top of its panel. Serif.
    pub const NAME: TypeStyle = TypeStyle {
        size: 22.0,
        line: 28.0,
        weight: Weight::Regular,
    };
    /// Onboarding and empty states, in the serif.
    pub const DISPLAY: TypeStyle = TypeStyle {
        size: 32.0,
        line: 38.0,
        weight: Weight::Regular,
    };
    /// The first-run welcome's titles, in the serif. Only there.
    pub const HERO: TypeStyle = TypeStyle {
        size: 44.0,
        line: 50.0,
        weight: Weight::Regular,
    };
}

/// The 4 pt spacing grid.
pub mod space {
    /// 4 pt.
    pub const S4: f64 = 4.0;
    /// 8 pt.
    pub const S8: f64 = 8.0;
    /// 12 pt.
    pub const S12: f64 = 12.0;
    /// 16 pt.
    pub const S16: f64 = 16.0;
    /// 24 pt.
    pub const S24: f64 = 24.0;
    /// 32 pt.
    pub const S32: f64 = 32.0;
    /// 48 pt.
    pub const S48: f64 = 48.0;
}

/// Corner radii.
pub mod radius {
    /// Controls and pills.
    pub const CONTROL: f64 = 6.0;
    /// Rows and cards.
    pub const ROW: f64 = 10.0;
    /// The page sheet and floating panels.
    pub const SHEET: f64 = 14.0;
}

/// Hairline width, in points.
pub const HAIRLINE: f64 = 1.0;

/// The one shadow, for floating surfaces in Paper: `0 8 24 rgba(34, 32, 28, 0.08)`.
/// Ink uses a `rule` hairline instead.
pub mod shadow {
    use super::Rgb;

    /// Downward offset.
    pub const Y: f64 = 8.0;
    /// Blur, as in CSS. Core Animation's shadow radius is about half of this.
    pub const BLUR: f64 = 24.0;
    /// Shadow color: Paper ink.
    pub const COLOR: Rgb = Rgb::hex(0x22201C);
    /// Shadow opacity.
    pub const OPACITY: f64 = 0.08;
}

/// Motion durations, in seconds.
pub mod motion {
    /// Fades, hover, small state changes.
    pub const FAST: f64 = 0.12;
    /// Rows, pills, menus.
    pub const BASE: f64 = 0.2;
    /// The quickest a thrown space comes to rest.
    pub const SETTLE: f64 = 0.16;
    /// Shortest layout change: peek, sidebar collapse, space switching.
    pub const LAYOUT_MIN: f64 = 0.24;
    /// Longest layout change: page fullscreen.
    pub const LAYOUT_MAX: f64 = 0.38;
    /// One full breath of the agent working dot.
    pub const BREATHE: f64 = 2.4;

    /// A timing curve, as cubic Bezier control points `(x1, y1, x2, y2)`.
    ///
    /// Neither curve overshoots, so nothing bounces.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Ease {
        /// Things that enter: quick to respond, slow to settle.
        Out,
        /// Things that leave: gather speed, then go.
        In,
    }

    impl Ease {
        /// The curve's control points.
        #[must_use]
        pub const fn points(self) -> (f32, f32, f32, f32) {
            match self {
                Self::Out => (0.2, 0.9, 0.3, 1.0),
                Self::In => (0.3, 0.0, 0.8, 0.15),
            }
        }

        /// How fast the curve sets off, against an even pace: its slope at the
        /// start. A slide that starts at a given speed takes this many times as
        /// long as that speed would need for the distance.
        #[must_use]
        pub fn start_slope(self) -> f64 {
            let (x1, y1, _, _) = self.points();
            f64::from(y1) / f64::from(x1)
        }

        /// The curve for a layout change: ease in when something that was shown
        /// goes away, ease out otherwise.
        #[must_use]
        pub const fn for_change(was_shown: bool, shown: bool) -> Self {
            if was_shown && !shown {
                Self::In
            } else {
                Self::Out
            }
        }
    }
}

/// Split view: a tab dragged onto the page.
pub mod split {
    /// `split-pane-min`: the narrowest pane a dropped tab may make.
    pub const PANE_MIN: f64 = 320.0;
    /// `split-reach`: how far past the sidebar a dragged tab leaves the list.
    pub const REACH: f64 = 24.0;
    /// `split-edge`: how much of the page's width at each side opens a pane.
    pub const EDGE: f64 = 0.25;
    /// `split-slack`: how far past its side a held tab keeps the pane open.
    pub const SLACK: f64 = 24.0;
    /// `split-card`: width and height of a held tab once it is out of the list.
    pub const CARD: (f64, f64) = (168.0, 112.0);
}

/// The card beside a tab row the pointer rests on.
pub mod tab_card {
    /// `tab-card-width`.
    pub const WIDTH: f64 = 248.0;
    /// `tab-card-icon`: side of the site icon.
    pub const ICON: f64 = 20.0;
    /// `tab-card-button`: height of a button, its icon over its word.
    pub const BUTTON: f64 = 48.0;
    /// `tab-card-delay`: how long the pointer rests on a row first, in seconds.
    pub const DELAY: f64 = 0.8;
    /// `tab-card-leave`: how long the card waits for a pointer heading its way.
    pub const LEAVE: f64 = 0.16;
    /// How far along a move must go, per point across, to head for the card.
    pub const AIM: f64 = 0.5;
}

/// The S-curve that carries the active tab into the page, `tab-slope`.
pub mod tab_slope {
    /// How far from the page the tab starts to widen.
    pub const RUN: f64 = 34.0;
    /// How far above and below the tab it has widened where it meets the page.
    pub const RISE: f64 = 12.0;
    /// How far in from the page the curve holds the tab's own edge.
    pub const LEAVE: f64 = 10.0;
    /// How far from the tab's edge the curve starts to follow the page's.
    pub const MEET: f64 = 2.0;
}

/// Opacity of the page's color over the glass in the active tab, `tab-glass`. The
/// page shows through what is left.
pub const TAB_GLASS: f64 = 0.65;

/// The same over a dark page, `tab-glass-dark`. Light text behind a dark tab stands
/// out more than dark text behind a light one, so less of it shows.
pub const TAB_GLASS_DARK: f64 = 0.8;

/// Opacity of `wash` on an Essentials tile at rest, `tile-rest` in the brand guide.
pub const TILE_REST: f64 = 0.5;

/// Width of the outline on an agent's page sheet.
pub const SHEET_OUTLINE: f64 = 2.0;

/// Width of the `ink` ring on the sidebar item keyboard focus is on, `focus-ring`.
pub const FOCUS_RING: f64 = 2.0;

/// Prompts over a page: JavaScript dialogs and permission requests.
pub mod prompt {
    /// Width of the prompt card.
    pub const WIDTH: f64 = 420.0;
    /// Opacity of the `paper` scrim behind a dialog that blocks the page.
    pub const SCRIM_OPACITY: f64 = 0.72;
}

/// The sign-in chooser: a site asks to sign in with an account the human holds
/// elsewhere, through FedCM.
pub mod sign_in {
    /// `sign-in-width`: the chooser card.
    pub const WIDTH: f64 = 360.0;
    /// `sign-in-row`: an account's row.
    pub const ROW: f64 = 52.0;
    /// `sign-in-avatar`: an account's round picture.
    pub const AVATAR: f64 = 32.0;
    /// `sign-in-icon`: the identity provider's icon beside the title.
    pub const ICON: f64 = 20.0;
    /// `sign-in-close`: the close button.
    pub const CLOSE: f64 = 24.0;
    /// `sign-in-button`: the height of "Continue as".
    pub const BUTTON: f64 = 32.0;
}

/// The Send feedback window.
pub mod feedback {
    /// Height of the message box.
    pub const MESSAGE_HEIGHT: f64 = 140.0;
    /// Width of Cancel and Send.
    pub const BUTTON_WIDTH: f64 = 88.0;
}

/// Glance, a link previewed in a card over the page.
pub mod glance {
    /// Opacity of the `paper` scrim behind the card. Lighter than a prompt's,
    /// so the page that opened it stays in view.
    pub const SCRIM_OPACITY: f64 = 0.45;
}

/// A tab's last frame, shown while its page loads again.
pub mod last_frame {
    /// Opacity of the picture over `sheet` once the live page is late.
    pub const DIM_OPACITY: f64 = 0.8;
}

/// The quick window: a link from another app, in a small window of its own.
pub mod quick {
    /// Width of a new quick window.
    pub const WIDTH: f64 = 960.0;
    /// Height of a new quick window.
    pub const HEIGHT: f64 = 720.0;
    /// Smallest a quick window can be made.
    pub const MIN_WIDTH: f64 = 480.0;
    /// Smallest height a quick window can be made.
    pub const MIN_HEIGHT: f64 = 360.0;
    /// Height of the bar above the page, which holds the traffic lights.
    pub const BAR: f64 = 40.0;
    /// Room kept at the left of the bar for the traffic lights.
    pub const LIGHTS: f64 = 84.0;
    /// Width of the button that makes a link rule, after "Open in".
    pub const RULE: f64 = 24.0;
    /// How far each further quick window steps down and right.
    pub const CASCADE: f64 = 24.0;
}

/// The trail: the agent's steps in its panel.
pub mod trail {
    /// Height of one step.
    pub const ROW: f64 = 30.0;
    /// The most steps shown at once. Older ones scroll.
    pub const MAX_ROWS: usize = 40;
}

/// The progress ring on the downloads button while downloads run.
pub mod download_ring;

/// The agent panel docked beside an agent's page.
pub mod agent_panel {
    /// The open panel's width.
    pub const WIDTH: f64 = 320.0;
    /// The folded panel's width: a rail of icons.
    pub const RAIL: f64 = 52.0;
    /// Between the page sheet and the panel. The desk shows through.
    pub const GAP: f64 = 8.0;
    /// The narrowest the page gets beside the open panel. Narrower, the open
    /// panel floats over the page's edge.
    pub const MIN_PAGE: f64 = 480.0;
    /// Room inside the panel's edges.
    pub const PAD: f64 = 16.0;
    /// "Take over" and "Hand back": the panel's one strong button.
    pub const ACTION: f64 = 36.0;
}

/// The agents page: every agent in one place.
pub mod agents_page;

/// The passwords page in Settings.
pub mod passwords;

/// Settings and the welcome.
pub mod settings {
    /// `import-icon`: a browser's app icon at the start of its import row.
    pub const IMPORT_ICON: f64 = 32.0;
    /// `menu-icon`: a company's icon beside its name in a pop-up menu.
    pub const MENU_ICON: f64 = 16.0;
}

/// Web panels: small web pages docked beside the page.
pub mod web_panel {
    /// The header over the top of a panel's page while the pointer is there:
    /// back, forward, reload, the site, and its dock and close buttons.
    /// `panel-header`, the Glance header's height.
    pub const HEADER: f64 = 40.0;
    /// The strip along a panel's top edge that brings its header in, so the page
    /// keeps every point of the panel the rest of the time. `panel-reveal`.
    pub const REVEAL: f64 = 8.0;
    /// Between the page sheet and a docked panel. The desk shows through.
    pub const GAP: f64 = 8.0;
    /// Between a floating panel and the page sheet's edges. `panel-float-inset`.
    pub const FLOAT_INSET: f64 = 8.0;
    /// The strip along a panel's inner edge that drags its width. `panel-grip`.
    pub const GRIP: f64 = 8.0;
    /// A panel's icon in the sidebar: a toolbar button's target. `panel-icon`.
    pub const ICON: f64 = 28.0;
    /// The favicon inside a panel's icon: the row favicon.
    pub const FAVICON: f64 = 18.0;
}

/// The replay: a short video of an agent's steps, one frame each.
pub mod replay {
    /// How long each step shows, in seconds.
    pub const HOLD: f64 = 0.8;
    /// How long the last step shows, so the video does not end on a cut.
    pub const LAST_HOLD: f64 = 1.6;
    /// The cross-fade between steps, in seconds. Within `fast` to `layout`.
    pub const FADE: f64 = 0.2;
    /// Video frames per second during a fade.
    pub const FPS: u32 = 30;
    /// The widest the video gets, in pixels.
    pub const MAX_WIDTH: u32 = 1280;
    /// Height of the caption band under each frame, in video pixels.
    pub const BAND: f64 = 56.0;
    /// Caption type size in video pixels. Mono, the agent's voice.
    pub const CAPTION_SIZE: f64 = 20.0;
    /// Stroke of the mark, in video pixels. The agent outline, at video scale.
    pub const MARK_STROKE: f64 = 4.0;
    /// Room around a box mark, so it does not cover the field's edge.
    pub const MARK_PAD: f64 = 4.0;
    /// Height of the card's header, which says "Replay" and "Close".
    pub const HEADER: f64 = 28.0;
    /// Room between the page sheet's edge and the card.
    pub const INSET: f64 = 32.0;
    /// Opacity of the Ink `paper` that dims the page behind the replay.
    pub const DIM: f64 = 0.9;
    /// The gap between two steps' ticks on the replay's transport.
    pub const TICK_GAP: f64 = 2.0;
    /// The thinnest a tick gets before the gaps close up.
    pub const TICK_MIN: f64 = 3.0;
}

/// Picture in picture: the floating window that plays a tab's video.
pub mod pip {
    use super::Rgb;

    /// The window's long side when it opens. `pip-width`.
    pub const WIDTH: f64 = 400.0;
    /// The smallest the window's long side gets. `pip-min`.
    pub const MIN_WIDTH: f64 = 240.0;
    /// Between the window and the screen's edges when it opens. `pip-screen-inset`.
    pub const SCREEN_INSET: f64 = 16.0;
    /// A round button over the video. `pip-button`.
    pub const BUTTON: f64 = 28.0;
    /// Between a corner button and the window's edges. `pip-pad`.
    pub const PAD: f64 = 8.0;
    /// The bar over a call, which holds its buttons and site. `pip-bar`.
    pub const BAR: f64 = 36.0;
    /// A call's page or window when it opens, unless the page asks. `pip-call`.
    pub const CALL: (u32, u32) = (400, 300);
    /// The smallest a call's page or window gets. `pip-call-min`.
    pub const CALL_MIN: (f64, f64) = (240.0, 160.0);
    /// The most of the screen a call's window takes when it opens, as a share of
    /// each side. `pip-call-most`.
    pub const CALL_MOST: f64 = 0.8;
    /// The music player when it opens, width by height. `pip-music`.
    pub const MUSIC: (f64, f64) = (380.0, 88.0);
    /// The narrowest the music player gets. `pip-music-min`.
    pub const MUSIC_MIN: f64 = 320.0;
    /// The widest the music player gets. `pip-music-most`.
    pub const MUSIC_MOST: f64 = 560.0;
    /// Around and between the parts of the music player. `pip-music-pad`.
    pub const MUSIC_PAD: f64 = 12.0;
    /// The side of the song's cover. `pip-cover`.
    pub const COVER: f64 = 64.0;
    /// The music player's round play button. `pip-play`.
    pub const PLAY: f64 = 40.0;
    /// The symbols of the music player's controls. `pip-play-symbol`.
    pub const PLAY_SYMBOL: f64 = 16.0;
    /// The music player's close button. `pip-music-close`.
    pub const MUSIC_CLOSE: f64 = 20.0;
    /// The symbol inside it. `pip-music-close-symbol`.
    pub const MUSIC_CLOSE_SYMBOL: f64 = 9.0;
    /// The height of the line that shows how far the song is. `pip-line`.
    pub const LINE: f64 = 3.0;
    /// The symbol inside a button. `pip-symbol`.
    pub const SYMBOL: f64 = 12.0;
    /// Around a video of another shape than the window: Ink `paper`, in every
    /// appearance, as video sits on dark.
    pub const LETTERBOX: Rgb = Rgb::hex(0x1A1917);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn argb_is_opaque_rgb() {
        assert_eq!(Rgb::hex(0xFBFAF6).argb(), 0xFFFB_FAF6);
        assert_eq!(Rgb::hex(0x252421).argb(), 0xFF25_2421);
    }

    #[test]
    fn hex_splits_channels() {
        assert_eq!(
            Rgb::hex(0x3A5BB8),
            Rgb {
                r: 0x3A,
                g: 0x5B,
                b: 0xB8
            }
        );
        let (r, g, b) = Rgb::hex(0xFF0080).unit();
        assert!((r - 1.0).abs() < 1e-9 && g.abs() < 1e-9 && (b - 128.0 / 255.0).abs() < 1e-9);
    }

    #[test]
    fn paper_is_never_pure_white_or_black() {
        for color in [Color::Paper, Color::PrivatePaper, Color::Sheet, Color::Ink] {
            for rgb in [color.pair().light, color.pair().dark] {
                assert_ne!(rgb, Rgb::hex(0xFFFFFF));
                assert_ne!(rgb, Rgb::hex(0x000000));
            }
        }
    }

    /// Every text color against every surface it sits on, in both appearances.
    fn worst(texts: &[Rgb; 2], surfaces: &[Color]) -> f64 {
        let mut least = f64::MAX;
        for (i, dark) in [false, true].into_iter().enumerate() {
            for surface in surfaces {
                least = least.min(texts[i].contrast(surface.pair().pick(dark)));
            }
        }
        least
    }

    #[test]
    fn text_reads_in_both_appearances() {
        // Body text: 4.5:1 on paper and sheet, 4:1 on a hover row or a private window.
        let mut body: Vec<Pair> = [Color::Ink, Color::Ink2, Color::NeedsYou, Color::Danger]
            .iter()
            .map(|c| c.pair())
            .collect();
        body.extend(Accent::ALL.iter().map(|a| a.pair()));
        for p in &body {
            let texts = [p.light, p.dark];
            assert!(worst(&texts, &[Color::Paper, Color::Sheet]) >= 4.5, "{p:?}");
            assert!(
                worst(&texts, &[Color::Wash, Color::PrivatePaper]) >= 4.0,
                "{p:?}"
            );
        }
        // Hints: 3:1 everywhere.
        let hint = Color::Ink3.pair();
        let all = [Color::Paper, Color::Sheet, Color::Wash, Color::PrivatePaper];
        assert!(worst(&[hint.light, hint.dark], &all) >= 3.0);
    }

    #[test]
    fn increase_contrast_steps_the_quiet_tokens_up() {
        let all = [Color::Paper, Color::Sheet, Color::Wash, Color::PrivatePaper];
        let both = |p: Pair| [p.light, p.dark];
        // Secondary text and hints read as body text everywhere.
        for c in [Color::Ink2, Color::Ink3] {
            let p = c.contrast_pair();
            assert!(worst(&both(p), &all) >= 4.5, "{c:?}");
            for dark in [false, true] {
                let surface = Color::Paper.pair().pick(dark);
                assert!(p.pick(dark).contrast(surface) > c.pair().pick(dark).contrast(surface));
            }
        }
        // Hairlines reach 3:1, as any non-text mark should.
        assert!(
            worst(
                &both(Color::Rule.contrast_pair()),
                &[Color::Paper, Color::Sheet]
            ) >= 3.0
        );
        // The order holds: ink, then ink-2, then ink-3.
        for dark in [false, true] {
            let paper = Color::Paper.pair().pick(dark);
            let on = |c: Color| c.contrast_pair().pick(dark).contrast(paper);
            assert!(on(Color::Ink) > on(Color::Ink2) && on(Color::Ink2) > on(Color::Ink3));
        }
        // Nothing else moves, and the accent never does.
        for c in [
            Color::Paper,
            Color::Sheet,
            Color::Ink,
            Color::Accent,
            Color::NeedsYou,
        ] {
            assert_eq!(c.contrast_pair(), c.pair());
            assert_eq!(c.pair_for(false), c.pair());
        }
    }

    #[test]
    fn contrast_spans_one_to_twenty_one() {
        assert!(Rgb::hex(0xFFFFFF).contrast(Rgb::hex(0)) > 20.9);
        assert!((Rgb::hex(0x123456).contrast(Rgb::hex(0x123456)) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn accent_is_one_value() {
        assert_eq!(Color::Accent.pair(), AGENT_ACCENT.pair());
        assert_eq!(AGENT_ACCENT, Accent::InkBlue);
        assert_eq!(Accent::ALL.len(), 5);
    }

    #[test]
    fn motion_fits_the_table() {
        for d in [
            motion::FAST,
            motion::BASE,
            motion::LAYOUT_MIN,
            motion::LAYOUT_MAX,
        ] {
            assert!((0.12..=0.38).contains(&d));
        }
        assert!((motion::BREATHE - 2.4).abs() < 1e-9);
    }

    #[test]
    fn curves_never_overshoot() {
        for ease in [motion::Ease::Out, motion::Ease::In] {
            let (x1, y1, x2, y2) = ease.points();
            for v in [x1, y1, x2, y2] {
                assert!((0.0..=1.0).contains(&v), "{ease:?} leaves the unit square");
            }
        }
    }

    #[test]
    fn leaving_eases_in_and_entering_eases_out() {
        use motion::Ease;
        assert_eq!(Ease::for_change(true, false), Ease::In);
        assert_eq!(Ease::for_change(false, true), Ease::Out);
        assert_eq!(Ease::for_change(true, true), Ease::Out);
        assert_eq!(Ease::for_change(false, false), Ease::Out);
    }

    #[test]
    fn space_is_on_the_grid() {
        for s in [
            space::S4,
            space::S8,
            space::S12,
            space::S16,
            space::S24,
            space::S32,
            space::S48,
        ] {
            assert!(s % 4.0 == 0.0);
        }
    }
}
