//! Glance: a Shift-clicked link previewed in a floating card over the active tab.
//!
//! The model is [`crate::model::glance`]. This module owns the card's views and the
//! preview's page view, and keeps them in step with the model on every render:
//!
//! - `card`: the scrim, the sheet, the header and its buttons.
//! - `keys`: Escape dismisses and Command-Return promotes, while a Glance is open.
//! - `grow`: the card growing from the link, back toward it, and onto the page.
//!
//! The preview's page is a real page with its own [`TabId`], asked from the content
//! source like any tab's. Dismissing drops it. "Open as tab" moves the same view into
//! the sidebar below the opener, so the page does not load again. The window's
//! [`crate::model::PageViews`] holds the preview's page, so it is counted with the rest.

mod card;
mod grow;
pub(super) mod keys;

use objc2::MainThreadMarker;
use objc2::Message as _;
use objc2::rc::{Retained, Weak};
use objc2_app_kit::NSView;
use tandem_core::{SessionId, TabId};

use super::{ChromeController, ROWS_DURATION, State, fill_mask};
use crate::mac::style::{FADE_DURATION, animate, animate_then, reduce_motion};
use crate::mac::{MenuLine, pop_up_at_pointer};
use crate::model::SpaceId;
use crate::model::glance::{CardMotion, Glances, card_frame};
use crate::model::layout::{ChromeLayout, Rect};
use crate::model::side_page::PageReport;
use crate::tokens::motion::{self, Ease};

/// Where the spaces start in the header's space menu, after its heading and rule.
const SPACE_MENU_FIRST: usize = 2;

/// The window's Glance: its model, its card and the preview's page.
pub(super) struct GlanceCard {
    pub(super) glances: Glances,
    card: card::Card,
    controller: Weak<ChromeController>,
    /// Watches Escape and Command-Return while a Glance is open.
    keys: Option<keys::KeyMonitor>,
    /// The card fading out after a dismiss or a promote, if it is.
    leaving: Option<Leaving>,
    /// Counts fades out, so a finished fade knows whether it is still the latest.
    fades: u64,
    /// The profile the preview's page was made in, `None` for Default.
    page_profile: Option<SessionId>,
    /// Where the pointer was as the link was Shift-clicked, in the root view's
    /// coordinates from its top left. The card grows from there and draws back
    /// toward it.
    link: Option<(f64, f64)>,
    /// The view the card sits in, for placing the pointer.
    root: Retained<NSView>,
}

/// How the card leaves.
#[derive(Debug, Clone, Copy)]
enum Exit {
    /// Dismissed: it draws back toward the link as it fades.
    Dismiss,
    /// Opened as a tab: it grows onto the page sheet, `content`, as it fades.
    Promote(Rect),
}

/// A card on its way out.
struct Leaving {
    /// Which fade this is, from [`GlanceCard::fades`].
    fade: u64,
    /// The dismissed page, dropped once the card is gone. None after a promote,
    /// whose page already lives in its tab.
    page: Option<TabId>,
}

impl GlanceCard {
    /// The card's view, for working out what a click lands on.
    pub(super) fn host(&self) -> &NSView {
        &self.card.host
    }

    /// Builds the hidden card inside `root`, below `above` so the command bar covers it.
    pub(super) fn new(
        mtm: MainThreadMarker,
        controller: &ChromeController,
        root: &NSView,
        above: &NSView,
    ) -> Self {
        Self {
            glances: Glances::default(),
            card: card::Card::new(mtm, controller, root, above),
            controller: Weak::from(controller),
            keys: None,
            leaving: None,
            fades: 0,
            page_profile: None,
            link: None,
            root: root.retain(),
        }
    }
}

impl State {
    /// Previews `url` in a Glance over `opener`, as a Shift-clicked link asks. A link
    /// from a tab that is not on screen opens as a tab instead.
    pub(crate) fn open_glance(&mut self, opener: TabId, url: &str) {
        let active = self.browser.active_tab().map(|t| t.id);
        if active != Some(opener) && !self.glance.glances.holds(opener) {
            self.open_tab(url);
            return;
        }
        let space = self.browser.active_space().id();
        self.glance.link = self.pointer_in_root();
        let opened = self.glance.glances.open(opener, space, url);
        crate::mac::usage::feature(self.mtm, tandem_telemetry::Feature::GlanceOpened);
        if let Some(old) = opened.replaced {
            self.drop_glance_page(old);
        }
        self.render(0.0);
    }

