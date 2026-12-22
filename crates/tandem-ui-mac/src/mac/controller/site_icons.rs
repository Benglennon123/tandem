//! Site icons for Essentials, pinned rows and web panels before their first visit.
//!
//! The model is `model::site_icons` and the fetching and cache are
//! `tandem-favicons`. One hub on the main thread serves every window: it starts
//! the icon service on first use, keeps the icons that arrived, and redraws each
//! window's rows and tiles when one comes in or the appearance switches between
//! light and dark. It also keeps the favicon each Essential and pinned tab's
//! page shows, on disk by origin, so tiles keep their icons after the page
//! unloads or tandem relaunches. Private windows never ask or keep, so they
//! leave nothing in the profile. Views outside the chrome, such as the welcome's
//! Essentials picker, ask through `CoverHost` and watch for arrivals here.
//!
//! What a tile shows is picked in `model::icon_fit`, so every icon reads on its
//! tile in the current appearance.

use std::cell::RefCell;
use std::rc::{Rc, Weak as RcWeak};
use std::sync::Arc;

use objc2_app_kit::NSAppearanceCustomization;
use tandem_favicons::{Arrived, IconService, origin_key};

use super::*;
use crate::mac::main_queue::on_main;
use crate::mac::style::is_dark;
use crate::model::Tab;
use crate::model::icon_fit::{Fitted, IconFits, tiles};
use crate::model::site_icons::{SiteIcons, to_keep, wanted};

/// Told when a site icon arrives. Held weakly, so dropping it stops the calls.
pub(crate) type IconWatcher = Rc<dyn Fn()>;

/// The icon service, the icons it delivered, how each fits its tile, the
/// windows to redraw and the other views watching.
#[derive(Default)]
struct Hub {
    service: Option<IconService>,
    icons: SiteIcons,
    fits: IconFits,
    windows: Vec<Weak<ChromeController>>,
    watchers: Vec<RcWeak<dyn Fn()>>,
}

/// Calls `watcher` each time a site icon arrives, for as long as it is held.
pub(super) fn watch_site_icons(watcher: &IconWatcher) {
    let weak = Rc::downgrade(watcher);
    HUB.with(|hub| {
        let mut hub = hub.borrow_mut();
        if !hub.watchers.iter().any(|w| RcWeak::ptr_eq(w, &weak)) {
            hub.watchers.push(weak);
        }
    });
}

thread_local! {
    /// Only touched on the main thread.
    static HUB: RefCell<Hub> = RefCell::new(Hub::default());
}

/// One window's way back from the hub.
pub(super) struct SiteIconLink {
    controller: Weak<ChromeController>,
}

impl SiteIconLink {
    /// A link that redraws `controller` when icons arrive.
    pub(super) fn new(controller: &ChromeController) -> Self {
        Self {
            controller: Weak::from(controller),
        }
    }
}

impl State {
    /// Asks for the site icons of Essentials and pinned tabs, and keeps the
    /// favicons their pages showed. Cheap when nothing is new: each origin is
    /// asked once per run and each favicon kept once.
    pub(super) fn ask_site_icons(&self) {
        if self.kind().is_private() {
            return;
        }
        self.keep_favicons();
        let mut pages = wanted(&self.browser);
        if self.has_panels() {
            pages.extend(self.panels.model.items().iter().map(|p| p.url.as_str()));
        }
        self.request_icons(pages);
    }

