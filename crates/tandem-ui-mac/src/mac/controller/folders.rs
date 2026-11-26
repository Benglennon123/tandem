//! Folders in the Pinned section, for the controller: the rename prompt.
//!
//! The model is `model::browser::folders`. Rows are built in `rows`, dragged in
//! `tab_drag` and get their menu from `tab_menu`. Naming a folder asks with a
//! small native sheet on the window, so page events keep reaching the chrome.

use block2::RcBlock;
use objc2_app_kit::{NSAlert, NSAlertFirstButtonReturn, NSModalResponse};

use super::*;

/// Width of the name field in the rename sheet.
const FIELD_WIDTH: f64 = 240.0;

impl ChromeController {
    /// Asks for a folder's new name, if a rename was asked for during the last
    /// event. Call only when the state is not borrowed.
    pub(super) fn show_rename_prompt(&self) {
        let Some((window, folder, name)) = self
            .with_state(|s| {
                let folder = s.menu.rename.take()?;
                let name = s
                    .browser
                    .spaces()
                    .iter()
                    .find_map(|space| space.folder(folder))?
                    .name()
                    .to_owned();
                Some((s.window(), folder, name))
            })
            .flatten()
        else {
            return;
        };
        let mtm = self.mtm();
        let alert = NSAlert::new(mtm);
        alert.setMessageText(&NSString::from_str("Rename folder"));
        let field = NSTextField::textFieldWithString(&NSString::from_str(&name), mtm);
        field.setFrame(NSRect::new(
            NSPoint::new(0.0, 0.0),
            NSSize::new(FIELD_WIDTH, field.fittingSize().height),
        ));
        alert.setAccessoryView(Some(&field));
        alert.addButtonWithTitle(&NSString::from_str("Rename"));
        alert.addButtonWithTitle(&NSString::from_str("Cancel"));
        alert.layout();
        alert.window().setInitialFirstResponder(Some(&field));

        let weak = Weak::from(self);
        let typed = field.clone();
        let handler = RcBlock::new(move |response: NSModalResponse| {
            if response != NSAlertFirstButtonReturn {
                return;
            }
            let name = typed.stringValue().to_string();
            if let Some(controller) = weak.load() {
                controller.with_state(|s| {
                    if s.browser.rename_folder(folder, &name) {
                        tracing::info!(?folder, "folder renamed");
                    }
                    s.render(0.0);
                });
            }
        });
        alert.beginSheetModalForWindow_completionHandler(&window, Some(&handler));
    }
}
