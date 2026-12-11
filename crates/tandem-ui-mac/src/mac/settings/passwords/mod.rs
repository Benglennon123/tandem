//! The passwords section: saved logins to search, show, copy and delete, and the sites
//! never saved. See ADR 0076.
//!
//! Native views, never a web page, so no agent has a tab or a snapshot of it. What shows
//! and how long an unlock lasts is `model::passwords`. The store is the app's, handed
//! over with [`set_logins`]. Each visit opens it, and leaving closes it, which is when a
//! delete can no longer be undone.
//!
//! - `root` says when the page leaves the screen and when the search changes.
//! - `list` draws the rows.
//! - `touch_id` asks macOS who is there.
//! - `clipboard` copies a password and clears it.
//! - `watch` says when the window loses focus or the Mac locks.

mod clipboard;
mod list;
mod root;
mod touch_id;
mod watch;

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::Instant;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{
    NSFocusRingType, NSSegmentSwitchTracking, NSSegmentedControl, NSTextField, NSView,
};
use objc2_foundation::{NSArray, NSPoint, NSRect, NSSize, NSString, NSTimer};
use zeroize::Zeroizing;

pub(crate) use self::clipboard::clear as clear_clipboard;
use self::list::{Builder, Built};
use self::root::{Root, RootEvent};
use self::touch_id::Answer;
use self::watch::{Away, Watch};
use super::{BODY_WIDTH, CONTROL_HEIGHT, Cx, Section};
use crate::mac::CoverHost;
use crate::mac::controller::copy_to_clipboard;
use crate::mac::input_field::{input_field, keep_one_line};
use crate::mac::main_queue;
use crate::mac::style::{font, set_text};
use crate::mac::views::{Fill, Outline, Surface};
use crate::model::passwords::{Copied, Half, Listed, PasswordsPage, UNLOCK, Want};
use crate::model::settings_page::SettingsPane;
use crate::tokens::{Color, Face, HAIRLINE, radius, space, text};

/// The saved logins. Every call may block and runs off the main thread.
/// Dropping it ends the chance to undo a delete.
pub trait LoginBook: Send + Sync {
    /// Every login and never-saved site, without passwords.
    fn list(&self) -> Listed;
    /// One login's password. Asked for only after Touch ID.
    fn reveal(&self, id: i32) -> Option<Zeroizing<String>>;
    /// Deletes a login. True once it is gone.
    fn remove(&self, id: i32) -> bool;
    /// Puts a deleted login back. True once it is there.
    fn restore(&self, id: i32) -> bool;
    /// Lets a never-saved site offer again. True once it does.
    fn unblock(&self, realm: &str) -> bool;
}

/// Opens the saved logins. May block.
pub type OpenLogins = Arc<dyn Fn() -> Option<Arc<dyn LoginBook>> + Send + Sync>;

thread_local! {
    static OPEN: RefCell<Option<OpenLogins>> = const { RefCell::new(None) };
}

/// Gives Settings the app's saved logins, and lists the passwords page. Call on the main
/// thread, before Settings opens.
pub fn set_logins(open: OpenLogins) {
    OPEN.with(|o| *o.borrow_mut() = Some(open));
    crate::model::passwords::set_enabled(true);
}

/// What a press does.
#[derive(Debug, Clone)]
enum Press {
    Open(i32),
    CopyUsername,
    Show,
    CopyPassword,
    Lock,
    Delete(i32),
    Undo(i32),
    Unblock(String),
    More,
    Import,
}

pub(super) struct PasswordsSection {
    cx: Weak<Cx>,
    host: CoverHost,
    view: Retained<Root>,
    well: Retained<Surface>,
    search: Retained<NSTextField>,
    halves: Retained<NSSegmentedControl>,
    page: RefCell<PasswordsPage>,
    book: RefCell<Option<Arc<dyn LoginBook>>>,
    built: RefCell<Built>,
    watch: RefCell<Option<Watch>>,
    /// Moves on each visit and when the Mac locks, so late answers are dropped.
    visit: Cell<u64>,
    /// True while the page shows.
    here: Cell<bool>,
    /// True while the store or Touch ID is asked. Presses wait.
    busy: Cell<bool>,
    weak: Weak<Self>,
}

