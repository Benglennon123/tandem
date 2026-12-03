//! The tabs section: idle tab unloading, auto-archive, automatic picture in
//! picture, and where links from other apps open.

use std::rc::Rc;

use objc2::rc::Retained;
use objc2_app_kit::{NSButton, NSPopUpButton, NSView};
use tandem_settings::{AutoArchive, Choice, KeepClosed, OtherAppLinks};

use super::rows::{ROW_STEP, checkbox, hint, menu, select, set_checked};
use super::{Cx, Flipped, Section};
use crate::tokens::space;

/// Minutes off screen before a tab unloads, as the menu offers them.
const UNLOAD_MINUTES: [u32; 6] = [5, 10, 15, 30, 60, 120];

/// Under the unload controls.
const UNLOAD_HINT: &str = "Tabs off screen give their memory back and load again when you open them. \
     Agent tabs and tabs playing sound stay loaded.";
/// Under the archive menu.
const ARCHIVE_HINT: &str = "Closes tabs you have not opened in a while. Pinned tabs, \
     Essentials and agent tabs stay. Reopen closed tab brings them back.";
/// Under the keep closed menu.
const KEEP_HINT: &str = "Closed tabs wait under Closed at the bottom of your tabs, \
     where you can search them and bring one back. Quitting clears them.";
/// Under the links menu.
const LINKS_HINT: &str = "A link from Slack, Mail or another app opens on its own in a small \
     window. Close it when you are done, or open it in a space to keep it.";

/// Under the picture in picture checkbox.
const PIP_HINT: &str = "When you leave a tab whose video plays with sound, the video \
     keeps playing in a small window. Return to the tab to bring it back.";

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
    view: Retained<Flipped>,
    unload: Retained<NSButton>,
    after: Retained<NSPopUpButton>,
    archive: Retained<NSPopUpButton>,
    keep: Retained<NSPopUpButton>,
    pip: Retained<NSButton>,
    links: Retained<NSPopUpButton>,
}

impl TabsSection {
    pub(super) fn new(cx: &Rc<Cx>) -> Rc<Self> {
        let view = Flipped::new(cx.mtm);
        let mut y = ROW_STEP;
        let prefs = Rc::clone(&cx.prefs);
        let after = menu::<UnloadAfter>(cx, &view, "Unload a tab", y, move |v| {
            prefs.update(|s| s.tabs.unload_after_minutes = v.0);
        });
        let prefs = Rc::clone(&cx.prefs);
        let menu_ref = after.clone();
        let unload = checkbox(cx, &view, "Unload idle tabs", 0.0, move |on| {
            prefs.update(|s| s.tabs.unload_idle = on);
            // The time menu only matters while unloading is on.
            menu_ref.setEnabled(on);
        });
        y += ROW_STEP;
        y += hint(cx, &view, UNLOAD_HINT, y) + space::S16;
        let prefs = Rc::clone(&cx.prefs);
        let archive = menu::<AutoArchive>(cx, &view, "Archive unused tabs", y, move |v| {
            prefs.update(|s| s.tabs.auto_archive = v);
        });
        y += ROW_STEP;
        y += hint(cx, &view, ARCHIVE_HINT, y) + space::S16;
        let prefs = Rc::clone(&cx.prefs);
        let keep = menu::<KeepClosed>(cx, &view, "Keep closed tabs", y, move |v| {
            prefs.update(|s| s.tabs.keep_closed = v);
        });
        y += ROW_STEP;
        y += hint(cx, &view, KEEP_HINT, y) + space::S16;
        let prefs = Rc::clone(&cx.prefs);
        let pip = checkbox(
            cx,
            &view,
            "Picture in picture when you leave a tab",
            y,
            move |on| {
                prefs.update(|s| s.tabs.auto_picture_in_picture = on);
            },
        );
        y += ROW_STEP;
        y += hint(cx, &view, PIP_HINT, y) + space::S16;
        let prefs = Rc::clone(&cx.prefs);
        let links = menu::<OtherAppLinks>(cx, &view, "Open links from other apps", y, move |v| {
            prefs.update(|s| s.links.from_other_apps = v);
        });
        y += ROW_STEP;
        y += hint(cx, &view, LINKS_HINT, y);
        view.set_height(y);

        let this = Rc::new(Self {
            cx: Rc::clone(cx),
            view,
            unload,
            after,
            archive,
            keep,
            pip,
            links,
        });
        this.refresh();
        this
    }
}

impl Section for TabsSection {
    fn view(&self) -> &NSView {
        &self.view
    }

    fn refresh(&self) {
        let tabs = self.cx.prefs.get().tabs;
        set_checked(&self.unload, tabs.unload_idle);
        select(&self.after, UnloadAfter::nearest(tabs.unload_after_minutes));
        self.after.setEnabled(tabs.unload_idle);
        select(&self.archive, tabs.auto_archive);
        select(&self.keep, tabs.keep_closed);
        set_checked(&self.pip, tabs.auto_picture_in_picture);
        select(&self.links, self.cx.prefs.get().links.from_other_apps);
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