    /// Asks the service for the icons of `pages`' sites. Never in a private
    /// window, so it leaves nothing in the profile.
    pub(super) fn request_icons<'a>(&self, pages: impl IntoIterator<Item = &'a str>) {
        if self.kind().is_private() {
            return;
        }
        let mut pages = pages.into_iter().peekable();
        if pages.peek().is_none() {
            return;
        }
        HUB.with(|hub| {
            let mut hub = hub.borrow_mut();
            self.join_hub(&mut hub);
            let service = hub.service();
            for page in pages {
                service.request(page);
            }
        });
    }

    /// Asks for the icons of `pages`' sites ahead of any already asked, for
    /// icons someone is looking at now. Never in a private window.
    pub(super) fn request_icons_first(&self, pages: &[String]) {
        if self.kind().is_private() || pages.is_empty() {
            return;
        }
        HUB.with(|hub| {
            let mut hub = hub.borrow_mut();
            self.join_hub(&mut hub);
            let service = hub.service();
            // Last first, so they keep their order at the front of the queue.
            for page in pages.iter().rev() {
                service.request_first(page);
            }
        });
    }

    /// Keeps on disk the favicons of Essentials and pinned tabs that changed
    /// since they were last kept, so their tiles show them after an unload or a
    /// relaunch. Never in a private window.
    pub(super) fn keep_favicons(&self) {
        if self.kind().is_private() {
            return;
        }
        let icons = to_keep(&self.browser);
        if icons.is_empty() {
            return;
        }
        HUB.with(|hub| {
            let mut hub = hub.borrow_mut();
            for (url, icon) in icons {
                let Some(key) = origin_key(url) else { continue };
                if hub.icons.set_seen(key, Arc::clone(icon)) {
                    hub.service().remember(url, Arc::clone(icon));
                }
            }
        });
    }

    /// Adds this window to those the hub redraws, once.
    fn join_hub(&self, hub: &mut Hub) {
        let controller = &self.site_icons.controller;
        if let Some(this) = controller.load() {
            let known = hub
                .windows
                .iter()
                .any(|w| w.load().is_some_and(|c| std::ptr::eq(&*c, &*this)));
            if !known {
                hub.windows.push(controller.clone());
            }
        }
    }

    /// True while the window draws in Ink, the dark appearance.
    fn dark(&self) -> bool {
        is_dark(&self.ui.window.effectiveAppearance())
    }

    /// What a tile or row for `tab` shows in the current appearance: the first
    /// of its page's favicon and its site's icons that reads, else one made to
    /// read, else the letter.
    pub(super) fn fitted_icon(&self, tab: &Tab) -> Fitted {
        Self::fitted_icon_on(tab, self.dark())
    }

    /// [`State::fitted_icon`] for a row that is `dark` or not, whatever the window is.
    pub(super) fn fitted_icon_on(tab: &Tab, dark: bool) -> Fitted {
        HUB.with(|hub| {
            let mut hub = hub.borrow_mut();
            let candidates = hub.icons.candidates(tab, dark);
            hub.fits.fit(&candidates, dark)
        })
    }

    /// The icon a row for a page at `url` shows, from its site's icons, or
    /// `None` for the letter. For pages with no open tab, such as history.
    pub(super) fn page_icon(&self, url: &str) -> Option<Arc<[u8]>> {
        let dark = self.dark();
        HUB.with(|hub| {
            let mut hub = hub.borrow_mut();
            let candidates = hub.icons.page_candidates(url, dark);
            hub.fits.fit(&candidates, dark).image
        })
    }

    /// The icon a row for `tab` shows, or `None` for the letter.
    pub(super) fn shown_icon(&self, tab: &Tab) -> Option<Arc<[u8]>> {
        self.fitted_icon(tab).image
    }

    /// Redraws icons after a site icon arrived or the appearance switched. No
    /// frames move.
    pub(super) fn site_icons_changed(&mut self) {
        self.update_rows();
        self.update_tile_content();
        self.update_panel_bar();
        if self.command.is_open() {
            self.render(0.0);
        }
    }
}

impl Hub {
    /// The icon service, started on first use.
    fn service(&mut self) -> &IconService {
        self.service.get_or_insert_with(|| {
            let profile = tandem_core::paths::default_profile_dir();
            IconService::start(
                &profile,
                tiles(),
                Arc::new(|key, icon| on_main(move || arrived(key, icon))),
            )
        })
    }
}

/// Icons came in from the service. Stores them and redraws every window.
fn arrived(key: String, icon: Arrived) {
    let (windows, watchers) = HUB.with(|hub| {
        let mut hub = hub.borrow_mut();
        hub.windows.retain(|w| w.load().is_some());
        hub.watchers.retain(|w| w.strong_count() > 0);
        let changed = match icon {
            Arrived::Site(icon) => hub.icons.set(key, icon),
            Arrived::Seen(icon) => hub.icons.set_seen(key, icon),
        };
        if changed {
            let watchers: Vec<IconWatcher> =
                hub.watchers.iter().filter_map(RcWeak::upgrade).collect();
            (hub.windows.clone(), watchers)
        } else {
            (Vec::new(), Vec::new())
        }
    });
    for window in windows {
        if let Some(controller) = window.load() {
            controller.with_state(State::site_icons_changed);
        }
    }
    for watcher in watchers {
        watcher();
    }
}
