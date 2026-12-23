//! Pointer input on the tab strip. The tab row goes to the shared page code in
//! page coordinates, the toolbar row to the toolbar, and the strip's buttons
//! are handled here.
//!
//! Closing a tab with the pointer keeps the other tabs at their width until the
//! pointer leaves the tab row, so the next close button comes under it and you
//! can close several in a row without aiming again.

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
    ) -> bool {
        let bar = self.strip_bar();
        let layout = self.space_layout(self.browser.active_space(), 0.0, Some(&bar));
        let (px, py) = (x - bar.tabs.x, y - bar.tabs.y);
        // A drag keeps going wherever the pointer goes.
        if self.drag.is_some() && matches!(kind, Pointer::Dragged | Pointer::Up) {
            return self.page_pointer(kind, &layout, px, py, true);
        }
        let button = strip_button_at(&bar, x, y);
        let on_tools = y >= TRAFFIC_LIGHT_ZONE;
        self.ui.strip.on_tools.set(on_tools);
        if kind == Pointer::Exited || on_tools {
            self.let_tabs_grow();
        }
        match kind {
            Pointer::Moved => self.strip_hover(button),
            Pointer::Exited => self.strip_hover(None),
            _ => {}
        }
        if let (Pointer::Down, Some(button)) = (kind, button) {
            self.strip_press(button, &bar);
            return true;
        }
        if kind == Pointer::Secondary && button == Some(StripButton::Space) {
            self.strip_press(StripButton::Space, &bar);
            return true;
        }
        if on_tools {
            if self.hover.take().is_some() {
                self.update_fills();
            }
            return self.chrome_pointer(kind, bar.chrome.hit(x, y));
        }
        self.leave_chrome();
        let inside = bar.tabs.contains(x, y);
        let closing = match (kind, layout.hit(px, py)) {
            (Pointer::Down, Some(SidebarHit::Close(tab)))
            | (
                Pointer::Middle,
                Some(SidebarHit::Close(tab) | SidebarHit::Item(SidebarItem::Tab(tab))),
            ) => layout.rect_of(SidebarItem::Tab(tab)),
            _ => None,
        };
        if let Some(rect) = closing.filter(|r| !layout::is_icon_row(r.width)) {
            self.ui.strip.held.set(Some(rect.width));
        }
        let handled = self.page_pointer(kind, &layout, px, py, inside);
        if closing.is_some() {
            // Another tab slid under the still pointer.
            let layout = self.space_layout(self.browser.active_space(), 0.0, Some(&bar));
            self.page_pointer(Pointer::Moved, &layout, px, py, inside);
        }
        if kind == Pointer::Secondary && !handled {
            self.request_menu(tab_menu::MenuTarget::Strip, x, y);
            return true;
        }
        handled
    }

    /// Lets the tabs share the row again after closing some with the pointer.
    fn let_tabs_grow(&mut self) {
        if self.ui.strip.held.take().is_some() {
            self.render(ROWS_DURATION);
        }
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
                let duration = self.show_downloads();
                self.render(duration);
            }
            StripButton::Agents => self.agents_press(),
            // Runs on the next turn of the run loop, after this event.
            StripButton::Update => crate::mac::updater::restart_to_update(),
            StripButton::Account => self.account_press(),
            // The page needs the state free, so it opens after this event.
            StripButton::Settings => self
                .deferred
                .push((Command::OpenSettings, tandem_telemetry::Via::Mouse)),
        }
    }
}

/// The strip button under a point, if any.
fn strip_button_at(bar: &StripBar, x: f64, y: f64) -> Option<StripButton> {
    [
        (Some(bar.space), StripButton::Space),
        (bar.update, StripButton::Update),
        (bar.downloads, StripButton::Downloads),
        (Some(bar.agents), StripButton::Agents),
        (Some(bar.settings), StripButton::Settings),
        (bar.account, StripButton::Account),
    ]
    .into_iter()
    .find(|(rect, _)| rect.is_some_and(|r| r.contains(x, y)))
    .map(|(_, button)| button)
}
