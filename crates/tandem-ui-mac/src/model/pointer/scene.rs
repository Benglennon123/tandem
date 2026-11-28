//! A stack of layers and the target under a point.

use tandem_core::TabId;

use super::window::ChromePart;
use crate::model::layout::Rect;

/// What a click lands on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerTarget {
    /// A piece of the browser's own chrome.
    Chrome(ChromePart),
    /// A tab's page.
    Page(TabId),
    /// Nothing: the point is outside the window.
    Nothing,
}

/// How a layer treats the pointer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Catch {
    /// Takes clicks anywhere in its frame, even while faded to alpha zero.
    Clicks,
    /// Only paints. Clicks fall through to the layers below.
    PaintOnly,
}

/// One view, or a group of views that answer as one, in window coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layer {
    /// The frame, already clipped to its parents.
    pub frame: Rect,
    /// The corner radius it paints with. Hit testing ignores it.
    pub radius: f64,
    /// Whether it takes clicks.
    pub catch: Catch,
    /// What a click on it reaches.
    pub target: PointerTarget,
}

impl Layer {
    /// A layer that takes clicks for `target`.
    #[must_use]
    pub fn clicks(frame: Rect, target: PointerTarget) -> Self {
        Self {
            frame,
            radius: 0.0,
            catch: Catch::Clicks,
            target,
        }
    }

    /// A layer that only paints.
    #[must_use]
    pub fn paint_only(frame: Rect) -> Self {
        Self {
            frame,
            radius: 0.0,
            catch: Catch::PaintOnly,
            target: PointerTarget::Nothing,
        }
    }

    /// The same layer with rounded corners.
    #[must_use]
    pub fn rounded(self, radius: f64) -> Self {
        Self { radius, ..self }
    }

    /// True when AppKit would offer it the point: inside its frame. Rounded
    /// corners do not count, as `hitTest:` checks frames.
    #[must_use]
    pub fn holds(&self, x: f64, y: f64) -> bool {
        self.frame.contains(x, y)
    }

    /// True when it paints the point: inside its frame and its rounded shape.
    #[must_use]
    pub fn paints(&self, x: f64, y: f64) -> bool {
        if !self.holds(x, y) {
            return false;
        }
        let f = self.frame;
        let r = self.radius.min(f.width / 2.0).min(f.height / 2.0).max(0.0);
        // The nearest corner circle's centre, if the point is in a corner square.
        let cx = if x < f.x + r {
            f.x + r
        } else if x > f.max_x() - r {
            f.max_x() - r
        } else {
            return true;
        };
        let cy = if y < f.y + r {
            f.y + r
        } else if y > f.max_y() - r {
            f.max_y() - r
        } else {
            return true;
        };
        (x - cx).powi(2) + (y - cy).powi(2) <= r * r
    }
}

/// The window's layers, bottom first.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PointerScene {
    layers: Vec<Layer>,
}

impl PointerScene {
    /// Adds a layer on top of the others.
    pub fn push(&mut self, layer: Layer) {
        self.layers.push(layer);
    }

    /// Every layer, bottom first.
    #[must_use]
    pub fn layers(&self) -> &[Layer] {
        &self.layers
    }

    /// The target under a point: the topmost layer that holds it and takes
    /// clicks. Paint-only layers never count.
    #[must_use]
    pub fn target_at(&self, x: f64, y: f64) -> PointerTarget {
        self.layers
            .iter()
            .rev()
            .find(|l| l.catch == Catch::Clicks && l.holds(x, y))
            .map_or(PointerTarget::Nothing, |l| l.target)
    }
}

