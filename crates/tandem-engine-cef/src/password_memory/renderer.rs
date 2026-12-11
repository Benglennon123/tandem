//! The password field memory, renderer side. Renderer main thread only.

use std::cell::RefCell;

use cef::*;

use super::{CLEAR_MESSAGE, CLEARED_MESSAGE, SCRIPT};

/// One document's memory: its main world, and the function `memory.js` evaluated to.
#[derive(Clone)]
struct Memory {
    context: V8Context,
    ask: V8Value,
}

thread_local! {
    static MEMORIES: RefCell<Vec<Memory>> = const { RefCell::new(Vec::new()) };
}

/// Focus moved in `frame`. Notes its password fields in a task of its own, since the
/// page may be in the middle of a change where no script may run.
pub(crate) fn on_focused_node_changed(frame: Option<&Frame>) {
    if let Some(frame) = frame {
        let mut task = Note::new(frame.clone());
        post_task(ThreadId::RENDERER, Some(&mut task));
    }
}

/// Forgets a document that went away.
pub(crate) fn on_context_released(context: Option<&V8Context>) {
    if let Some(context) = context {
        MEMORIES.with(|m| {
            m.borrow_mut()
                .retain(|m| m.context.is_same(Some(&mut context.clone())) == 0);
        });
    }
}

/// Whether the field with focus in `frame` was a password field before.
pub(crate) fn focus_was_password(frame: &Frame) -> bool {
    known(frame).is_some_and(|memory| ask(&memory, "focused") == Some(1))
}

/// Empties the frame's fields that were password fields, and answers how many. Returns
/// true if the message was this module's.
pub(crate) fn on_process_message(frame: Option<&Frame>, message: Option<&ProcessMessage>) -> bool {
    let Some(message) = message else {
        return false;
    };
    if CefString::from(&message.name()).to_string() != CLEAR_MESSAGE {
        return false;
    }
    let (Some(frame), Some(args)) = (frame, message.argument_list()) else {
        return true;
    };
    // A document where focus never moved has no memory, and nothing typed.
    let cleared = known(frame).map_or(0, |memory| ask(&memory, "clear").unwrap_or(-1));
    let Some(mut reply) = process_message_create(Some(&CefString::from(CLEARED_MESSAGE))) else {
        return true;
    };
    if let Some(list) = reply.argument_list() {
        list.set_int(0, args.int(0));
        list.set_int(1, cleared);
    }
    frame.send_process_message(ProcessId::BROWSER, Some(&mut reply));
    true
}

/// The memory of the document `frame` shows, if it has one.
fn known(frame: &Frame) -> Option<Memory> {
    let mut context = frame.v8_context()?;
    MEMORIES.with(|m| {
        m.borrow()
            .iter()
            .find(|m| m.context.is_same(Some(&mut context)) != 0)
            .cloned()
    })
}

/// Makes the memory of the document `frame` shows.
fn make(frame: &Frame) -> Option<Memory> {
    let context = frame.v8_context()?;
    if context.is_valid() == 0 || context.enter() == 0 {
        return None;
    }
    let (mut retval, mut exception) = (None, None);
    context.eval(
        Some(&CefString::from(SCRIPT)),
        None,
        0,
        Some(&mut retval),
        Some(&mut exception),
    );
    context.exit();
    let memory = Memory {
        context,
        ask: retval.filter(|v| v.is_function() != 0)?,
    };
    MEMORIES.with(|m| m.borrow_mut().push(memory.clone()));
    Some(memory)
}

/// Asks a memory one thing. `None` when its script could not run.
fn ask(memory: &Memory, what: &str) -> Option<i32> {
    if memory.context.is_valid() == 0 || memory.context.enter() == 0 {
        return None;
    }
    let what = v8_value_create_string(Some(&CefString::from(what)));
    let answer = memory.ask.execute_function(None, Some(&[what]));
    let answer = answer.filter(|v| v.is_int() != 0).map(|v| v.int_value());
    memory.context.exit();
    answer
}

wrap_task! {
    struct Note {
        frame: Frame,
    }

    impl Task {
        fn execute(&self) {
            if self.frame.is_valid() == 0 {
                return;
            }
            if let Some(memory) = known(&self.frame).or_else(|| make(&self.frame)) {
                ask(&memory, "note");
            }
        }
    }
}
