//! The shortcuts section: every action with its key, recording a new one, and
//! putting keys back to their defaults.
//!
//! The rows, their names and where they sit are `model::shortcuts_page`. What a
//! key press does, and what collides, is `model::keys::ShortcutEditor`. Every
//! change is saved at once. The app's change callback makes the new keymap the
//! active one and builds the menu bar again, so the menu shows the new keys.

mod record;

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use objc2::rc::Retained;
use objc2_app_kit::{NSButton, NSTextField, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

use super::{BODY_WIDTH, CONTROL_HEIGHT, Cx, Flipped, Section, place_right, place_text};
use crate::mac::style::{color, font, set_text};
use crate::model::keys::{Command, Keymap, NoteKind, ShortcutEditor};
use crate::model::shortcuts_page::{
    NOTE_BUTTONS, ROW_HEIGHT, ShortcutsLayout, action_name, groups,
};
use crate::tokens::{Color, Face, space, text};

/// `shortcut-keys`: width of the button that shows an action's keys.
const KEYS_WIDTH: f64 = 112.0;
/// `shortcut-reset`: width of the Reset button beside it.
const RESET_WIDTH: f64 = 56.0;
/// What the keys button says while it listens.
const LISTENING: &str = "Type keys";
/// What the keys button says for an action with no shortcut.
const NO_KEYS: &str = "None";

/// One action's row.
struct Row {
    command: Command,
    name: Retained<NSTextField>,
    keys: Retained<NSButton>,
    reset: Retained<NSButton>,
}

/// The line under the action being recorded, with Replace and Cancel when it asks.
struct Note {
    text: Retained<NSTextField>,
    replace: Retained<NSButton>,
    cancel: Retained<NSButton>,
}

pub(super) struct ShortcutsSection {
    cx: Rc<Cx>,
    view: Retained<Flipped>,
    editor: RefCell<ShortcutEditor>,
    reset_all: Retained<NSButton>,
    headers: Vec<Retained<NSTextField>>,
    rows: Vec<Row>,
    note: Note,
    /// Listens for keys while an action records.
    recorder: RefCell<Option<record::Recorder>>,
}

impl ShortcutsSection {
    pub(super) fn new(cx: &Rc<Cx>) -> Rc<Self> {
        let keymap = Keymap::from_settings(&cx.prefs.get().shortcuts);
        let this = Rc::new_cyclic(|me: &Weak<Self>| {
            let view = Flipped::new(cx.mtm);
            let reset_all = cx.button("Reset all", act(me, Self::reset_all));
            view.addSubview(&reset_all);
            let mut headers = Vec::new();
            let mut rows = Vec::new();
            for group in groups(&keymap) {
                let header = cx.label(group.title, text::CAPTION, Color::Ink3);
                view.addSubview(&header);
                headers.push(header);
                for row in group.rows {
                    rows.push(build_row(cx, &view, me, row.command, &row.name));
                }
            }
            let note = Note {
                text: cx.paragraph("", text::SMALL, Color::Ink2),
                replace: cx.button("Replace", act(me, Self::replace)),
                cancel: cx.button("Cancel", act(me, Self::cancel)),
            };
            for v in [&*note.text as &NSView, &*note.replace, &*note.cancel] {
                v.setHidden(true);
                view.addSubview(v);
            }
            Self {
                cx: Rc::clone(cx),
                view,
                editor: RefCell::new(ShortcutEditor::new(keymap)),
                reset_all,
                headers,
                rows,
                note,
                recorder: RefCell::new(None),
            }
        });
        this.update();
        this
    }

    /// The keys button of `command` was pressed: listen for its new keys, or
    /// stop if it already listens.
    fn toggle_listening(self: &Rc<Self>, command: Command) {
        let listening = self.editor.borrow().recording() == Some(command);
        if listening {
            self.cancel();
            return;
        }
        self.editor.borrow_mut().listen(command);
        if self.recorder.borrow().is_none() {
            let wants = Rc::downgrade(self);
            let take = Rc::downgrade(self);
            let recorder = record::record(
                move || wants.upgrade().is_some_and(|s| s.wants_keys()),
                move |binding| {
                    if let Some(this) = take.upgrade() {
                        let changed = this.editor.borrow_mut().press(binding);
                        this.after(changed);
                    }
                },
            );
            *self.recorder.borrow_mut() = recorder;
        }
        tracing::debug!(command = command.name(), "recording a shortcut");
        self.update();
    }

    /// True while keys should come here: an action listens and the pane shows.
    fn wants_keys(&self) -> bool {
        self.editor.borrow().is_listening()
            && self.view.window().is_some()
            && !self.view.isHiddenOrHasHiddenAncestor()
    }

    /// Takes the keys asked about from the action that had them.
    fn replace(&self) {
        let changed = self.editor.borrow_mut().replace();
        self.after(changed);
    }

    /// Stops recording, changing nothing.
    fn cancel(&self) {
        self.editor.borrow_mut().cancel();
        self.after(false);
    }

    /// Puts one action back to its default key.
    fn reset(&self, command: Command) {
        let changed = self.editor.borrow_mut().reset(command);
        self.after(changed);
    }

    /// Puts every action back to its default key.
    fn reset_all(&self) {
        let changed = self.editor.borrow_mut().reset_all();
        self.after(changed);
    }

    /// Saves a changed keymap, stops listening once the recording ended, and
    /// redraws.
    fn after(&self, changed: bool) {
        if changed {
            let shortcuts = self.editor.borrow().keymap().to_settings();
            tracing::info!(changes = shortcuts.overrides.len(), "shortcuts changed");
            self.cx.prefs.update(|s| s.shortcuts = shortcuts);
        }
        if !self.editor.borrow().is_listening() {
            self.recorder.borrow_mut().take();
        }
        self.update();
    }

    /// Shows the keymap and the recording as they stand, and lays the rows out.
    fn update(&self) {
        let editor = self.editor.borrow();
        let keymap = editor.keymap();
        let recording = editor.recording();
        self.reset_all.setEnabled(keymap.has_changes());
        for row in &self.rows {
            let title = if recording == Some(row.command) {
                LISTENING.to_owned()
            } else {
                keymap
                    .binding(row.command)
                    .map_or_else(|| NO_KEYS.to_owned(), |b| b.label())
            };
            row.keys.setTitle(&NSString::from_str(&title));
            row.reset.setHidden(!keymap.is_changed(row.command));
        }
        let note = editor.note(action_name);
        drop(editor);
        self.layout(note.as_ref());
    }

    fn layout(&self, note: Option<&crate::model::keys::EditorNote>) {
        let top = CONTROL_HEIGHT + space::S16;
        place_right(&self.reset_all, 0.0, CONTROL_HEIGHT);
        let asks = note.is_some_and(|n| n.kind == NoteKind::Ask);
        let note_height = note.map(|n| {
            set_text(&self.note.text, &n.text);
            self.note.text.setTextColor(Some(&color(match n.kind {
                NoteKind::Hint => Color::Ink2,
                NoteKind::Ask => Color::Ink,
                NoteKind::Refused => Color::Danger,
            })));
            let h = place_text(&self.note.text, 0.0, 0.0, BODY_WIDTH - KEYS_WIDTH);
            if asks {
                h + space::S8 + NOTE_BUTTONS
            } else {
                h
            }
        });
        let groups = groups(self.editor.borrow().keymap());
        let l = ShortcutsLayout::new(&groups, top, note.map(|n| n.command).zip(note_height));
        for (i, y) in &l.headers {
            if let Some(header) = self.headers.get(*i) {
                header.setFrame(NSRect::new(
                    NSPoint::new(0.0, *y),
                    NSSize::new(BODY_WIDTH, text::CAPTION.line),
                ));
            }
        }
        for row in &self.rows {
            let Some(y) = l.row(row.command) else {
                continue;
            };
            let name_width = BODY_WIDTH - KEYS_WIDTH - RESET_WIDTH - space::S16;
            row.name.setFrame(NSRect::new(
                NSPoint::new(0.0, y + ((ROW_HEIGHT - text::BODY.line) / 2.0).round()),
                NSSize::new(name_width, text::BODY.line),
            ));
            row.keys.setFrame(NSRect::new(
                NSPoint::new(BODY_WIDTH - KEYS_WIDTH, y),
                NSSize::new(KEYS_WIDTH, ROW_HEIGHT),
            ));
            row.reset.setFrame(NSRect::new(
                NSPoint::new(BODY_WIDTH - KEYS_WIDTH - RESET_WIDTH - space::S8, y),
                NSSize::new(RESET_WIDTH, ROW_HEIGHT),
            ));
        }
        self.note.text.setHidden(l.note.is_none());
        self.note.replace.setHidden(!asks);
        self.note.cancel.setHidden(!asks);
        if let Some(y) = l.note {
            place_text(&self.note.text, 0.0, y, BODY_WIDTH - KEYS_WIDTH);
            let buttons_y = y + self.note.text.frame().size.height + space::S8;
            let mut x = 0.0;
            for button in [&self.note.replace, &self.note.cancel] {
                let width = button
                    .fittingSize()
                    .width
                    .ceil()
                    .max(space::S48 + space::S24);
                button.setFrame(NSRect::new(
                    NSPoint::new(x, buttons_y),
                    NSSize::new(width, NOTE_BUTTONS),
                ));
                x += width + space::S8;
            }
        }
        self.view.set_height(l.height);
        self.cx.relayout();
    }
}

/// A control action that runs `f` on the section, if it is still there.
fn act(me: &Weak<ShortcutsSection>, f: fn(&ShortcutsSection)) -> impl Fn() + 'static {
    let me = me.clone();
    move || {
        if let Some(this) = me.upgrade() {
            f(&this);
        }
    }
}

