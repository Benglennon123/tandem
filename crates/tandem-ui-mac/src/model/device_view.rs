//! Device view: the page shown at another screen's size, such as a phone's, for
//! the human building a site. Plain data: the devices, the size chosen, and where
//! the bar, the page and its grips go.
//!
//! A device tells the page its size, pixel density, touch and user agent, as
//! Chrome's device toolbar does. Responsive keeps the Mac's density and agent and
//! lets the human drag the page to any size. A page larger than the room it has
//! is drawn smaller, never cut off.

use super::devtools_dock::Frame;

/// What the page is told it runs in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Agent {
    /// The Mac's own browser.
    Desktop,
    /// Chrome on an Android phone or tablet.
    Android,
    /// Safari on an iPhone or iPad.
    Ios,
}

/// A device the human can pick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Device {
    /// Its name in the menu.
    pub name: &'static str,
    /// Its screen's width upright, in CSS pixels.
    pub width: u32,
    /// Its screen's height upright, in CSS pixels.
    pub height: u32,
    /// Device pixels per CSS pixel.
    pub scale_factor: f64,
    /// What it tells pages.
    pub agent: Agent,
}

/// The devices in the menu, phones then tablets, smallest first in each.
pub const DEVICES: [Device; 8] = [
    Device {
        name: "iPhone SE",
        width: 375,
        height: 667,
        scale_factor: 2.0,
        agent: Agent::Ios,
    },
    Device {
        name: "iPhone 15",
        width: 393,
        height: 852,
        scale_factor: 3.0,
        agent: Agent::Ios,
    },
    Device {
        name: "iPhone 15 Pro Max",
        width: 430,
        height: 932,
        scale_factor: 3.0,
        agent: Agent::Ios,
    },
    Device {
        name: "Pixel 8",
        width: 412,
        height: 915,
        scale_factor: 2.625,
        agent: Agent::Android,
    },
    Device {
        name: "Galaxy S24",
        width: 384,
        height: 832,
        scale_factor: 3.0,
        agent: Agent::Android,
    },
    Device {
        name: "iPad mini",
        width: 768,
        height: 1024,
        scale_factor: 2.0,
        agent: Agent::Ios,
    },
    Device {
        name: "iPad Air",
        width: 820,
        height: 1180,
        scale_factor: 2.0,
        agent: Agent::Ios,
    },
    Device {
        name: "iPad Pro",
        width: 1024,
        height: 1366,
        scale_factor: 2.0,
        agent: Agent::Ios,
    },
];

/// The name of the free size.
pub const RESPONSIVE: &str = "Responsive";

/// The smallest a responsive page gets, in CSS pixels.
pub const MIN_SIZE: u32 = 160;
/// The largest a responsive page gets, in CSS pixels.
pub const MAX_SIZE: u32 = 3840;

/// The responsive size the first time, in CSS pixels.
const FIRST_SIZE: (u32, u32) = (400, 800);

/// The size the human chose for the page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DeviceState {
    /// The device, or `None` for responsive.
    pub device: Option<usize>,
    /// The page's width now, in CSS pixels, turned if the device is turned.
    pub width: u32,
    /// The page's height now, in CSS pixels.
    pub height: u32,
}

impl Default for DeviceState {
    fn default() -> Self {
        Self::responsive(FIRST_SIZE.0, FIRST_SIZE.1)
    }
}

impl DeviceState {
    /// A free size, kept within [`MIN_SIZE`] and [`MAX_SIZE`].
    #[must_use]
    pub fn responsive(width: u32, height: u32) -> Self {
        Self {
            device: None,
            width: width.clamp(MIN_SIZE, MAX_SIZE),
            height: height.clamp(MIN_SIZE, MAX_SIZE),
        }
    }

    /// The device at `index` in [`DEVICES`], upright. Responsive if there is none.
    #[must_use]
    pub fn device(index: usize) -> Self {
        DEVICES.get(index).map_or_else(Self::default, |d| Self {
            device: Some(index),
            width: d.width,
            height: d.height,
        })
    }

    fn chosen(&self) -> Option<&'static Device> {
        self.device.and_then(|i| DEVICES.get(i))
    }

    /// The name the bar shows.
    #[must_use]
    pub fn name(&self) -> &'static str {
        self.chosen().map_or(RESPONSIVE, |d| d.name)
    }

    /// Whether the human may drag the page's size: only when responsive.
    #[must_use]
    pub fn is_responsive(&self) -> bool {
        self.chosen().is_none()
    }

    /// Device pixels per CSS pixel, or `None` for the Mac's own.
    #[must_use]
    pub fn scale_factor(&self) -> Option<f64> {
        self.chosen().map(|d| d.scale_factor)
    }

    /// What the page is told it runs in.
    #[must_use]
    pub fn agent(&self) -> Agent {
        self.chosen().map_or(Agent::Desktop, |d| d.agent)
    }

    /// Whether the page is told it is on a phone or tablet: a mobile viewport,
    /// touch, and overlay scrollbars.
    #[must_use]
    pub fn is_mobile(&self) -> bool {
        self.agent() != Agent::Desktop
    }

    /// The same page turned a quarter: width and height swapped.
    #[must_use]
    pub fn turned(self) -> Self {
        Self {
            width: self.height,
            height: self.width,
            ..self
        }
    }

    /// The size as the bar shows it, such as "393 × 852".
    #[must_use]
    pub fn size_label(&self) -> String {
        format!("{} \u{d7} {}", self.width, self.height)
    }

    /// Reads the saved line. `None` if it is not one.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.trim().rsplitn(3, ' ');
        let height = parts.next()?.parse().ok()?;
        let width = parts.next()?.parse().ok()?;
        let name = parts.next()?;
        if name == RESPONSIVE {
            return Some(Self::responsive(width, height));
        }
        let index = DEVICES.iter().position(|d| d.name == name)?;
        let state = Self::device(index);
        let turned = (width, height) == (state.height, state.width);
        Some(if turned { state.turned() } else { state })
    }

    /// The saved line: the name, then the size.
    #[must_use]
    pub fn to_text(&self) -> String {
        format!("{} {} {}", self.name(), self.width, self.height)
    }
}

