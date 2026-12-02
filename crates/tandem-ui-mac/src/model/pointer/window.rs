//! The browser window's layers in every mode.
//!
//! The order matches the window's view tree, bottom first: the paper
//! backdrop, the page sheet with its pages and their dialogs, an open web panel,
//! the sidebar and its downloads
//! shelf, the control pill and its trail card, the find bar, the Glance, the command bar, a page
//! in HTML fullscreen, then a cover over the whole window. Views that only
//! paint, like the link pill and the page's corner band, sit among them and
//! take nothing.

use tandem_core::TabId;

use super::scene::{Layer, PointerScene, PointerTarget, clip};
use crate::model::glance::page_frame as glance_page_frame;
use crate::model::layout::{ChromeLayout, Rect, corner_ring};
use crate::model::split::{SplitLayout, SplitPair, SplitPane};
use crate::tokens::radius;

/// A piece of chrome that takes clicks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChromePart {
    /// The paper behind everything. A press there drags the window.
    Window,
    /// The page sheet where no page shows: an empty sheet, or the rule
    /// between split panes. A press there drags the window too.
    Sheet,
    /// The sidebar, expanded or peeking.
    Sidebar,
    /// The downloads shelf at the bottom of the sidebar.
    Downloads,
    /// The control pill over an agent's tab.
    Pill,
    /// The trail card under the control pill.
    Trail,
    /// The replay card over the page.
    Replay,
    /// The find bar.
    FindBar,
    /// The dimmed sheet around a Glance. A click dismisses the Glance.
    GlanceScrim,
    /// A Glance card's header and buttons.
    Glance,
    /// The window-wide catcher under an open command bar. A click closes it.
    CommandScrim,
    /// The command bar.
    CommandBar,
    /// A page's dialog, such as a sign-in or a permission ask. The browser
    /// draws it over the page, so it is not the page's own content.
    Prompt,
    /// Settings or the welcome, over the sheet or the whole window.
    Cover,
    /// An open web panel's header and its edges.
    Panel,
    /// The strip on a web panel's inner edge that drags its width.
    PanelGrip,
}

/// What the page sheet holds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Sheet {
    /// No tab. The sheet shows a hint.
    Empty,
    /// One tab across the whole sheet.
    Tab(TabId),
    /// Two tabs side by side.
    Split(SplitPair),
}

/// An open Glance.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlanceLayer {
    /// The preview's own tab.
    pub tab: TabId,
    /// The card, in window coordinates. See [`crate::model::glance::card_frame`].
    pub card: Rect,
}

/// An open web panel, docked beside the sheet or floating over it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PanelLayer {
    /// The panel's page, once it has one.
    pub tab: Option<TabId>,
    /// The panel, in window coordinates.
    pub card: Rect,
    /// The grip on its inner edge, in window coordinates.
    pub grip: Rect,
    /// True while its header shows over the top of its page.
    pub header: bool,
}

/// The chrome that floats over the sheet, as it shows now. Frames are in
/// window coordinates. `None` is hidden.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Overlays {
    /// The downloads shelf.
    pub downloads: Option<Rect>,
    /// The open web panel.
    pub panel: Option<PanelLayer>,
    /// The control pill.
    pub pill: Option<Rect>,
    /// The trail card under the pill.
    pub trail: Option<Rect>,
    /// The replay card over the page.
    pub replay: Option<Rect>,
    /// The find bar.
    pub find: Option<Rect>,
    /// The Glance card. Its scrim covers the sheet.
    pub glance: Option<GlanceLayer>,
    /// The command bar. Its scrim covers the window.
    pub command: Option<Rect>,
    /// Dialogs over the pages, modal ones covering their page.
    pub prompts: Vec<Rect>,
    /// Settings shown on the sheet, over its pages.
    pub page_cover: bool,
    /// A cover over the whole window, such as the welcome.
    pub window_cover: bool,
    /// The tab whose page fills the window in HTML fullscreen.
    pub fullscreen: Option<TabId>,
    /// Views that only paint: the link pill, the copy toast, the zoom badge.
    pub decorations: Vec<Rect>,
}

/// Everything the window's layers depend on.
#[derive(Debug, Clone, PartialEq)]
pub struct WindowScene {
    /// Window content width, in points.
    pub width: f64,
    /// Window content height, in points.
    pub height: f64,
    /// The sidebar and sheet, from [`crate::model::layout::chrome_layout`].
    pub chrome: ChromeLayout,
    /// What the sheet holds.
    pub sheet: Sheet,
    /// What floats over it.
    pub overlays: Overlays,
}

impl WindowScene {
    /// The target under a point in window coordinates, top-left origin.
    #[must_use]
    pub fn target_at(&self, x: f64, y: f64) -> PointerTarget {
        window_scene(self).target_at(x, y)
    }
}

fn chrome(part: ChromePart) -> PointerTarget {
    PointerTarget::Chrome(part)
}

