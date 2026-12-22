//! The window a page opens for itself, such as Google Meet's with its mute, camera
//! and share buttons, in tandem's floating window.
//!
//! The engine makes the page's window in a view of its own, and this puts that view
//! on the floating window's stage. The tab's page stays in its tab. While the tab is
//! off screen its page waits under the stage's content, at the size it had, so
//! Chromium keeps it running and laying out: the page's scripts fill the window.
//! Chrome keeps such a page painting too.
//!
//! Leaving a call's tab, or tandem while it shows, asks the page for its window. The
//! floating window stays clear until that comes. If none does, the whole page floats instead.

use objc2::Message as _;
use objc2_app_kit::NSApplication;

use super::shell::Shell;
use super::*;
use crate::model::pip::{DocumentAnswer, VideoSize, call_frame};

/// The floating window for a page's own window.
pub(super) struct DocumentWindow {
    pub(super) shell: Shell,
    /// The tab's page, while its tab is off screen.
    page: Option<Retained<NSView>>,
    /// The page's window, once it came.
    document: Option<Retained<NSView>>,
}

impl DocumentWindow {
    /// Keeps the tab's `page` running under the stage's content, at its own size.
    fn tuck(&mut self, page: &NSView) {
        let size = page.frame().size;
        page.removeFromSuperview();
        page.setAutoresizingMask(NSAutoresizingMaskOptions::ViewNotSizable);
        page.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), size));
        let below = self.document.as_deref();
        self.shell.stage.addSubview_positioned_relativeTo(
            page,
            objc2_app_kit::NSWindowOrderingMode::Below,
            below,
        );
        self.page = Some(page.retain());
    }

    /// True while the tab's page waits in this window.
    pub(super) fn has_page(&self) -> bool {
        self.page.is_some()
    }

    /// Hands the tab's page back, out of the window.
    fn untuck(&mut self) -> Option<Retained<NSView>> {
        let page = self.page.take()?;
        page.removeFromSuperview();
        Some(page)
    }

    /// Shows `document`, in place of one before it.
    fn show(&mut self, document: Retained<NSView>, frame: NSRect) {
        let first = match self.document.take() {
            Some(old) => {
                old.removeFromSuperview();
                false
            }
            None => true,
        };
        if first {
            self.shell.panel.setFrame_display(frame, false);
            // The resize event finds the chrome busy with this, so lay out here.
            self.shell.layout();
        }
        self.shell.fill(&document);
        self.document = Some(document);
        self.shell.panel.setIgnoresMouseEvents(false);
        if first {
            self.shell.fade_in();
        }
    }

    /// Fades the window out, then closes it.
    fn leave(mut self) {
        if self.document.is_none() {
            self.shell.close();
            return;
        }
        let held = std::cell::RefCell::new(None);
        let done = std::rc::Rc::new(held);
        let on_done = std::rc::Rc::clone(&done);
        self.shell.fade_out(move || {
            if let Some(window) = on_done.take() {
                let window: Self = window;
                window.shell.close();
            }
        });
        done.replace(Some(self));
    }
}

impl State {
    /// Opens the floating window for `tab`, clear until its page's window comes,
    /// and asks the page for that. `page` waits in it meanwhile.
    pub(super) fn pip_ask_document(&mut self, tab: TabId, page: &NSView) {
        let Some(mut window) = self.pip_document_window(tab) else {
            tracing::warn!(%tab, "no floating window for a call");
            self.pip.model.end(End::Closed);
            return;
        };
        window.tuck(page);
        window.shell.panel.setAlphaValue(0.0);
        window.shell.panel.setIgnoresMouseEvents(true);
        // On screen though clear, so Chromium keeps the page running.
        window.shell.panel.orderFrontRegardless();
        self.pip.document = Some(window);
        self.content.enter_pip(tab);
        tracing::info!(%tab, "asked the page for its picture in picture window");
    }

