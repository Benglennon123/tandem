//! The card beside a tab row the pointer rests on: the tab's icon, title and
//! site over buttons for its quickest actions.
//!
//! The timing, the buttons and the layout are `model::tab_card`. This module
//! runs its clock, draws it and passes presses on as tab actions.

use std::ptr::NonNull;

use block2::RcBlock;
use objc2_app_kit::NSWindowOrderingMode;
use objc2_foundation::{NSRunLoop, NSRunLoopCommonModes, NSTimer};

use super::tab_icon::TabIcon;
use super::*;
use crate::model::Tab;
use crate::model::tab_card::{CardButton, CardLayout, TabCard, Wait, card_buttons, heads_for_card};

/// Size of a button's symbol.
const SYMBOL: f64 = 14.0;

/// One button: its symbol over its word.
struct Tile {
    offer: CardButton,
    root: Retained<Surface>,
}

/// The card and its clock.
pub(super) struct TabCardView {
    controller: Weak<ChromeController>,
    card: TabCard,
    timer: Option<Retained<NSTimer>>,
    /// Where the pointer was last in the sidebar.
    at: (f64, f64),
    root: Retained<Surface>,
    events: Retained<EventView>,
    icon: TabIcon,
    title: Retained<NSTextField>,
    site: Retained<NSTextField>,
    tiles: Vec<Tile>,
    /// The tab on screen, `None` while the card is away or fading out.
    drawn: Option<TabId>,
}

impl TabCardView {
    /// Builds the hidden card in `window`, under `above`.
    pub(super) fn new(
        mtm: MainThreadMarker,
        controller: &ChromeController,
        window: &NSView,
        above: &NSView,
    ) -> Self {
        let layout = CardLayout::new(0);
        let root = Surface::new(mtm, Fill::Sheet, radius::ROW);
        root.set_shadow(true);
        root.setHidden(true);
        // Its buttons are in the tab's menu too, which VoiceOver opens.
        root.set_quiet(true);
        window.addSubview_positioned_relativeTo(&root, NSWindowOrderingMode::Below, Some(above));
        let icon = TabIcon::new(mtm, &root, layout.icon);
        let style = TypeStyle {
            weight: Weight::Medium,
            ..text::BODY
        };
        let title = label(mtm, "", style, Face::Ui, Color::Ink);
        title.setFrame(ns_rect(layout.title));
        root.addSubview(&title);
        let site = label(mtm, "", text::SMALL, Face::Ui, Color::Ink3);
        site.setFrame(ns_rect(layout.site));
        root.addSubview(&site);
        // Over everything: takes the pointer for the buttons.
        let events = EventView::new(mtm, Source::TabCard, true, false);
        events.set_handler(handler(controller));
        events.track_pointer();
        events.setAutoresizingMask(fill_mask());
        root.addSubview(&events);
        Self {
            controller: Weak::from(controller),
            card: TabCard::default(),
            timer: None,
            at: (0.0, 0.0),
            root,
            events,
            icon,
            title,
            site,
            tiles: Vec::new(),
            drawn: None,
        }
    }

    /// The card's view, for the window's pointer scene.
    pub(super) fn host(&self) -> &NSView {
        &self.root
    }

    /// True while the card shows, so a peeking sidebar stays for it.
    pub(super) fn is_open(&self) -> bool {
        self.drawn.is_some()
    }

