//! The About section: the version with a check now button, automatic updates,
//! and the open source licenses the app ships with. Once an update is ready, the
//! version row names it and the button restarts into it. See ADR 0069.

use std::rc::Rc;

use objc2::rc::Retained;
use objc2_app_kit::{NSButton, NSSwitch, NSView};
use objc2_foundation::{NSBundle, NSString};

use super::form::{Form, Row, set_on, switch};
use super::{Cx, Section};
use crate::mac::updater::{app_version, check_for_updates, restart_to_update, updates_available};
use crate::model::{licenses, update};

/// Under the switch, when this build can update.
const AUTOMATIC_HINT: &str = "Installs the next time you quit, never while you work.";
/// Under the switch, in a build that cannot update.
const OFF_HINT: &str = "This build does not update itself. Builds from the download do.";

pub(super) struct AboutSection {
    cx: Rc<Cx>,
    form: Form,
    version: Rc<Row>,
    automatic: Retained<NSSwitch>,
    check: Retained<NSButton>,
}

impl AboutSection {
    pub(super) fn new(cx: &Rc<Cx>) -> Rc<Self> {
        let form = Form::new(cx.mtm);
        let available = updates_available();
        let check = cx.button(update::settings_button(false), || {
            if update::ready().is_some() {
                restart_to_update();
            } else {
                check_for_updates();
            }
        });
        check.setEnabled(available);
        let version = form.row(cx, &update::settings_line(&app_version(), None));
        version.control(&check);

        let prefs = Rc::clone(&cx.prefs);
        let automatic = switch(cx, move |on| prefs.update(|s| s.updates.automatic = on));
        automatic.setEnabled(available);
        let row = form.row(cx, "Update automatically");
        row.set_hint(if available { AUTOMATIC_HINT } else { OFF_HINT });
        row.control(&automatic);

        form.card();
        let row = form.row(cx, licenses::BUTTON);
        row.set_hint(licenses::HINT);
        row.control(&licenses_button(cx));

        let this = Rc::new(Self {
            cx: Rc::clone(cx),
            form,
            version,
            automatic,
            check,
        });
        this.refresh();
        this
    }
}

/// The button that opens the licenses in a tab, off when this build has none, such
/// as a run outside an app bundle.
fn licenses_button(cx: &Rc<Cx>) -> Retained<NSButton> {
    let url = NSBundle::mainBundle()
        .resourcePath()
        .map(|p| std::path::PathBuf::from(p.to_string()))
        .and_then(|resources| licenses::index_url(&resources, std::path::Path::exists));
    let open_cx = Rc::downgrade(cx);
    let target = url.clone();
    let button = cx.button("Open", move || {
        if let (Some(cx), Some(url)) = (open_cx.upgrade(), target.as_deref()) {
            cx.open_page(url);
        }
    });
    button.setEnabled(url.is_some());
    button
}

impl Section for AboutSection {
    fn view(&self) -> &NSView {
        self.form.view()
    }

    fn refresh(&self) {
        let on = self.cx.prefs.get().updates.automatic && updates_available();
        set_on(&self.automatic, on);
        let ready = update::ready();
        self.version
            .set_title(&update::settings_line(&app_version(), ready.as_deref()));
        self.check
            .setTitle(&NSString::from_str(update::settings_button(
                ready.is_some(),
            )));
        self.form.layout();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_is_calm() {
        for line in [AUTOMATIC_HINT, OFF_HINT] {
            assert!(!line.contains('!'));
        }
    }
}
