//! Comment mode: the human points at an element of the page and leaves a comment for
//! a coding agent. See ADR 0058.
//!
//! ⇧⌘M, the tab menu or the command bar turn it on in the active tab. The page then
//! highlights what is under the pointer, and a click opens the comment box under that
//! element ([`card`]). The list of comments sits at the page's top right ([`list`]).
//! Escape, the list's close button, or showing another tab leaves. The model is
//! [`crate::model::page_comments`]. The page's part, the highlight, the pick and the
//! pins, goes through the [`ContentSource`](crate::mac::ContentSource).

mod card;
mod list;

use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObjectProtocol, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAppearanceCustomization, NSButton, NSControl, NSControlTextEditingDelegate,
    NSTextFieldDelegate, NSTextView, NSView, NSWorkspace,
};
use objc2_foundation::{NSObject, NSString, NSURL};
use tandem_core::TabId;

use super::{ChromeController, State};
use crate::mac::style::{is_dark, ns_rect};
use crate::model::Command;
use crate::model::layout::ChromeLayout;
use crate::model::page_comments::{self, CommentAction, Draft, PageComments, handoff, pins, place};

/// What the toast says once a prompt is copied.
const PROMPT_COPIED: &str = "Prompt copied";

/// Instance variables of [`CommentsDelegate`].
pub(crate) struct CommentsDelegateIvars {
    controller: Weak<ChromeController>,
}

define_class!(
    // SAFETY: NSObject may be subclassed. The methods match AppKit's action and
    // delegate signatures, and the weak ivar is only read on the main thread.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TandemCommentsDelegate"]
    #[ivars = CommentsDelegateIvars]
    pub(crate) struct CommentsDelegate;

    impl CommentsDelegate {
        #[unsafe(method(saveComment:))]
        fn save_comment(&self, _sender: Option<&AnyObject>) {
            self.with(State::comment_save);
        }

        #[unsafe(method(cancelComment:))]
        fn cancel_comment(&self, _sender: Option<&AnyObject>) {
            self.with(State::comment_cancel);
        }

        #[unsafe(method(leaveComments:))]
        fn leave_comments(&self, _sender: Option<&AnyObject>) {
            self.with(|s| s.comments_command(Command::CloseComments));
        }

        #[unsafe(method(commentAction:))]
        fn comment_action(&self, sender: Option<&NSButton>) {
            let Some(tag) = sender.map(|b| b.tag()) else { return };
            self.with(|s| s.comment_row(tag));
        }
    }

    unsafe impl NSObjectProtocol for CommentsDelegate {}

    unsafe impl NSControlTextEditingDelegate for CommentsDelegate {
        #[unsafe(method(control:textView:doCommandBySelector:))]
        fn do_command(&self, _control: &NSControl, _view: &NSTextView, selector: Sel) -> bool {
            if selector == sel!(insertNewline:) {
                self.with(State::comment_save);
                true
            } else if selector == sel!(cancelOperation:) {
                self.with(State::comment_cancel);
                true
            } else {
                false
            }
        }
    }

    unsafe impl NSTextFieldDelegate for CommentsDelegate {}
);

impl CommentsDelegate {
    fn new(mtm: MainThreadMarker, controller: &ChromeController) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(CommentsDelegateIvars {
            controller: Weak::from(controller),
        });
        // SAFETY: init is NSObject's designated initializer.
        unsafe { msg_send![super(this), init] }
    }

    fn with(&self, f: impl FnOnce(&mut State)) {
        if let Some(controller) = self.ivars().controller.load() {
            controller.with_state(f);
        }
    }
}

/// Comment mode's views and model in one window.
pub(super) struct CommentsView {
    mode: PageComments,
    card: card::CommentBox,
    list: list::CommentList,
    delegate: Retained<CommentsDelegate>,
    /// The URL the list was read for, to read again when the page moves.
    url: String,
    /// The list needs rebuilding.
    dirty: bool,
    /// The list's height, from the last rebuild.
    height: f64,
    /// Show the comment box and give its field the keys on the next sync.
    open_box: bool,
}

impl CommentsView {
    /// Builds the hidden views inside `root`, below `above`.
    pub(super) fn new(
        mtm: MainThreadMarker,
        controller: &ChromeController,
        root: &NSView,
        above: &NSView,
    ) -> Self {
        let delegate = CommentsDelegate::new(mtm, controller);
        let list = list::CommentList::new(mtm, &delegate, root, above);
        let card = card::CommentBox::new(mtm, &delegate, root, above);
        Self {
            mode: PageComments::default(),
            card,
            list,
            delegate,
            url: String::new(),
            dirty: false,
            height: 0.0,
            open_box: false,
        }
    }