impl PasswordsSection {
    pub(super) fn new(cx: &Rc<Cx>, host: &CoverHost) -> Rc<Self> {
        let mtm = cx.mtm;
        let body = font(mtm, text::BODY, Face::Ui);
        let search = input_field(mtm, &body, "Search sites and usernames");
        search.setFocusRingType(NSFocusRingType::None);
        let halves = {
            let names = NSArray::from_retained_slice(&[
                NSString::from_str("Saved"),
                NSString::from_str("Never"),
            ]);
            // SAFETY: no target or action yet. `on_action` sets both.
            unsafe {
                NSSegmentedControl::segmentedControlWithLabels_trackingMode_target_action(
                    &names,
                    NSSegmentSwitchTracking::SelectOne,
                    None,
                    None,
                    mtm,
                )
            }
        };
        halves.setFont(Some(&body));
        let this = Rc::new_cyclic(|weak| Self {
            cx: Rc::downgrade(cx),
            host: host.clone(),
            view: Root::new(mtm),
            well: Surface::new(mtm, Fill::Clear, radius::CONTROL),
            search,
            halves,
            page: RefCell::new(PasswordsPage::new()),
            book: RefCell::default(),
            built: RefCell::default(),
            watch: RefCell::default(),
            visit: Cell::new(0),
            here: Cell::new(false),
            busy: Cell::new(false),
            weak: weak.clone(),
        });
        this.well.set_outline(Some(Outline {
            color: Color::Rule,
            width: HAIRLINE,
        }));
        this.well.addSubview(&this.search);
        this.view.addSubview(&this.well);
        this.view.addSubview(&this.halves);
        // SAFETY: the delegate is the root view, which lives as long as the field in it.
        unsafe {
            this.search
                .setDelegate(Some(ProtocolObject::from_ref(&*this.view)));
        }
        let weak = this.weak.clone();
        this.view.on_event(move |event| {
            if let Some(this) = weak.upgrade() {
                match event {
                    RootEvent::Left => this.leave(),
                    RootEvent::Typed => this.typed(),
                }
            }
        });
        let weak = this.weak.clone();
        cx.on_action(&this.halves, move || {
            if let Some(this) = weak.upgrade() {
                let half = if this.halves.selectedSegment() == 1 {
                    Half::Never
                } else {
                    Half::Saved
                };
                this.change(|page| page.show_half(half));
            }
        });
        this
    }

    /// Changes the page and draws it again.
    fn change(&self, f: impl FnOnce(&mut PasswordsPage)) {
        f(&mut self.page.borrow_mut());
        self.build();
    }

    fn typed(&self) {
        keep_one_line(&self.search);
        let query = self.search.stringValue().to_string();
        self.change(|page| page.search(&query));
    }

    /// The page came on screen.
    fn arrive(&self) {
        self.here.set(true);
        let weak = self.weak.clone();
        *self.watch.borrow_mut() = Some(Watch::new(move |away| {
            if let Some(this) = weak.upgrade() {
                this.away(away);
            }
        }));
        self.open();
    }

    /// The page left the screen. Nothing of it stays: not a password, not the unlock and
    /// not what was deleted.
    fn leave(&self) {
        if !self.here.replace(false) {
            return;
        }
        self.watch.borrow_mut().take();
        self.forget();
        self.built.borrow_mut().clear();
        tracing::debug!("passwords page left");
    }

    fn forget(&self) {
        self.visit.set(self.visit.get() + 1);
        self.busy.set(false);
        self.book.borrow_mut().take();
        *self.page.borrow_mut() = PasswordsPage::new();
        set_text(&self.search, "");
    }

    /// The window lost focus, or the Mac locked.
    fn away(&self, away: Away) {
        let has_password = self.page.borrow().password().is_some();
        match away {
            // The Touch ID prompt takes the focus too, with nothing on screen yet.
            Away::Focus if has_password => self.change(PasswordsPage::hide),
            Away::Focus => {}
            Away::Mac => {
                // An answer on its way is for someone who may have left.
                if self.busy.get() {
                    self.refresh_visit();
                }
                self.change(PasswordsPage::lock);
            }
        }
    }

    /// Drops answers on their way, and keeps the page and its book.
    fn refresh_visit(&self) {
        self.visit.set(self.visit.get() + 1);
        self.busy.set(false);
        if self.book.borrow().is_some() {
            self.list();
        } else {
            self.open();
        }
    }

    /// Opens the store and lists it.
    fn open(&self) {
        self.build();
        let Some(open) = OPEN.with(|o| o.borrow().clone()) else {
            return;
        };
        self.ask(
            move || {
                let book = open();
                let listed = book.as_ref().map_or(Listed::Failed, |b| b.list());
                (book, listed)
            },
            |this, (book, listed)| {
                *this.book.borrow_mut() = book;
                let (logins, never) = match &listed {
                    Listed::Ready(l, n) => (l.len(), n.len()),
                    _ => (0, 0),
                };
                tracing::info!(logins, never, "passwords listed");
                this.change(|page| page.listed(listed));
            },
        );
    }

