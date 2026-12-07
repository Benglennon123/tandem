# 0067. Screen sharing through the macOS picker, and calls in picture in picture

- Status: proposed
- Date: 2026-12-07

## Context

Sharing a screen in a call felt wrong in two ways.

There was no choice of what to share. tandem tabs are Alloy style. When a page calls `getDisplayMedia` and the human allows it, CEF's `media_access_query.cc` grants the whole main display, with no picker. Chrome shows its own dialog of screens, windows and tabs, which Alloy does not have. On macOS 15 and later Chrome can show macOS's own picker instead, `SCContentSharingPicker`, behind the `UseSCContentSharingPicker` feature. Content has the code for it, `content::desktop_capture::OpenNativeScreenCapturePicker`, but only Chrome's dialog calls it.

Leaving a call's tab hid the call. Automatic picture in picture (ADR 0043) floats the largest video playing with sound. A call's videos are muted, as Meet plays its sound through other elements, so nothing floated. Meet's own picture in picture button uses Document Picture-in-Picture, which Alloy does not implement, so Meet hides it.

## Decision

1. **getDisplayMedia shows macOS's picker.** CEF patch `0006` makes an allowed `getDisplayMedia` call open `SCContentSharingPicker` through content's native picker, when `UseSCContentSharingPicker` is on and macOS is 15.2 or later. 15.2 is when the picker reports a picked display's id, which tells a display from a window. What the human picks is captured. Cancelling rejects the call with `NotAllowedError`. A second feature the patch adds, `SCContentSharingPickerAnySource`, lets the one picker offer displays and windows, as Safari's does, so tandem needs no dialog of its own. tandem turns both features on in `tandem_engine_cef::switches`.
2. **tandem's site prompt stays in front of it.** The first time a site asks, the human allows it in tandem's prompt, and the answer is kept per site. Then the picker shows, every time. The prompt stays because a CEF without the patch would capture the whole display with no other consent. A page an agent drives asks the human every time, as before.
3. **A call floats whole.** CEF's display handler reports when a page starts or stops using the camera, microphone or screen. The chrome treats such a tab as in a call. Leaving it floats its whole page view in the picture in picture window, ahead of any video, under the same setting and rules as a video. Nothing is lifted, so the page lays out at the window's size and shows what the call shows there. The window has close and back to tab, and no play button. Closing it leaves the call running. The call ending closes the window.

## Consequences

- Sharing a screen or one window works in Meet, Zoom, Teams and any page using `getDisplayMedia`, through the same picker as Safari and FaceTime. macOS no longer needs to grant tandem screen recording for it, since the picker is the consent.
- The menu bar shows macOS's sharing indicator, and the human can change what is shared from it.
- macOS before 15.2 keeps the old behaviour: the whole main display.
- The patch has to be redone with each CEF update, like the others. Without it, the features do nothing.
- A floating call is not interactive yet. A click drags the window, as with a video, so muting means going back to the tab. Letting clicks reach the page is a follow-up.
- A call whose page lays out poorly at a small size looks cramped. The window can be resized.
- Meet's own picture in picture button stays hidden until Document Picture-in-Picture is supported.
- A share carries no system audio. When a site asked for it, tandem used to grant the whole system's output, the call's own sound included, so the other side heard themselves echo. Chrome on macOS shares none by default either. Sharing a video's sound would need tab audio, which tandem does not capture yet.