/// One action's name, keys button and Reset button.
fn build_row(
    cx: &Cx,
    view: &Flipped,
    me: &Weak<ShortcutsSection>,
    command: Command,
    name: &str,
) -> Row {
    let label = cx.label(name, text::BODY, Color::Ink);
    let weak = me.clone();
    let keys = cx.button(NO_KEYS, move || {
        if let Some(this) = weak.upgrade() {
            this.toggle_listening(command);
        }
    });
    keys.setFont(Some(&font(cx.mtm, text::CAPTION, Face::Ui)));
    let weak = me.clone();
    let reset = cx.button("Reset", move || {
        if let Some(this) = weak.upgrade() {
            this.reset(command);
        }
    });
    reset.setBordered(false);
    reset.setFont(Some(&font(cx.mtm, text::SMALL, Face::Ui)));
    reset.setContentTintColor(Some(&color(Color::Ink2)));
    reset.setToolTip(Some(&NSString::from_str("Back to the default keys")));
    for v in [&*label as &NSView, &*keys, &*reset] {
        view.addSubview(v);
    }
    Row {
        command,
        name: label,
        keys,
        reset,
    }
}

impl Section for ShortcutsSection {
    fn view(&self) -> &NSView {
        &self.view
    }

    /// Picks up keys saved elsewhere, and stops any recording left running.
    fn refresh(&self) {
        let keymap = Keymap::from_settings(&self.cx.prefs.get().shortcuts);
        {
            let mut editor = self.editor.borrow_mut();
            editor.cancel();
            editor.set_keymap(keymap);
        }
        self.recorder.borrow_mut().take();
        self.update();
    }
}