    /// The views a click may land on, for working out what it hit.
    pub(super) fn hosts(&self) -> [&NSView; 2] {
        [&self.list.host, &self.card.host]
    }
}

impl State {
    /// Runs a comment command on the active tab.
    pub(super) fn comments_command(&mut self, command: Command) {
        match command {
            Command::Comments => match self.browser.active_tab().map(|t| t.id) {
                Some(tab) if self.comments.mode.is_on(tab) => self.stop_comments(),
                Some(tab) => self.start_comments(tab),
                None => {}
            },
            Command::CloseComments => {
                if self.comments.mode.draft().is_some() {
                    self.comment_cancel();
                } else {
                    self.stop_comments();
                }
            }
            _ => {}
        }
        self.render(0.0);
    }

    /// Whether a comment command can run now. Escape only leaves comment mode while
    /// it is on, so it reaches the page otherwise.
    pub(super) fn comments_enabled(&self, command: Command) -> bool {
        if self.command.is_open() || !page_comments::enabled() {
            return false;
        }
        let Some(tab) = self.browser.active_tab() else {
            return false;
        };
        match command {
            Command::CloseComments => self.comments.mode.is_on(tab.id),
            _ => tab.agent.is_none() && page_comments::can_comment(&tab.url),
        }
    }

    /// Whether Escape, the find bar's key, should leave comment mode: the mode is on
    /// and no find bar is open to close first.
    pub(super) fn escape_leaves_comments(&self) -> bool {
        self.comments_enabled(Command::CloseComments) && !self.find_enabled(Command::CloseFind)
    }

    /// Comment mode from the tab menu: shows the tab, then turns the mode on.
    pub(super) fn comment_on(&mut self, tab: TabId) {
        let _ = self.browser.activate(tab);
        self.start_comments(tab);
    }

    fn start_comments(&mut self, tab: TabId) {
        let Some(url) = self
            .browser
            .tab(tab)
            .filter(|t| t.agent.is_none())
            .map(|t| t.url.clone())
        else {
            return;
        };
        if !page_comments::can_comment(&url) {
            return;
        }
        if let Some(before) = self.comments.mode.start(tab) {
            self.content.comment_mode(before, false);
        }
        tracing::info!(%tab, "comment mode on");
        self.content.comment_mode(tab, true);
        self.refresh_comments();
    }

    fn stop_comments(&mut self) {
        let Some(tab) = self.comments.mode.stop() else {
            return;
        };
        tracing::info!(%tab, "comment mode off");
        self.content.comment_mode(tab, false);
        self.comments.card.hide();
        self.comments.list.host.setHidden(true);
        self.comments.open_box = false;
        if self.comments.card.field.currentEditor().is_some() {
            self.ui.window.makeFirstResponder(None);
        }
        self.content.focus_page(tab);
    }

    /// Reads the comments of the tab's site again and sends the page its pins.
    fn refresh_comments(&mut self) {
        let Some(tab) = self.comments.mode.tab() else {
            return;
        };
        let url = self
            .browser
            .tab(tab)
            .map(|t| t.url.clone())
            .unwrap_or_default();
        let list = self.content.comments_for(&url);
        self.comments.mode.set_comments(&url, list);
        self.comments.url = url;
        let dark = is_dark(&self.ui.window.effectiveAppearance());
        let spec = pins::pins(&self.comments.mode, dark, self.appearance.accent());
        self.content.comment_pins(tab, spec);
        self.comments.dirty = true;
    }

    /// The human clicked an element in `tab`'s page while in comment mode.
    pub(crate) fn comment_picked(&mut self, tab: TabId, draft: Draft) {
        if self.comments.mode.picked(tab, draft) {
            self.comments.open_box = true;
            self.render(0.0);
        } else {
            // Picked after the mode ended. Nothing waits for it.
            self.content.comment_resume(tab);
        }
    }

    /// The page said which comments' elements it found.
    pub(crate) fn comment_found(&mut self, tab: TabId, ids: Vec<String>) {
        if self.comments.mode.is_on(tab) && self.comments.mode.set_found(ids) {
            self.comments.dirty = true;
            self.render(0.0);
        }
    }