    /// Reads the list again.
    fn list(&self) {
        self.with_book(
            |book| book.list(),
            |this, listed| this.change(|page| page.listed(listed)),
        );
    }

    /// Runs `work` off the main thread, then `then` if the page is still on this visit.
    /// Presses wait until then.
    fn ask<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
        then: impl FnOnce(&Self, T) + 'static,
    ) {
        self.busy.set(true);
        let visit = self.visit.get();
        let weak = self.weak.clone();
        main_queue::spawn("tandem-passwords", work, move |value| {
            if let Some(this) = weak.upgrade().filter(|t| t.visit.get() == visit) {
                this.busy.set(false);
                then(&this, value);
            }
        });
    }

    fn with_book<T: Send + 'static>(
        &self,
        work: impl FnOnce(&dyn LoginBook) -> T + Send + 'static,
        then: impl FnOnce(&Self, T) + 'static,
    ) {
        let Some(book) = self.book.borrow().clone() else {
            return;
        };
        self.ask(move || work(&*book), then);
    }

    fn press(&self, press: Press) {
        if self.busy.get() {
            return;
        }
        match press {
            Press::Open(id) => self.change(|page| page.toggle(id)),
            Press::CopyUsername => {
                let name = self.page.borrow().open_login().map(|l| l.username.clone());
                if name.is_some_and(|n| copy_to_clipboard(&n)) {
                    self.change(|page| page.copied(Copied::Username));
                }
            }
            Press::Show if self.page.borrow().password().is_some() => {
                self.change(PasswordsPage::hide);
            }
            Press::Show => self.want(Want::Show),
            Press::CopyPassword => self.want(Want::Copy),
            Press::Lock => self.change(PasswordsPage::lock),
            Press::Delete(id) => self.with_book(
                move |book| book.remove(id),
                move |this, done| {
                    this.change(|page| {
                        if done {
                            page.deleted(id);
                        } else {
                            page.fail("Couldn't delete this login.");
                        }
                    });
                },
            ),
            Press::Undo(id) => self.with_book(
                move |book| book.restore(id),
                move |this, done| {
                    this.change(|page| {
                        if done {
                            page.restored(id);
                        } else {
                            page.fail("Couldn't bring this login back. Try again.");
                        }
                    });
                },
            ),
            Press::Unblock(realm) => {
                let sent = realm.clone();
                self.with_book(
                    move |book| book.unblock(&sent),
                    move |this, done| {
                        this.change(|page| {
                            if done {
                                page.unblocked(&realm);
                            } else {
                                page.fail("Couldn't remove this site.");
                            }
                        });
                    },
                );
            }
            Press::More => self.change(PasswordsPage::more),
            Press::Import => {
                if let Some(cx) = self.cx.upgrade() {
                    cx.go_to(SettingsPane::Import);
                }
            }
        }
    }

    /// Shows or copies the open login's password, after Touch ID unless an unlock lasts.
    fn want(&self, want: Want) {
        let Some(id) = self.page.borrow().open_login().map(|l| l.id) else {
            return;
        };
        if self.page.borrow().unlocked(Instant::now()) {
            self.fetch(id, want);
            return;
        }
        self.busy.set(true);
        let visit = self.visit.get();
        let weak = self.weak.clone();
        touch_id::ask(want.reason(), move |answer| {
            let Some(this) = weak.upgrade().filter(|t| t.visit.get() == visit) else {
                return;
            };
            this.busy.set(false);
            match answer {
                Answer::Passed => {
                    this.page.borrow_mut().unlock(Instant::now());
                    this.lock_later();
                    this.fetch(id, want);
                }
                Answer::Refused => {}
                Answer::Unavailable => {
                    this.change(|page| page.fail("Set a password for this Mac first."));
                }
            }
        });
    }

    /// Draws the page again once the unlock ends, with the password gone.
    fn lock_later(&self) {
        let visit = self.visit.get();
        let weak = self.weak.clone();
        let block = RcBlock::new(move |_| {
            if let Some(this) = weak.upgrade().filter(|t| t.visit.get() == visit) {
                // Locked by hand and unlocked again since: that unlock has its own timer.
                if !this.page.borrow().unlocked(Instant::now()) {
                    this.change(PasswordsPage::lock);
                }
            }
        });
        // SAFETY: the timer runs on this run loop, the main one, where the block's weak
        // pointer belongs.
        unsafe {
            NSTimer::scheduledTimerWithTimeInterval_repeats_block(
                UNLOCK.as_secs_f64() + 0.1,
                false,
                &block,
            );
        }
    }

    fn fetch(&self, id: i32, want: Want) {
        self.with_book(
            move |book| book.reveal(id),
            move |this, password| {
                this.change(|page| match (password, want) {
                    (Some(password), Want::Show) => page.reveal(id, password, Instant::now()),
                    (Some(password), Want::Copy) if clipboard::copy(&password) => {
                        page.copied(Copied::Password);
                    }
                    _ => page.fail("Couldn't read this password."),
                });
            },
        );
    }

    /// Draws the page as it is now. The search field stays, so it keeps the keyboard.
    fn build(&self) {
        let Some(cx) = self.cx.upgrade().filter(|_| self.here.get()) else {
            return;
        };
        self.built.borrow_mut().clear();
        let page = self.page.borrow();
        let mut y = 0.0;

        let blank = page.blank();
        self.well.setHidden(blank.is_some());
        self.halves.setHidden(blank.is_some());
        if blank.is_none() {
            y = self.tools(&page, y);
        }

        let weak = self.weak.clone();
        let press = move |press: Press| -> Box<dyn Fn()> {
            let weak = weak.clone();
            Box::new(move || {
                let (weak, press) = (weak.clone(), press.clone());
                // On the next turn: the press may take down the button it came from.
                main_queue::ticket(move |()| {
                    if let Some(this) = weak.upgrade() {
                        this.press(press);
                    }
                })
                .complete(());
            })
        };
        let mut rows = Builder::new(&cx, &self.host, &self.view, y, &press);
        if let Some(blank) = blank {
            if !blank.title.is_empty() {
                rows.title(blank.title);
                rows.paragraph(blank.body, Color::Ink2, false, space::S16);
            }
            if blank.import {
                rows.lone_button("Import passwords", Press::Import);
            }
        } else {
            if page.half() == Half::Never {
                rows.paragraph(
                    "tandem doesn't offer to save passwords on these sites.",
                    Color::Ink2,
                    true,
                    space::S8,
                );
            }
            // The open login shows its own problem.
            if let Some(problem) = page.problem().filter(|_| page.open_login().is_none()) {
                rows.paragraph(problem, Color::Danger, true, space::S8);
            }
            let now = Instant::now();
            let (list, more) = page.rows();
            if list.is_empty() {
                rows.paragraph(page.none_line(), Color::Ink2, false, 0.0);
            }
            for row in &list {
                rows.row(row, &page, now);
            }
            if more > 0 {
                rows.paragraph(
                    &format!("{} more.", super::count(more)),
                    Color::Ink2,
                    true,
                    space::S8,
                );
                rows.lone_button("Show more", Press::More);
            }
        }
        let (built, end) = rows.finish();
        *self.built.borrow_mut() = built;
        drop(page);
        self.view.setFrameSize(NSSize::new(BODY_WIDTH, end));
        cx.relayout();
    }

    /// Places the search field and the two halves. Returns where the rows start.
    fn tools(&self, page: &PasswordsPage, y: f64) -> f64 {
        let (saved, never) = page.counts();
        for (i, (name, n)) in [("Saved", saved), ("Never", never)].into_iter().enumerate() {
            let label = format!("{name} {}", super::count(n));
            self.halves
                .setLabel_forSegment(&NSString::from_str(&label), i.cast_signed());
        }
        self.halves
            .setSelectedSegment(isize::from(page.half() == Half::Never));
        let width = self.halves.fittingSize().width.ceil();
        self.halves.setFrame(NSRect::new(
            NSPoint::new(BODY_WIDTH - width, y),
            NSSize::new(width, CONTROL_HEIGHT),
        ));
        let well = BODY_WIDTH - width - space::S12;
        self.well.setFrame(NSRect::new(
            NSPoint::new(0.0, y),
            NSSize::new(well, CONTROL_HEIGHT),
        ));
        let line = self.search.intrinsicContentSize().height.ceil();
        self.search.setFrame(NSRect::new(
            NSPoint::new(space::S8, ((CONTROL_HEIGHT - line) / 2.0).round()),
            NSSize::new(well - 2.0 * space::S8, line),
        ));
        y + CONTROL_HEIGHT + space::S12
    }
}

impl Section for PasswordsSection {
    fn view(&self) -> &NSView {
        &self.view
    }

    fn refresh(&self) {
        if !self.here.get() {
            self.arrive();
        } else if !self.busy.get() {
            self.list();
        }
    }
}
