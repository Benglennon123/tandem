//! Pointer input on the tab strip. The tab row goes to the shared page code in
//! page coordinates, the toolbar row to the toolbar, and the strip's own
//! buttons are handled here.

use super::views::StripButton;
use super::*;
use crate::model::layout::TRAFFIC_LIGHT_ZONE;

impl State {
    /// A pointer event on the strip, in strip coordinates.
    pub(in crate::mac::controller) fn strip_pointer(
        &mut self,
        kind: Pointer,
        x: f64,
        y: f64,
        clicks: isize,
    ) -> bool {
        let bar = self.strip_bar();
        let layout = self.space_layout(self.browser.active_space(), 0.0, Some(&bar));
        let (px, py) = (x - bar.tabs.x, y - bar.tabs.y);
        // A drag keeps going wherever the pointer goes.
        if self.drag.is_some() && matches!(kind, Pointer::Dragged | Pointer::Up) {
            return self.page_pointer(kind, &layout, px, py, clicks, true);
        }
        let button = strip_button_at(&bar, x, y);
        match kind {
            Pointer::Moved => self.strip_hover(button),
            Pointer::Exited => self.strip_hover(None),
            _ => {}
        }
        if let (Pointer::Down, Some(button)) = (kind, button) {
            self.strip_press(button, &bar);
            return true;
        }
        if y >= TRAFFIC_LIGHT_ZONE {
            if self.hover.take().is_some() {
                self.update_fills();
            }
            return self.chrome_pointer(kind, bar.chrome.hit(x, y));
        }
        self.leave_chrome();
        let inside = bar.tabs.contains(x, y);
        self.page_pointer(kind, &layout, px, py, clicks, inside)
    }

    /// A press on one of the strip's own buttons.
    fn strip_press(&mut self, button: StripButton, bar: &StripBar) {
        match button {
            StripButton::Space => {
                // The menu drops from the button's bottom left.
                let at = bar.space;
                self.request_menu(tab_menu::MenuTarget::Spaces, at.x, at.max_y() + space::S4);
            }
            StripButton::Downloads => {
                let shelf = &self.ui.strip.shelf_open;
                shelf.set(!shelf.get());
                self.render(0.0);
            }
            // The page needs the state free, so it opens after this event.
            StripButton::Settings => self.deferred.push(Command::OpenSettings),
        }
    }
}

/// The strip button under a point, if any.
fn strip_button_at(bar: &StripBar, x: f64, y: f64) -> Option<StripButton> {
    if bar.space.contains(x, y) {
        Some(StripButton::Space)
    } else if bar.downloads.is_some_and(|d| d.contains(x, y)) {
        Some(StripButton::Downloads)
    } else if bar.settings.contains(x, y) {
        Some(StripButton::Settings)
    } else {
        None
    }
}