    /// Closes the Glance and gives focus back to the page under it.
    pub(crate) fn dismiss_glance(&mut self) {
        if let Some(tab) = self.glance.glances.dismiss() {
            self.leave_glance(Some(tab), Exit::Dismiss);
            if let Some(active) = self.browser.active_tab().map(|t| t.id) {
                self.content.focus_page(active);
            }
            self.render(0.0);
        }
    }

    /// Turns the Glance into a real tab just below its opener, keeping its page.
    pub(crate) fn promote_glance(&mut self) {
        let Some(promotion) = self.glance.glances.promote() else {
            return;
        };
        let id = promotion.tab.id;
        crate::mac::usage::feature(self.mtm, tandem_telemetry::Feature::GlanceKept);
        match self.tab_views.promote_glance(id) {
            Some(Ok(view)) => {
                view.removeFromSuperview();
                // Should its space's profile differ, the page loads again there.
                self.view_profiles.insert(id, self.glance.page_profile);
            }
            Some(Err((tab, view))) => {
                view.removeFromSuperview();
                self.content.tab_closed(tab);
            }
            None => {}
        }
        let content = rect_of(&self.glance.card.scrim.frame());
        self.leave_glance(None, Exit::Promote(content));
        // Below its opener in the opener's space, else at the end of the space
        // picked in the header, which then shows, as a quick window does.
        let other = (self.browser.active_space().id() != promotion.space)
            .then(|| self.space_index(promotion.space))
            .flatten();
        match other {
            Some(index) => {
                self.browser.switch_space(index);
                self.browser.attach(promotion.tab);
                tracing::info!(tab = %id, "glance opened as a tab in another space");
            }
            None => {
                self.browser.insert_below(promotion.tab, promotion.opener);
            }
        }
        self.history_url_committed(id);
        self.render(ROWS_DURATION);
    }

    /// True when `tab` is the open Glance's page.
    pub(crate) fn holds_glance(&self, tab: TabId) -> bool {
        self.glance.glances.holds(tab)
    }

    /// Takes a page report for the Glance's page. Returns false if `tab` is not it.
    pub(super) fn glance_report(&mut self, tab: TabId, report: PageReport<'_>) -> bool {
        let glances = &mut self.glance.glances;
        if !glances.holds(tab) {
            return false;
        }
        if glances.report(tab, report)
            && let Some(g) = glances.current()
        {
            self.glance.card.set_header(&g.host(), &g.title());
        }
        true
    }