/// Builds the window's layers, bottom first.
#[must_use]
pub fn window_scene(scene: &WindowScene) -> PointerScene {
    let window = Rect::new(0.0, 0.0, scene.width.max(0.0), scene.height.max(0.0));
    let c = scene.chrome;
    let content = clip(c.content, window);
    let overlays = &scene.overlays;
    let mut out = PointerScene::default();
    out.push(Layer::clicks(window, chrome(ChromePart::Window)));
    out.push(Layer::clicks(content, chrome(ChromePart::Sheet)).rounded(c.content_radius));
    push_sheet(&mut out, scene.sheet, content);
    for &prompt in &overlays.prompts {
        out.push(Layer::clicks(
            clip(prompt, content),
            chrome(ChromePart::Prompt),
        ));
    }
    if overlays.page_cover {
        out.push(Layer::clicks(content, chrome(ChromePart::Cover)));
    }
    // The band that rounds the sheet's corners from above, inside the card.
    let ring = corner_ring(c.content.width, c.content.height, c.content_radius);
    out.push(Layer::paint_only(clip(
        ring.frame.offset(c.content.x, c.content.y),
        content,
    )));
    if let Some(panel) = overlays.panel {
        push_panel(&mut out, panel, window);
    }
    let sidebar = clip(c.sidebar, window);
    out.push(Layer::clicks(sidebar, chrome(ChromePart::Sidebar)).rounded(c.sidebar_radius));
    if let Some(shelf) = overlays.downloads {
        // In the sidebar the shelf stays inside it. Under the tab strip it
        // hangs in its own card over the page.
        let bound = if c.sidebar.width >= scene.width && c.sidebar.height < scene.height {
            window
        } else {
            sidebar
        };
        out.push(Layer::clicks(
            clip(shelf, bound),
            chrome(ChromePart::Downloads),
        ));
    }
    push_floating(&mut out, overlays, content, window);
    if let Some(tab) = overlays.fullscreen {
        // The page moves to the top of the window when it goes fullscreen.
        out.push(Layer::clicks(window, PointerTarget::Page(tab)));
    }
    for &decoration in &overlays.decorations {
        out.push(Layer::paint_only(clip(decoration, window)));
    }
    if overlays.window_cover {
        out.push(Layer::clicks(window, chrome(ChromePart::Cover)));
    }
    out
}

/// A web panel: its header takes clicks as chrome, its page as a page, and the
/// grip over its inner edge drags.
fn push_panel(out: &mut PointerScene, panel: PanelLayer, window: Rect) {
    use crate::tokens::web_panel::HEADER;
    let card = clip(panel.card, window);
    out.push(Layer::clicks(card, chrome(ChromePart::Panel)).rounded(radius::SHEET));
    if let Some(tab) = panel.tab {
        let inner = crate::model::web_panel::layout::page_frame(card.width, card.height);
        out.push(Layer::clicks(
            clip(inner.offset(card.x, card.y), card),
            PointerTarget::Page(tab),
        ));
    }
    if panel.header {
        let head = Rect::new(card.x, card.y, card.width, HEADER.min(card.height));
        out.push(Layer::clicks(head, chrome(ChromePart::Panel)));
    }
    out.push(Layer::clicks(
        clip(panel.grip, window),
        chrome(ChromePart::PanelGrip),
    ));
}

/// The sheet's pages, and the rule and outlines of a split.
fn push_sheet(out: &mut PointerScene, sheet: Sheet, content: Rect) {
    match sheet {
        Sheet::Empty => {}
        Sheet::Tab(tab) => out.push(Layer::clicks(content, PointerTarget::Page(tab))),
        Sheet::Split(pair) => {
            let split = SplitLayout::new(content.width, content.height, pair.ratio());
            let place = |r: Rect| clip(r.offset(content.x, content.y), content);
            for pane in [SplitPane::Left, SplitPane::Right] {
                out.push(Layer::clicks(
                    place(split.frame(pane)),
                    PointerTarget::Page(pair.tab(pane)),
                ));
            }
            out.push(Layer::paint_only(place(split.divider)));
            for pane in [SplitPane::Left, SplitPane::Right] {
                out.push(Layer::paint_only(place(split.frame(pane))));
            }
        }
    }
}

