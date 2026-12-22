//! Routes events from the chrome's event views to the part that handles them.

use super::*;

impl State {
    /// Routes an event from one of the chrome's event views.
    pub(super) fn handle(&mut self, source: Source, event: ViewEvent) -> bool {
        match (source, event) {
            (Source::Root, ViewEvent::Resized) => {
                self.follow_fullscreen();
                self.render(0.0);
                true
            }
            // Icons are fitted to the tile of one appearance. Fit them again.
            (Source::Root, ViewEvent::Appearance) => {
                self.site_icons_changed();
                // A page that follows the appearance changes with it.
                if let Some(tab) = self.browser.active_tab().map(|t| t.id) {
                    self.page_moved(tab);
                }
                true
            }
            // A page covers the window. The sidebar waits for it.
            (Source::Root, ViewEvent::Pointer { .. }) if self.cover_open() => true,
            (Source::Root, ViewEvent::Pointer { kind, x, y, .. }) => {
                self.panel_reveal(kind, x, y);
                // A peeking sidebar stays while its tab card is out.
                if self.tab_card.is_open() {
                    return true;
                }
                let x = self
                    .sidebar
                    .edge_distance(x, y, self.ui.root.bounds().size.width);
                let changed = match kind {
                    Pointer::Moved => self.sidebar.pointer_moved(x),
                    Pointer::Exited => self.sidebar.pointer_left_window(x),
                    _ => return false,
                };
                if changed {
                    self.render(PEEK_DURATION);
                }
                true
            }
            (Source::Sidebar, ViewEvent::Pointer { kind, x, y, clicks }) => {
                let handled = self.sidebar_pointer(kind, x, y, clicks);
                self.aim_tab_card(kind, x, y);
                handled
            }
            (Source::TabCard, ViewEvent::Pointer { kind, x, y, .. }) => {
                self.tab_card_pointer(kind, x, y)
            }
            // The card takes scrolls, so they never reach the page.
            (Source::TabCard, ViewEvent::Scroll { .. }) => true,
            (Source::Downloads, ViewEvent::Pointer { kind, x, y, .. }) => {
                self.downloads_pointer(kind, x, y)
            }
            (Source::Downloads, ViewEvent::Scroll { dy, .. }) => self.downloads_scroll(dy),
            (Source::Closed, ViewEvent::Pointer { kind, x, y, .. }) => {
                self.closed_pointer(kind, x, y)
            }
            (Source::Closed, ViewEvent::Scroll { dy, .. }) => self.closed_scroll(dy),
            (Source::ClosedRow, ViewEvent::Pointer { kind, .. }) => self.closed_row_pointer(kind),
            (Source::Sidebar, ViewEvent::Scroll { dx, dy, phase }) => {
                self.dismiss_tab_card();
                self.sidebar_swipe(dx, dy, phase)
            }
            (Source::Results, ViewEvent::Pointer { kind, y, .. })
                if !matches!(kind, Pointer::Secondary | Pointer::Middle) =>
            {
                if let Some(row) = self.ui.command.layout.row_at(y) {
                    self.command.select(row);
                }
                if kind == Pointer::Down
                    && let Some(outcome) = self.command.choose()
                {
                    self.apply_outcome(outcome);
                    self.render(ROWS_DURATION);
                } else {
                    self.render(0.0);
                }
                true
            }
            (Source::Pill, ViewEvent::Pointer { kind, x, y, .. }) => self.pill_pointer(kind, x, y),
            (Source::Pill, ViewEvent::Scroll { dy, .. }) => self.scroll_trail(dy),
            (Source::Trail, ViewEvent::Scroll { dy, .. }) => self.scroll_trail(dy),
            // The card takes its own clicks, so they never reach the page.
            (Source::Trail, ViewEvent::Pointer { kind, x, y, .. }) => self.ask_pointer(kind, x, y),
            (Source::Replay, ViewEvent::Pointer { kind, x, y, .. }) => {
                self.replay_pointer(kind, x, y)
            }
            // The card takes its own clicks and scrolls, so they never reach the page.
            (Source::Replay, ViewEvent::Scroll { .. }) => true,
            (
                Source::Scrim,
                ViewEvent::Pointer {
                    kind: Pointer::Down,
                    ..
                },
            ) => {
                self.command.close();
                self.render(0.0);
                true
            }
            (
                Source::Glance,
                ViewEvent::Pointer {
                    kind: Pointer::Down,
                    ..
                },
            ) => {
                self.dismiss_glance();
                true
            }
            (Source::Pip, event) => self.pip_event(event),
            (Source::Panel, ViewEvent::Pointer { kind, x, y, .. }) => {
                self.panel_header_pointer(kind, x, y)
            }
            (Source::PanelGrip, ViewEvent::Pointer { kind, x, .. }) => {
                self.panel_grip_pointer(kind, x)
            }
            (Source::PanelBar, ViewEvent::Pointer { kind, x, y, .. }) => {
                self.panel_bar_pointer(kind, x, y)
            }
            _ => false,
        }
    }
}