    /// Shows the card over the active tab while its Glance is open, and hides it
    /// otherwise. A Glance whose opener left the screen is dismissed here.
    pub(super) fn sync_glance(&mut self, chrome: &ChromeLayout) {
        let active = self.browser.active_tab().map(|t| t.id);
        if let Some(gone) = self.glance.glances.follow_active(active) {
            self.drop_glance_page(gone);
        }
        let Some(glance) = self.glance.glances.current().cloned() else {
            self.glance.keys = None;
            // A card fading out hides itself when the fade ends.
            if self.glance.leaving.is_none() {
                self.glance.card.set_hidden(true);
            }
            return;
        };
        // A Glance opened while the last one was still fading out takes its card
        // back from wherever the fade had got to.
        let returning = self.glance.leaving.take();
        if let Some(Leaving {
            page: Some(old), ..
        }) = returning
        {
            self.drop_glance_page(old);
        }

        let card = card_frame(chrome.content);
        self.glance
            .card
            .layout(chrome.content, chrome.content_radius, card);
        self.glance.card.set_header(&glance.host(), &glance.title());
        // Private windows have one context and no profiles, and with one space
        // there is nothing to choose, so neither shows the space.
        let choice = !self.kind().is_private() && self.browser.spaces().len() > 1;
        let space_name = choice
            .then(|| self.space_index(glance.space))
            .flatten()
            .map(|i| self.browser.spaces()[i].name().to_owned());
        self.glance.card.set_space(space_name.as_deref());

        if self.tab_views.glance() != Some(glance.tab.id) {
            let mtm = self.mtm;
            let profile = self.glance_profile(glance.space, glance.opener);
            self.glance.page_profile = profile;
            let view = self.content.view_for_tab(&glance.tab, profile, mtm);
            view.setFrame(self.glance.card.page.bounds());
            view.setAutoresizingMask(fill_mask());
            self.glance.card.page.addSubview(&view);
            if let Some((_, old)) = self.tab_views.show_glance(glance.tab.id, view) {
                old.removeFromSuperview();
            }
            self.content.tab_shown(glance.tab.id);
            tracing::debug!(tab = %glance.tab.id, host = %glance.host(), "glance shown");
        }

        let (scrim, host) = (
            self.glance.card.scrim.clone(),
            self.glance.card.host.clone(),
        );
        if host.isHidden() {
            self.glance.card.set_hidden(false);
            if !reduce_motion() {
                // The card grows from the link as it fades in, so it reads as
                // coming from the click. It scales on the render server: the
                // page inside never resizes on the way.
                scrim.setAlphaValue(0.0);
                host.setAlphaValue(0.0);
                let from = CardMotion::from_link(card, self.glance.link);
                grow::arrive(&host, from, motion::LAYOUT_MIN, Ease::Out);
                animate(FADE_DURATION, || {
                    scrim.setAlphaValue(1.0);
                    host.setAlphaValue(1.0);
                });
            }
        } else if returning.is_some() {
            self.glance.card.set_leaving(false);
            grow::settle(&host);
            animate(FADE_DURATION, || {
                scrim.setAlphaValue(1.0);
                host.setAlphaValue(1.0);
            });
        }
        if self.glance.keys.is_none() {
            self.glance.keys = keys::watch(&self.glance.controller);
        }
    }

    /// The profile a Glance in `space` loads in: that space's, or the opener's
    /// when the space has gone.
    fn glance_profile(&self, space: SpaceId, opener: TabId) -> Option<SessionId> {
        match self.space_index(space) {
            Some(i) => self.browser.spaces()[i].profile(),
            None => self.browser.profile_of(opener),
        }
    }

    /// Where `space` sits in the window's list of spaces.
    fn space_index(&self, space: SpaceId) -> Option<usize> {
        self.browser.spaces().iter().position(|s| s.id() == space)
    }

    /// The header's space menu: a heading that says what the choice means, then
    /// every space by name, the Glance's own checked. The spaces start at
    /// [`SPACE_MENU_FIRST`]. `None` while no Glance is open.
    fn glance_space_menu(&self) -> Option<Vec<MenuLine>> {
        let current = self.glance.glances.current()?.space;
        let mut lines = vec![
            MenuLine::Choice {
                title: "Use sign-ins from".to_owned(),
                checked: false,
                enabled: false,
            },
            MenuLine::Separator,
        ];
        lines.extend(self.browser.spaces().iter().map(|s| MenuLine::Choice {
            title: s.name().to_owned(),
            checked: s.id() == current,
            enabled: true,
        }));
        Some(lines)
    }

    /// Moves the Glance to the space at `index`. A space of another profile
    /// loads the page again, signed in as that space.
    fn move_glance_to(&mut self, index: usize) {
        let Some((space, profile)) = self
            .browser
            .spaces()
            .get(index)
            .map(|s| (s.id(), s.profile()))
        else {
            return;
        };
        let reload = profile != self.glance.page_profile;
        let Some(moved) = self.glance.glances.move_to(space, reload) else {
            return;
        };
        tracing::info!(reload, "glance moved to another space");
        if let Some(old) = moved.dropped {
            self.drop_glance_page(old);
        }
        self.render(0.0);
    }

    /// Where the pointer is now, in the root view's coordinates from its top left.
    fn pointer_in_root(&self) -> Option<(f64, f64)> {
        let root = &self.glance.root;
        let at =
            root.convertPoint_fromView(self.ui.window.mouseLocationOutsideOfEventStream(), None);
        let y = if root.isFlipped() {
            at.y
        } else {
            root.bounds().size.height - at.y
        };
        Some((at.x, y))
    }