    fn start(&mut self, wait: Option<Wait>) {
        let Some((generation, seconds)) = wait else {
            return;
        };
        self.stop();
        let weak = self.controller.clone();
        let block = RcBlock::new(move |_timer: NonNull<NSTimer>| {
            if let Some(controller) = weak.load() {
                controller.with_state(|s| s.tab_card_fired(generation));
            }
        });
        // SAFETY: the timer is scheduled on the main run loop, the one this runs
        // on, so the block only ever runs on the main thread that made it.
        let timer = unsafe {
            NSTimer::scheduledTimerWithTimeInterval_repeats_block(seconds, false, &block)
        };
        // SAFETY: a valid timer and the run loop's own constant.
        unsafe { NSRunLoop::currentRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes) };
        self.timer = Some(timer);
    }

    fn stop(&mut self) {
        if let Some(timer) = self.timer.take() {
            timer.invalidate();
        }
    }

    /// Draws `tab` with `offers`, unless it shows just that.
    fn draw(
        &mut self,
        mtm: MainThreadMarker,
        tab: &Tab,
        icon: Option<&NSImage>,
        offers: &[CardButton],
    ) {
        self.icon.show(tab, icon);
        set_text(&self.title, &tab.display_title());
        set_text(&self.site, &tab.host());
        if self.tiles.iter().map(|t| &t.offer).eq(offers) {
            return;
        }
        for tile in self.tiles.drain(..) {
            tile.root.removeFromSuperview();
        }
        let layout = CardLayout::new(offers.len());
        for (offer, frame) in offers.iter().zip(&layout.buttons) {
            let root = Surface::new(mtm, wash(false, false), radius::CONTROL);
            root.setFrame(ns_rect(*frame));
            let symbol = symbol_view(mtm, offer.icon, SYMBOL, Weight::Medium, Color::Ink);
            let line = text::CAPTION.line;
            let top = ((frame.height - SYMBOL - space::S4 - line) / 2.0).round();
            symbol.setFrame(ns_rect(Rect::new(0.0, top, frame.width, SYMBOL)));
            root.addSubview(&symbol);
            let word = label(mtm, offer.word, text::CAPTION, Face::Ui, Color::Ink);
            center_text(&word);
            let y = top + SYMBOL + space::S4;
            word.setFrame(ns_rect(Rect::new(0.0, y, frame.width, line)));
            root.addSubview(&word);
            self.root.addSubview(&root);
            self.tiles.push(Tile {
                offer: *offer,
                root,
            });
        }
        // Back over the buttons.
        self.events.removeFromSuperview();
        self.root.addSubview(&self.events);
    }

    /// Lights the button at `on`.
    fn light(&self, on: Option<usize>, pressed: bool) {
        for (i, tile) in self.tiles.iter().enumerate() {
            let hovered = on == Some(i);
            tile.root.set_fill(wash(hovered, hovered && pressed));
        }
    }
}

fn wash(hovered: bool, pressed: bool) -> Fill {
    Fill::Wash { hovered, pressed }
}

impl State {
    /// The pointer moved, pressed or left in the sidebar, after the sidebar
    /// itself took the event.
    pub(super) fn aim_tab_card(&mut self, kind: Pointer, x: f64, y: f64) {
        let (px, py) = std::mem::replace(&mut self.tab_card.at, (x, y));
        let wait = match kind {
            Pointer::Moved => {
                let tab = match self.hover {
                    Some(SidebarHit::Item(SidebarItem::Tab(tab)) | SidebarHit::Close(tab)) => {
                        Some(tab)
                    }
                    _ => None,
                };
                let toward = heads_for_card(self.sidebar.side(), x - px, y - py);
                self.tab_card.card.hover(tab, toward)
            }
            // The card sits just past the sidebar, so leaving may lead to it.
            Pointer::Exited => self.tab_card.card.hover(None, true),
            _ => {
                self.dismiss_tab_card();
                return;
            }
        };
        self.tab_card.start(wait);
        self.sync_tab_card();
    }

    /// Takes the card away until the pointer rests on another row.
    pub(super) fn dismiss_tab_card(&mut self) {
        self.tab_card.card.dismiss();
        self.tab_card.stop();
        self.sync_tab_card();
    }

    fn tab_card_fired(&mut self, generation: u64) {
        self.tab_card.timer = None;
        let wait = self.tab_card.card.fire(generation);
        self.tab_card.start(wait);
        self.sync_tab_card();
    }