    /// A comment was added, changed or deleted, here or by an agent.
    pub(crate) fn comments_changed(&mut self) {
        if self.comments.mode.tab().is_some() {
            self.refresh_comments();
            self.render(0.0);
        }
    }

    /// The page could not keep comment mode, such as when it closed.
    pub(crate) fn comment_mode_ended(&mut self, tab: TabId) {
        if self.comments.mode.is_on(tab) {
            self.stop_comments();
            self.render(0.0);
        }
    }

    fn comment_save(&mut self) {
        let Some(tab) = self.comments.mode.tab() else {
            return;
        };
        let words = self.comments.card.field.stringValue().to_string();
        if words.trim().is_empty() {
            self.comments
                .card
                .say("Write what should change, or press Escape.");
            return;
        }
        match self.content.save_comment(tab, &words) {
            Ok(()) => {
                self.comments.mode.close_draft();
                self.comments.card.hide();
                self.ui.window.makeFirstResponder(None);
                self.content.comment_resume(tab);
                self.content.focus_page(tab);
                self.refresh_comments();
                self.render(0.0);
            }
            Err(problem) => self.comments.card.say(&problem),
        }
    }

    fn comment_cancel(&mut self) {
        let Some(tab) = self.comments.mode.tab() else {
            return;
        };
        if self.comments.mode.close_draft().is_some() {
            self.comments.card.hide();
            self.ui.window.makeFirstResponder(None);
            self.content.comment_resume(tab);
            self.content.focus_page(tab);
        }
    }

    /// A row's button.
    fn comment_row(&mut self, tag: isize) {
        let Some(tab) = self.comments.mode.tab() else {
            return;
        };
        let Some((id, action)) = usize::try_from(tag)
            .ok()
            .and_then(|i| self.comments.list.actions.get(i).cloned())
        else {
            return;
        };
        let comment = self.comments.mode.get(&id).cloned();
        match action {
            CommentAction::Show => {
                self.comments.mode.select(Some(id.clone()));
                self.content.comment_select(tab, &id);
            }
            CommentAction::CopyPrompt => {
                if let Some(c) = comment
                    && super::toast::copy_to_clipboard(&handoff::prompt(&c))
                {
                    self.show_notice(PROMPT_COPIED);
                }
            }
            CommentAction::OpenInClaude => {
                let url = comment.map(|c| handoff::claude_link(&c));
                if let Some(url) = url.and_then(|u| NSURL::URLWithString(&NSString::from_str(&u))) {
                    NSWorkspace::sharedWorkspace().openURL(&url);
                }
            }
            CommentAction::Done | CommentAction::Reopen | CommentAction::Delete => {
                self.content.comment_action(&id, action);
            }
        }
    }

    /// Shows the list and the comment box over the tab in comment mode, and leaves the
    /// mode when that tab is no longer shown or an agent took it.
    pub(super) fn sync_comments(&mut self, chrome: &ChromeLayout) {
        let Some(tab) = self.comments.mode.tab() else {
            return;
        };
        let active = self.browser.active_tab();
        let still = active.is_some_and(|t| t.id == tab && t.agent.is_none());
        if !still {
            self.stop_comments();
            return;
        }
        let url = active.map(|t| t.url.clone()).unwrap_or_default();
        if url != self.comments.url {
            self.comments.mode.close_draft();
            self.comments.card.hide();
            self.refresh_comments();
        }
        let content = chrome.content;
        let width = place::LIST_WIDTH.min(content.width - 24.0).max(0.0);
        if std::mem::take(&mut self.comments.dirty) {
            let mtm: MainThreadMarker = self.mtm;
            let view = &mut self.comments;
            view.height = view.list.fill(mtm, &view.delegate, &view.mode, width);
        }
        let frame = place::list(content, self.comments.height);
        self.comments.list.host.setFrame(ns_rect(frame));
        self.comments.list.host.setHidden(false);
        match self.comments.mode.draft() {
            Some(draft) => {
                let at = place::element(content, draft.view, draft.viewport);
                let frame = place::comment_box(content, at, Some(frame));
                if std::mem::take(&mut self.comments.open_box) {
                    self.comments.card.show(frame, &draft.label);
                    self.ui
                        .window
                        .makeFirstResponder(Some(&self.comments.card.field));
                } else {
                    self.comments.card.host.setFrame(ns_rect(frame));
                }
            }
            None => self.comments.card.hide(),
        }
    }
}
