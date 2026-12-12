//! Chat in the agent panel: the Steps and Chat tabs under its hairline, the
//! conversation, and the box to ask in. Behind `TANDEM_CHAT`. See ADR 0081.
//!
//! The model is [`crate::model::chat`]. The app runs the agent: the box hands it
//! the human's message through [`ContentSource::chat_ask`], and the agent's words
//! come back through [`State::chat_event`]. The panel keeps everything it had.
//! Steps stays the full record. On a tab no agent holds, ⌥⌘B opens the panel on
//! Chat alone, so the human can start one there.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};

use objc2::runtime::{AnyObject, Sel};
use objc2::{DefinedClass, define_class, msg_send, sel};
use objc2_app_kit::{
    NSButton, NSControl, NSControlTextEditingDelegate, NSTextFieldDelegate, NSTextView,
};
use tandem_chat::{Event, Here};

use super::pill::mark::MarkView;
use super::*;
use crate::mac::input_field::input_field;
use crate::model::agent_mark::mark_for;
use crate::model::chat::{CHAT, Chat, ChatRow, PLACEHOLDER, RUNS_ON, STEPS, THIS_TAB, View};
use crate::model::layout::Dock;
use crate::model::trail::Entry;
use crate::tokens::agent_panel::PAD;

/// The agent tandem runs for a chat. Its mark and name in the panel.
const AGENT: &str = "claude";
/// The tabs' row: "Steps" and "Chat".
const TABS: f64 = 32.0;
/// The ask box.
const ASK_BOX: f64 = 76.0;
/// The send button.
const SEND: f64 = 26.0;
/// The agent's mark beside its words.
const SAID_MARK: f64 = 16.0;
/// A folded run.
const RUN_CARD: f64 = 30.0;
/// Between rows in the conversation.
const GAP: f64 = 14.0;

/// Instance variables of [`ChatDelegate`].
pub(crate) struct ChatDelegateIvars {
    controller: Weak<ChromeController>,
}

define_class!(
    // SAFETY: NSObject may be subclassed. The methods match the AppKit delegate and
    // action signatures, and the weak ivar is only read on the main thread.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TandemChatDelegate"]
    #[ivars = ChatDelegateIvars]
    pub(crate) struct ChatDelegate;

    impl ChatDelegate {
        #[unsafe(method(sendChat:))]
        fn send_chat(&self, _sender: Option<&AnyObject>) {
            self.send();
        }
    }

    unsafe impl NSObjectProtocol for ChatDelegate {}

    unsafe impl NSControlTextEditingDelegate for ChatDelegate {
        #[unsafe(method(control:textView:doCommandBySelector:))]
        fn do_command(&self, _control: &NSControl, _view: &NSTextView, selector: Sel) -> bool {
            let send = selector == sel!(insertNewline:);
            if send {
                self.send();
            }
            send
        }
    }

    unsafe impl NSTextFieldDelegate for ChatDelegate {}
);

impl ChatDelegate {
    fn new(mtm: MainThreadMarker, controller: &ChromeController) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(ChatDelegateIvars {
            controller: Weak::from(controller),
        });
        // SAFETY: init is NSObject's designated initializer.
        unsafe { msg_send![super(this), init] }
    }

    fn send(&self) {
        if let Some(controller) = self.ivars().controller.load() {
            controller.with_state(State::chat_send);
        }
    }
}

/// What a press in the chat lands on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Spot {
    Steps,
    Chat,
    Run,
}

/// Every tab's chat, and the views that show the active one's.
pub(super) struct ChatViews {
    /// `TANDEM_CHAT`, read once.
    on: bool,
    chats: HashMap<TabId, Chat>,
    /// Tabs no agent holds where the human opened the panel to chat.
    here: HashSet<TabId>,
    view: Cell<View>,
    /// "Steps" and "Chat", over the panel's steps row.
    tabs: Retained<EventView>,
    steps_word: Retained<NSTextField>,
    steps_count: Retained<NSTextField>,
    chat_word: Retained<NSTextField>,
    chat_count: Retained<NSTextField>,
    underline: Retained<Surface>,
    /// The conversation.
    host: Retained<EventView>,
    marks: RefCell<Vec<MarkView>>,
    spots: RefCell<Vec<(Rect, Spot)>>,
    /// The ask box, its field, chips and send button.
    ask: Retained<EventView>,
    ask_body: Retained<Surface>,
    field: Retained<NSTextField>,
    chip: Retained<Surface>,
    chip_word: Retained<NSTextField>,
    runs_on: Retained<NSTextField>,
    send: Retained<NSButton>,
    /// Measures how tall words wrap. Never on screen.
    measure: Retained<NSTextField>,
    _delegate: Retained<ChatDelegate>,
}