    /// Drops the Glance without a render, as the window closes.
    pub(super) fn drop_glance(&mut self) {
        self.glance.keys = None;
        if let Some(Leaving {
            page: Some(tab), ..
        }) = self.glance.leaving.take()
        {
            self.drop_glance_page(tab);
        }
        if let Some(tab) = self.glance.glances.dismiss() {
            self.drop_glance_page(tab);
        }
    }

    /// Fades the card and scrim out, then hides them and drops `page`, the
    /// dismissed Glance's page. Keeping the page until the card is gone means the
    /// card never fades out blank. With Reduce Motion it is a cut.
    fn leave_glance(&mut self, page: Option<TabId>, exit: Exit) {
        self.glance.keys = None;
        if let Some(Leaving {
            page: Some(old), ..
        }) = self.glance.leaving.take()
        {
            self.drop_glance_page(old);
        }
        let card = &self.glance.card;
        if reduce_motion() || card.host.isHidden() {
            card.set_hidden(true);
            if let Some(tab) = page {
                self.drop_glance_page(tab);
            }
            return;
        }
        self.glance.fades += 1;
        let fade = self.glance.fades;
        self.glance.leaving = Some(Leaving { fade, page });
        let (scrim, host) = (card.scrim.clone(), card.host.clone());
        // Clicks fall through the fading card to the page below, so nothing on
        // screen waits on the fade.
        scrim.set_passive(true);
        host.set_passive(true);
        let frame = rect_of(&host.frame());
        let (to, duration) = match exit {
            Exit::Dismiss => (
                CardMotion::from_link(frame, self.glance.link),
                FADE_DURATION,
            ),
            Exit::Promote(content) => {
                // The page is in its tab already, under the card. A hollow card,
                // its header and edge, grows out to the page's edges, so the page
                // shows through the whole way.
                card.set_hollow(true);
                (CardMotion::onto(frame, content), motion::LAYOUT_MIN)
            }
        };
        let ease = match exit {
            Exit::Dismiss => Ease::In,
            Exit::Promote(_) => Ease::Out,
        };
        grow::leave(&host, to, duration, ease);
        let controller = self.glance.controller.clone();
        animate_then(
            duration,
            Ease::In,
            || {
                scrim.setAlphaValue(0.0);
                host.setAlphaValue(0.0);
            },
            move || {
                if let Some(controller) = controller.load() {
                    controller.with_state(|s| s.glance_left(fade));
                }
            },
        );
    }

    /// Finishes fade `fade`, unless a newer Glance took the card back first.
    fn glance_left(&mut self, fade: u64) {
        if self.glance.leaving.as_ref().is_none_or(|l| l.fade != fade) {
            return;
        }
        if let Some(Leaving {
            page: Some(tab), ..
        }) = self.glance.leaving.take()
        {
            self.drop_glance_page(tab);
        }
        if !self.glance.glances.is_open() {
            self.glance.card.set_hidden(true);
        }
    }

    /// Removes the Glance page view for `tab` and tells the content source.
    fn drop_glance_page(&mut self, tab: TabId) {
        if let Some(view) = self.tab_views.release_glance(tab) {
            view.removeFromSuperview();
        }
        self.content.tab_closed(tab);
    }
}

impl ChromeController {
    /// Lists the spaces under the pointer, from the Glance header's space
    /// button, and moves the Glance to the one picked. The menu runs its own
    /// event loop, so the state is not held while it is open.
    pub(super) fn choose_glance_space(&self) {
        let Some(Some(lines)) = self.with_state(|s| s.glance_space_menu()) else {
            return;
        };
        if let Some(index) = pop_up_at_pointer(&lines).and_then(|i| i.checked_sub(SPACE_MENU_FIRST))
        {
            self.with_state(|s| s.move_glance_to(index));
        }
    }
}

/// An AppKit frame as a layout rectangle.
fn rect_of(frame: &objc2_foundation::NSRect) -> Rect {
    Rect::new(
        frame.origin.x,
        frame.origin.y,
        frame.size.width,
        frame.size.height,
    )
}
