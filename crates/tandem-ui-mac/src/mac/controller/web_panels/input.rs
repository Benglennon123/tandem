//! The pointer on a web panel: its header buttons, the grip that drags its width,
//! and the bar of icons, with its menu. Also frames and fills the bar.

use objc2::runtime::AnyObject;
use objc2::{class, msg_send};

use super::super::tab_menu::MenuTarget;
use super::super::{ROWS_DURATION, State};
use super::views::IconLook;
use crate::mac::views::Pointer;
use crate::model::layout::Rect;
use crate::model::web_panel::layout::{
    BarHit, PanelBar, PanelPart, header, header_hit, header_wanted, sidebar_bar, strip_bar,
    width_at,
};

/// What the pointer is over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in super::super) enum Hover {
    /// A header button.
    Part(PanelPart),
    /// The icon of the panel at this index.
    Icon(usize),
    /// The "+" on the bar.
    Add,
}

impl State {
    /// A pointer event on the open panel's header.
    pub(in super::super) fn panel_header_pointer(&mut self, kind: Pointer, x: f64, y: f64) -> bool {
        let Some(place) = self.panels.placed.get() else {
            return true;
        };
        let over = header_hit(&header(place.frame.width), x, y);
        match kind {
            Pointer::Moved | Pointer::Dragged => self.panel_hover(over.map(Hover::Part)),
            Pointer::Exited => self.panel_hover(None),
            Pointer::Up => {
                if let Some(part) = over {
                    self.panel_part(part);
                }
            }
            _ => {}
        }
        true
    }

    /// The pointer moved anywhere in the window, over the page too. Brings the
    /// open panel's header in at the panel's top edge, and takes it away once the
    /// pointer leaves it.
    pub(in super::super) fn panel_reveal(&self, kind: Pointer, x: f64, y: f64) {
        let shown = self.panels.header_shown.get();
        let want = match (kind, self.panels.placed.get()) {
            (Pointer::Moved, Some(place)) => header_wanted(place.frame, x, y, shown),
            // Mid drag, nothing moves under the pointer.
            (Pointer::Dragged, _) => return,
            _ => false,
        };
        if want != shown {
            self.panels.header_shown.set(want);
            self.panels.card.show_header(want);
        }
    }

    /// A pointer event on the grip. Dragging sets the open panel's width, saved
    /// when the drag ends.
    pub(in super::super) fn panel_grip_pointer(&mut self, kind: Pointer, x: f64) -> bool {
        let Some(place) = self.panels.placed.get() else {
            return true;
        };
        let grip = self.panels.card.grip.frame();
        let window_x = grip.origin.x + x;
        match kind {
            Pointer::Moved => set_cursor(Cursor::Resize),
            Pointer::Exited if self.panels.resize.get().is_none() => {
                set_cursor(Cursor::Arrow);
            }
            Pointer::Down => self.panels.resize.set(Some(place.frame)),
            Pointer::Dragged => {
                let Some(start) = self.panels.resize.get() else {
                    return true;
                };
                let width = width_at(start, self.panel_side(), window_x);
                if let Some(id) = self.panels.model.open_id() {
                    // Rounded to whole points, so the cast is exact and in range.
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    let width = width as u32;
                    let sync = self.panels.model.edit(|s| {
                        if let Some(p) = s.get_mut(id) {
                            p.width = width;
                        }
                    });
                    self.apply_panel_sync(sync);
                    self.render(0.0);
                }
            }
            Pointer::Up => {
                self.panels.resize.set(None);
                set_cursor(Cursor::Arrow);
                // One save for the whole drag.
                if self.panels.model.take_changed() {
                    self.request(crate::mac::windows::WindowRequest::PanelsChanged);
                }
            }
            _ => {}
        }
        true
    }

    /// A pointer event on the bar of icons. A click opens or closes a panel,
    /// the "+" adds the page showing, and a right click asks for the panel's menu.
    pub(in super::super) fn panel_bar_pointer(&mut self, kind: Pointer, x: f64, y: f64) -> bool {
        let bar = self.panel_bar_layout();
        let over = bar.hit(x, y).map(|h| match h {
            BarHit::Icon(i) => Hover::Icon(i),
            BarHit::Add => Hover::Add,
        });
        match kind {
            Pointer::Moved | Pointer::Dragged => self.panel_hover(over),
            Pointer::Exited => self.panel_hover(None),
            Pointer::Up => match over {
                Some(Hover::Icon(i)) => {
                    if let Some(id) = self.panels.model.items().get(i).map(|p| p.id) {
                        self.toggle_panel(id);
                    }
                }
                Some(Hover::Add) => self.add_panel_from_active(),
                _ => {}
            },
            Pointer::Secondary => {
                if let Some(Hover::Icon(i)) = over
                    && let Some(id) = self.panels.model.items().get(i).map(|p| p.id)
                {
                    let origin = self.panels.bar.host.frame().origin;
                    let at = (origin.x + x, origin.y + y);
                    self.request_menu(MenuTarget::Panel(id), at.0, at.1);
                }
            }
            _ => {}
        }
        true
    }