impl State {
    /// True when the active tab shows a chat: chat is on and an agent holds the tab
    /// or the human opened the panel to chat.
    pub(super) fn chat_here(&self) -> bool {
        let c = &self.ui.chat;
        c.on && self
            .browser
            .active_tab()
            .is_some_and(|t| t.agent.is_some() || c.here.contains(&t.id))
    }

    /// The panel on a tab no agent holds, opened to chat.
    pub(super) fn chat_only(&self) -> bool {
        let c = &self.ui.chat;
        c.on && self
            .browser
            .active_tab()
            .is_some_and(|t| t.agent.is_none() && c.here.contains(&t.id))
    }

    /// The room the ask box keeps at the panel's foot, or 0 with no chat.
    pub(super) fn chat_reserve(&self) -> f64 {
        if self.chat_here() {
            ASK_BOX + PAD + space::S8
        } else {
            0.0
        }
    }

    /// True when the Steps view shows, as it always did without chat.
    pub(super) fn steps_showing(&self) -> bool {
        !self.chat_here() || (self.ui.chat.view.get() == View::Steps && !self.chat_only())
    }

    /// ⌥⌘B on a tab no agent holds: opens the panel to chat, or closes it.
    /// False when chat is off, so the command does what it always did.
    pub(super) fn toggle_chat_panel(&mut self) -> bool {
        let Some(tab) = self.browser.active_tab().filter(|t| t.agent.is_none()) else {
            return false;
        };
        let tab = tab.id;
        let chat = &mut self.ui.chat;
        if !chat.on {
            return false;
        }
        if !chat.here.remove(&tab) {
            chat.here.insert(tab);
            chat.view.set(View::Chat);
            if let Some(window) = self.ui.window.contentView().and_then(|v| v.window()) {
                window.makeFirstResponder(Some(&chat.field));
            }
        }
        tracing::debug!(%tab, open = chat.here.contains(&tab), "chat panel toggled");
        self.render(ROWS_DURATION);
        true
    }

    /// Asks as if the human typed `text` in the ask box and pressed Return.
    pub(crate) fn ask_agent(&mut self, text: &str) {
        if !self.chat_here() {
            return;
        }
        set_text(&self.ui.chat.field, text);
        self.chat_send();
    }

    /// The human pressed Return or send in the ask box.
    pub(super) fn chat_send(&mut self) {
        let Some(tab) = self.browser.active_tab() else {
            return;
        };
        let (id, title, url) = (tab.id, tab.title.clone(), tab.url.clone());
        let text = self.ui.chat.field.stringValue().to_string();
        let Some(message) = self.ui.chat.chats.entry(id).or_default().ask(&text) else {
            return;
        };
        set_text(&self.ui.chat.field, "");
        self.ui.chat.view.set(View::Chat);
        // The question joins the steps, in the human's own words.
        let _ = self
            .browser
            .push_entry(id, Entry::YouAsked(message.clone()));
        tracing::info!(tab = %id, "human asked the agent");
        let here = Here {
            tab: id,
            title,
            url,
        };
        self.content.chat_ask(id, &here, &message);
        self.sync_chat_now();
    }

    /// What the agent running a chat said or did, or `None` when it ended.
    pub(crate) fn chat_event(&mut self, tab: TabId, event: Option<Event>) {
        let chat = self.ui.chat.chats.entry(tab).or_default();
        match &event {
            Some(e) => chat.event(e),
            None => chat.ended(),
        }
        self.sync_chat_if(tab);
    }

    /// The agent for a chat could not start, worded for the human.
    pub(crate) fn chat_failed(&mut self, tab: TabId, why: &str) {
        self.ui.chat.chats.entry(tab).or_default().failed(why);
        self.sync_chat_if(tab);
    }

    /// A step the agent took in `tab`, for the run the chat is in.
    pub(super) fn chat_step(&mut self, tab: TabId, step: &tandem_core::trail::Step) {
        if let Some(chat) = self.ui.chat.chats.get_mut(&tab) {
            chat.step(Entry::Agent(step.clone()).line(AGENT).text);
        }
    }

