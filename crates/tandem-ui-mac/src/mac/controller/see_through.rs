//! Shows the page's own color through the active tab, and asks the page for it.
//! The rules are `model::see_through`.

use std::ptr::NonNull;
use std::time::{Duration, Instant};

use block2::RcBlock;
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua,
    NSEvent, NSEventType,
};
use objc2_foundation::{NSRunLoop, NSRunLoopCommonModes, NSTimer};

use super::*;
use crate::model::Space;
use crate::model::see_through::{Follow, PagePoint, under_sidebar, wants_dark};
use crate::tokens::Rgb;

/// Keys that scroll a page: space, Home, Page Up, End, Page Down, and the up and
/// down arrows.
const SCROLL_KEYS: [u16; 7] = [49, 115, 116, 119, 121, 125, 126];

/// How long the clock waits for a busy page's answer before it asks again, so asks
/// never pile up there. A page that has not painted never answers.
const PATIENCE: Duration = Duration::from_millis(250);

/// What one window last asked its page, and the clock that asks again.
pub(super) struct SeeThrough {
    controller: Weak<ChromeController>,
    follow: Follow,
    timer: Option<Retained<NSTimer>>,
    asked: Option<(TabId, PagePoint)>,
    /// When the ask still out was sent.
    waiting: Option<Instant>,
}

impl SeeThrough {
    /// Reports to `controller`.
    pub(super) fn new(controller: &ChromeController) -> Self {
        Self {
            controller: Weak::from(controller),
            follow: Follow::default(),
            timer: None,
            asked: None,
            waiting: None,
        }
    }

    /// Starts the clock over, or leaves it be for `None`.
    fn schedule(&mut self, after: Option<Duration>) {
        let Some(after) = after else { return };
        if let Some(timer) = self.timer.take() {
            timer.invalidate();
        }
        let weak = self.controller.clone();
        let block = RcBlock::new(move |_timer: NonNull<NSTimer>| {
            if let Some(controller) = weak.load() {
                controller.with_state(State::see_through_fired);
            }
        });
        // SAFETY: the timer is scheduled on the main run loop, the one this runs
        // on, so the block only ever runs on the main thread that made it.
        let timer = unsafe {
            NSTimer::scheduledTimerWithTimeInterval_repeats_block(
                after.as_secs_f64(),
                false,
                &block,
            )
        };
        // Lets macOS fire it along with other work.
        timer.setTolerance(after.as_secs_f64() / 5.0);
        // Common modes, so it runs while a scroll is tracked too.
        // SAFETY: a valid timer and the run loop's own constant.
        unsafe { NSRunLoop::currentRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes) };
        self.timer = Some(timer);
    }
}

/// The appearance whose ink reads on `page`, or `None` for the window's own.
pub(super) fn appearance_for(page: Option<Rgb>) -> Option<Retained<NSAppearance>> {
    // SAFETY: reading immutable framework constants.
    let (aqua, dark) = unsafe { (NSAppearanceNameAqua, NSAppearanceNameDarkAqua) };
    NSAppearance::appearanceNamed(if wants_dark(page?) { dark } else { aqua })
}

impl State {
    /// True when `item`'s row opens onto the page in `space`: the active tab's, and
    /// its split mate's, as the two are cut as one. In the strip no tab joins the page.
    pub(super) fn shows_page(&self, space: &Space, item: SidebarItem) -> bool {
        !self.on_top()
            && item.tab().is_some_and(|tab| {
                space.active() == Some(tab) || (self.has_hole(space) && space.is_on_page(tab))
            })
    }

    /// The page color `item` shows in `space`: the active tab's page's.
    pub(super) fn seen_through(&self, space: &Space, item: SidebarItem) -> Option<Rgb> {
        if !self.shows_page(space, item) {
            return None;
        }
        self.browser.tab(space.active()?)?.page_color
    }

    /// Dresses `row` for the page color it shows, or for the window again. Every
    /// token in it then resolves to the ink that reads there.
    pub(super) fn dress_row(row: &RowViews, seen: Option<Rgb>) {
        let dark = seen.map(wants_dark);
        if row.dressed.replace(dark) == dark {
            return;
        }
        row.root.setAppearance(appearance_for(seen).as_deref());
    }

