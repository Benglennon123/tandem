# 0073. Calls float in their own window

- Status: proposed
- Date: 2026-12-09

## Context

Leaving a call's tab floated its whole page, shrunk into a small window (ADR 0067). A click there only dragged the window, so muting or sharing meant going back to the tab. In Chrome, Google Meet opens a small window of its own with the people in the call and buttons for the microphone, camera and screen share.

Meet makes that window with Document Picture-in-Picture, `documentPictureInPicture.requestWindow()`. ADR 0067 said Alloy does not implement it. It does, up to the last step: Blink has the API and asks for a popup with the `NEW_PICTURE_IN_PICTURE` disposition. tandem cancelled that popup.

Chrome opens the window by itself when you leave the tab. It runs the handler the page set for the media session's `enterpictureinpicture` action. Alloy never runs it.

## Decision

1. **tandem hosts the page's own window.** `embed::document_pip` lets CEF make the popup inside a view that is in no window, and the chrome puts that view in its floating panel. It is the document Chromium made, so the page's buttons, styles and events work as in Chrome. No CEF patch is needed. It asks for a user gesture, and an agent's page gets none.
2. **Leaving a call runs the page's handler.** The page script notes the `enterpictureinpicture` handler. When you leave a tab in a call that has one, tandem runs it through `Runtime.evaluate` with a user gesture, which `requestWindow()` needs. The rules and the setting are those of automatic picture in picture.
3. **The tab's page keeps running under it.** Chromium stops laying out a page whose view is in no window, and the page's scripts fill the small window. So while its tab is off screen the page view sits behind the small window's content, covered, at the size it had. It never reflows.
4. **A page with no window of its own still floats whole.** So does one whose handler opens nothing within a second. It now takes clicks and keys.
5. **Calls get a bar.** Buttons over the content would cover the call's own. A bar above it holds close, the site's name and back to tab, and drags the window. The site shows because the page draws everything below it.

Going back to the tab closes a window that opened by itself. One you opened from the page's button stays until you close it or press back to tab, as in Chrome. If the page asks for a permission while it is off screen, tandem goes back to the tab, as the prompt shows over the page.

## Consequences

- Meet's own controls work in the floating window, as do those of any site that uses the same API.
- A call costs a second, small page while it floats, in the same renderer process. The tab's page goes on drawing.
- Running the handler gives the page a user gesture it could use for something else, such as a popup. Chrome gives only the right to open the window. It happens only as you leave a tab that is using your camera, microphone or screen.
- CEF does not pass on the size the page asked for, so the page script reports it.
- A call with the camera and microphone both off when you leave does not count as a call, so nothing floats by itself. The page's own button still works.
- `node scripts/check/call-window-check.mjs` checks all this against a page that works as Meet does. It does not check Meet.
