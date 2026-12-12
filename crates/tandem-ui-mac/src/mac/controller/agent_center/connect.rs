//! Connect an agent on the agents page: the agent apps on this Mac and a button on
//! each that adds or removes tandem from its settings. Optional, so it waits in the
//! list until the human picks it.
//!
//! Apps are looked for again each time the human picks the pane. Rows, wording and
//! order are `model::connect`. The configs are edited by `tandem-connect`, the same
//! code `tandem-mcp setup` runs. Each points at the `tandem-mcp` bridge inside this
//! app.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::{Rc, Weak};

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSScrollView, NSTextField, NSView};
use objc2_foundation::{NSRect, NSSize};
use tandem_connect::{Client, Env};

use super::body::rect;
use crate::mac::settings::{Bound, CONTROL_HEIGHT, Flipped, paragraph, place_text, push_button};
use crate::mac::style::{label, text_width};
use crate::model::connect::{ABOUT, Done, Found, RECOMMENDED, TITLE, WEB, rows};
use crate::tokens::{Color, Face, TypeStyle, Weight, space, text};

/// The pane, in a column that scrolls.
pub(super) struct Connect {
    mtm: MainThreadMarker,
    scroll: Retained<NSScrollView>,
    view: Retained<Flipped>,
    title: Retained<NSTextField>,
    about: Retained<NSTextField>,
    web: Retained<NSTextField>,
    /// The apps, built again on each refresh.
    list: Retained<Flipped>,
    /// Where to look for apps, or `None` without a home folder.
    env: Option<Env>,
    /// What the human last pressed.
    done: RefCell<Option<Done>>,
    /// The column's width, set by the page.
    width: Cell<f64>,
    /// Targets of the list's buttons, this build's and the one before. A press
    /// rebuilds the list from inside its own target, so that target lives one more
    /// build.
    row_bound: RefCell<[Vec<Bound>; 2]>,
    me: Weak<Self>,
}

impl Connect {
    /// Builds the column, hidden, on `parent`.
    pub(super) fn new(mtm: MainThreadMarker, parent: &NSView) -> Rc<Self> {
        Rc::new_cyclic(|me: &Weak<Self>| {
            let view = Flipped::new(mtm);
            let title = label(mtm, TITLE, text::NAME, Face::Display, Color::Ink);
            let about = paragraph(mtm, ABOUT, text::BODY, Color::Ink2);
            let web = paragraph(mtm, WEB, text::SMALL, Color::Ink2);
            let list = Flipped::new(mtm);
            for v in [&*title as &NSView, &*about, &*list, &*web] {
                view.addSubview(v);
            }
            let scroll = super::page::scroll_view(mtm);
            scroll.setDocumentView(Some(&view));
            scroll.setHidden(true);
            parent.addSubview(&scroll);
            Self {
                mtm,
                scroll,
                view,
                title,
                about,
                web,
                list,
                env: Env::current(),
                done: RefCell::new(None),
                width: Cell::new(0.0),
                row_bound: RefCell::new([Vec::new(), Vec::new()]),
                me: me.clone(),
            }
        })
    }

    /// The scroll view, so the page can pass it wheel scrolls.
    pub(super) fn scroll(&self) -> &NSScrollView {
        &self.scroll
    }

    /// Looks for the apps again and lays the column out.
    pub(super) fn refresh(&self) {
        self.rebuild();
        self.layout();
    }

    /// Shows the column at `frame`, `width` wide inside it, or hides it.
    pub(super) fn place(&self, frame: Option<NSRect>, width: f64) {
        self.scroll.setHidden(frame.is_none());
        let Some(frame) = frame else { return };
        self.scroll.setFrame(frame);
        if (self.width.replace(width) - width).abs() > f64::EPSILON {
            self.refresh();
        }
    }

    /// Adds tandem to `client`, or removes it when it is there.
    fn toggle(&self, client: Client) {
        let Some(env) = &self.env else { return };
        let done = if client.connected(env) {
            match client.disconnect(env) {
                Ok(_) => Done::Disconnected(client),
                Err(error) => failed(client, &error),
            }
        } else {
            match bridge() {
                Some(command) => match client.connect(env, &command, &[]) {
                    Ok(_) => Done::Connected(client),
                    Err(error) => failed(client, &error),
                },
                None => Done::Failed(client, "This copy of tandem has no tandem-mcp.".into()),
            }
        };
        tracing::info!(client = client.name(), ?done, "connect an agent");
        *self.done.borrow_mut() = Some(done);
        self.refresh();
    }

