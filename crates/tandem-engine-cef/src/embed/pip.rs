//! Picture in picture glue: the page's reports in, the app's answers out. The
//! script and its messages live in [`crate::pip`].

use super::*;
use crate::pip::{self, PipReport};

impl LiveBrowser {
    /// Lifts the video that asked, or the largest one playing with sound, over the
    /// whole page, so a small view shows only the video. `letterbox` is the
    /// `0xRRGGBB` color around a video of another shape.
    pub fn show_picture_in_picture(&self, letterbox: u32) {
        self.run_in_main_frame(&pip::show_script(letterbox));
    }

    /// Turns down the page's request for picture in picture.
    pub fn refuse_picture_in_picture(&self) {
        self.run_in_main_frame(&pip::refuse_script());
    }

    /// Puts the video back in the page. `pause` pauses it too.
    pub fn leave_picture_in_picture(&self, pause: bool) {
        self.run_in_main_frame(&pip::leave_script(pause));
    }

    /// Hides every scroll bar of the page while it floats, or brings them back.
    pub fn show_scrollbars(&self, on: bool) {
        self.run_in_main_frame(&pip::scrollbars_script(on));
    }

    /// Plays or pauses the video in picture in picture.
    pub fn toggle_picture_in_picture_playback(&self) {
        self.run_in_main_frame(&pip::toggle_script());
    }

    /// Runs the page's own handler for entering picture in picture, as Chrome does
    /// when you leave a call's tab, so the page opens its own window. The handler
    /// counts as a user gesture, which opening the window needs and uses up.
    pub fn enter_picture_in_picture(&self) {
        if let Some(host) = self.browser.host() {
            let params = serde_json::json!({
                "expression": pip::enter_script(),
                "userGesture": true,
            });
            devtools::send_once(&host, "Runtime.evaluate", params);
        }
    }

    fn run_in_main_frame(&self, script: &str) {
        if let Some(frame) = self.browser.main_frame() {
            frame.execute_java_script(Some(&CefString::from(script)), None, 0);
        }
    }
}

/// Reads a console message. Returns true if it was a picture in picture report,
/// after passing it on.
pub(super) fn pip_message(events: &PageEvents, message: &str) -> bool {
    let Some(report) = pip::parse(message, crate::media::marker()) else {
        return false;
    };
    events(PageEvent::PictureInPicture(report));
    true
}

/// The main frame moved to a new page. Its video and its call went with it.
pub(super) fn pip_page_changed(events: &PageEvents) {
    events(PageEvent::PictureInPicture(PipReport::Video(None)));
    events(PageEvent::PictureInPicture(PipReport::Exit));
    events(PageEvent::PictureInPicture(PipReport::Call(false)));
    events(PageEvent::PictureInPicture(PipReport::Enters(false)));
}
