//! The Account pane: who is signed in to tandem, and a button to sign in or out.
//! The app owns the account. This pane only reads [`crate::model::account`] and
//! hands the button to the app. See ADR 0063.

use std::rc::{Rc, Weak};

use objc2::rc::Retained;
use objc2_app_kit::{NSButton, NSView};
use objc2_foundation::NSString;

use super::form::{Form, Row};
use super::{Cx, Section};
use crate::model::Command;
use crate::model::account::{self, AccountState};
use crate::tokens::Color;

/// Under the status, when nothing went wrong.
const HINT: &str = "Signing in opens a tab. Signing out keeps everything on this Mac.";

pub(super) struct AccountSection {
    form: Form,
    row: Rc<Row>,
    button: Retained<NSButton>,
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
            let form = Form::new(cx.mtm);
            let row = form.row(cx, "");
            row.control(&button);
            Self { form, row, button }
        });
        this.refresh();
        this
    }
}

impl Section for AccountSection {
    fn view(&self) -> &NSView {
        self.form.view()
    }

    fn refresh(&self) {
        let email = account::email();
        self.row.set_title(&account::status_line(email.as_deref()));
        let problem = account::problem();
        self.row
            .set_hint(problem.map_or(HINT, account::Problem::message));
        self.row.set_hint_tint(if problem.is_some() {
            Color::Danger
        } else {
            Color::Ink2
        });
        let title = if email.is_some() {
            "Sign out"
        } else {
            "Sign in"
        };
        self.button.setTitle(&NSString::from_str(title));
        self.button.setEnabled(true);
        self.form.layout();
    }
}
