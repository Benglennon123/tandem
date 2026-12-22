//! The tabs section: idle tab unloading, auto-archive, how long closed tabs stay,
//! and automatic picture in picture. Links from other apps are in General.

use std::rc::Rc;

use objc2::rc::Retained;
use objc2_app_kit::{NSPopUpButton, NSSwitch, NSView};
use tandem_settings::{AutoArchive, Choice, KeepClosed};

use super::form::{Form, Row, menu, select, set_on, switch};
use super::{Cx, Section};

/// Minutes off screen before a tab unloads, as the menu offers them.
const UNLOAD_MINUTES: [u32; 6] = [5, 10, 15, 30, 60, 120];

/// Under the unload switch.
const UNLOAD_HINT: &str = "Agent tabs and tabs playing sound stay loaded.";
/// Under the archive menu.
const ARCHIVE_HINT: &str = "Pinned tabs, Essentials and agent tabs stay.";
/// Under the keep closed menu.
const KEEP_HINT: &str = "Find them under Closed at the bottom of your tabs.";
/// Under the picture in picture switch.
const PIP_HINT: &str = "A video playing with sound, or a call, keeps going in a small window.";

/// An unload time in the menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct UnloadAfter(u32);

impl Choice for UnloadAfter {
    const ALL: &'static [Self] = &[
        Self(UNLOAD_MINUTES[0]),
        Self(UNLOAD_MINUTES[1]),
        Self(UNLOAD_MINUTES[2]),
        Self(UNLOAD_MINUTES[3]),
        Self(UNLOAD_MINUTES[4]),
        Self(UNLOAD_MINUTES[5]),
    ];

    fn label(self) -> &'static str {
        match self.0 {
            5 => "After 5 minutes",
            10 => "After 10 minutes",
            15 => "After 15 minutes",
            30 => "After 30 minutes",
            60 => "After 1 hour",
            _ => "After 2 hours",
        }
    }
}

impl UnloadAfter {
    /// The menu entry nearest to `minutes`.
    fn nearest(minutes: u32) -> Self {
        UNLOAD_MINUTES
            .iter()
            .min_by_key(|m| m.abs_diff(minutes))
            .map_or(Self(10), |m| Self(*m))
    }
}

pub(super) struct TabsSection {
    cx: Rc<Cx>,
    form: Form,
    unload: Retained<NSSwitch>,
    after_row: Rc<Row>,
    after: Retained<NSPopUpButton>,
    archive: Retained<NSPopUpButton>,
    keep: Retained<NSPopUpButton>,
    pip: Retained<NSSwitch>,
}

impl TabsSection {
    pub(super) fn new(cx: &Rc<Cx>) -> Rc<Self> {
        let form = Form::new(cx.mtm);
        form.caption(cx, "Idle tabs");
        let prefs = Rc::clone(&cx.prefs);
        let after = menu::<UnloadAfter>(cx, move |v| {
            prefs.update(|s| s.tabs.unload_after_minutes = v.0);
        });
        let weak_cx = Rc::downgrade(cx);
        let unload = switch(cx, move |on| {
            if let Some(cx) = weak_cx.upgrade() {
                cx.prefs.update(|s| s.tabs.unload_idle = on);
                cx.reload();
            }
        });
        let row = form.row(cx, "Unload idle tabs");
        row.set_hint(UNLOAD_HINT);
        row.control(&unload);
        let after_row = form.row(cx, "Unload after");
        after_row.control(&after);

        let prefs = Rc::clone(&cx.prefs);
        let archive = menu::<AutoArchive>(cx, move |v| {
            prefs.update(|s| s.tabs.auto_archive = v);
        });
        let prefs = Rc::clone(&cx.prefs);
        let keep = menu::<KeepClosed>(cx, move |v| {
            prefs.update(|s| s.tabs.keep_closed = v);
        });
        form.caption(cx, "Closed tabs");
        let row = form.row(cx, "Archive unused tabs");
        row.set_hint(ARCHIVE_HINT);
        row.control(&archive);
        let row = form.row(cx, "Keep closed tabs");
        row.set_hint(KEEP_HINT);
        row.control(&keep);

        let prefs = Rc::clone(&cx.prefs);
        let pip = switch(cx, move |on| {
            prefs.update(|s| s.tabs.auto_picture_in_picture = on);
        });
        form.caption(cx, "Video");
        let row = form.row(cx, "Picture in picture when you leave a tab or tandem");
        row.set_hint(PIP_HINT);
        row.control(&pip);

        let this = Rc::new(Self {
            cx: Rc::clone(cx),
            form,
            unload,
            after_row,
            after,
            archive,
            keep,
            pip,
        });
        this.refresh();
        this
    }
}

impl Section for TabsSection {
    fn view(&self) -> &NSView {
        self.form.view()
    }

    fn refresh(&self) {
        let tabs = self.cx.prefs.get().tabs;
        set_on(&self.unload, tabs.unload_idle);
        select(&self.after, UnloadAfter::nearest(tabs.unload_after_minutes));
        // The time only matters while unloading is on.
        self.after_row.set_hidden(!tabs.unload_idle);
        select(&self.archive, tabs.auto_archive);
        select(&self.keep, tabs.keep_closed);
        set_on(&self.pip, tabs.auto_picture_in_picture);
        self.form.layout();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unload_menu_snaps_to_the_nearest_time() {
        assert_eq!(UnloadAfter::nearest(30), UnloadAfter(30));
        assert_eq!(UnloadAfter::nearest(5), UnloadAfter(5));
        assert_eq!(UnloadAfter::nearest(9), UnloadAfter(10));
        assert_eq!(UnloadAfter::nearest(50), UnloadAfter(60));
        assert_eq!(UnloadAfter::nearest(500), UnloadAfter(120));
    }

    #[test]
    fn unload_labels_read_well() {
        let labels: Vec<_> = UnloadAfter::ALL.iter().map(|u| u.label()).collect();
        assert_eq!(
            labels,
            [
                "After 5 minutes",
                "After 10 minutes",
                "After 15 minutes",
                "After 30 minutes",
                "After 1 hour",
                "After 2 hours"
            ]
        );
    }
}
