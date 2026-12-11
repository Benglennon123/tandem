//! Where developer tools sit: docked along the page's right edge, along its
//! bottom, or in a window of their own. Plain data: the layout of a docked page
//! and the human's saved choice.
//!
//! Docked tools keep their width, or height, in points as the window resizes, as
//! Chrome's do. The page takes the rest. Neither gets smaller than a usable size.

/// Where developer tools sit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DockSide {
    /// Along the page's right edge.
    #[default]
    Right,
    /// Along the page's bottom edge.
    Bottom,
    /// In a window of their own.
    Window,
}

impl DockSide {
    /// The side "Move developer tools" goes to next: right, bottom, window, then
    /// right again.
    #[must_use]
    pub fn next(self) -> Self {
        match self {
            Self::Right => Self::Bottom,
            Self::Bottom => Self::Window,
            Self::Window => Self::Right,
        }
    }

    /// Its name in the saved file.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Right => "right",
            Self::Bottom => "bottom",
            Self::Window => "window",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        [Self::Right, Self::Bottom, Self::Window]
            .into_iter()
            .find(|s| s.name() == name)
    }
}

/// The narrowest docked tools get, in points.
pub const MIN_TOOLS: f64 = 240.0;
/// The least room docked tools leave the page, in points.
pub const MIN_PAGE: f64 = 160.0;
/// How wide the strip that drags the divider is, in points. It straddles the
/// one point rule between page and tools.
pub const GRIP: f64 = 6.0;

/// Docked tools' width at first, in points.
const DEFAULT_WIDTH: f64 = 480.0;
/// Docked tools' height at first, in points.
const DEFAULT_HEIGHT: f64 = 320.0;

/// The human's choice of where developer tools sit, and how big they are docked.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DockPrefs {
    /// Where they sit.
    pub side: DockSide,
    /// Their width docked on the right, in points.
    pub width: f64,
    /// Their height docked along the bottom, in points.
    pub height: f64,
}

impl Default for DockPrefs {
    fn default() -> Self {
        Self {
            side: DockSide::default(),
            width: DEFAULT_WIDTH,
            height: DEFAULT_HEIGHT,
        }
    }
}

impl DockPrefs {
    /// Reads the saved file. Unknown lines and bad values keep their defaults.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let mut prefs = Self::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once(' ') else {
                continue;
            };
            let value = value.trim();
            let size = || {
                value
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite() && *v > 0.0)
            };
            match key {
                "side" => prefs.side = DockSide::from_name(value).unwrap_or(prefs.side),
                "width" => prefs.width = size().unwrap_or(prefs.width),
                "height" => prefs.height = size().unwrap_or(prefs.height),
                _ => {}
            }
        }
        prefs
    }

    /// The saved file's text.
    #[must_use]
    pub fn to_text(&self) -> String {
        format!(
            "side {}\nwidth {}\nheight {}\n",
            self.side.name(),
            self.width.round(),
            self.height.round()
        )
    }

    /// The docked size for `side`: the width on the right, the height along the
    /// bottom. A window keeps the width, for when the tools dock again.
    #[must_use]
    pub fn size_for(&self, side: DockSide) -> f64 {
        match side {
            DockSide::Bottom => self.height,
            DockSide::Right | DockSide::Window => self.width,
        }
    }

    /// Keeps a docked size for `side`. Ignored for a window.
    pub fn set_size(&mut self, side: DockSide, size: f64) {
        match side {
            DockSide::Right => self.width = size,
            DockSide::Bottom => self.height = size,
            DockSide::Window => {}
        }
    }
}

/// A rectangle in a non-flipped view: the origin is the bottom left corner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    /// Left edge.
    pub x: f64,
    /// Bottom edge.
    pub y: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
}

/// Where each part of a docked tab goes, inside the tab's view.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DockLayout {
    /// The page.
    pub page: Frame,
    /// The developer tools.
    pub tools: Frame,
    /// The one point rule between them.
    pub rule: Frame,
    /// The strip that drags the rule, over its both sides.
    pub grip: Frame,
}

/// `size` kept within reach: at least [`MIN_TOOLS`], and leaving the page at least
/// [`MIN_PAGE`] of `extent`. A view too small for both gives the tools what it can.
#[must_use]
pub fn clamp(size: f64, extent: f64) -> f64 {
    let most = (extent - MIN_PAGE).max(MIN_TOOLS).min(extent.max(0.0));
    size.max(MIN_TOOLS).min(most)
}

/// The size after dragging the rule by `dx`, `dy` points in screen coordinates,
/// where y grows upward, from `start`. Not clamped.
#[must_use]
pub fn dragged(side: DockSide, start: f64, dx: f64, dy: f64) -> f64 {
    match side {
        // The tools sit right of the rule, so dragging left widens them.
        DockSide::Right => start - dx,
        // The tools sit under the rule, so dragging up makes them taller.
        DockSide::Bottom => start + dy,
        DockSide::Window => start,
    }
}