    /// `tab`'s page opened a window of its own, of `size`.
    pub(super) fn pip_document(&mut self, tab: TabId, size: VideoSize) {
        let known = self.browser.tab(tab).is_some() && !self.holds_panel(tab);
        let state = self.pip_state(tab);
        let answer = if known {
            self.pip.model.document(tab, size, state)
        } else {
            DocumentAnswer::Refuse
        };
        tracing::info!(%tab, ?answer, "page opened a picture in picture window");
        match answer {
            DocumentAnswer::Refuse => {
                self.content.close_pip_document(tab);
                return;
            }
            DocumentAnswer::Fill => {}
            DocumentAnswer::Show { replaces } => {
                if let Some(old) = replaces {
                    self.pip_finish(old.tab, End::Replaced);
                }
                self.pip_land_now();
                crate::mac::usage::feature_via(
                    tandem_telemetry::Feature::PipOpened,
                    tandem_telemetry::Via::Other,
                );
                self.pip.document = self.pip_document_window(tab);
            }
        }
        let view = self.content.pip_document_view(tab);
        let frame = self.pip_screen().map(|s| ns_rect(call_frame(s, size)));
        match (self.pip.document.as_mut(), view, frame) {
            (Some(window), Some(view), Some(frame)) => window.show(view, frame),
            _ => {
                tracing::warn!(%tab, "no picture in picture window to show");
                self.pip_close_now(End::Closed);
            }
        }
    }

    /// `tab`'s page was asked for its window and opened none.
    pub(super) fn pip_no_document(&mut self, tab: TabId) {
        match self.pip.model.no_document(tab) {
            NoDocumentAnswer::Ignore => return,
            NoDocumentAnswer::End(why) => {
                tracing::info!(%tab, "no picture in picture window came");
                self.pip_finish(tab, why);
                return;
            }
            NoDocumentAnswer::WholePage => {}
        }
        tracing::info!(%tab, "no picture in picture window came, floating the page");
        let page = self.pip.document.take().and_then(|mut window| {
            let page = window.untuck();
            window.leave();
            page
        });
        if let Some(page) = page {
            self.pip_float(tab, &page);
        }
    }

    /// Ends `tab`'s own window. Its page goes back to its tab, or off screen.
    pub(super) fn pip_finish_document(&mut self, mut window: DocumentWindow, tab: TabId, why: End) {
        let page = window.untuck();
        let shown = match page {
            Some(page) if why != End::TabGone => self.pip_put_home(&page, tab),
            _ => false,
        };
        self.content.close_pip_document(tab);
        window.leave();
        if shown {
            self.content.tab_shown(tab);
        }
        self.sync_pip();
    }

    /// `tab` leaves the screen with its `page`. Returns true if it floats already,
    /// so the page stays awake.
    pub(in crate::mac::controller) fn pip_keeps(&mut self, tab: TabId, page: &NSView) -> bool {
        if self.pip.model.tab() != Some(tab) {
            return false;
        }
        if let Some(window) = self.pip.document.as_mut() {
            window.tuck(page);
        }
        true
    }

    /// `tab` comes on screen. Its page leaves the floating window, so it can mount.
    pub(in crate::mac::controller) fn pip_gives_back(&mut self, tab: TabId) {
        if self.pip.model.tab() == Some(tab)
            && let Some(window) = self.pip.document.as_mut()
        {
            window.untuck();
        }
    }

    /// `tab`'s page asks the human something over its page. If the page waits under
    /// its own window, nobody would see it, so this goes back to the tab.
    pub(crate) fn pip_reveal(&mut self, tab: TabId) {
        let tucked = self.pip.model.tab() == Some(tab)
            && self
                .pip
                .document
                .as_ref()
                .is_some_and(DocumentWindow::has_page);
        if tucked {
            self.pip_button(Button::Back);
        }
    }

    /// Closes the floating window if it has the keyboard, as ⌘W does. Returns true
    /// if it did.
    pub(crate) fn pip_close_key(&mut self) -> bool {
        let Some(key) = NSApplication::sharedApplication(self.mtm).keyWindow() else {
            return false;
        };
        let ours = self
            .pip
            .shell()
            .is_some_and(|s| std::ptr::eq::<NSWindow>(&**s.panel, &*key));
        if ours {
            self.pip_close_now(End::Closed);
        }
        ours
    }

    fn pip_document_window(&self, tab: TabId) -> Option<DocumentWindow> {
        let controller = self.pip.controller.load()?;
        let frame = ns_rect(call_frame(
            self.pip_screen()?,
            self.pip.model.floating()?.video,
        ));
        let site = self.pip_site(tab);
        let shell = Shell::new(self.mtm, frame, Kind::Document, &site, handler(&controller));
        Some(DocumentWindow {
            shell,
            page: None,
            document: None,
        })
    }
}
