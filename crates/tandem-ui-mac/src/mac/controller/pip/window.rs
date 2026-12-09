//! A tab's page view in the floating window: its video, lifted over the page, or a
//! whole call.

use objc2::rc::Retained;
use objc2::{MainThreadMarker, Message as _};
use objc2_app_kit::NSView;
use objc2_foundation::{NSRect, NSSize};

use super::shell::Shell;
use crate::mac::views::Handler;
use crate::model::pip::{Kind, VideoSize, min_size};

/// The floating window and the page view it holds.
pub(super) struct PipWindow {
    pub(super) shell: Shell,
    /// The tab's page view, while it sits in the window.
    page: Retained<NSView>,
    video: VideoSize,
}

impl PipWindow {
    /// Opens a window at `frame`, in screen coordinates, and moves `page` into it,
    /// with the buttons over `kind`. `site` names a call's page.
    pub(super) fn open(
        mtm: MainThreadMarker,
        page: &NSView,
        frame: NSRect,
        (video, kind): (VideoSize, Kind),
        site: &str,
        handler: Handler,
    ) -> Self {
        let shell = Shell::new(mtm, frame, kind, site, handler);
        if kind == Kind::Video {
            let aspect = NSSize::new(f64::from(video.width), f64::from(video.height));
            shell.panel.setContentAspectRatio(aspect);
            let (min_w, min_h) = min_size(video);
            shell.panel.setContentMinSize(NSSize::new(min_w, min_h));
        }
        shell.fill(page);
        shell.fade_in();
        Self {
            shell,
            page: page.retain(),
            video,
        }
    }

    /// True while `page` sits in this window.
    pub(super) fn holds(&self, page: &NSView) -> bool {
        std::ptr::eq(&*self.page, page)
    }

    /// The video's size, for the window's shape.
    pub(super) fn video(&self) -> VideoSize {
        self.video
    }

    /// The tab's page view.
    pub(super) fn page(&self) -> Retained<NSView> {
        self.page.clone()
    }

    /// Takes the page view out and closes the window. The caller puts the page
    /// view back where it belongs.
    pub(super) fn close(self) -> Retained<NSView> {
        // SAFETY: reading the view hierarchy on the main thread.
        let in_window = unsafe { self.page.superview() }
            .is_some_and(|parent| std::ptr::eq(&*self.shell.stage, &*parent));
        if in_window {
            self.page.removeFromSuperview();
        }
        self.shell.close();
        self.page
    }
}