    fn found(&self) -> Vec<Found> {
        let Some(env) = &self.env else {
            return Vec::new();
        };
        Client::ALL
            .iter()
            .map(|&client| Found {
                client,
                installed: client.installed(env),
                connected: client.connected(env),
            })
            .collect()
    }

    /// Builds the list of apps again.
    fn rebuild(&self) {
        for v in self.list.subviews().iter() {
            v.removeFromSuperview();
        }
        let mtm = self.mtm;
        let width = self.width.get();
        let medium = TypeStyle {
            weight: Weight::Medium,
            ..text::BODY
        };
        let mut bound = Vec::new();
        let mut y = 0.0;
        for row in rows(&self.found(), self.done.borrow().as_ref()) {
            let top = y;
            // The button and state sit at the right. The human's action, in ink.
            let mut right = width;
            if let Some(words) = row.button {
                let client = row.client;
                let (button, b) = push_button(mtm, words, on_row(&self.me, client));
                bound.push(b);
                let w = button.fittingSize().width.ceil();
                right -= w;
                button.setFrame(rect(right, top, w, CONTROL_HEIGHT));
                self.list.addSubview(&button);
                right -= space::S12;
            }
            if !row.state.is_empty() {
                let state = label(mtm, row.state, text::SMALL, Face::Ui, Color::Ink3);
                let w = text_width(&state);
                right -= w;
                state.setFrame(rect(
                    right,
                    top + (CONTROL_HEIGHT - text::SMALL.line) / 2.0,
                    w,
                    text::SMALL.line,
                ));
                self.list.addSubview(&state);
                right -= space::S12;
            }
            let name = label(mtm, row.title, medium, Face::Ui, Color::Ink);
            let name_w = text_width(&name).min(right.max(0.0));
            let name_top = top + ((CONTROL_HEIGHT - medium.line) / 2.0).max(0.0);
            name.setFrame(rect(0.0, name_top, name_w, medium.line));
            self.list.addSubview(&name);
            if row.recommended {
                let x = name_w + space::S8;
                let tag = label(mtm, RECOMMENDED, text::CAPTION, Face::Ui, Color::Ink3);
                tag.setFrame(rect(
                    x,
                    name_top + medium.line - text::CAPTION.line,
                    (right - x).max(0.0),
                    text::CAPTION.line,
                ));
                self.list.addSubview(&tag);
            }
            y = name_top + medium.line;
            let about = paragraph(mtm, row.about, text::SMALL, Color::Ink2);
            self.list.addSubview(&about);
            y += place_text(&about, 0.0, y, right.max(0.0));
            if let Some((note, failed)) = &row.note {
                let tint = if *failed { Color::Danger } else { Color::Ink };
                let note = paragraph(mtm, note, text::SMALL, tint);
                self.list.addSubview(&note);
                y += space::S4 + place_text(&note, 0.0, y + space::S4, width);
            }
            y = y.max(top + CONTROL_HEIGHT) + space::S16;
        }
        self.list.setFrameSize(NSSize::new(width, y));
        let mut kept = self.row_bound.borrow_mut();
        let last = std::mem::replace(&mut kept[0], bound);
        let older = std::mem::replace(&mut kept[1], last);
        drop(kept);
        drop(older);
    }

    /// Places the heading, the apps and the note for web chats.
    fn layout(&self) {
        let width = self.width.get();
        self.title.setFrame(rect(0.0, 0.0, width, text::NAME.line));
        let mut y = text::NAME.line + space::S8;
        y += place_text(&self.about, 0.0, y, width) + space::S24;
        let height = self.list.frame().size.height;
        self.list.setFrame(rect(0.0, y, width, height));
        y += height + space::S8;
        y += place_text(&self.web, 0.0, y, width);
        self.view.setFrameSize(NSSize::new(width, y + space::S48));
    }
}

/// The `tandem-mcp` bridge beside this app's executable, if it is there.
fn bridge() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let path = exe.parent()?.join("tandem-mcp");
    path.exists().then_some(path)
}

fn failed(client: Client, error: &tandem_connect::ConnectError) -> Done {
    tracing::warn!(client = client.name(), %error, "could not change an agent app's settings");
    Done::Failed(client, format!("{error}."))
}

/// Wraps the toggle for one app, without keeping the pane alive.
fn on_row(me: &Weak<Connect>, client: Client) -> impl Fn() + 'static {
    let me = me.clone();
    move || {
        if let Some(this) = me.upgrade() {
            this.toggle(client);
        }
    }
}
