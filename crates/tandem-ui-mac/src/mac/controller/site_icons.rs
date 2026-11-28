//! Site icons for Essentials and pinned rows before their first visit.
//!
//! The model is `model::site_icons` and the fetching and cache are
//! `tandem-favicons`. One hub on the main thread serves every window: it starts
//! the icon service on first use, keeps the icons that arrived, and redraws each
//! window's rows and tiles when one comes in. Private windows never ask, so they
//! leave nothing in the profile.

use std::cell::RefCell;
use std::sync::Arc;

use tandem_favicons::IconService;

use super::*;
use crate::mac::main_queue::on_main;
use crate::model::Tab;
use crate::model::site_icons::{SiteIcons, wanted};

/// The icon service, the icons it delivered, and the windows to redraw.
#[derive(Default)]
struct Hub {
    service: Option<IconService>,
    icons: SiteIcons,
    windows: Vec<Weak<ChromeController>>,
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
    /// Asks for the site icons of Essentials and pinned tabs that have none.
    /// Cheap when nothing is new: each origin is asked once per run.
    pub(super) fn ask_site_icons(&self) {
        if self.kind().is_private() {
            return;
        }
        let pages = wanted(&self.browser);
        if pages.is_empty() {
            return;
        }
        HUB.with(|hub| {
            let mut hub = hub.borrow_mut();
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
            let service = hub.service.get_or_insert_with(|| {
                let profile = tandem_core::paths::default_profile_dir();
                IconService::start(
                    &profile,
                    Arc::new(|key, icon| on_main(move || arrived(key, icon))),
                )
            });
            for page in pages {
                service.request(page);
            }
        });
    }

    /// The icon a tile or row for `tab` shows: its page's, else its site's.
    pub(super) fn shown_icon(&self, tab: &Tab) -> Option<Arc<[u8]>> {
        if let Some(own) = &tab.favicon {
            return Some(Arc::clone(own));
        }
        HUB.with(|hub| hub.borrow().icons.shown(tab).cloned())
    }

    /// Redraws icons after a site icon arrived. No frames move.
    fn site_icons_changed(&mut self) {
        self.update_rows();
        self.update_tile_content();
    }
}

/// An icon came in from the service. Stores it and redraws every window.
fn arrived(key: String, icon: Arc<[u8]>) {
    let windows = HUB.with(|hub| {
        let mut hub = hub.borrow_mut();
        hub.windows.retain(|w| w.load().is_some());
        if hub.icons.set(key, icon) {
            hub.windows.clone()
        } else {
            Vec::new()
        }
    });
    for window in windows {
        if let Some(controller) = window.load() {
            controller.with_state(State::site_icons_changed);
        }
    }
}