    /// Forgets a closed tab's chat. The app ends its agent.
    pub(super) fn chat_tab_closed(&mut self, tab: TabId) {
        self.ui.chat.chats.remove(&tab);
        self.ui.chat.here.remove(&tab);
    }

    fn sync_chat_if(&self, tab: TabId) {
        if self.browser.active_tab().is_some_and(|t| t.id == tab) {
            self.sync_chat_now();
        }
    }

    fn sync_chat_now(&self) {
        let chrome = self.chrome_now();
        self.sync_pill(&chrome);
        self.sync_trail(&chrome);
        self.sync_chat(&chrome);
    }

    /// A press on the tabs or the conversation.
    pub(super) fn chat_pointer(&mut self, source: Source, kind: Pointer, x: f64, y: f64) -> bool {
        if kind != Pointer::Up {
            return true;
        }
        let spots = self.ui.chat.spots.borrow().clone();
        let hit = spots.iter().find(|(r, s)| {
            let tabs = matches!(s, Spot::Steps | Spot::Chat);
            (tabs == (source == Source::ChatTabs)) && r.contains(x, y)
        });
        let view = match hit.map(|(_, s)| *s) {
            Some(Spot::Steps | Spot::Run) => View::Steps,
            Some(Spot::Chat) => View::Chat,
            None => return true,
        };
        self.ui.chat.view.set(view);
        self.sync_chat_now();
        true
    }

    /// Shows the tabs, the conversation and the ask box in the open panel, or hides
    /// them.
    pub(super) fn sync_chat(&self, _chrome: &ChromeLayout) {
        let c = &self.ui.chat;
        let panel = self.ui.pill.docked.get().filter(|(_, d)| *d == Dock::Open);
        let shown = self
            .browser
            .active_tab()
            .filter(|_| self.chat_here())
            .zip(panel);
        let Some((tab, (panel, _))) = shown else {
            for v in [&c.tabs, &c.host, &c.ask] {
                v.setHidden(true);
            }
            return;
        };
        let only = self.chat_only();
        if only {
            c.view.set(View::Chat);
        }
        let chat = c.chats.get(&tab.id);
        let view = c.view.get();
        let mut spots = Vec::new();

        // The tabs, over the steps row. Chat alone has no Steps to switch to.
        let tabs_top = self.steps_top() - TABS - space::S4;
        let w = panel.width - PAD * 2.0;
        c.tabs.setFrame(ns_rect(Rect::new(
            panel.x + PAD,
            panel.y + tabs_top,
            w,
            TABS,
        )));
        let steps = tab.agent.as_ref().map_or(0, |a| a.trail.step_count());
        let asks = chat.map_or(0, Chat::asks);
        let mut x = 0.0;
        let mut put = |word: &NSTextField, count: &NSTextField, n: usize, on: bool, spot: Spot| {
            word.setTextColor(Some(&color(if on { Color::Ink } else { Color::Ink3 })));
            set_text(
                count,
                &if n == 0 || on {
                    String::new()
                } else {
                    n.to_string()
                },
            );
            let ww = text_width(word);
            let cw = text_width(count);
            let y = ((TABS - text::SMALL.line) / 2.0).round() - space::S4;
            word.setFrame(ns_rect(Rect::new(x, y, ww, text::SMALL.line)));
            count.setFrame(ns_rect(Rect::new(
                x + ww + space::S4,
                y,
                cw,
                text::SMALL.line,
            )));
            let span = ww + if cw > 0.0 { cw + space::S4 } else { 0.0 };
            if on {
                c.underline
                    .setFrame(ns_rect(Rect::new(x, TABS - 1.5 - space::S4, ww, 1.5)));
            }
            spots.push((Rect::new(x - space::S4, 0.0, span + space::S8, TABS), spot));
            x += span + space::S24;
        };
        if !only {
            put(
                &c.steps_word,
                &c.steps_count,
                steps,
                view == View::Steps,
                Spot::Steps,
            );
        }
        c.steps_word.setHidden(only);
        c.steps_count.setHidden(only);
        put(
            &c.chat_word,
            &c.chat_count,
            asks,
            view == View::Chat,
            Spot::Chat,
        );
        c.tabs.setHidden(false);

        // The ask box at the foot.
        let ask = Rect::new(
            panel.x + PAD,
            panel.y + panel.height - PAD - ASK_BOX,
            w,
            ASK_BOX,
        );
        c.ask.setFrame(ns_rect(ask));
        c.ask_body
            .setFrame(ns_rect(Rect::new(0.0, 0.0, w, ASK_BOX)));
        let inner = space::S12;
        c.field.setFrame(ns_rect(Rect::new(
            inner,
            space::S8,
            w - inner * 2.0,
            text::BODY.line + space::S8,
        )));
        let can_ask = chat.is_none_or(Chat::can_ask);
        c.field.setEnabled(can_ask);
        let chip_y = ASK_BOX - space::S8 - 22.0;
        let chip_w = text_width(&c.chip_word) + space::S16;
        c.chip
            .setFrame(ns_rect(Rect::new(inner, chip_y, chip_w, 22.0)));
        c.chip_word.setFrame(ns_rect(Rect::new(
            space::S8,
            ((22.0 - text::CAPTION.line) / 2.0).round(),
            chip_w - space::S16,
            text::CAPTION.line,
        )));
        c.send.setFrame(ns_rect(Rect::new(
            w - inner - SEND + space::S4,
            ASK_BOX - space::S8 - SEND + 2.0,
            SEND,
            SEND,
        )));
        c.send.setEnabled(can_ask);
        let runs_w = text_width(&c.runs_on);
        c.runs_on.setFrame(ns_rect(Rect::new(
            w - inner - SEND - space::S8 - runs_w,
            chip_y + ((22.0 - text::CAPTION.line) / 2.0).round(),
            runs_w,
            text::CAPTION.line,
        )));
        c.ask.setHidden(false);

        // The conversation, newest at the foot.
        let top = self.steps_top() + space::S8;
        let room = (ask.y - space::S8 - (panel.y + top)).max(0.0);
        let frame = Rect::new(panel.x + PAD, panel.y + top, w, room);
        if view == View::Chat {
            c.host.setFrame(ns_rect(frame));
            self.fill_chat(
                chat.map(Chat::rows).unwrap_or_default(),
                w,
                room,
                &mut spots,
            );
            c.host.setHidden(false);
        } else {
            c.host.setHidden(true);
        }
        // Tab spots are in the tabs' own view, rows in the conversation's.
        *c.spots.borrow_mut() = spots;
    }