    /// Records the color a tab's page shows beside its row.
    pub(crate) fn set_tab_page_color(&mut self, tab: TabId, page: Rgb) {
        if self.is_mounted(tab) {
            self.see_through.waiting = None;
        }
        let Some(old) = self.browser.tab(tab).map(|t| t.page_color) else {
            return;
        };
        if old != Some(page) && self.browser.set_page_color(tab, page).is_ok() {
            tracing::debug!(%tab, color = format_args!("{:06x}", page.argb() & 0xFF_FFFF), "page color changed");
            // Icons and status lines only know dark from light.
            if old.map(wants_dark) != Some(wants_dark(page)) {
                self.update_rows();
            }
            self.update_fills();
            // It may be easing to another color.
            if self.tab_shown() {
                self.page_moved(tab);
            }
        }
    }

    /// A tab's page painted a new document. Reads its color at once.
    pub(crate) fn tab_painted(&mut self, tab: TabId) {
        if self.is_mounted(tab) {
            self.ask_page_color();
            self.page_moved(tab);
        }
    }

    /// A tab's page may show another color soon: it scrolled, moved to another
    /// address or was clicked.
    pub(super) fn page_moved(&mut self, tab: TabId) {
        if self.is_mounted(tab) && self.edge_point().is_some() {
            let after = self.see_through.follow.moved(self.tab_shown());
            self.see_through.schedule(after);
        }
    }

    /// A real mouse, scroll or key event reached the window.
    pub(super) fn page_may_move(&mut self, event: &NSEvent) {
        let moves = match event.r#type() {
            NSEventType::ScrollWheel | NSEventType::LeftMouseDown => true,
            NSEventType::KeyDown => SCROLL_KEYS.contains(&event.keyCode()),
            _ => false,
        };
        if !moves || event.windowNumber() != self.ui.window.windowNumber() {
            return;
        }
        if let Some(tab) = self.ui.mounted.as_ref().map(|m| m.0) {
            self.page_moved(tab);
        }
    }

    /// Asks the page when its row sits by another part of it than last time, as after
    /// a tab switch. Starts the clock when the tab comes to show.
    pub(super) fn sync_page_color(&mut self) {
        let here = self.ui.mounted.as_ref().map(|m| m.0).zip(self.edge_point());
        if here.is_some() && self.see_through.asked != here {
            self.ask_page_color();
        }
        if self.tab_shown() {
            let after = self.see_through.follow.moved(true);
            self.see_through.schedule(after);
        }
    }

    /// True while a human can see the active tab beside or over its page.
    fn tab_shown(&self) -> bool {
        self.sidebar.is_visible() && self.edge_point().is_some() && self.window_visible()
    }

    fn see_through_fired(&mut self) {
        let waiting = self.see_through.waiting;
        if waiting.is_none_or(|since| since.elapsed() > PATIENCE) {
            self.ask_page_color();
        }
        let after = self.see_through.follow.asked(self.tab_shown());
        self.see_through.schedule(after);
    }

    fn ask_page_color(&mut self) {
        let Some(tab) = self.ui.mounted.as_ref().map(|m| m.0) else {
            return;
        };
        let Some(point) = self.edge_point() else {
            return;
        };
        self.see_through.asked = Some((tab, point));
        self.see_through.waiting = Some(Instant::now());
        self.content.ask_page_color(tab, point);
    }

    fn is_mounted(&self, tab: TabId) -> bool {
        self.ui.mounted.as_ref().is_some_and(|m| m.0 == tab)
    }

    /// The point on the shown page to read for its row: just past the row's end, or
    /// under the row in a sidebar that floats. `None` with no row. A sidebar that is
    /// away counts as slid out, so its tab has the right color from its first frame.
    fn edge_point(&self) -> Option<PagePoint> {
        if self.on_top() {
            return None;
        }
        let (tab, view) = self.ui.mounted.as_ref()?;
        let row = &self.active_row(SidebarItem::Tab(*tab))?.root;
        let (size, height) = (view.bounds().size, row.bounds().size.height);
        let host = &self.ui.sidebar_host;
        let width = host.bounds().size.width;
        let side = self.sidebar.side();
        let x = if self.sidebar.is_compact() {
            under_sidebar(side, width, size.width)
        } else {
            let past = match side {
                SidebarSide::Right => -1.0,
                _ => width + 1.0,
            };
            host.convertPoint_toView(NSPoint::new(past, 0.0), Some(view))
                .x
        };
        let middle = NSPoint::new(0.0, height / 2.0);
        let on_row = row.convertPoint_toView(middle, Some(view));
        let y = if view.isFlipped() {
            on_row.y
        } else {
            size.height - on_row.y
        };
        PagePoint::new(x, y, height, (size.width, size.height))
    }
}
