# Media in visible tabs

What works for audio and video in the CEF tabs, what does not, and why.

## Fullscreen video

A page that calls the HTML fullscreen API, such as YouTube's fullscreen button, reaches the app through CEF's `DisplayHandler::on_fullscreen_mode_change`. The embed reports it as `PageEvent::Fullscreen`.

The chrome then moves the tab's view off its page sheet and over the whole window, above the sidebar and toolbar, and puts the window in native fullscreen. When the page leaves fullscreen, for example on Esc, the view goes back on its sheet. The window leaves native fullscreen only if tandem put it there.

If you leave native fullscreen from the window, or switch tabs, the chrome asks the page to leave fullscreen too, through `BrowserHost::exit_fullscreen`.

## Playing audio indicator

CEF has no "this tab is audible" callback. `AudioHandler` captures the stream instead of playing it, so it cannot be used to watch.

Each frame gets a small watcher script when it finishes loading. It tracks `<audio>` and `<video>` elements, including ones never added to the page, and reports changes as a console message with a random per-process marker. The display handler reads those messages and keeps them out of the page's console. See `crates/tandem-engine-cef/src/media.rs`.

Gaps: sound from the Web Audio API, media in closed shadow roots, and pages that replace `console.debug` before load ends are not seen. A page can fake its own state, which only changes its own tab's speaker.

A tab that plays sound, or is muted, shows a speaker on its sidebar row. Click it, or press ⌃M, to mute or unmute. It is ink on your tabs and the accent on agent tabs. Muting uses `BrowserHost::set_audio_muted` and lasts across navigation in that tab.

## Picture-in-picture

`document.pictureInPictureEnabled` is true, but tandem runs CEF in the Alloy runtime style. Alloy does not implement Chromium's `WebContentsDelegate::EnterPictureInPicture`, so `requestPictureInPicture()` is expected to reject with `NotSupportedError`. The Chrome runtime style has a picture-in-picture window manager, but switching styles changes how tabs are hosted in the native chrome.

Not confirmed in the running app yet. The test machine's screen was locked, which froze page scripts.

To support it we would either switch tabs to the Chrome runtime style, or build our own floating `NSPanel` that hosts the video. Both are their own change.

## Media keys and Now Playing

Chromium's content layer owns media keys and Now Playing on macOS through its media session service. Alloy builds include it, so a page that sets `navigator.mediaSession` should show in Control Center and answer the play and pause keys. tandem adds no code for this.

Not confirmed in the running app yet, for the same reason. To check, play a video, press the play key, then open Control Center.

## DRM video: Netflix and Spotify

Not possible with the CEF build we use. Checked in the running app:

- `navigator.requestMediaKeySystemAccess('com.widevine.alpha', …)` rejects with `NotSupportedError`.
- `MediaSource.isTypeSupported` is false for H.264 and AAC. VP9 and AV1 work.

The prebuilt CEF distribution we download leaves out proprietary codecs and the Widevine CDM. Netflix needs both. Spotify's web player needs Widevine.

Widevine would need:

1. A CEF build from source with `proprietary_codecs=true ffmpeg_branding=Chrome` and Widevine enabled. That also raises H.264 and AAC licensing questions.
2. The Widevine CDM, which Chromium fetches at runtime through its component updater, or which we ship.
3. A Widevine license agreement with Google.
4. Verified Media Path signing of the app on macOS, for example through castLabs' EVS service. Netflix refuses playback without it, even after the steps above.

Until then, these sites show their "browser not supported" message.