    /// Builds the conversation's rows across `w`, the newest at the foot of `room`.
    fn fill_chat(&self, rows: Vec<ChatRow>, w: f64, room: f64, spots: &mut Vec<(Rect, Spot)>) {
        let c = &self.ui.chat;
        for v in c.host.subviews().iter() {
            v.removeFromSuperview();
        }
        let mut marks = c.marks.borrow_mut();
        for m in marks.iter() {
            m.hide();
        }
        marks.clear();
        let words_x = SAID_MARK + space::S12;
        let bubble_max = (w * 0.84).round();
        let heights: Vec<f64> = rows
            .iter()
            .map(|r| match r {
                ChatRow::You(t) => self.chat_text_height(t, text::BODY, bubble_max - 24.0) + 16.0,
                ChatRow::Said(t) => self.chat_text_height(t, text::BODY, w - words_x),
                ChatRow::Run { .. } => RUN_CARD,
                ChatRow::Thinking => text::BODY.line,
                ChatRow::Problem(t) => self.chat_text_height(t, text::SMALL, w),
            })
            .collect();
        // The newest rows that fit, kept at the foot.
        let mut first = rows.len();
        let mut used = 0.0;
        while first > 0 && used + heights[first - 1] <= room {
            first -= 1;
            used += heights[first] + GAP;
        }
        let mut y = (room - used + GAP).max(0.0);
        for (row, h) in rows.iter().zip(&heights).skip(first) {
            let h = *h;
            match row {
                ChatRow::You(t) => {
                    let tw = self.chat_text_width(t, text::BODY).min(bubble_max - 24.0);
                    let bw = tw + 24.0;
                    let bubble = Surface::new(self.mtm, Fill::Status(Color::Wash), 14.0);
                    bubble.set_passive(true);
                    bubble.setFrame(ns_rect(Rect::new(w - bw, y, bw, h)));
                    c.host.addSubview(&bubble);
                    let words = wrapping(self.mtm, t, text::BODY, Color::Ink);
                    words.setFrame(ns_rect(Rect::new(w - bw + 12.0, y + 8.0, tw, h - 16.0)));
                    c.host.addSubview(&words);
                }
                ChatRow::Said(t) => {
                    let mark = MarkView::new(self.mtm, &c.host, true);
                    mark.show(self.mtm, mark_for(AGENT), 0.0, y + 1.0, SAID_MARK);
                    marks.push(mark);
                    let words = wrapping(self.mtm, t, text::BODY, Color::Ink);
                    words.setFrame(ns_rect(Rect::new(words_x, y, w - words_x, h)));
                    c.host.addSubview(&words);
                }
                ChatRow::Run {
                    latest,
                    steps,
                    live,
                } => {
                    let tint = if *live { Color::Accent } else { Color::Ink2 };
                    let card = Surface::new(self.mtm, Fill::Clear, radius::ROW);
                    card.set_passive(true);
                    card.set_outline(Some(Outline {
                        color: if *live { Color::Accent } else { Color::Rule },
                        width: HAIRLINE,
                    }));
                    let rect = Rect::new(words_x, y, w - words_x, RUN_CARD);
                    card.setFrame(ns_rect(rect));
                    c.host.addSubview(&card);
                    let mark = MarkView::new(self.mtm, &c.host, true);
                    mark.show(self.mtm, mark_for(AGENT), 0.0, y + 7.0, SAID_MARK);
                    marks.push(mark);
                    let mut x = words_x + space::S12;
                    if *live {
                        let dot =
                            Surface::new(self.mtm, Fill::Status(Color::Accent), STATUS_DOT / 2.0);
                        dot.set_passive(true);
                        dot.setFrame(ns_rect(Rect::new(
                            x,
                            y + ((RUN_CARD - STATUS_DOT) / 2.0).round(),
                            STATUS_DOT,
                            STATUS_DOT,
                        )));
                        c.host.addSubview(&dot);
                        breathe(&dot, true);
                        x += STATUS_DOT + space::S8;
                    }
                    let count = label(
                        self.mtm,
                        &if *steps == 1 {
                            "1 step".to_owned()
                        } else {
                            format!("{steps} steps")
                        },
                        text::CAPTION,
                        Face::Ui,
                        Color::Ink3,
                    );
                    let cw = text_width(&count);
                    let right = rect.max_x() - space::S12;
                    count.setFrame(ns_rect(Rect::new(
                        right - cw,
                        y + ((RUN_CARD - text::CAPTION.line) / 2.0).round(),
                        cw,
                        text::CAPTION.line,
                    )));
                    c.host.addSubview(&count);
                    let step = label(self.mtm, latest, text::SMALL, Face::Mono, tint);
                    step.setFrame(ns_rect(Rect::new(
                        x,
                        y + ((RUN_CARD - text::SMALL.line) / 2.0).round(),
                        (right - cw - space::S8 - x).max(0.0),
                        text::SMALL.line,
                    )));
                    c.host.addSubview(&step);
                    spots.push((rect, Spot::Run));
                }
                ChatRow::Thinking => {
                    let dot = Surface::new(self.mtm, Fill::Status(Color::Accent), STATUS_DOT / 2.0);
                    dot.set_passive(true);
                    dot.setFrame(ns_rect(Rect::new(
                        words_x,
                        y + ((h - STATUS_DOT) / 2.0).round(),
                        STATUS_DOT,
                        STATUS_DOT,
                    )));
                    c.host.addSubview(&dot);
                    breathe(&dot, true);
                }
                ChatRow::Problem(t) => {
                    let words = wrapping(self.mtm, t, text::SMALL, Color::NeedsYou);
                    words.setFrame(ns_rect(Rect::new(0.0, y, w, h)));
                    c.host.addSubview(&words);
                }
            }
            y += h + GAP;
        }
    }

