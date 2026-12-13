//! The account button alone at the right end of the sidebar's tool shelf, while the
//! tandem account is on. A head in a circle, in ink like every tool: an outline
//! while signed out, filled while signed in. Never the accent, which is the
//! agent's. What it shows and does comes from [`crate::model::account`].

use std::cell::Cell;

use super::*;
use crate::model::account::{self, AccountClick, ShelfButton};

/// The button's views.
pub(super) struct AccountViews {
    button: Retained<Surface>,
    icon: Retained<NSImageView>,
    /// The symbol the icon shows now, so a refresh only redraws a change.
    symbol: Cell<&'static str>,
}

/// Builds the hidden button in `parent`, the sidebar. The sidebar takes its
/// clicks, so it only draws.
pub(super) fn build(mtm: MainThreadMarker, parent: &NSView) -> AccountViews {
    let button = Surface::new(mtm, Fill::Tool { hovered: false }, radius::CONTROL);
    // As settings, downloads and agents: a toolbar button in ink-2.
    let icon = NSImageView::initWithFrame(NSImageView::alloc(mtm), NSRect::ZERO);
    icon.setContentTintColor(Some(&color(Color::Ink2)));
    let size = layout::TOOL_SIZE;
    icon.setFrame(ns_rect(Rect::new(0.0, 0.0, size, size)));
    button.addSubview(&icon);
    button.setHidden(true);
    parent.addSubview(&button);
    AccountViews {
        button,
        icon,
        symbol: Cell::new(""),
    }
}

/// The button for where the account stands now.
fn current() -> Option<ShelfButton> {
    account::shelf_button(account::state(), account::email().as_deref())
}

impl State {
    /// Frames the account button at `rect`, in sidebar coordinates, or hides it,
    /// and shows where the account stands.
    pub(super) fn place_account_button(&self, rect: Option<Rect>) {
        let views = &self.ui.account;
        let shown = rect.zip(current());
        views.button.setHidden(shown.is_none());
        let Some((rect, look)) = shown else { return };
        views.button.setFrame(ns_rect(rect));
        if views.symbol.get() != look.symbol {
            views
                .icon
                .setImage(symbol(look.symbol, text::BODY.size, Weight::Medium).as_deref());
            views.symbol.set(look.symbol);
        }
        views
            .button
            .setToolTip(Some(&NSString::from_str(&look.tip)));
        let said = crate::model::access::shelf::account(account::email().as_deref());
        crate::mac::access::apply(&views.button, &said, crate::mac::views::PressAt::Middle);
    }

    /// Lights the account button under the pointer.
    pub(super) fn account_hover(&self, kind: Pointer, on: bool) {
        let on = match kind {
            Pointer::Moved => on,
            Pointer::Exited => false,
            _ => return,
        };
        self.ui.account.button.set_fill(Fill::Tool { hovered: on });
    }

    /// The command a click on the account button asks for: sign in, or show the
    /// Account pane.
    pub(super) fn account_command() -> Option<Command> {
        current().map(|b| match b.click {
            AccountClick::SignIn => Command::SignIn,
            AccountClick::ShowAccount => Command::ShowAccount,
        })
    }

    /// The account changed: redraws the shelf, which gains, loses or changes
    /// the account button.
    pub(crate) fn account_changed(&mut self) {
        tracing::debug!(state = ?account::state(), "account button");
        self.render(0.0);
    }
}
