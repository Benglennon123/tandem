//! Comment mode: the human points at an element of the page and leaves a comment for
//! a coding agent. See ADR 0058.
//!
//! ⇧⌘M, the tab menu or the command bar turn it on in the active tab. A small pill
//! at the page's top says so ([`pill`]). The page highlights what is under the
//! pointer, and a click opens the card beside that element ([`card`]): a new comment,
//! or the one the element already has. The pill's count drops the list ([`list`]).
//! Escape steps back, the card, then the list, then the mode, and showing another tab
//! leaves. The model is [`crate::model::page_comments`]. The page's part, the
//! highlight, the pick and the pins, goes through the
//! [`ContentSource`](crate::mac::ContentSource).

mod card;
mod list;
mod parts;
mod pill;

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
use crate::mac::style::{FADE_DURATION, animate, is_dark, ns_rect};
use crate::mac::{MenuLine, pop_up_at_pointer};
use crate::model::Command;
use crate::model::layout::ChromeLayout;
use crate::model::page_comments::card::thread;
use crate::model::page_comments::{
    self, Anchor, Back, Card, CommentAction, Draft, PageComments, handoff, pins, place,
};

/// What the toast says once a prompt is copied.
const PROMPT_COPIED: &str = "Prompt copied. Paste it to your agent";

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

        #[unsafe(method(closeCard:))]
        fn close_card(&self, _sender: Option<&AnyObject>) {
            self.with(State::comment_close_card);
        }

        #[unsafe(method(toggleList:))]
        fn toggle_list(&self, _sender: Option<&AnyObject>) {
            self.with(State::comment_toggle_list);
        }

        #[unsafe(method(leaveComments:))]
        fn leave_comments(&self, _sender: Option<&AnyObject>) {
            self.with(State::comment_leave);
        }

        #[unsafe(method(listRow:))]
        fn list_row(&self, sender: Option<&NSButton>) {
            let Some(tag) = sender.map(|b| b.tag()) else { return };
            self.with(|s| s.comment_row(tag));
        }

        #[unsafe(method(commentPrimary:))]
        fn comment_primary(&self, _sender: Option<&AnyObject>) {
            self.with(State::comment_primary);
        }

        #[unsafe(method(commentMenu:))]
        fn comment_menu(&self, _sender: Option<&AnyObject>) {
            let Some(controller) = self.ivars().controller.load() else { return };
            let Some(Some(menu)) = controller.with_state(|s| s.comment_menu()) else { return };
            // The menu runs its own loop, so it pops up with the state let go.
            let lines: Vec<MenuLine> = menu
                .iter()
                .map(|item| match item {
                    Some((_, title)) => MenuLine::Choice {
                        title: (*title).to_owned(),
                        checked: false,
                        enabled: true,
                    },
                    None => MenuLine::Separator,
                })
                .collect();
            let picked = pop_up_at_pointer(&lines).and_then(|i| menu.get(i).copied().flatten());
            if let Some((action, _)) = picked {
                controller.with_state(|s| s.comment_act(action));
            }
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
                self.with(State::comment_close_card);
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

/// The menu's items for the comment its card shows. `None` is a separator.
type Menu = Vec<Option<(CommentAction, &'static str)>>;

/// Comment mode's views and model in one window.
pub(super) struct CommentsView {
    mode: PageComments,
    pill: pill::Pill,
    list: list::CommentList,
    card: card::CommentCard,
    delegate: Retained<CommentsDelegate>,
    /// The URL the comments were read for, to read again when the page moves.
    url: String,
    /// The list and the card need rebuilding.
    dirty: bool,
    /// The list's and the card's heights, from the last rebuild.
    list_height: f64,
    card_height: f64,
    /// The card was hidden before this sync, so it fades in.
    card_shown: bool,
    /// Give the field the keys on the next sync.
    focus: bool,
    /// A comment to show once its page has loaded, after a row from another page.
    pending: Option<String>,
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
        let card = card::CommentCard::new(mtm, &delegate, root, above);
        let list = list::CommentList::new(mtm, root, above);
        let pill = pill::Pill::new(mtm, &delegate, root, above);
        Self {
            mode: PageComments::default(),
            pill,
            list,
            card,
            delegate,
            url: String::new(),
            dirty: false,
            list_height: 0.0,
            card_height: 0.0,
            card_shown: false,
            focus: false,
            pending: None,
        }
    }

    /// The views a click may land on, for working out what it hit.
    pub(super) fn hosts(&self) -> [&NSView; 3] {
        [&self.pill.host, &self.list.host, &self.card.host]
    }

    fn hide(&mut self) {
        self.pill.host.setHidden(true);
        self.list.host.setHidden(true);
        self.card.hide();
        self.card_shown = false;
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
            Command::CloseComments => self.comment_back(),
            _ => {}
        }
        self.render(0.0);
    }

    /// Whether a comment command can run now. Escape only works while the mode is on,
    /// so it reaches the page otherwise.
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

    /// Whether Escape, the find bar's key, should step back in comment mode: the mode
    /// is on and no find bar is open to close first.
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
        let host = self.comments.pill.host.clone();
        host.setAlphaValue(0.0);
        host.setHidden(false);
        animate(FADE_DURATION, || host.setAlphaValue(1.0));
    }

    fn stop_comments(&mut self) {
        let Some(tab) = self.comments.mode.stop() else {
            return;
        };
        tracing::info!(%tab, "comment mode off");
        self.content.comment_mode(tab, false);
        self.comments.hide();
        self.comments.focus = false;
        self.comments.pending = None;
        if self.comments.card.field.currentEditor().is_some() {
            self.ui.window.makeFirstResponder(None);
        }
        self.content.focus_page(tab);
    }

    /// Escape: the card, then the list, then the mode.
    fn comment_back(&mut self) {
        match self.comments.mode.back() {
            Back::Card => self.comment_close_card(),
            Back::List => {
                self.comments.mode.close_list();
            }
            Back::Leave => self.stop_comments(),
        }
    }

    fn comment_leave(&mut self) {
        self.stop_comments();
        self.render(0.0);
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

    /// The human clicked an element with no comment in `tab`'s page.
    pub(crate) fn comment_picked(&mut self, tab: TabId, draft: Draft) {
        if self.comments.mode.picked(tab, draft) {
            self.content.comment_select(tab, None);
            self.comments.dirty = true;
            self.comments.focus = true;
            self.render(0.0);
        }
    }

    /// A comment's element is in view in `tab`'s page: show its card beside it.
    pub(crate) fn comment_showing(&mut self, tab: TabId, id: String, at: Anchor) {
        if self.comments.mode.showing(tab, id, at) {
            if self.comments.card.field.currentEditor().is_some() {
                self.ui.window.makeFirstResponder(None);
            }
            self.comments.dirty = true;
            self.render(0.0);
        }
    }

    /// The page said which comments' elements it found.
    pub(crate) fn comment_found(&mut self, tab: TabId, ids: Vec<String>) {
        if !self.comments.mode.is_on(tab) {
            return;
        }
        if let Some(id) = self.comments.pending.take() {
            if ids.contains(&id) {
                self.content.comment_select(tab, Some(&id));
            } else {
                self.comments.pending = Some(id);
            }
        }
        if self.comments.mode.set_found(ids) {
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

    pub(crate) fn comment_toggle_list(&mut self) {
        self.comments.mode.toggle_list();
        if let Some(tab) = self.comments.mode.tab()
            && self.comments.mode.list_open()
        {
            self.content.comment_select(tab, None);
            if self.comments.card.field.currentEditor().is_some() {
                self.ui.window.makeFirstResponder(None);
            }
        }
        self.comments.dirty = true;
        self.render(0.0);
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
                self.comments.mode.close_card();
                self.ui.window.makeFirstResponder(None);
                self.content.focus_page(tab);
                self.refresh_comments();
                self.render(0.0);
            }
            Err(problem) => self.comments.card.say(&problem),
        }
    }

    fn comment_close_card(&mut self) {
        let Some(tab) = self.comments.mode.tab() else {
            return;
        };
        if self.comments.mode.close_card().is_some() {
            self.content.comment_select(tab, None);
            if self.comments.card.field.currentEditor().is_some() {
                self.ui.window.makeFirstResponder(None);
            }
            self.content.focus_page(tab);
            self.render(0.0);
        }
    }

    /// A row of the list: shows its comment, on this page or after going to its page.
    fn comment_row(&mut self, tag: isize) {
        let Some(tab) = self.comments.mode.tab() else {
            return;
        };
        let Some(id) = usize::try_from(tag)
            .ok()
            .and_then(|i| self.comments.list.rows.get(i).cloned())
        else {
            return;
        };
        if self.comments.mode.number(&id).is_some() {
            self.content.comment_select(tab, Some(&id));
            return;
        }
        let Some(url) = self.comments.mode.get(&id).map(|c| c.url.clone()) else {
            return;
        };
        self.comments.mode.close_list();
        self.comments.pending = Some(id);
        if self.browser.navigate(tab, url).is_ok()
            && let Some(t) = self.browser.tab(tab)
        {
            self.content.navigate(t);
        }
        self.render(0.0);
    }

    /// The comment the card shows.
    fn shown_comment(&self) -> Option<tandem_core::Comment> {
        match self.comments.mode.card()? {
            Card::Comment { id, .. } => self.comments.mode.get(id).cloned(),
            Card::New(_) => None,
        }
    }

    /// The menu for the comment the card shows.
    fn comment_menu(&self) -> Option<Menu> {
        let c = self.shown_comment()?;
        Some(thread(&self.comments.mode, &c).menu)
    }

    /// The card's quiet action.
    fn comment_primary(&mut self) {
        let Some(c) = self.shown_comment() else {
            return;
        };
        let action = thread(&self.comments.mode, &c).primary;
        self.comment_act(action);
    }

    /// Does `action` to the comment the card shows.
    fn comment_act(&mut self, action: CommentAction) {
        let Some(c) = self.shown_comment() else {
            return;
        };
        match action {
            CommentAction::CopyPrompt => {
                if super::toast::copy_to_clipboard(&handoff::prompt(&c)) {
                    self.show_notice(PROMPT_COPIED);
                }
            }
            CommentAction::OpenInClaude => {
                let link = handoff::claude_link(&c);
                if let Some(url) = NSURL::URLWithString(&NSString::from_str(&link)) {
                    NSWorkspace::sharedWorkspace().openURL(&url);
                }
            }
            CommentAction::Done | CommentAction::Delete => {
                // Its pin goes, so its card goes too.
                self.comment_close_card();
                self.content.comment_action(&c.id, action);
            }
            CommentAction::Reopen => self.content.comment_action(&c.id, action),
        }
    }

    /// Shows the pill, the list and the card over the tab in comment mode, and leaves
    /// the mode when that tab is no longer shown or an agent took it.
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
            self.refresh_comments();
        }
        let content = chrome.content;
        let mtm: MainThreadMarker = self.mtm;
        let dirty = std::mem::take(&mut self.comments.dirty);
        let view = &mut self.comments;

        let pill = place::pill(content, view.pill.fill(&view.mode));
        view.pill.host.setFrame(ns_rect(pill));
        view.pill.host.setHidden(false);

        if view.mode.list_open() {
            let width = place::list(content, pill, 0.0).width;
            if dirty || view.list.host.isHidden() {
                view.list_height = view.list.fill(mtm, &view.delegate, &view.mode, width);
            }
            let frame = place::list(content, pill, view.list_height);
            view.list.host.setFrame(ns_rect(frame));
            if view.list.host.isHidden() {
                let host = view.list.host.clone();
                host.setAlphaValue(0.0);
                host.setHidden(false);
                animate(FADE_DURATION, || host.setAlphaValue(1.0));
            }
        } else {
            view.list.host.setHidden(true);
        }

        let card = view.mode.card().cloned();
        let Some(card) = card else {
            view.card.hide();
            view.card_shown = false;
            return;
        };
        if dirty || !view.card_shown {
            view.card_height = match &card {
                Card::New(draft) => view.card.fill_new(mtm, &view.delegate, draft),
                Card::Comment { id, .. } => match view.mode.get(id) {
                    Some(c) => {
                        let t = thread(&view.mode, c);
                        view.card.fill_thread(mtm, &view.delegate, &t)
                    }
                    None => return,
                },
            };
        }
        let at = card.at();
        let element = place::element(content, at.view, at.viewport);
        let frame = place::card(content, element, pill, view.card_height);
        view.card.host.setFrame(ns_rect(frame));
        if !view.card_shown {
            let host = view.card.host.clone();
            host.setAlphaValue(0.0);
            host.setHidden(false);
            animate(FADE_DURATION, || host.setAlphaValue(1.0));
            view.card_shown = true;
        }
        if std::mem::take(&mut view.focus) {
            let field = view.card.field.clone();
            self.ui.window.makeFirstResponder(Some(&field));
        }
    }
}