    fn chat_text_height(&self, s: &str, style: TypeStyle, width: f64) -> f64 {
        let field = &self.ui.chat.measure;
        field.setFont(Some(&font(self.mtm, style, Face::Ui)));
        set_text(field, s);
        let bounds = NSRect::new(
            NSPoint::new(0.0, 0.0),
            NSSize::new(width.max(1.0), 10_000.0),
        );
        field.cell().map_or(style.line, |cell| {
            cell.cellSizeForBounds(bounds).height.ceil()
        })
    }

    fn chat_text_width(&self, s: &str, style: TypeStyle) -> f64 {
        let field = &self.ui.chat.measure;
        field.setFont(Some(&font(self.mtm, style, Face::Ui)));
        set_text(field, s);
        let bounds = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(10_000.0, 10_000.0));
        field
            .cell()
            .map_or(0.0, |cell| cell.cellSizeForBounds(bounds).width.ceil())
    }
}

/// A label that wraps, never cut short.
fn wrapping(
    mtm: MainThreadMarker,
    s: &str,
    style: TypeStyle,
    tint: Color,
) -> Retained<NSTextField> {
    let field = NSTextField::wrappingLabelWithString(&NSString::from_str(s), mtm);
    field.setSelectable(true);
    field.setFont(Some(&font(mtm, style, Face::Ui)));
    field.setTextColor(Some(&color(tint)));
    field.setLineBreakMode(objc2_app_kit::NSLineBreakMode::ByWordWrapping);
    field
}