    /// Shows, updates or fades the card to match its model. Something that
    /// covers the page or takes the sidebar away ends it.
    pub(super) fn sync_tab_card(&mut self) {
        let Some(tab) = self.tab_card.card.shown() else {
            self.fade_tab_card();
            return;
        };
        let blocked = self.drag.is_some_and(|d| d.active)
            || self.swipe.is_some()
            || self.command.is_open()
            || (self.cover_open() && !self.cover_in_page())
            || self.fullscreen_tab().is_some()
            || !self.sidebar.is_visible();
        let offers = card_buttons(&self.browser, tab);
        let place = self.row_in_window(SidebarItem::Tab(tab));
        let (false, false, Some(row), Some(shown)) = (
            blocked,
            offers.is_empty(),
            place,
            self.browser.tab(tab).cloned(),
        ) else {
            self.tab_card.card.dismiss();
            self.tab_card.stop();
            self.fade_tab_card();
            return;
        };
        let icon = self.held_icon(SidebarItem::Tab(tab));
        self.tab_card
            .draw(self.mtm, &shown, icon.as_deref(), &offers);
        let size = self.ui.root.bounds().size;
        let frame = CardLayout::new(offers.len()).frame(
            &self.chrome_now(),
            self.sidebar.side(),
            row,
            (size.width, size.height),
        );
        let root = &self.tab_card.root;
        root.setFrame(ns_rect(frame));
        if self.tab_card.drawn.replace(tab) != Some(tab) {
            self.tab_card.light(None, false);
            root.setHidden(false);
            root.setAlphaValue(0.0);
            animate(FADE_DURATION, || root.setAlphaValue(1.0));
            tracing::debug!(%tab, "tab card shown");
        }
    }

    fn fade_tab_card(&mut self) {
        if self.tab_card.drawn.take().is_none() {
            return;
        }
        let root = self.tab_card.root.clone();
        let controller = self.tab_card.controller.clone();
        animate_then(
            FADE_DURATION,
            Ease::In,
            || root.setAlphaValue(0.0),
            move || {
                if let Some(controller) = controller.load() {
                    controller.with_state(|s| {
                        // It may have come back since.
                        if !s.tab_card.is_open() {
                            s.tab_card.root.setHidden(true);
                        }
                    });
                }
            },
        );
    }

    /// The pointer is on the card.
    pub(super) fn tab_card_pointer(&mut self, kind: Pointer, x: f64, y: f64) -> bool {
        let layout = CardLayout::new(self.tab_card.tiles.len());
        let on = layout.button_at(x, y);
        match kind {
            Pointer::Exited => {
                self.tab_card.card.on_card(false);
                self.sync_tab_card();
            }
            Pointer::Moved => {
                self.tab_card.card.on_card(true);
                self.tab_card.light(on, false);
            }
            Pointer::Down | Pointer::Dragged => self.tab_card.light(on, true),
            Pointer::Up => {
                let offer = on.and_then(|i| self.tab_card.tiles.get(i)).map(|t| t.offer);
                if let (Some(offer), Some(tab)) = (offer, self.tab_card.drawn) {
                    self.dismiss_tab_card();
                    self.tab_action(tab, offer.action);
                    self.render(ROWS_DURATION);
                }
            }
            Pointer::Secondary | Pointer::Middle => {}
        }
        true
    }

    /// Where a row of the space showing sits in the window.
    pub(super) fn row_in_window(&self, item: SidebarItem) -> Option<Rect> {
        let bar = self.bar_if_top();
        let (width, _) = self.sidebar_size();
        let layout = self.space_layout(self.browser.active_space(), width, bar.as_ref());
        let (x, y) = self.page_origin_in_window();
        Some(layout.rect_of(item)?.offset(x, y))
    }
}

impl ChromeController {
    /// Rests the pointer on `tab`'s row, through the sidebar's own events, for
    /// the screenshots.
    pub(crate) fn rest_on_tab(&self, tab: TabId) {
        let found = self.with_state(|s| {
            let (x, y) = s.row_in_window(SidebarItem::Tab(tab))?.center();
            let at = s.chrome_now().sidebar;
            Some((s.ui.sidebar.clone(), x - at.x, y - at.y))
        });
        if let Some((sidebar, x, y)) = found.flatten() {
            let kind = Pointer::Moved;
            sidebar.send(ViewEvent::Pointer {
                kind,
                x,
                y,
                clicks: 0,
            });
        }
    }
}
