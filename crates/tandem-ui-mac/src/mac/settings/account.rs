//! The Account pane: who is signed in to tandem, and a button to sign in or out.
//! The app owns the account. This pane only reads [`crate::model::account`] and
//! hands the button to the app. See ADR 0063.

use std::rc::{Rc, Weak};

use objc2::rc::Retained;
use objc2_app_kit::{NSButton, NSTextField, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

use super::{BODY_WIDTH, CONTROL_HEIGHT, Cx, Flipped, Section, place_text};
use crate::mac::style::set_text;
use crate::model::Command;
use crate::model::account::{self, AccountState};
use crate::tokens::{Color, space, text};

pub(super) struct AccountSection {
    view: Retained<Flipped>,
    status: Retained<NSTextField>,
    /// What went wrong last, hidden when nothing did.
    problem: Retained<NSTextField>,
    button: Retained<NSButton>,
    hint: Retained<NSTextField>,
}

impl AccountSection {
    pub(super) fn new(cx: &Rc<Cx>) -> Rc<Self> {
        let this = Rc::new_cyclic(|weak: &Weak<Self>| {
            let weak = weak.clone();
            let button = cx.button("Sign in", move || {
                let command = match account::state() {
                    AccountState::SignedIn => Command::SignOut,
                    _ => Command::SignIn,
                };
                if let Some(this) = weak.upgrade() {
                    this.button.setEnabled(false);
                }
                crate::mac::account::run(command);
            });
            Self {
                view: Flipped::new(cx.mtm),
                status: cx.label("", text::BODY, Color::Ink),
                problem: cx.paragraph("", text::SMALL, Color::Ink2),
                button,
                hint: cx.paragraph(
                    "Signing in opens a tab. Signing out keeps everything on this Mac.",
                    text::SMALL,
                    Color::Ink2,
                ),
            }
        });
        for view in [
            &*this.status,
            &*this.problem,
            &*this.button as &NSView,
            &*this.hint,
        ] {
            this.view.addSubview(view);
        }
        this.refresh();
        this
    }

    fn layout(&self) {
        let mut y = 0.0;
        self.status.setFrame(NSRect::new(
            NSPoint::new(0.0, y),
            NSSize::new(BODY_WIDTH, text::BODY.line),
        ));
        y += text::BODY.line + space::S12;
        if !self.problem.isHidden() {
            y += place_text(&self.problem, 0.0, y, BODY_WIDTH) + space::S12;
        }
        let width = self.button.fittingSize().width.ceil();
        self.button.setFrame(NSRect::new(
            NSPoint::new(0.0, y),
            NSSize::new(width, CONTROL_HEIGHT),
        ));
        y += CONTROL_HEIGHT + space::S8;
        y += place_text(&self.hint, 0.0, y, BODY_WIDTH);
        self.view.set_height(y);
    }
}

impl Section for AccountSection {
    fn view(&self) -> &NSView {
        &self.view
    }

    fn refresh(&self) {
        let email = account::email();
        set_text(&self.status, &account::status_line(email.as_deref()));
        let problem = account::problem();
        set_text(&self.problem, problem.map_or("", account::Problem::message));
        self.problem.setHidden(problem.is_none());
        let title = if email.is_some() {
            "Sign out"
        } else {
            "Sign in"
        };
        self.button.setTitle(&NSString::from_str(title));
        self.button.setEnabled(true);
        self.layout();
    }
}
