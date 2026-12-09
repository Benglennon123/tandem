# 0043. Picture in picture in our own window

- Status: proposed
- Date: 2026-12-02

## Context

tandem runs CEF in the Alloy runtime style. Alloy does not implement Chromium's `WebContentsDelegate::EnterPictureInPicture`, so a page's `requestPictureInPicture()` cannot open Chromium's own floating window. Arc and Zen also float a playing video when you leave its tab, and people expect that of a browser now.

There were two ways to get it. The Chrome runtime style has Chromium's picture in picture window manager, but switching styles changes how every tab is hosted in the native chrome. It is being looked at separately, for extensions. The other way is a window of our own that works in the runtime we have.

A video's frames cannot be shared between two browsers. A second browser would load the video again, lose its place and play it twice.

## Decision

tandem floats the tab's own page view in a small `NSPanel`, and the page lifts its video over the whole view.

- The media watcher's main frame part, `crate::pip` in the engine, replaces `HTMLVideoElement.prototype.requestPictureInPicture`, `document.exitPictureInPicture` and `document.pictureInPictureElement`, and fires `enterpictureinpicture` and `leavepictureinpicture` with a stand-in `PictureInPictureWindow`. It reports requests and the video it would float as marked console messages, as the audio watcher does.
- To float, the chrome moves the page view into the panel and the script puts the video in the top layer, as a manual popover, with inline styles that cover the viewport. The top layer escapes every ancestor's transform and stacking. Inline styles get past a page's Content Security Policy, which can block a style sheet.
- A popover leaves the top layer when the page moves it. YouTube moves its player when it lays out for the panel's size, and its player writes its own size and offset over the video's inline styles, which drops their `!important`. So while a video floats the script makes it a popover again whenever it is not one, and puts its styles back whenever the page changes them.
- Leaving a tab whose largest video plays with sound floats it, unless the human turned that off in Settings > Tabs. Returning to the tab, the panel's back button, its close button and the page itself end it. Closing pauses the video.
- Going back to the tab, the page moves into a clear window over the way home and takes its home size once, so Chromium lays it out one time. Core Animation draws it small where the panel was and grows it onto the sheet, on the render server, so nothing lays out on the way. When it lands the page view moves back to the sheet at the size it already has, and the page drops its lifted video. Anything that moves the page view meanwhile lands it at once first.
- On a panel that is not key, AppKit's title bar code takes the first click in the title bar's band, where the close and back buttons sit. The panel, a `ClickPanel`, looks at each click in `sendEvent:` before the window handles it, and sends a click on a button straight to the buttons' view, so one click is enough. The title bar's container stays hidden so a double click there never zooms the window.
- The rules live in `tandem_ui_mac::model::pip`, the panel in `mac::controller::pip`.

## Consequences

- `requestPictureInPicture()` works in the main frame of any page, YouTube's button included, and the video keeps its sound, place and controls.
- The page reflows to the panel's size while it floats, and back after. A page that rebuilds its player on resize could lose its place. YouTube does not.
- A video inside an iframe, such as an embedded player, is not covered. Its request still rejects with `NotSupportedError`.
- Only one video floats per window. A second window's video replaces nothing in the first.
- The page sees its own `requestPictureInPicture` replaced. A page that checks for the native function by its source would notice.
- A tab in a call floats the window its page opens, or its whole page, with nothing lifted. See ADR 0073.
- If tandem moves to the Chrome runtime style, Chromium's own window manager can take over the standard API and this script part goes. The automatic float on leaving a tab, its setting and the rules in `model::pip` stay, and would call Chromium's auto picture in picture instead of moving the view.