/// A grip on the page's edge that drags its size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grip {
    /// The right edge: the width.
    Right,
    /// The bottom edge: the height.
    Bottom,
    /// The bottom right corner: both.
    Corner,
}

/// The size after dragging `grip` by `dx`, `dy` screen points, where y grows
/// upward, from `start`, with the page drawn at `scale`. The page stays centred
/// across, so the right edge moves half as far as the width grows. Clamped.
#[must_use]
pub fn dragged(start: DeviceState, grip: Grip, dx: f64, dy: f64, scale: f64) -> DeviceState {
    let scale = if scale > 0.0 { scale } else { 1.0 };
    let grow_x = matches!(grip, Grip::Right | Grip::Corner);
    let grow_y = matches!(grip, Grip::Bottom | Grip::Corner);
    let width = f64::from(start.width) + if grow_x { 2.0 * dx / scale } else { 0.0 };
    let height = f64::from(start.height) - if grow_y { dy / scale } else { 0.0 };
    DeviceState::responsive(to_px(width), to_px(height))
}

fn to_px(v: f64) -> u32 {
    // Clamped to the size range right after, far inside u32.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let px = v.round().max(0.0) as u32;
    px
}

/// Sizes the device view lays out with, in points. From the tokens.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics {
    /// The bar's height.
    pub bar: f64,
    /// Room between the page and the area's edges.
    pub margin: f64,
    /// A grip's thickness.
    pub grip: f64,
}

/// Where each part of the device view goes, in a non-flipped view.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DeviceLayout {
    /// The bar along the top.
    pub bar: Frame,
    /// The desk under the bar, around the page.
    pub area: Frame,
    /// The page, drawn at [`DeviceLayout::scale`].
    pub page: Frame,
    /// How much smaller than its size the page is drawn, 1 when it fits.
    pub scale: f64,
    /// The grips, when the size is the human's to drag.
    pub grips: Option<[(Grip, Frame); 3]>,
}