/// The part of `rect` inside `within`. Empty, at `rect`'s origin, when they
/// do not meet. A child view can only take points inside its parents.
#[must_use]
pub(super) fn clip(rect: Rect, within: Rect) -> Rect {
    let x = rect.x.max(within.x);
    let y = rect.y.max(within.y);
    let max_x = rect.max_x().min(within.max_x());
    let max_y = rect.max_y().min(within.max_y());
    if max_x <= x || max_y <= y {
        return Rect::new(rect.x, rect.y, 0.0, 0.0);
    }
    Rect::new(x, y, max_x - x, max_y - y)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: PointerTarget = PointerTarget::Chrome(ChromePart::Window);
    const PILL: PointerTarget = PointerTarget::Chrome(ChromePart::Pill);

    fn page_scene(tab: TabId) -> PointerScene {
        let mut scene = PointerScene::default();
        scene.push(Layer::clicks(Rect::new(0.0, 0.0, 100.0, 100.0), WINDOW));
        scene.push(Layer::clicks(
            Rect::new(10.0, 10.0, 80.0, 80.0),
            PointerTarget::Page(tab),
        ));
        scene
    }

    #[test]
    fn the_topmost_layer_wins() {
        let tab = TabId::new();
        let mut scene = page_scene(tab);
        assert_eq!(scene.target_at(50.0, 50.0), PointerTarget::Page(tab));
        assert_eq!(scene.target_at(5.0, 5.0), WINDOW);
        scene.push(Layer::clicks(Rect::new(40.0, 40.0, 20.0, 20.0), PILL));
        assert_eq!(scene.target_at(50.0, 50.0), PILL);
        assert_eq!(scene.target_at(39.0, 50.0), PointerTarget::Page(tab));
    }

    #[test]
    fn a_paint_only_layer_lets_clicks_through() {
        let tab = TabId::new();
        let mut scene = page_scene(tab);
        scene.push(Layer::paint_only(Rect::new(0.0, 0.0, 100.0, 100.0)));
        assert_eq!(scene.target_at(50.0, 50.0), PointerTarget::Page(tab));
        assert_eq!(scene.target_at(5.0, 5.0), WINDOW);
    }

    #[test]
    fn edges_follow_appkit_half_open_frames() {
        let tab = TabId::new();
        let scene = page_scene(tab);
        // The top and left edges belong to the page, the bottom and right ones do not.
        assert_eq!(scene.target_at(10.0, 10.0), PointerTarget::Page(tab));
        assert_eq!(scene.target_at(90.0, 50.0), WINDOW);
        assert_eq!(scene.target_at(50.0, 90.0), WINDOW);
        assert_eq!(scene.target_at(89.999, 89.999), PointerTarget::Page(tab));
        assert_eq!(scene.target_at(9.999, 50.0), WINDOW);
    }

    #[test]
    fn outside_every_layer_is_nothing() {
        let scene = page_scene(TabId::new());
        assert_eq!(scene.target_at(-1.0, 50.0), PointerTarget::Nothing);
        assert_eq!(scene.target_at(50.0, 100.0), PointerTarget::Nothing);
        assert_eq!(
            PointerScene::default().target_at(0.0, 0.0),
            PointerTarget::Nothing
        );
    }

    #[test]
    fn a_rounded_layer_still_takes_its_square_corners() {
        let layer = Layer::clicks(Rect::new(0.0, 0.0, 100.0, 40.0), PILL).rounded(20.0);
        // The very corner is outside the painted shape but inside the frame.
        assert!(!layer.paints(0.5, 0.5));
        assert!(layer.holds(0.5, 0.5));
        assert!(layer.paints(20.0, 1.0));
        assert!(layer.paints(50.0, 20.0));
        assert!(!layer.paints(99.5, 39.5));
        let mut scene = PointerScene::default();
        scene.push(layer);
        assert_eq!(scene.target_at(0.5, 0.5), PILL);
    }

    #[test]
    fn a_radius_larger_than_the_layer_makes_a_capsule() {
        let layer = Layer::paint_only(Rect::new(0.0, 0.0, 40.0, 20.0)).rounded(99.0);
        assert!(layer.paints(20.0, 10.0));
        assert!(layer.paints(10.0, 0.5));
        assert!(!layer.paints(1.0, 1.0));
    }

    #[test]
    fn clip_keeps_a_child_inside_its_parent() {
        let parent = Rect::new(0.0, 0.0, 100.0, 100.0);
        assert_eq!(
            clip(Rect::new(-10.0, 90.0, 50.0, 50.0), parent),
            Rect::new(0.0, 90.0, 40.0, 10.0)
        );
        let gone = clip(Rect::new(200.0, 0.0, 10.0, 10.0), parent);
        assert_eq!((gone.width, gone.height), (0.0, 0.0));
        assert!(!gone.contains(200.0, 0.0));
    }
}
