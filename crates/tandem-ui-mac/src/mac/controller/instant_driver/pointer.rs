//! The driver's pointer acts, for the README demo recording.
//!
//! `where` finds a tab row or the approval's Allow button. `move`, `down` and
//! `up` send a pointer event to the chrome view under a window point, the way
//! AppKit routes the mouse, through the same path VoiceOver presses take. So
//! hover fills, clicks and answers are the app's own. Points are in the window's
//! content, from its top left, so a recording of the window can draw a cursor at
//! them. A pressed row can be dragged anywhere. Any other point over the page replies `err no chrome under the point`: the demo
//! works the page over DevTools.

use super::*;
use crate::model::approval::Choice;

/// Reads `<x> <y>` after a pointer act's word.
pub(super) fn parse(kind: Pointer, rest: &str) -> Option<Act> {
    let mut parts = rest.split_whitespace().map(str::parse::<f64>);
    let (Some(Ok(x)), Some(Ok(y)), None) = (parts.next(), parts.next(), parts.next()) else {
        return None;
    };
    Some(Act::Pointer(kind, x, y))
}

/// Runs a pointer act. None for any other act. `{at}` in the reply is the act's time.
pub(super) fn run(this: &ChromeController, act: &Act) -> Option<String> {
    let reply = match act {
        Act::Where(text) => this
            .with_state(|s| s.driver_where(text))
            .unwrap_or_else(|| Err("busy".to_owned())),
        // Sent outside the state: the view's handler takes the state itself.
        Act::Pointer(kind, x, y) => send(this, *kind, *x, *y),
        _ => return None,
    };
    Some(match reply {
        Ok(note) => format!("ok {{at}}{note}"),
        Err(why) => format!("err {why}"),
    })
}

/// Sends `kind` at window point `x`, `y` to the chrome view under it.
fn send(this: &ChromeController, kind: Pointer, x: f64, y: f64) -> Result<String, String> {
    let (window, root) = this
        .with_state(|s| (s.ui.sidebar.window(), s.ui.root.clone()))
        .ok_or("busy")?;
    let window = window.ok_or("no window")?;
    let content = window.contentView().ok_or("no content view")?;
    let at = NSPoint::new(x, content.frame().size.height - y);
    let dragging = matches!(kind, Pointer::Dragged | Pointer::Up)
        && this.with_state(|s| s.drag.is_some()).unwrap_or(false);
    let target = if dragging {
        // As AppKit does: the view that took the press gets the rest of it.
        this.with_state(|s| s.ui.sidebar.clone()).ok_or("busy")?
    } else {
        let hit = content.hitTest(at).ok_or("nothing under the point")?;
        crate::mac::access::event_view_above(&hit).ok_or("no chrome under the point")?
    };
    // The root holds the page too. A point only it takes is over the page.
    if std::ptr::eq::<EventView>(&*target, &*root) {
        return Err("no chrome under the point".to_owned());
    }
    let p = target.convertPoint_fromView(at, None);
    target.send(ViewEvent::Pointer {
        kind,
        x: p.x,
        y: p.y,
        clicks: isize::from(kind == Pointer::Down),
    });
    Ok(String::new())
}

impl State {
    /// The middle of a tab row whose URL contains `text`, or of the Allow button
    /// for `allow`, in window points.
    fn driver_where(&self, text: &str) -> Result<String, String> {
        let (view, rect): (&NSView, _) = if text == "allow" {
            let rect = self
                .ui
                .approval
                .ask
                .spot(Choice::Accept)
                .ok_or("no ask showing")?;
            (&self.ui.trail.host, rect)
        } else {
            let tab = self.driver_tab(text)?;
            let (width, _) = self.sidebar_size();
            let bar = self.bar_if_top();
            let layout = self.space_layout(self.browser.active_space(), width, bar.as_ref());
            let (x, y) = self.page_origin();
            let rect = layout
                .rect_of(SidebarItem::Tab(tab))
                .ok_or_else(|| format!("no row for the tab at {text}"))?
                .offset(x, y);
            (&self.ui.sidebar, rect)
        };
        let window = view.window().ok_or("no window")?;
        let height = window
            .contentView()
            .ok_or("no content view")?
            .frame()
            .size
            .height;
        let mid = NSPoint::new(rect.x + rect.width / 2.0, rect.y + rect.height / 2.0);
        let p = view.convertPoint_toView(mid, None);
        Ok(format!(" at {:.1} {:.1}", p.x, height - p.y))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pointer_act_takes_two_numbers() {
        assert_eq!(
            parse(Pointer::Moved, "10 20.5"),
            Some(Act::Pointer(Pointer::Moved, 10.0, 20.5))
        );
        assert_eq!(parse(Pointer::Up, "10"), None);
        assert_eq!(parse(Pointer::Up, "10 x"), None);
        assert_eq!(parse(Pointer::Up, "1 2 3"), None);
    }
}