/// Lays out the device view in `region`, the room the page has in its tab.
#[must_use]
pub fn layout(region: Frame, state: &DeviceState, m: Metrics) -> DeviceLayout {
    let bar_height = m.bar.min(region.height);
    let bar = Frame {
        x: region.x,
        y: region.y + region.height - bar_height,
        width: region.width,
        height: bar_height,
    };
    let area = Frame {
        x: region.x,
        y: region.y,
        width: region.width,
        height: region.height - bar_height,
    };
    // Room for the grips on the right and below, as well as the margins.
    let room_w = (area.width - 2.0 * (m.margin + m.grip)).max(1.0);
    let room_h = (area.height - 2.0 * m.margin - m.grip).max(1.0);
    let (w, h) = (f64::from(state.width), f64::from(state.height));
    let scale = (room_w / w).min(room_h / h).min(1.0);
    let (pw, ph) = ((w * scale).floor(), (h * scale).floor());
    let page = Frame {
        x: (area.x + (area.width - pw) / 2.0).round(),
        y: area.y + area.height - m.margin - ph,
        width: pw,
        height: ph,
    };
    let grips = state.is_responsive().then_some([
        (
            Grip::Right,
            Frame {
                x: page.x + page.width,
                y: page.y,
                width: m.grip,
                height: page.height,
            },
        ),
        (
            Grip::Bottom,
            Frame {
                x: page.x,
                y: page.y - m.grip,
                width: page.width,
                height: m.grip,
            },
        ),
        (
            Grip::Corner,
            Frame {
                x: page.x + page.width,
                y: page.y - m.grip,
                width: m.grip,
                height: m.grip,
            },
        ),
    ]);
    DeviceLayout {
        bar,
        area,
        page,
        scale,
        grips,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const M: Metrics = Metrics {
        bar: 40.0,
        margin: 16.0,
        grip: 8.0,
    };

    fn region(width: f64, height: f64) -> Frame {
        Frame {
            x: 0.0,
            y: 0.0,
            width,
            height,
        }
    }

    #[test]
    fn devices_are_named_once_and_upright() {
        for (i, d) in DEVICES.iter().enumerate() {
            assert!(d.width < d.height, "{}", d.name);
            assert!(d.scale_factor >= 1.0, "{}", d.name);
            assert_eq!(
                DEVICES.iter().position(|o| o.name == d.name),
                Some(i),
                "{}",
                d.name
            );
            assert_ne!(d.name, RESPONSIVE);
        }
    }

    #[test]
    fn a_device_tells_the_page_what_it_is() {
        let phone = DeviceState::device(1);
        assert_eq!(phone.name(), "iPhone 15");
        assert_eq!((phone.width, phone.height), (393, 852));
        assert_eq!(phone.scale_factor(), Some(3.0));
        assert_eq!(phone.agent(), Agent::Ios);
        assert!(phone.is_mobile());
        assert!(!phone.is_responsive());
        let free = DeviceState::default();
        assert_eq!(free.name(), RESPONSIVE);
        assert_eq!(free.scale_factor(), None);
        assert!(!free.is_mobile());
        assert!(free.is_responsive());
    }

    #[test]
    fn turning_swaps_the_size() {
        let turned = DeviceState::device(3).turned();
        assert_eq!((turned.width, turned.height), (915, 412));
        assert_eq!(turned.name(), "Pixel 8");
        assert_eq!(turned.turned(), DeviceState::device(3));
    }

    #[test]
    fn saved_lines_round_trip() {
        for state in [
            DeviceState::default(),
            DeviceState::responsive(1280, 720),
            DeviceState::device(2),
            DeviceState::device(6).turned(),
        ] {
            assert_eq!(DeviceState::parse(&state.to_text()), Some(state));
        }
        assert_eq!(DeviceState::parse("Nokia 3310 84 48"), None);
        assert_eq!(DeviceState::parse("Responsive wide 9"), None);
        assert_eq!(DeviceState::parse(""), None);
    }

    #[test]
    fn sizes_stay_in_range() {
        let tiny = DeviceState::responsive(1, 99_999);
        assert_eq!((tiny.width, tiny.height), (MIN_SIZE, MAX_SIZE));
        assert_eq!(size_label_of(390, 844), "390 \u{d7} 844");
    }

    fn size_label_of(w: u32, h: u32) -> String {
        DeviceState::responsive(w, h).size_label()
    }

    #[test]
    fn a_page_that_fits_is_full_size_and_centred_under_the_bar() {
        let l = layout(region(1000.0, 1000.0), &DeviceState::device(1), M);
        assert_eq!(l.bar.y, 960.0);
        assert_eq!(l.bar.height, 40.0);
        assert_eq!(l.area.height, 960.0);
        assert_eq!(l.scale, 1.0);
        assert_eq!((l.page.width, l.page.height), (393.0, 852.0));
        // Centred across, a margin under the bar.
        assert_eq!(l.page.x, ((1000.0 - 393.0) / 2.0_f64).round());
        assert_eq!(l.page.y + l.page.height, 960.0 - 16.0);
        assert!(l.grips.is_none());
    }

    #[test]
    fn a_page_too_big_is_drawn_smaller() {
        let l = layout(
            region(800.0, 600.0),
            &DeviceState::responsive(1600, 1000),
            M,
        );
        assert!(l.scale < 1.0);
        assert!(l.page.width <= 800.0 - 2.0 * (16.0 + 8.0));
        assert!(l.page.height <= 560.0 - 2.0 * 16.0 - 8.0);
        let ratio = l.page.width / l.page.height;
        assert!((ratio - 1.6).abs() < 0.01);
    }

    #[test]
    fn responsive_has_grips_on_the_page_edges() {
        let l = layout(region(1000.0, 1000.0), &DeviceState::default(), M);
        let grips = l.grips.expect("responsive");
        let right = grips[0].1;
        assert_eq!(grips[0].0, Grip::Right);
        assert_eq!(right.x, l.page.x + l.page.width);
        assert_eq!(right.height, l.page.height);
        let bottom = grips[1].1;
        assert_eq!(bottom.y + bottom.height, l.page.y);
        assert_eq!(grips[2].0, Grip::Corner);
    }

    #[test]
    fn dragging_grows_the_page() {
        let start = DeviceState::responsive(400, 800);
        // The page stays centred, so the width grows twice as far as the edge moves.
        let wider = dragged(start, Grip::Right, 50.0, 30.0, 1.0);
        assert_eq!((wider.width, wider.height), (500, 800));
        // Screen y grows upward, so dragging down makes the page taller.
        let taller = dragged(start, Grip::Bottom, 30.0, -100.0, 0.5);
        assert_eq!((taller.width, taller.height), (400, 1000));
        let both = dragged(start, Grip::Corner, -10.0, 10.0, 1.0);
        assert_eq!((both.width, both.height), (380, 790));
        let floor = dragged(start, Grip::Right, -5000.0, 0.0, 1.0);
        assert_eq!(floor.width, MIN_SIZE);
        // Dragging always leaves a free size.
        let from_device = dragged(DeviceState::device(0), Grip::Right, 0.0, 0.0, 1.0);
        assert!(from_device.is_responsive());
    }
}
