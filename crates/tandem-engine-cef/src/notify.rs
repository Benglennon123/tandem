//! Web notifications, renderer side.
//!
//! Chromium in this embedding has no path from `new Notification(...)` to the macOS
//! notification center. In every frame we replace the `Notification` constructor with
//! one that hands the title, body and tag to a native function. That function sends
//! them to the browser process, where [`crate::prompts::on_process_message`] checks
//! the frame's origin against the human's decision and posts the notification.
//!
//! Blink adds `Notification` to the page just after the context is created, so the
//! shim swaps it on the first task. A page script that stores the constructor before
//! then keeps Chromium's, which shows nothing here.
//!
//! `Notification.permission` and `Notification.requestPermission` stay Chromium's
//! own, so asking still goes through the permission prompt.
//!
//! Not covered: notifications from service workers (`showNotification`).

use cef::*;

/// Process message the renderer sends for `new Notification(...)`.
pub(crate) const NOTIFY_MESSAGE: &str = "tandem.notify";

/// Name of the native function. Removed from the page as soon as the shim reads it.
const NATIVE: &str = "__tandemNotify";

/// Replaces `Notification` in a fresh context.
const SHIM: &str = r#"(() => {
  const send = globalThis.__tandemNotify;
  delete globalThis.__tandemNotify;
  if (typeof send !== "function") return;
  const text = (v) => (v == null ? "" : String(v));
  const patch = () => {
    const Native = globalThis.Notification;
    if (typeof Native !== "function") return;
    class Notification extends EventTarget {
      constructor(title, options = {}) {
        super();
        this.title = text(title);
        this.body = text(options.body);
        this.tag = text(options.tag);
        this.data = options.data ?? null;
        this.onclick = this.onshow = this.onclose = this.onerror = null;
        if (Native.permission === "granted") send(this.title, this.body, this.tag);
      }
      close() {}
      static get permission() { return Native.permission; }
      static requestPermission(callback) { return Native.requestPermission(callback); }
      static get maxActions() { return 0; }
    }
    Object.defineProperty(globalThis, "Notification", {
      value: Notification, writable: true, configurable: true,
    });
  };
  // Blink adds `Notification` just after the context is created, before the page's
  // first script task. The first timer runs after that.
  setTimeout(patch, 0);
})();"#;

/// The app for helper processes. Only renderers use it.
pub(crate) fn helper_app() -> App {
    HelperApp::new()
}

wrap_app! {
    struct HelperApp;

    impl App {
        fn render_process_handler(&self) -> Option<RenderProcessHandler> {
            Some(NotifyRenderHandler::new())
        }
    }
}