/// Lays out a tab's view of `width` by `height` with tools of `size` docked on
/// `side`. `None` for tools in a window, which leave the page the whole view.
#[must_use]
pub fn layout(width: f64, height: f64, side: DockSide, size: f64) -> Option<DockLayout> {
    match side {
        DockSide::Right => {
            let tools = clamp(size, width);
            let edge = width - tools;
            Some(DockLayout {
                page: Frame {
                    x: 0.0,
                    y: 0.0,
                    width: edge,
                    height,
                },
                tools: Frame {
                    x: edge,
                    y: 0.0,
                    width: tools,
                    height,
                },
                rule: Frame {
                    x: edge,
                    y: 0.0,
                    width: 1.0,
                    height,
                },
                grip: Frame {
                    x: edge - GRIP / 2.0,
                    y: 0.0,
                    width: GRIP,
                    height,
                },
            })
        }
        DockSide::Bottom => {
            let tools = clamp(size, height);
            Some(DockLayout {
                page: Frame {
                    x: 0.0,
                    y: tools,
                    width,
                    height: height - tools,
                },
                tools: Frame {
                    x: 0.0,
                    y: 0.0,
                    width,
                    height: tools,
                },
                rule: Frame {
                    x: 0.0,
                    y: tools - 1.0,
                    width,
                    height: 1.0,
                },
                grip: Frame {
                    x: 0.0,
                    y: tools - GRIP / 2.0,
                    width,
                    height: GRIP,
                },
            })
        }
        DockSide::Window => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sides_cycle_through_all_three() {
        let mut side = DockSide::Right;
        let mut seen = vec![side];
        for _ in 0..2 {
            side = side.next();
            seen.push(side);
        }
        assert_eq!(seen, [DockSide::Right, DockSide::Bottom, DockSide::Window]);
        assert_eq!(side.next(), DockSide::Right);
    }

    #[test]
    fn prefs_round_trip() {
        let prefs = DockPrefs {
            side: DockSide::Bottom,
            width: 512.0,
            height: 300.0,
        };
        assert_eq!(DockPrefs::parse(&prefs.to_text()), prefs);
    }

    #[test]
    fn bad_prefs_keep_defaults() {
        let prefs = DockPrefs::parse("side sideways\nwidth -3\nheight NaN\njunk\nother 1\n");
        assert_eq!(prefs, DockPrefs::default());
        assert_eq!(DockPrefs::parse(""), DockPrefs::default());
    }

    #[test]
    fn size_follows_the_side() {
        let mut prefs = DockPrefs::default();
        prefs.set_size(DockSide::Right, 600.0);
        assert_eq!(prefs.size_for(DockSide::Right), 600.0);
        prefs.set_size(DockSide::Bottom, 250.0);
        assert_eq!(prefs.size_for(DockSide::Bottom), 250.0);
        assert_eq!(prefs.width, 600.0);
        prefs.set_size(DockSide::Window, 1.0);
        assert_eq!(prefs.size_for(DockSide::Window), 600.0);
        assert_eq!(prefs.height, 250.0);
    }

    #[test]
    fn right_dock_splits_the_width() {
        let l = layout(1200.0, 800.0, DockSide::Right, 400.0).expect("docked");
        assert_eq!(l.page.width, 800.0);
        assert_eq!(l.tools.x, 800.0);
        assert_eq!(l.tools.width, 400.0);
        assert_eq!(l.tools.height, 800.0);
        assert_eq!(l.rule.x, 800.0);
        assert_eq!(l.grip.x + l.grip.width / 2.0, 800.0);
    }

    #[test]
    fn bottom_dock_puts_tools_under_the_page() {
        let l = layout(1200.0, 800.0, DockSide::Bottom, 300.0).expect("docked");
        assert_eq!(l.tools.y, 0.0);
        assert_eq!(l.tools.height, 300.0);
        assert_eq!(l.page.y, 300.0);
        assert_eq!(l.page.height, 500.0);
        assert_eq!(l.rule.y + l.rule.height, 300.0);
    }

    #[test]
    fn window_leaves_no_dock() {
        assert_eq!(layout(1200.0, 800.0, DockSide::Window, 300.0), None);
    }

    #[test]
    fn sizes_stay_usable() {
        assert_eq!(clamp(10.0, 1200.0), MIN_TOOLS);
        assert_eq!(clamp(5000.0, 1200.0), 1200.0 - MIN_PAGE);
        // Too small for both: the tools get their minimum, within the view.
        assert_eq!(clamp(300.0, 300.0), MIN_TOOLS);
        assert_eq!(clamp(300.0, 100.0), 100.0);
        assert_eq!(clamp(300.0, 0.0), 0.0);
    }

    #[test]
    fn dragging_moves_the_rule() {
        assert_eq!(dragged(DockSide::Right, 400.0, -50.0, 9.0), 450.0);
        assert_eq!(dragged(DockSide::Bottom, 300.0, 9.0, 40.0), 340.0);
        assert_eq!(dragged(DockSide::Window, 300.0, 9.0, 40.0), 300.0);
    }
}
