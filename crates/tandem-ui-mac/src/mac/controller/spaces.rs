//! Making and naming spaces, for the controller: the name sheet.
//!
//! The model is `Browser::new_space` and `Browser::rename_space`. A new space
//! also picks its profile here, see `profiles`. The sheet
//! hangs off the window, like the folder rename sheet, so pages keep running.

use block2::RcBlock;
use objc2_app_kit::{NSAlert, NSAlertFirstButtonReturn, NSModalResponse};

use super::*;

/// Width of the name field in the sheet.
const FIELD_WIDTH: f64 = 240.0;

impl ChromeController {
    /// Asks for a space's name: a new one for `Command::NewSpace`, the showing
    /// space's for `Command::RenameSpace`. Call only when the state is free.
    pub(super) fn prompt_space_name(&self, command: Command) {
        let renaming = command == Command::RenameSpace;
        let mtm = self.mtm();
        let Some((window, space, current, count, menu)) = self.with_state(|s| {
            let active = s.browser.active_space();
            (
                s.window(),
                active.id(),
                active.name().to_owned(),
                s.browser.spaces().len(),
                // A new space picks its profile under its name. Default unless changed.
                (!renaming).then(|| profiles::profile_menu(mtm, &s.browser, None)),
            )
        }) else {
            return;
        };
        let alert = NSAlert::new(mtm);
        let (title, button, text) = if renaming {
            ("Rename space", "Rename", current)
        } else {
            ("New space", "Create", format!("Space {}", count + 1))
        };
        alert.setMessageText(&NSString::from_str(title));
        let field = NSTextField::textFieldWithString(&NSString::from_str(&text), mtm);
        field.setFrame(NSRect::new(
            NSPoint::new(0.0, 0.0),
            NSSize::new(FIELD_WIDTH, field.fittingSize().height),
        ));
        match &menu {
            Some(menu) => {
                let field_height = field.frame().size.height;
                let menu_height = menu.frame().size.height;
                let gap = crate::tokens::space::S8;
                let stack = NSView::initWithFrame(
                    NSView::alloc(mtm),
                    NSRect::new(
                        NSPoint::new(0.0, 0.0),
                        NSSize::new(FIELD_WIDTH, field_height + gap + menu_height),
                    ),
                );
                field.setFrameOrigin(NSPoint::new(0.0, menu_height + gap));
                stack.addSubview(&field);
                stack.addSubview(menu);
                alert.setAccessoryView(Some(&stack));
            }
            None => alert.setAccessoryView(Some(&field)),
        }
        alert.addButtonWithTitle(&NSString::from_str(button));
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
            let profile = menu.as_deref().map(profiles::picked);
            let Some(controller) = weak.load() else {
                return;
            };
            controller.with_state(|s| {
                if renaming {
                    if s.browser.rename_space(space, &name) {
                        tracing::info!(?space, "space renamed");
                    }
                    s.render(0.0);
                } else {
                    let id = s.browser.new_space(&name);
                    if let Some(index) = profile {
                        let _ = s.browser.pick_profile(id, index);
                    }
                    tracing::info!(?id, "space created");
                    s.render(SPACE_DURATION);
                }
            });
        });
        alert.beginSheetModalForWindow_completionHandler(&window, Some(&handler));
    }
}