    fn panel_hover(&self, hover: Option<Hover>) {
        if self.panels.hover.replace(hover) != hover {
            self.update_panel_header();
            self.update_panel_bar();
        }
    }

    /// The bar's layout in its own coordinates, in the sidebar or the strip.
    fn panel_bar_layout(&self) -> PanelBar {
        let count = self.panel_count();
        if self.on_top() {
            let room = self.panels.bar.host.frame().size;
            return strip_bar(count, room.width, room.height / 2.0);
        }
        sidebar_bar(count, self.sidebar.width())
    }

    /// How many icons the bar shows: none in a private window.
    pub(in super::super) fn panel_count(&self) -> usize {
        if self.has_panels() {
            self.panels.model.items().len()
        } else {
            0
        }
    }

    /// Frames the bar above the downloads shelf, at the foot of a sidebar
    /// `width` wide whose tab list ends at `bottom`. Returns the room it took.
    pub(in super::super) fn apply_panel_bar_frames(&self, width: f64, bottom: f64) -> f64 {
        let bar = sidebar_bar(self.panel_count(), width);
        let frame = Rect::new(0.0, bottom - bar.height, width, bar.height);
        self.panels.bar.layout(frame, &bar);
        bar.height
    }

    /// Frames the bar in the tab strip's toolbar row, at `room`.
    pub(in super::super) fn apply_panel_strip_frames(&self, room: Option<Rect>) {
        let room = room.unwrap_or_default();
        let bar = strip_bar(self.panel_count(), room.width, room.height / 2.0);
        self.panels.bar.layout(room, &bar);
    }

    /// Makes one icon per panel and sets each one's image, tooltip and fill.
    /// Part of the render pass, and again when an icon arrives.
    pub(in super::super) fn update_panel_bar(&self) {
        let count = self.panel_count();
        self.panels.bar.sync(self.mtm, count);
        let hover = self.panels.hover.get();
        let open = self.panels.model.open_id();
        for (i, panel) in self.panels.model.items().iter().enumerate().take(count) {
            // The loaded page's favicon first, then the site's icon.
            let mut tab = crate::model::Tab::new(panel.url.clone(), panel.title.clone());
            if let Some(page) = self.panels.model.page(panel.id) {
                tab.favicon.clone_from(&page.favicon);
            }
            let fitted = self.fitted_icon(&tab);
            let tip = if panel.title.is_empty() {
                tab.host()
            } else {
                panel.title.clone()
            };
            self.panels.bar.show_icon(
                i,
                IconLook {
                    fitted: &fitted,
                    letter: tab.badge(),
                    tip: &tip,
                    open: open == Some(panel.id),
                    hovered: hover == Some(Hover::Icon(i)),
                },
            );
        }
        let can_add = self.browser.active_tab().is_some_and(|t| {
            t.agent.is_none() && crate::model::web_panel::menu::can_be_panel(&t.url)
        });
        self.panels.bar.show_add(hover == Some(Hover::Add), can_add);
    }

    /// The menu for panel `id`'s icon.
    pub(in super::super) fn panel_menu(
        &self,
        id: crate::model::web_panel::PanelId,
    ) -> Vec<crate::model::tab_menu::MenuEntry> {
        use crate::model::web_panel::menu::{PanelState, panel_menu};
        let model = &self.panels.model;
        let Some(panel) = model.get(id) else {
            return Vec::new();
        };
        let state = PanelState {
            loaded: model.page(id).is_some(),
            muted: model.is_muted(id),
            mode: model.mode(),
        };
        panel_menu(panel, state)
    }

    /// Runs an entry picked from a panel's menu.
    pub(in super::super) fn panel_menu_action(
        &mut self,
        id: crate::model::web_panel::PanelId,
        action: crate::model::tab_menu::TabAction,
    ) {
        self.panel_action(id, action);
        self.render(ROWS_DURATION);
    }
}

/// The pointer's look over the grip.
#[derive(Clone, Copy)]
enum Cursor {
    /// The plain arrow.
    Arrow,
    /// Left and right arrows: the grip drags.
    Resize,
}

/// Sets the pointer's look. `NSCursor` is reached through the runtime, as the
/// app kit bindings are built without it.
fn set_cursor(cursor: Cursor) {
    let cls = class!(NSCursor);
    // SAFETY: both are NSCursor class methods taking no arguments and returning
    // a shared cursor, and `set` takes none. Runs on the main thread, in an event.
    unsafe {
        let shared: *mut AnyObject = match cursor {
            Cursor::Arrow => msg_send![cls, arrowCursor],
            Cursor::Resize => msg_send![cls, resizeLeftRightCursor],
        };
        if let Some(shared) = shared.as_ref() {
            let () = msg_send![shared, set];
        }
    }
}