/// The chat's views, hidden until a panel shows a chat.
pub(super) fn build_chat(
    mtm: MainThreadMarker,
    controller: &ChromeController,
    root: &NSView,
) -> ChatViews {
    let delegate = ChatDelegate::new(mtm, controller);
    let view = |source| {
        let v = EventView::new(mtm, source, true, false);
        v.set_handler(handler(controller));
        v.setHidden(true);
        super::pill::dark(&v);
        root.addSubview(&v);
        v
    };
    let tabs = view(Source::ChatTabs);
    let host = view(Source::Chat);
    let ask = view(Source::ChatTabs);
    let tab_word = |s: &str| {
        let style = TypeStyle {
            weight: Weight::Medium,
            ..text::SMALL
        };
        let l = label(mtm, s, style, Face::Ui, Color::Ink3);
        tabs.addSubview(&l);
        l
    };
    let count = || {
        let l = label(mtm, "", text::CAPTION, Face::Ui, Color::Ink3);
        tabs.addSubview(&l);
        l
    };
    let steps_word = tab_word(STEPS);
    let steps_count = count();
    let chat_word = tab_word(CHAT);
    let chat_count = count();
    let underline = Surface::new(mtm, Fill::Status(Color::Ink), 1.0);
    underline.set_passive(true);
    tabs.addSubview(&underline);

    // The ask box: the Ink sheet with a hairline, the human's words, then the chip,
    // what runs, and send.
    let ask_body = Surface::new(mtm, Fill::Status(Color::Sheet), radius::SHEET);
    ask_body.set_passive(true);
    ask_body.set_outline(Some(Outline {
        color: Color::Rule,
        width: HAIRLINE,
    }));
    ask.addSubview(&ask_body);
    let field = input_field(mtm, &font(mtm, text::BODY, Face::Ui), PLACEHOLDER);
    field.setTextColor(Some(&color(Color::Ink)));
    // SAFETY: the delegate lives as long as the views, which live as long as the window.
    unsafe { field.setDelegate(Some(ProtocolObject::from_ref(&*delegate))) };
    ask.addSubview(&field);
    let chip = Surface::new(mtm, Fill::Status(Color::Wash), radius::CONTROL);
    chip.set_passive(true);
    ask.addSubview(&chip);
    let chip_word = label(mtm, THIS_TAB, text::CAPTION, Face::Ui, Color::Ink2);
    chip.addSubview(&chip_word);
    let runs_on = label(mtm, RUNS_ON, text::CAPTION, Face::Ui, Color::Ink3);
    ask.addSubview(&runs_on);
    let target: &AnyObject = &delegate;
    // SAFETY: the target implements the action, taking one object argument, and
    // lives as long as the button.
    let send = unsafe {
        match symbol("arrow.up.circle.fill", SEND, Weight::Medium) {
            Some(image) => NSButton::buttonWithImage_target_action(
                &image,
                Some(target),
                Some(sel!(sendChat:)),
                mtm,
            ),
            None => NSButton::buttonWithTitle_target_action(
                &NSString::from_str("Send"),
                Some(target),
                Some(sel!(sendChat:)),
                mtm,
            ),
        }
    };
    send.setBordered(false);
    // Sending is the human's, so ink, never the accent.
    send.setContentTintColor(Some(&color(Color::Ink)));
    send.setToolTip(Some(&NSString::from_str("Send")));
    ask.addSubview(&send);

    ChatViews {
        on: tandem_core::flags::CHAT.is_on(),
        chats: HashMap::new(),
        here: HashSet::new(),
        view: Cell::new(View::Steps),
        tabs,
        steps_word,
        steps_count,
        chat_word,
        chat_count,
        underline,
        host,
        marks: RefCell::new(Vec::new()),
        spots: RefCell::new(Vec::new()),
        ask,
        ask_body,
        field,
        chip,
        chip_word,
        runs_on,
        send,
        measure: NSTextField::wrappingLabelWithString(&NSString::from_str(""), mtm),
        _delegate: delegate,
    }
}