wrap_render_process_handler! {
    struct NotifyRenderHandler;

    impl RenderProcessHandler {
        fn on_browser_created(
            &self,
            browser: Option<&mut Browser>,
            extra_info: Option<&mut DictionaryValue>,
        ) {
            crate::passkeys::renderer::on_browser_created(browser.as_deref(), extra_info.as_deref());
            crate::tailors::renderer::on_browser_created(extra_info.as_deref());
            crate::nearby_sign_in::renderer::on_browser_created(
                browser.as_deref(),
                extra_info.as_deref(),
            );
            crate::page_timing::renderer::on_browser_created(
                browser.as_deref(),
                extra_info.as_deref(),
            );
            crate::link_ahead::renderer::on_browser_created(
                browser.as_deref(),
                extra_info.as_deref(),
            );
            crate::media::renderer::on_browser_created(browser.as_deref(), extra_info.as_deref());
            crate::page_transitions::renderer::on_browser_created(
                browser.as_deref(),
                extra_info.as_deref(),
            );
            crate::devtools_host::renderer::on_browser_created(
                browser.as_deref(),
                extra_info.as_deref(),
            );
        }

        fn on_browser_destroyed(&self, browser: Option<&mut Browser>) {
            crate::passkeys::renderer::on_browser_destroyed(browser.as_deref());
            crate::devtools_host::renderer::on_browser_destroyed(browser.as_deref());
            crate::tailors::renderer::on_browser_destroyed(browser.as_deref());
            crate::page_timing::renderer::on_browser_destroyed(browser.as_deref());
            crate::link_ahead::renderer::on_browser_destroyed(browser.as_deref());
            crate::nearby_sign_in::renderer::on_browser_destroyed(browser.as_deref());
            crate::media::renderer::on_browser_destroyed(browser.as_deref());
            crate::page_transitions::renderer::on_browser_destroyed(browser.as_deref());
        }

        fn on_context_released(
            &self,
            browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            context: Option<&mut V8Context>,
        ) {
            crate::passkeys::renderer::on_context_released(context.as_deref());
            crate::sign_in_guard::renderer::on_context_released(context.as_deref());
            crate::password_memory::renderer::on_context_released(context.as_deref());
            crate::link_ahead::renderer::on_context_released(
                browser.as_deref(),
                context.as_deref(),
            );
        }

        fn on_focused_node_changed(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            node: Option<&mut Domnode>,
        ) {
            let frame = frame.as_deref();
            crate::password_memory::renderer::on_focused_node_changed(frame);
            crate::sign_in_guard::renderer::on_focused_node_changed(
                browser.as_deref(),
                frame,
                node.as_deref(),
            );
        }

        fn on_process_message_received(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _source_process: ProcessId,
            message: Option<&mut ProcessMessage>,
        ) -> ::std::os::raw::c_int {
            let message = message.as_deref();
            let handled = crate::renderer_ping::on_process_message(frame.as_deref(), message)
                || crate::renderer_pid::on_process_message(frame.as_deref(), message)
                || crate::place::on_process_message(frame.as_deref(), message)
                || crate::edge::on_process_message(frame.as_deref(), message)
                || crate::frame_check::on_process_message(frame.as_deref(), message)
                || crate::passkeys::renderer::on_process_message(message)
                || crate::password_memory::renderer::on_process_message(frame.as_deref(), message)
                || crate::sign_in_guard::renderer::on_process_message(
                    browser.as_deref(),
                    frame.as_deref(),
                    message,
                )
                || crate::link_ahead::renderer::on_process_message(browser.as_deref(), message)
                || crate::tailors::renderer::on_process_message(
                    browser.as_deref(),
                    frame.as_deref(),
                    message,
                );
            i32::from(handled)
        }

        fn on_context_created(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            context: Option<&mut V8Context>,
        ) {
            crate::passkeys::renderer::on_context_created(browser.as_deref(), context.as_deref());
            crate::nearby_sign_in::renderer::on_context_created(
                browser.as_deref(),
                context.as_deref(),
            );
            crate::tailors::renderer::on_context_created(
                browser.as_deref(),
                frame.as_deref(),
                context.as_deref(),
            );
            crate::page_timing::renderer::on_context_created(
                browser.as_deref(),
                frame.as_deref(),
                context.as_deref(),
            );
            crate::link_ahead::renderer::on_context_created(
                browser.as_deref(),
                frame.as_deref(),
                context.as_deref(),
            );
            crate::media::renderer::on_context_created(
                browser.as_deref(),
                frame.as_deref(),
                context.as_deref(),
            );
            crate::page_transitions::renderer::on_context_created(
                browser.as_deref(),
                frame.as_deref(),
                context.as_deref(),
            );
            crate::devtools_host::renderer::on_context_created(
                browser.as_deref(),
                frame.as_deref(),
                context.as_deref(),
            );
            let Some(context) = context else {
                return;
            };
            let Some(global) = context.global() else {
                return;
            };
            let name = CefString::from(NATIVE);
            let mut handler = NotifyV8Handler::new();
            let mut function = v8_value_create_function(Some(&name), Some(&mut handler));
            global.set_value_bykey(Some(&name), function.as_mut(), V8Propertyattribute::default());
            let (mut retval, mut exception) = (None, None);
            context.eval(
                Some(&CefString::from(SHIM)),
                None,
                0,
                Some(&mut retval),
                Some(&mut exception),
            );
        }
    }
}

wrap_v8_handler! {
    struct NotifyV8Handler;

    impl V8Handler {
        fn execute(
            &self,
            _name: Option<&CefString>,
            _object: Option<&mut V8Value>,
            arguments: Option<&[Option<V8Value>]>,
            _retval: Option<&mut Option<V8Value>>,
            _exception: Option<&mut CefString>,
        ) -> ::std::os::raw::c_int {
            let Some(frame) = v8_context_get_current_context().and_then(|c| c.frame()) else {
                return 1;
            };
            let Some(mut message) = process_message_create(Some(&CefString::from(NOTIFY_MESSAGE)))
            else {
                return 1;
            };
            if let Some(list) = message.argument_list() {
                let arguments = arguments.unwrap_or_default();
                for index in 0..3 {
                    let value = arguments
                        .get(index)
                        .and_then(Option::as_ref)
                        .filter(|v| v.is_string() != 0)
                        .map(|v| CefString::from(&v.string_value()).to_string())
                        .unwrap_or_default();
                    list.set_string(index, Some(&CefString::from(value.as_str())));
                }
            }
            frame.send_process_message(ProcessId::BROWSER, Some(&mut message));
            1
        }
    }
}