/// The pill, find bar, Glance and command bar, in their stacking order.
fn push_floating(out: &mut PointerScene, overlays: &Overlays, content: Rect, window: Rect) {
    if let Some(pill) = overlays.pill {
        out.push(
            Layer::clicks(clip(pill, window), chrome(ChromePart::Pill)).rounded(radius::CONTROL),
        );
    }
    if let Some(trail) = overlays.trail {
        out.push(
            Layer::clicks(clip(trail, window), chrome(ChromePart::Trail)).rounded(radius::SHEET),
        );
    }
    if let Some(replay) = overlays.replay {
        out.push(
            Layer::clicks(clip(replay, window), chrome(ChromePart::Replay)).rounded(radius::SHEET),
        );
    }
    if let Some(find) = overlays.find {
        out.push(
            Layer::clicks(clip(find, window), chrome(ChromePart::FindBar)).rounded(radius::CONTROL),
        );
    }
    if let Some(glance) = overlays.glance {
        out.push(Layer::clicks(content, chrome(ChromePart::GlanceScrim)).rounded(radius::SHEET));
        let card = clip(glance.card, window);
        out.push(Layer::clicks(card, chrome(ChromePart::Glance)).rounded(radius::SHEET));
        let inner = Rect::new(0.0, 0.0, glance.card.width, glance.card.height);
        let page = glance_page_frame(inner).offset(glance.card.x, glance.card.y);
        out.push(Layer::clicks(
            clip(page, card),
            PointerTarget::Page(glance.tab),
        ));
    }
    if let Some(bar) = overlays.command {
        out.push(Layer::clicks(window, chrome(ChromePart::CommandScrim)));
        out.push(
            Layer::clicks(clip(bar, window), chrome(ChromePart::CommandBar)).rounded(radius::SHEET),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::glance::card_frame;
    use crate::model::layout::{CONTENT_INSET, RIGHT_LIGHTS_TOP, chrome_layout, command_bar_frame};
    use crate::model::sidebar::{PEEK_EDGE, PEEK_RELEASE, Sidebar, SidebarSide};

    const W: f64 = 1280.0;
    const H: f64 = 820.0;
    const WINDOW: PointerTarget = PointerTarget::Chrome(ChromePart::Window);
    const SHEET: PointerTarget = PointerTarget::Chrome(ChromePart::Sheet);
    const SIDEBAR: PointerTarget = PointerTarget::Chrome(ChromePart::Sidebar);

    fn page(tab: TabId) -> PointerTarget {
        PointerTarget::Page(tab)
    }

    fn part(part: ChromePart) -> PointerTarget {
        PointerTarget::Chrome(part)
    }

    #[derive(Clone, Copy)]
    enum Mode {
        Expanded,
        Compact,
        Peek,
    }

    const MODES: [Mode; 3] = [Mode::Expanded, Mode::Compact, Mode::Peek];
    const SIDES: [SidebarSide; 2] = [SidebarSide::Left, SidebarSide::Right];

    fn sidebar(mode: Mode, side: SidebarSide) -> Sidebar {
        let mut s = Sidebar::default();
        s.set_side(side);
        if !matches!(mode, Mode::Expanded) {
            s.toggle_compact();
        }
        if matches!(mode, Mode::Peek) {
            s.set_peeking(true);
        }
        s
    }

    fn window(mode: Mode, side: SidebarSide, fullscreen: bool, sheet: Sheet) -> WindowScene {
        WindowScene {
            width: W,
            height: H,
            chrome: chrome_layout(W, H, &sidebar(mode, side), fullscreen),
            sheet,
            overlays: Overlays::default(),
        }
    }

    fn tab_window(mode: Mode, side: SidebarSide) -> (WindowScene, TabId) {
        let tab = TabId::new();
        (window(mode, side, false, Sheet::Tab(tab)), tab)
    }

    #[test]
    fn a_web_panel_gives_its_page_the_whole_panel_until_its_header_shows() {
        use crate::model::web_panel::layout::{PanelPart, grip, place};
        use tandem_settings::PanelMode;
        let (mut w, tab) = tab_window(Mode::Expanded, SidebarSide::Left);
        let panel_tab = TabId::new();
        let placed = place(
            w.chrome,
            Some((400.0, PanelMode::Docked)),
            crate::model::layout::PanelSide::Left,
        );
        let frame = placed.panel.unwrap().frame;
        w.chrome = placed.chrome;
        w.overlays.panel = Some(PanelLayer {
            tab: Some(panel_tab),
            card: frame,
            grip: grip(frame, crate::model::layout::PanelSide::Left),
            header: false,
        });
        let _ = PanelPart::Close;
        // The header is away: the page has the panel's top too.
        assert_eq!(
            w.target_at(frame.x + 100.0, frame.y + 10.0),
            page(panel_tab)
        );
        let mut shown = w.clone();
        if let Some(p) = shown.overlays.panel.as_mut() {
            p.header = true;
        }
        assert_eq!(
            shown.target_at(frame.x + 100.0, frame.y + 10.0),
            part(ChromePart::Panel)
        );
        assert_eq!(
            w.target_at(frame.x + 100.0, frame.y + 300.0),
            page(panel_tab)
        );
        assert_eq!(
            w.target_at(frame.max_x(), frame.y + 300.0),
            part(ChromePart::PanelGrip)
        );
        let c = w.chrome.content;
        assert_eq!(w.target_at(c.x + 300.0, c.y + 300.0), page(tab));
        // A peeking sidebar covers the panel.
        let mut peek = w.clone();
        peek.chrome.sidebar = Rect::new(0.0, 0.0, 240.0, H);
        peek.chrome.sidebar_floats = true;
        assert_eq!(peek.target_at(100.0, 400.0), SIDEBAR);
    }

    // Normal: the sidebar expanded beside an inset sheet.

    #[test]
    fn expanded_left_sends_the_sheet_to_the_page_and_the_rest_to_chrome() {
        let (w, tab) = tab_window(Mode::Expanded, SidebarSide::Left);
        let c = w.chrome.content;
        assert_eq!(w.target_at(120.0, 400.0), SIDEBAR);
        assert_eq!(w.target_at(c.x + 300.0, c.y + 300.0), page(tab));
        // The paper inset around the sheet drags the window.
        assert_eq!(w.target_at(W - CONTENT_INSET / 2.0, 400.0), WINDOW);
        assert_eq!(w.target_at(c.x + 300.0, CONTENT_INSET / 2.0), WINDOW);
        assert_eq!(w.target_at(c.x + 300.0, H - 1.0), WINDOW);
    }

    #[test]
    fn expanded_left_edges_are_exact() {
        let (w, tab) = tab_window(Mode::Expanded, SidebarSide::Left);
        let c = w.chrome.content;
        let s = w.chrome.sidebar;
        assert_eq!(w.target_at(s.max_x() - 0.5, 400.0), SIDEBAR);
        assert_eq!(w.target_at(s.max_x(), 400.0), page(tab));
        assert_eq!(w.target_at(c.x, c.y), page(tab));
        assert_eq!(w.target_at(c.x + 10.0, c.y - 0.5), WINDOW);
        assert_eq!(w.target_at(c.max_x() - 0.5, c.max_y() - 0.5), page(tab));
        assert_eq!(w.target_at(c.max_x(), c.max_y() - 0.5), WINDOW);
        assert_eq!(w.target_at(c.max_x() - 0.5, c.max_y()), WINDOW);
    }

    #[test]
    fn expanded_right_mirrors_and_keeps_the_strip_for_the_lights() {
        let (w, tab) = tab_window(Mode::Expanded, SidebarSide::Right);
        let c = w.chrome.content;
        assert_eq!(c.y, RIGHT_LIGHTS_TOP);
        assert_eq!(w.target_at(W - 120.0, 400.0), SIDEBAR);
        assert_eq!(w.target_at(CONTENT_INSET / 2.0, 400.0), WINDOW);
        // The traffic lights' strip above the sheet is paper.
        assert_eq!(w.target_at(20.0, RIGHT_LIGHTS_TOP / 2.0), WINDOW);
        assert_eq!(w.target_at(c.x, c.y), page(tab));
        assert_eq!(w.target_at(c.max_x() - 0.5, 400.0), page(tab));
        assert_eq!(w.target_at(c.max_x(), 400.0), SIDEBAR);
    }

    #[test]
    fn window_corners_in_normal_mode() {
        let (w, _) = tab_window(Mode::Expanded, SidebarSide::Left);
        assert_eq!(w.target_at(0.0, 0.0), SIDEBAR);
        assert_eq!(w.target_at(0.0, H - 0.5), SIDEBAR);
        assert_eq!(w.target_at(W - 0.5, 0.0), WINDOW);
        assert_eq!(w.target_at(W - 0.5, H - 0.5), WINDOW);
        let (w, _) = tab_window(Mode::Expanded, SidebarSide::Right);
        assert_eq!(w.target_at(0.0, 0.0), WINDOW);
        assert_eq!(w.target_at(W - 0.5, H - 0.5), SIDEBAR);
    }

    // Compact: the sheet edge to edge, the sidebar off screen.

    #[test]
    fn compact_gives_the_whole_window_to_the_page() {
        for side in SIDES {
            let (w, tab) = tab_window(Mode::Compact, side);
            for (x, y) in [
                (0.0, 0.0),
                (W - 0.5, 0.0),
                (0.0, H - 0.5),
                (W - 0.5, H - 0.5),
            ] {
                assert_eq!(w.target_at(x, y), page(tab), "{side:?} at {x},{y}");
            }
            assert_eq!(w.target_at(W / 2.0, H / 2.0), page(tab));
            assert_eq!(w.target_at(W, H / 2.0), PointerTarget::Nothing);
        }
    }

    #[test]
    fn the_reveal_edge_never_steals_a_click() {
        // The peek starts on pointer movement. A click in the edge still reaches the page.
        let (w, tab) = tab_window(Mode::Compact, SidebarSide::Left);
        assert_eq!(w.target_at(0.0, 400.0), page(tab));
        assert_eq!(w.target_at(PEEK_EDGE - 0.5, 400.0), page(tab));
        let (w, tab) = tab_window(Mode::Compact, SidebarSide::Right);
        assert_eq!(w.target_at(W - PEEK_EDGE + 0.5, 400.0), page(tab));
    }

    // Peek: the sidebar slides over the page.

    #[test]
    fn a_peek_reached_from_the_edge_takes_clicks_over_the_page() {
        let mut s = sidebar(Mode::Compact, SidebarSide::Left);
        assert!(s.pointer_moved(s.edge_distance(PEEK_EDGE / 2.0, 400.0, W)));
        let tab = TabId::new();
        let w = WindowScene {
            width: W,
            height: H,
            chrome: chrome_layout(W, H, &s, false),
            sheet: Sheet::Tab(tab),
            overlays: Overlays::default(),
        };
        assert_eq!(w.target_at(PEEK_EDGE / 2.0, 400.0), SIDEBAR);
        assert_eq!(w.target_at(s.width() - 0.5, 400.0), SIDEBAR);
        assert_eq!(w.target_at(s.width(), 400.0), page(tab));
    }

    #[test]
    fn the_peek_release_zone_belongs_to_the_page() {
        for side in SIDES {
            let (w, tab) = tab_window(Mode::Peek, side);
            let width = w.chrome.sidebar.width;
            let into = |d: f64| if side == SidebarSide::Right { W - d } else { d };
            assert_eq!(w.target_at(into(0.5), 0.0), SIDEBAR, "{side:?}");
            assert_eq!(w.target_at(into(0.5), H - 0.5), SIDEBAR, "{side:?}");
            assert_eq!(w.target_at(into(width - 0.5), 400.0), SIDEBAR, "{side:?}");
            // Still peeking here, but the click is the page's.
            assert_eq!(w.target_at(into(width + 1.0), 400.0), page(tab), "{side:?}");
            assert_eq!(
                w.target_at(into(width + PEEK_RELEASE - 1.0), 400.0),
                page(tab)
            );
        }
    }

    #[test]
    fn the_strip_takes_clicks_across_the_top_and_the_page_has_the_rest() {
        let (w, tab) = tab_window(Mode::Peek, SidebarSide::Top);
        let strip = w.chrome.sidebar;
        assert_eq!(w.target_at(W / 2.0, 1.0), SIDEBAR);
        assert_eq!(w.target_at(W - 1.0, strip.max_y() - 0.5), SIDEBAR);
        assert_eq!(w.target_at(W / 2.0, strip.max_y() + 1.0), page(tab));
        assert_eq!(
            w.target_at(1.0, 400.0),
            page(tab),
            "the left edge is the page's"
        );
    }

    // Native fullscreen of the whole window.

    #[test]
    fn window_fullscreen_keeps_the_same_split_of_sidebar_and_page() {
        for side in SIDES {
            let tab = TabId::new();
            let w = window(Mode::Expanded, side, true, Sheet::Tab(tab));
            let c = w.chrome.content;
            // No strip for the lights on the right: they are gone.
            assert_eq!(c.y, CONTENT_INSET);
            assert_eq!(w.target_at(c.x + 1.0, c.y + 1.0), page(tab));
            assert_eq!(w.target_at(c.x + 1.0, c.y - 1.0), WINDOW);
            let s = w.chrome.sidebar;
            assert_eq!(w.target_at(s.x + 1.0, 1.0), SIDEBAR);
            let w = window(Mode::Compact, side, true, Sheet::Tab(tab));
            assert_eq!(w.target_at(0.0, 0.0), page(tab));
            assert_eq!(w.target_at(W - 0.5, H - 0.5), page(tab));
        }
    }

    // Split view.

    fn split_window(mode: Mode, ratio: f64) -> (WindowScene, SplitPair) {
        let mut pair = SplitPair::new(TabId::new(), TabId::new());
        pair.set_ratio(ratio);
        (
            window(mode, SidebarSide::Left, false, Sheet::Split(pair)),
            pair,
        )
    }

    #[test]
    fn split_panes_each_take_their_own_clicks() {
        for mode in MODES {
            let (w, pair) = split_window(mode, 0.5);
            let c = w.chrome.content;
            let layout = SplitLayout::new(c.width, c.height, 0.5);
            let rule = layout.divider.x + c.x;
            assert_eq!(w.target_at(rule - 0.5, 400.0), page(pair.left()));
            assert_eq!(
                w.target_at(rule + layout.divider.width, 400.0),
                page(pair.right())
            );
            assert_eq!(
                w.target_at(c.max_x() - 0.5, c.max_y() - 0.5),
                page(pair.right())
            );
        }
    }

    #[test]
    fn the_split_rule_is_bare_sheet() {
        let (w, pair) = split_window(Mode::Expanded, 0.5);
        let c = w.chrome.content;
        let layout = SplitLayout::new(c.width, c.height, 0.5);
        let rule = layout.divider.x + c.x + layout.divider.width / 2.0;
        // The rule only paints. Neither page is under it, so the sheet is.
        assert_eq!(w.target_at(rule, 400.0), SHEET);
        assert_ne!(w.target_at(rule, 400.0), page(pair.left()));
    }

    #[test]
    fn split_outlines_do_not_cover_the_panes() {
        let (w, pair) = split_window(Mode::Compact, 0.3);
        // The outline rings sit over each pane's edge and only paint.
        assert_eq!(w.target_at(0.0, 0.0), page(pair.left()));
        assert_eq!(w.target_at(W - 0.5, 0.0), page(pair.right()));
    }

    #[test]
    fn split_at_its_limits_keeps_both_panes_clickable() {
        for ratio in [0.0, 1.0, f64::NAN] {
            let (w, pair) = split_window(Mode::Compact, ratio);
            assert_eq!(w.target_at(1.0, 400.0), page(pair.left()), "{ratio}");
            assert_eq!(w.target_at(W - 1.0, 400.0), page(pair.right()), "{ratio}");
        }
    }

    #[test]
    fn a_peek_covers_the_left_pane_only_where_it_shows() {
        let (w, pair) = split_window(Mode::Peek, 0.5);
        assert_eq!(w.target_at(10.0, 400.0), SIDEBAR);
        assert_eq!(
            w.target_at(w.chrome.sidebar.width + 1.0, 400.0),
            page(pair.left())
        );
    }

    // Glance.

    fn glance_window(mode: Mode) -> (WindowScene, TabId, TabId) {
        let opener = TabId::new();
        let preview = TabId::new();
        let mut w = window(mode, SidebarSide::Left, false, Sheet::Tab(opener));
        w.overlays.glance = Some(GlanceLayer {
            tab: preview,
            card: card_frame(w.chrome.content),
        });
        (w, opener, preview)
    }

    #[test]
    fn a_glance_takes_the_sheet_and_gives_its_page_the_clicks() {
        for mode in MODES {
            let (w, opener, preview) = glance_window(mode);
            let c = w.chrome.content;
            let card = card_frame(c);
            // Around the card is the scrim, which dismisses. The opener gets nothing.
            assert_eq!(
                w.target_at(c.x + 1.0, c.y + 1.0),
                part(ChromePart::GlanceScrim)
            );
            assert_eq!(
                w.target_at(card.x - 0.5, card.y + 100.0),
                part(ChromePart::GlanceScrim)
            );
            // The header is the card's.
            assert_eq!(
                w.target_at(card.x + 1.0, card.y + 1.0),
                part(ChromePart::Glance)
            );
            let header = crate::model::glance::HEADER_HEIGHT;
            assert_eq!(
                w.target_at(card.x + 1.0, card.y + header - 0.5),
                part(ChromePart::Glance)
            );
            // Below it is the preview's own page.
            assert_eq!(w.target_at(card.x + 1.0, card.y + header), page(preview));
            assert_eq!(
                w.target_at(card.max_x() - 0.5, card.max_y() - 0.5),
                page(preview)
            );
            for (x, y) in [(c.x + 1.0, c.y + 1.0), card.center()] {
                assert_ne!(w.target_at(x, y), page(opener));
            }
        }
    }

    #[test]
    fn a_glance_leaves_the_sidebar_alone() {
        let (w, _, _) = glance_window(Mode::Expanded);
        assert_eq!(w.target_at(100.0, 400.0), SIDEBAR);
    }

    #[test]
    fn a_glance_dims_a_peeking_sidebar_and_takes_its_clicks() {
        // In compact mode the scrim covers the whole window, and it sits above
        // the sidebar in the view tree, so a peek under it is dimmed. A click
        // there dismisses the Glance, as it looks like it should.
        let (w, _, _) = glance_window(Mode::Peek);
        assert_eq!(w.target_at(100.0, 400.0), part(ChromePart::GlanceScrim));
    }

    // Command bar.

    #[test]
    fn an_open_command_bar_catches_every_click_in_the_window() {
        for mode in MODES {
            let (mut w, tab) = tab_window(mode, SidebarSide::Left);
            let bar = command_bar_frame(w.chrome.content, 3);
            w.overlays.command = Some(bar);
            let (cx, cy) = bar.center();
            assert_eq!(w.target_at(cx, cy), part(ChromePart::CommandBar));
            assert_eq!(w.target_at(bar.x, bar.y), part(ChromePart::CommandBar));
            assert_eq!(w.target_at(bar.max_x(), cy), part(ChromePart::CommandScrim));
            for (x, y) in [(1.0, 1.0), (100.0, 400.0), (W - 1.0, H - 1.0)] {
                assert_eq!(w.target_at(x, y), part(ChromePart::CommandScrim));
                assert_ne!(w.target_at(x, y), page(tab));
            }
        }
    }

    #[test]
    fn the_command_bar_sits_above_a_glance() {
        let (mut w, _, _) = glance_window(Mode::Compact);
        let bar = command_bar_frame(w.chrome.content, 0);
        w.overlays.command = Some(bar);
        let (cx, cy) = bar.center();
        assert_eq!(w.target_at(cx, cy), part(ChromePart::CommandBar));
        assert_eq!(w.target_at(1.0, H - 1.0), part(ChromePart::CommandScrim));
    }

    // Find bar, pill and the downloads shelf.

    #[test]
    fn the_pill_and_find_bar_take_only_their_frames() {
        let (mut w, tab) = tab_window(Mode::Expanded, SidebarSide::Left);
        let c = w.chrome.content;
        let pill = Rect::new(c.x + 400.0, c.y + 12.0, 240.0, 32.0);
        let find = Rect::new(c.max_x() - 332.0, c.y + 52.0, 320.0, 40.0);
        w.overlays.pill = Some(pill);
        w.overlays.find = Some(find);
        assert_eq!(w.target_at(pill.x, pill.y), part(ChromePart::Pill));
        assert_eq!(w.target_at(pill.max_x(), pill.y), page(tab));
        assert_eq!(
            w.target_at(find.x + 1.0, find.y + 1.0),
            part(ChromePart::FindBar)
        );
        assert_eq!(w.target_at(find.x + 1.0, find.max_y()), page(tab));
        // Rounded corners still take clicks: AppKit hit tests frames.
        assert_eq!(
            w.target_at(pill.x + 0.2, pill.y + 0.2),
            part(ChromePart::Pill)
        );
    }

    #[test]
    fn the_trail_card_takes_its_frame_over_the_page() {
        let (mut w, tab) = tab_window(Mode::Expanded, SidebarSide::Left);
        let c = w.chrome.content;
        let trail = Rect::new(c.x + 340.0, c.y + 52.0, 360.0, 200.0);
        w.overlays.trail = Some(trail);
        let (x, y) = trail.center();
        assert_eq!(w.target_at(x, y), part(ChromePart::Trail));
        assert_eq!(w.target_at(x, trail.max_y() + 4.0), page(tab));
    }

    #[test]
    fn the_replay_card_takes_its_frame_over_the_page_and_the_trail() {
        let (mut w, tab) = tab_window(Mode::Expanded, SidebarSide::Left);
        let c = w.chrome.content;
        let trail = Rect::new(c.x + 340.0, c.y + 52.0, 360.0, 200.0);
        let replay = Rect::new(c.x + 32.0, c.y + 100.0, 600.0, 400.0);
        w.overlays.trail = Some(trail);
        w.overlays.replay = Some(replay);
        assert_eq!(
            w.target_at(c.x + 400.0, c.y + 150.0),
            part(ChromePart::Replay)
        );
        assert_eq!(
            w.target_at(c.x + 400.0, c.y + 60.0),
            part(ChromePart::Trail)
        );
        assert_eq!(
            w.target_at(replay.x + 10.0, replay.max_y() + 4.0),
            page(tab)
        );
    }

    #[test]
    fn a_peek_covers_the_find_bar_but_not_the_pill() {
        let (mut w, _) = tab_window(Mode::Peek, SidebarSide::Right);
        let find = Rect::new(W - 332.0, 12.0, 320.0, 40.0);
        let pill = Rect::new(W - 300.0, 60.0, 200.0, 32.0);
        w.overlays.find = Some(find);
        w.overlays.pill = Some(pill);
        // The find bar sits above the sidebar in the view tree.
        assert_eq!(
            w.target_at(find.x + 10.0, find.y + 10.0),
            part(ChromePart::FindBar)
        );
        assert_eq!(
            w.target_at(pill.x + 10.0, pill.y + 10.0),
            part(ChromePart::Pill)
        );
    }

    #[test]
    fn the_downloads_shelf_sits_inside_the_sidebar() {
        let (mut w, tab) = tab_window(Mode::Expanded, SidebarSide::Left);
        let shelf = Rect::new(8.0, H - 140.0, 224.0, 96.0);
        w.overlays.downloads = Some(shelf);
        assert_eq!(w.target_at(20.0, H - 100.0), part(ChromePart::Downloads));
        assert_eq!(w.target_at(20.0, H - 141.0), SIDEBAR);
        assert_eq!(w.target_at(w.chrome.content.x + 1.0, H - 100.0), page(tab));
    }

    #[test]
    fn a_hidden_sidebar_takes_its_shelf_with_it() {
        let (mut w, tab) = tab_window(Mode::Compact, SidebarSide::Left);
        // The shelf keeps its place in the sidebar, which waits off screen.
        let s = w.chrome.sidebar;
        w.overlays.downloads = Some(Rect::new(s.x + 8.0, H - 140.0, 224.0, 96.0));
        for x in [0.0, 20.0, 100.0] {
            assert_eq!(w.target_at(x, H - 100.0), page(tab));
        }
    }

    // HTML fullscreen and covers.

    #[test]
    fn a_fullscreen_page_takes_the_whole_window() {
        for mode in MODES {
            for side in SIDES {
                let (mut w, tab) = tab_window(mode, side);
                w.overlays.fullscreen = Some(tab);
                w.overlays.pill = Some(Rect::new(400.0, 12.0, 200.0, 32.0));
                w.overlays.find = Some(Rect::new(900.0, 12.0, 320.0, 40.0));
                for (x, y) in [
                    (0.0, 0.0),
                    (100.0, 400.0),
                    (410.0, 20.0),
                    (910.0, 20.0),
                    (W - 0.5, H - 0.5),
                ] {
                    assert_eq!(w.target_at(x, y), page(tab), "{side:?} at {x},{y}");
                }
            }
        }
    }

    #[test]
    fn settings_on_the_sheet_cover_its_page_but_not_the_sidebar() {
        let (mut w, tab) = tab_window(Mode::Expanded, SidebarSide::Left);
        w.overlays.page_cover = true;
        let c = w.chrome.content;
        assert_eq!(w.target_at(c.x + 10.0, c.y + 10.0), part(ChromePart::Cover));
        assert_ne!(w.target_at(c.x + 10.0, c.y + 10.0), page(tab));
        assert_eq!(w.target_at(100.0, 400.0), SIDEBAR);
    }

    #[test]
    fn a_window_cover_takes_everything() {
        let (mut w, tab) = tab_window(Mode::Peek, SidebarSide::Left);
        w.overlays.window_cover = true;
        w.overlays.fullscreen = Some(tab);
        w.overlays.command = Some(command_bar_frame(w.chrome.content, 0));
        for (x, y) in [
            (0.0, 0.0),
            (100.0, 400.0),
            (W / 2.0, 60.0),
            (W - 0.5, H - 0.5),
        ] {
            assert_eq!(w.target_at(x, y), part(ChromePart::Cover));
        }
    }

    #[test]
    fn a_page_dialog_is_not_the_page() {
        let (mut w, tab) = tab_window(Mode::Expanded, SidebarSide::Left);
        let c = w.chrome.content;
        let card = Rect::new(c.x + 300.0, c.y + 12.0, 360.0, 200.0);
        w.overlays.prompts = vec![card];
        assert_eq!(
            w.target_at(card.x + 1.0, card.y + 1.0),
            part(ChromePart::Prompt)
        );
        assert_eq!(w.target_at(card.x - 1.0, card.y + 1.0), page(tab));
        // A modal one covers its whole page.
        w.overlays.prompts = vec![c];
        assert_eq!(
            w.target_at(c.x + 1.0, c.max_y() - 1.0),
            part(ChromePart::Prompt)
        );
        assert_eq!(w.target_at(100.0, 400.0), SIDEBAR);
    }

    #[test]
    fn a_dialog_over_one_split_pane_leaves_the_other() {
        let (mut w, pair) = split_window(Mode::Compact, 0.5);
        let c = w.chrome.content;
        let left = SplitLayout::new(c.width, c.height, 0.5).left;
        w.overlays.prompts = vec![left];
        assert_eq!(w.target_at(10.0, 10.0), part(ChromePart::Prompt));
        assert_eq!(w.target_at(W - 10.0, 10.0), page(pair.right()));
    }

    #[test]
    fn an_empty_sheet_is_chrome() {
        for mode in MODES {
            let w = window(mode, SidebarSide::Left, false, Sheet::Empty);
            assert_eq!(w.target_at(W - 100.0, H / 2.0), SHEET);
        }
    }

    // Paint-only chrome over the page.

    #[test]
    fn regression_a_faded_link_pill_lets_clicks_reach_the_page() {
        // 3b8e2c3: after hovering a link, the pill at the bottom left of the
        // page faded to alpha zero and kept its frame. The account menu on
        // claude.ai, under it, stopped opening.
        for mode in MODES {
            let (mut w, tab) = tab_window(mode, SidebarSide::Left);
            let c = w.chrome.content;
            let pill = Rect::new(c.x + 8.0, c.max_y() - 32.0, 480.0, 24.0);
            // Clear of a peeking sidebar, which would take the click itself.
            let menu = (c.x + 300.0, c.max_y() - 20.0);
            w.overlays.decorations = vec![pill];
            assert_eq!(
                w.target_at(menu.0, menu.1),
                page(tab),
                "the link pill ate the click"
            );
            // Built as a plain view, the same pill eats it. This is the bug.
            let mut layers = window_scene(&w);
            layers.push(Layer::clicks(pill, part(ChromePart::Pill)));
            assert_ne!(layers.target_at(menu.0, menu.1), page(tab));
        }
    }

    #[test]
    fn the_toast_and_zoom_badge_let_clicks_through_too() {
        let (mut w, tab) = tab_window(Mode::Expanded, SidebarSide::Left);
        let c = w.chrome.content;
        let toast = Rect::new(c.x + c.width / 2.0 - 60.0, c.max_y() - 48.0, 120.0, 28.0);
        let badge = Rect::new(c.max_x() - 72.0, c.y + 12.0, 60.0, 24.0);
        w.overlays.decorations = vec![toast, badge];
        assert_eq!(w.target_at(toast.center().0, toast.center().1), page(tab));
        assert_eq!(w.target_at(badge.center().0, badge.center().1), page(tab));
    }

    #[test]
    fn decorations_never_take_a_click_anywhere() {
        let (mut w, _) = tab_window(Mode::Expanded, SidebarSide::Left);
        let before = window_scene(&w);
        w.overlays.decorations = vec![Rect::new(0.0, 0.0, W, H)];
        let after = window_scene(&w);
        for (x, y) in grid() {
            assert_eq!(after.target_at(x, y), before.target_at(x, y), "at {x},{y}");
        }
    }

    #[test]
    fn the_rounded_sheet_corner_band_lets_clicks_reach_the_page() {
        let (w, tab) = tab_window(Mode::Expanded, SidebarSide::Left);
        let c = w.chrome.content;
        assert!(w.chrome.content_radius > 0.0);
        let sheet = Layer::clicks(c, page(tab)).rounded(w.chrome.content_radius);
        for (x, y) in [
            (c.x + 0.5, c.y + 0.5),
            (c.max_x() - 0.5, c.y + 0.5),
            (c.x + 0.5, c.max_y() - 0.5),
            (c.max_x() - 0.5, c.max_y() - 0.5),
        ] {
            // The band paints paper there, over the page's square corner.
            assert!(!sheet.paints(x, y));
            assert_eq!(w.target_at(x, y), page(tab), "at {x},{y}");
        }
    }

    #[test]
    fn the_corner_band_stays_inside_the_sheet() {
        let (w, _) = tab_window(Mode::Expanded, SidebarSide::Left);
        let c = w.chrome.content;
        for layer in window_scene(&w).layers() {
            if layer.catch == super::super::Catch::PaintOnly && layer.frame.width > 0.0 {
                assert!(
                    layer.frame.x >= c.x && layer.frame.max_x() <= c.max_x(),
                    "{layer:?}"
                );
            }
        }
    }

    // Every mode at once.

    fn grid() -> impl Iterator<Item = (f64, f64)> {
        (0..=64).flat_map(|i| {
            (0..=41).map(move |j| {
                (
                    f64::from(i) * W / 64.0 - 0.25,
                    f64::from(j) * H / 41.0 - 0.25,
                )
            })
        })
    }

    #[test]
    fn a_page_is_only_ever_hit_inside_the_sheet() {
        for mode in MODES {
            for side in SIDES {
                for fullscreen in [false, true] {
                    let tab = TabId::new();
                    let w = window(mode, side, fullscreen, Sheet::Tab(tab));
                    let scene = window_scene(&w);
                    let c = w.chrome.content;
                    let s = w.chrome.sidebar;
                    for (x, y) in grid() {
                        let inside = (0.0..W).contains(&x) && (0.0..H).contains(&y);
                        let got = scene.target_at(x, y);
                        if !inside {
                            assert_eq!(got, PointerTarget::Nothing);
                        } else if s.contains(x, y) {
                            assert_eq!(got, SIDEBAR);
                        } else if c.contains(x, y) {
                            assert_eq!(got, page(tab));
                        } else {
                            assert_eq!(got, WINDOW);
                        }
                    }
                }
            }
        }
    }
}
