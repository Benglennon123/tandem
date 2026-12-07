//! The updates section: automatic updates, the version, a check now button, and the
//! open source licenses the app ships with. Once an update is ready, the version line
//! names it and the button restarts into it. See ADR 0069.

use std::rc::Rc;

use objc2::rc::Retained;
use objc2_app_kit::{NSButton, NSTextField, NSView};
use objc2_foundation::{NSBundle, NSPoint, NSRect, NSSize, NSString};

use super::rows::{ROW_STEP, checkbox, hint, set_checked};
use super::{BODY_WIDTH, CONTROL_HEIGHT, Cx, Flipped, Section};
use crate::mac::updater::{app_version, check_for_updates, restart_to_update, updates_available};
use crate::model::{licenses, update};
use crate::tokens::{Color, space, text};

/// Under the checkbox, when this build can update.
const AUTOMATIC_HINT: &str = "tandem checks once a day and downloads new versions in the \
     background. They install the next time you quit, so nothing restarts while you or an \
     agent is working.";
/// Under the checkbox, in a build that cannot update.
const OFF_HINT: &str = "This build does not update itself. Builds from the download do.";

pub(super) struct UpdatesSection {
    cx: Rc<Cx>,
    view: Retained<Flipped>,
    automatic: Retained<NSButton>,
    version: Retained<NSTextField>,
    check: Retained<NSButton>,
}

impl UpdatesSection {
    pub(super) fn new(cx: &Rc<Cx>) -> Rc<Self> {
        let view = Flipped::new(cx.mtm);
        let available = updates_available();
        let prefs = Rc::clone(&cx.prefs);
        let automatic = checkbox(cx, &view, "Update automatically", 0.0, move |on| {
            prefs.update(|s| s.updates.automatic = on);
        });
        automatic.setEnabled(available);
        let mut y = ROW_STEP;
        let note = if available { AUTOMATIC_HINT } else { OFF_HINT };
        y += hint(cx, &view, note, y) + space::S16;

        let version: Retained<NSTextField> = cx.label(
            &update::settings_line(&app_version(), None),
            text::BODY,
            Color::Ink,
        );
        version.setFrame(NSRect::new(
            NSPoint::new(0.0, y),
            NSSize::new(BODY_WIDTH, text::BODY.line),
        ));
        view.addSubview(&version);
        y += text::BODY.line + space::S12;

        let check = cx.button(update::settings_button(false), || {
            if update::ready().is_some() {
                restart_to_update();
            } else {
                check_for_updates();
            }
        });
        check.setEnabled(available);
        check.setFrame(NSRect::new(
            NSPoint::new(0.0, y),
            NSSize::new(check.fittingSize().width.ceil(), CONTROL_HEIGHT),
        ));
        view.addSubview(&check as &NSView);
        y += CONTROL_HEIGHT + space::S24;
        y += hint(cx, &view, licenses::HINT, y) + space::S8;
        y += licenses_button(cx, &view, y);
        view.set_height(y);

        let this = Rc::new(Self {
            cx: Rc::clone(cx),
            view,
            automatic,
            version,
            check,
        });
        this.refresh();
        this
    }
}

/// The button that opens the licenses in a tab, off when this build has none, such
/// as a run outside an app bundle. Returns its height.
fn licenses_button(cx: &Rc<Cx>, view: &Flipped, y: f64) -> f64 {
    let url = NSBundle::mainBundle()
        .resourcePath()
        .map(|p| std::path::PathBuf::from(p.to_string()))
        .and_then(|resources| licenses::index_url(&resources, std::path::Path::exists));
    let open_cx = Rc::downgrade(cx);
    let target = url.clone();
    let button = cx.button(licenses::BUTTON, move || {
        if let (Some(cx), Some(url)) = (open_cx.upgrade(), target.as_deref()) {
            cx.open_page(url);
        }
    });
    button.setEnabled(url.is_some());
    let width = button.fittingSize().width.ceil();
    button.setFrame(NSRect::new(
        NSPoint::new(0.0, y),
        NSSize::new(width, CONTROL_HEIGHT),
    ));
    view.addSubview(&button as &NSView);
    CONTROL_HEIGHT
}

impl Section for UpdatesSection {
    fn view(&self) -> &NSView {
        &self.view
    }

    fn refresh(&self) {
        let on = self.cx.prefs.get().updates.automatic && updates_available();
        set_checked(&self.automatic, on);
        let ready = update::ready();
        let line = update::settings_line(&app_version(), ready.as_deref());
        self.version.setStringValue(&NSString::from_str(&line));
        self.check
            .setTitle(&NSString::from_str(update::settings_button(
                ready.is_some(),
            )));
        let mut frame = self.check.frame();
        frame.size.width = self.check.fittingSize().width.ceil();
        self.check.setFrame(frame);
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
