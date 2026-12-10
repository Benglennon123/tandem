//! The sign-in guard, renderer side: which documents an agent scripted, and whether a
//! sign-in field has focus. Renderer main thread only.

use std::cell::RefCell;
use std::collections::BTreeSet;

use cef::*;

use super::{FOCUSED_MESSAGE, LOOK_MESSAGE, SCRIPTED_MESSAGE, is_sign_in};

/// How long after a plain field takes focus it is looked at again. Some sites turn it
/// into a password field only then.
const LOOK_AGAIN_MS: i64 = 100;

thread_local! {
    /// The main world of each document an agent's script ran in.
    static SCRIPTED: RefCell<Vec<V8Context>> = const { RefCell::new(Vec::new()) };
}

fn none_scripted() -> bool {
    SCRIPTED.with(|s| s.borrow().is_empty())
}

fn same(a: &V8Context, b: &V8Context) -> bool {
    a.is_same(Some(&mut b.clone())) != 0
}

/// Notes a scripted document, or looks at what has focus now. Returns true if the
/// message was this module's.
pub(crate) fn on_process_message(
    browser: Option<&Browser>,
    frame: Option<&Frame>,
    message: Option<&ProcessMessage>,
) -> bool {
    let Some(message) = message else {
        return false;
    };
    let name = CefString::from(&message.name()).to_string();
    if name == LOOK_MESSAGE {
        if let Some(browser) = browser {
            look(browser);
        }
        return true;
    }
    if name != SCRIPTED_MESSAGE {
        return false;
    }
    if let Some(context) = frame.and_then(ImplFrame::v8_context) {
        SCRIPTED.with(|s| {
            let mut scripted = s.borrow_mut();
            if !scripted.iter().any(|c| same(c, &context)) {
                scripted.push(context);
            }
        });
    }
    true
}

/// Forgets a document that went away.
pub(crate) fn on_context_released(context: Option<&V8Context>) {
    if let Some(context) = context {
        SCRIPTED.with(|s| s.borrow_mut().retain(|c| !same(c, context)));
    }
}

/// A node took focus. Reports a sign-in field, and looks at any other field again in a
/// moment. Reads only the node: the page may be in the middle of a change.
pub(crate) fn on_focused_node_changed(
    browser: Option<&Browser>,
    frame: Option<&Frame>,
    node: Option<&Domnode>,
) {
    if none_scripted() {
        return;
    }
    let (Some(browser), Some(frame), Some(node)) = (browser, frame, node) else {
        return;
    };
    if sign_in_node(node) {
        report(frame);
    } else if node.is_editable() != 0 {
        let mut task = LookAgain::new(browser.clone());
        post_delayed_task(ThreadId::RENDERER, Some(&mut task), LOOK_AGAIN_MS);
    }
}

fn sign_in_node(node: &Domnode) -> bool {
    let attribute = |name: &str| {
        let value = node.element_attribute(Some(&CefString::from(name)));
        CefString::from(&value).to_string()
    };
    let password = node.is_form_control_element() != 0
        && node.form_control_element_type() == DomFormControlType::INPUT_PASSWORD;
    is_sign_in(password, &attribute("autocomplete"))
}

/// Reports the first of the browser's frames in this renderer whose focused field is
/// part of a sign-in, or was a password field before.
fn look(browser: &Browser) {
    if none_scripted() {
        return;
    }
    let mut ids = CefStringList::new();
    browser.frame_identifiers(Some(&mut ids));
    for id in ids {
        let Some(frame) = browser.frame_by_identifier(Some(&CefString::from(id.as_str()))) else {
            continue;
        };
        let found = std::rc::Rc::new(std::cell::Cell::new(false));
        let mut visitor = FocusVisitor::new(found.clone());
        frame.visit_dom(Some(&mut visitor));
        if found.get() || crate::password_memory::renderer::focus_was_password(&frame) {
            report(&frame);
            return;
        }
    }
}

/// Tells the browser process that a sign-in field in `frame` has focus, and which
/// browsers show a scripted document in this renderer.
fn report(frame: &Frame) {
    let shown: BTreeSet<i32> = SCRIPTED.with(|s| {
        s.borrow()
            .iter()
            .filter_map(|context| {
                let browser = context.browser()?;
                // One kept for going back is not shown, and runs nothing.
                let now = browser.main_frame()?.v8_context()?;
                same(&now, context).then(|| browser.identifier())
            })
            .collect()
    });
    if shown.is_empty() {
        return;
    }
    let Some(mut message) = process_message_create(Some(&CefString::from(FOCUSED_MESSAGE))) else {
        return;
    };
    if let Some(args) = message.argument_list() {
        for (index, id) in shown.into_iter().enumerate() {
            args.set_int(index, id);
        }
    }
    frame.send_process_message(ProcessId::BROWSER, Some(&mut message));
}

wrap_task! {
    struct LookAgain {
        browser: Browser,
    }

    impl Task {
        fn execute(&self) {
            if self.browser.is_valid() != 0 {
                look(&self.browser);
            }
        }
    }
}

wrap_domvisitor! {
    struct FocusVisitor {
        found: std::rc::Rc<std::cell::Cell<bool>>,
    }

    impl Domvisitor {
        fn visit(&self, document: Option<&mut Domdocument>) {
            let node = document.and_then(|d| d.focused_node());
            self.found.set(node.is_some_and(|n| sign_in_node(&n)));
        }
    }
}
