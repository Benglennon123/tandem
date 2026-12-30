# Media in visible tabs

What works for audio and video in the CEF tabs, what does not, and why.

## Fullscreen video

A page that calls the HTML fullscreen API, such as YouTube's fullscreen button, reaches the app through CEF's `DisplayHandler::on_fullscreen_mode_change`. The embed reports it as `PageEvent::Fullscreen`.

The chrome then moves the tab's view off its page sheet and over the whole window, above the sidebar and toolbar. It does not use native fullscreen, whose move to a new Space slides the whole screen sideways.

- A window that is not fullscreen turns borderless and grows to cover its screen, on the Space it is on. The page grows with it, out of its sheet. The Dock hides, and the menu bar hides until the pointer reaches the top.
- A window already in native fullscreen keeps its frame. The page fades out of its sheet and back in over the window.
- With Reduce Motion on, nothing moves. The window or the page fades out and back in.

When the page leaves fullscreen, for example on Esc, the same runs backwards and the view goes back on its sheet. The window gets back its frame, title bar and traffic lights. The frame you see while it covers the screen is never saved as yours. The timing is `model::fullscreen::motion`.

If you leave native fullscreen from the window while a page is fullscreen in it, or switch tabs, the chrome asks the page to leave fullscreen too, through `BrowserHost::exit_fullscreen`.

## Playing audio indicator

CEF has no "this tab is audible" callback. `AudioHandler` captures the stream instead of playing it, so it cannot be used to watch.

Each frame gets a small watcher script when it finishes loading. It tracks `<audio>` and `<video>` elements, including ones never added to the page, and reports changes as a console message with a random per-process marker. The display handler reads those messages and keeps them out of the page's console. See `crates/tandem-engine-cef/src/media.rs`.

Gaps: sound from the Web Audio API, media in closed shadow roots, and pages that replace `console.debug` before load ends are not seen. A page can fake its own state, which only changes its own tab's speaker.

A tab that plays sound, or is muted, shows a speaker on its sidebar row. Click it, or press ⌃M, to mute or unmute. It is ink on your tabs and the accent on agent tabs. Muting uses `BrowserHost::set_audio_muted` and lasts across navigation in that tab.

## Picture-in-picture

A video plays in a small floating window, with its sound, over every app and on every Space.

tandem runs CEF in the Alloy runtime style, which does not implement Chromium's picture-in-picture window. So tandem moves the tab's own page view into a floating `NSPanel`, and the page lifts its video over the whole view. Nothing loads twice, and the video keeps its place.

- **A page's own button.** The media watcher replaces `requestPictureInPicture()`, `document.exitPictureInPicture()` and `document.pictureInPictureElement` in each main frame, and fires `enterpictureinpicture` and `leavepictureinpicture`. YouTube's picture-in-picture button works. As in Chrome, a request needs a click or key press, and a video with `disablePictureInPicture` is refused. While the video floats, its page sheet says "Playing in picture in picture".
- **The context menu.** Right click a video, in a page's main frame, and choose Picture in picture. On YouTube, right click twice to get past its own menu.
- **Automatic.** Leaving a tab whose largest video plays with sound floats it, as Arc and Zen do. Leaving tandem for another app floats the tab on screen the same way, and coming back brings it home. What floats already stays as you change apps, and only one floats: the one from the browser window used last. A muted video, one under 160 by 90 points, an agent's tab, a tab in a split and a page in fullscreen do not float. Turn it off in Settings > Tabs, "Picture in picture when you leave a tab or tandem" (`tabs.auto_picture_in_picture`).
- **Calls.** Leaving a tab that uses the camera, microphone or screen, or leaving tandem with it on screen, floats the call, under the same setting. If the page has a window of its own, as Google Meet does, that opens, with its mute, camera and share buttons. If not, the whole page floats. Both take clicks and keys. A bar over them holds close, the site's name and back to tab. Closing leaves the call running.
- **A page's own window.** `documentPictureInPicture.requestWindow()` works from a click in the page. That window stays as you switch tabs, until you close it, the page does, or you press back to tab.
- **The window.** It opens in the bottom right of the screen, 400 points along its long side, at the video's shape, and keeps that shape as you resize it. Drag it anywhere. With the pointer over it, three buttons show: close at the top left, back to tab at the top right, and play or pause in the middle.
- **No scroll bars.** Nothing that floats shows one: not a video, a whole page or a page's own window. The page hides its bars while it floats, still scrolls, and gets them back in its tab.
- **Ending it.** Returning to the tab, or the back button, puts the video back in its page, still playing. Close puts it back paused. A page that leaves, navigates or loses its video closes the window too. So do closing, unloading or moving the tab, and closing its browser window. A second video replaces the first, paused, also from another browser window. A floating call stays when you leave a tab with a video or another call, and that tab plays on out of sight. Only a page you ask yourself replaces a call.

Gaps: a video inside an iframe, such as an embedded player, still rejects with `NotSupportedError`. The page reflows to the window's size while it floats.

The script is `crates/tandem-engine-cef/src/pip.rs`. A page's own window is hosted by `embed/document_pip.rs`, and `just pip-check` checks a video, a page's own window and a whole page in a background run. Run it after any change to picture in picture. The rules are `tandem_ui_mac::model::pip`, and the window is `mac::controller::pip`. If tandem moves to CEF's Chrome runtime style, Chromium's own window can take over the standard API. The automatic float, its setting and the rules would stay.

## Media keys and Now Playing

Chromium's content layer owns media keys and Now Playing on macOS through its media session service. Alloy builds include it, so a page that sets `navigator.mediaSession` should show in Control Center and answer the play and pause keys. tandem adds no code for this.

Not confirmed in the running app yet, for the same reason. To check, play a video, press the play key, then open Control Center.

## H.264 and AAC

The prebuilt CEF distribution is built without proprietary codecs, so it cannot play H.264 video or AAC audio. Most sites serve those: Twitch, Kick, Vimeo, X, Reddit, TikTok and any plain H.264 `.mp4`. YouTube works anyway because it also serves VP9, AV1 and Opus.

tandem uses its own CEF build instead (`docs/cef-codecs.md`). It hands H.264 to VideoToolbox and AAC to AudioToolbox, and ships no decoder of its own for either, as Safari and Firefox do on a Mac.

- H.264 plays in hardware, and in Apple's software decoder for what the hardware rejects, such as video under 64 pixels. Baseline, Main and High, 8-bit 4:2:0, up to 4096 by 4096.
- AAC LC, HE-AAC, HE-AAC v2 and xHE-AAC play through AudioToolbox, in files, through Media Source, and in ADTS.
- Not played, as in Safari: H.264 High 10, 4:2:2 and 4:4:4. A raw `.aac` file in a plain `<audio>` element does not play either.
- H.264 needs the GPU process. With `--disable-accelerated-video-decode` it does not play.

`just media-test --suite sites` shows the current state. In December 2026, Twitch, X, Reddit, TikTok and a live Kick channel played. Vimeo serves some public videos only with Widevine, which tandem keeps off, such as 76979871, the suites' video until 2026-12-06. Others it serves clear, so the suites now use 22439234, which plays. Kick's home page, logged out, no longer plays a stream, so its case finds no video.

## DRM: Spotify, Netflix and some Vimeo videos

Widevine is off for now, by decision. tandem keeps the CDM out, so no DRM plays in Chromium: Netflix, and Vimeo videos served only with Widevine, such as 76979871. Spotify plays in WebKit instead, see below. These are known limits. See Widevine in [licenses](licenses.md). We plan to apply to Google for a Widevine agreement in the future. It also brings VMP, so Spotify and Netflix would play. `TANDEM_WIDEVINE=1` lets it back in for testing. The rest of this section is what we found while it was on, kept for when it comes back.

### Streaming sites in WebKit

On by default, as partial support in the alpha. Spotify opens in WebKit, which ships with macOS and plays protected media through Apple's FairPlay. It needs no Google agreement, no entitlement and no CEF patch. `TANDEM_STREAMING_IN_WEBKIT=0` turns it off. It needs macOS 14: before that WebKit has no named data stores, and every space would share one sign-in. The list is in `crates/tandem-webkit/src/sites.rs`. Another service joins it once a human has signed in and played something on it.

What was checked, December 2026, on macOS 27: a public FairPlay test stream plays at 1080p with sound in a visible `WKWebView`, signed ad hoc with the hardened runtime, and in a tandem tab, where skipping, full screen, tab switching and mute work too. Spotify plays signed in, checked by hand in tandem. No other service has been played, so none is on the list. In a small hidden test host, protected video got its license but its clock stayed at 0, for a reason not found, though a background run of tandem played it. If playback stalls in a hidden window, try a visible one before calling it broken. A page that attaches its media keys before the `encrypted` event failed to decode that stream, so attach them in the event.

How it behaves:

- Only the human's tabs. An agent's tab on the same site stays in Chromium, and agents neither see nor take a WebKit tab.
- You sign in once more. No cookie moves between the engines.
- A link off the service opens a new tab. Redirects, forms, popups and links to Google, Apple and other sign-in pages stay, so a sign-in is never cut short. The rules are in `crates/tandem-webkit/src/moves.rs`.
- A clicked link from Chromium to a listed site opens a new tab. A typed address or a redirect moves the tab over, and its history starts over.
- Nothing is blocked. Blocking Spotify's audio host leaves its player silent at 0:00.
- The user agent says Safari and then tandem. Without Safari's part, Spotify shows a page for phones with no player.
- Picture in picture works as in a Chromium tab. A video playing with sound, such as a video podcast, floats as you leave the tab or tandem, by the same script and rules. Spotify's own miniplayer button opens its miniplayer in tandem's floating window, where it stays until you close it or press back to tab. With music playing and no video, leaving the tab or tandem shows the music player instead: a small floating window with the cover, the song, the artist, previous, play and next, and a line for how far the song is. Coming back closes it, and closing it leaves the music on. The page tells its song and takes its controls through the media session, as it does for media keys. The script is `crates/tandem-webkit/src/track.rs`, so only WebKit tabs have the player. tandem fetches the cover itself, over `https` and without cookies. The line shows only for a page that says how far its song is, as Spotify does. One gap: the page's context menu has no Picture in picture.
- WebKit has no `documentPictureInPicture`, which the miniplayer needs, so `crates/tandem-webkit/src/pip.rs` adds it. Spotify also looks for Chrome 119 by name before it shows the button. That one check, a function named `isSupported`, reads a user agent that says Chrome. Everything else on the page still reads Safari's, as the player picks FairPlay by it. If the button goes missing one day, look there first.

Not there yet: find counts, remembered zoom, print, developer tools, downloads, file uploads, saved passwords, passkeys, extensions, tailors, tandem's context menu, page pictures, prompts that name the space, and memory figures for these pages. Muting and the sound indicator use private WebKit methods, checked before use.

Memory, one run each, the signed-out Spotify home page after 40 s, a development build, all of tandem's processes: 592 MB in WebKit, 482 MB in Chromium.

### What works

Checked on open.spotify.com in a background run on CEF 156 with the codec build, November 2026:

- Chromium's component updater downloads the Widevine CDM into the CEF cache, under `WidevineCdm/`, about a minute after the first launch on a new profile. It is the same CDM Chrome uses, 4.10.3112.0. Before it arrives, `navigator.requestMediaKeySystemAccess('com.widevine.alpha', …)` rejects with `NotSupportedError`. Once it is there, the call succeeds. No restart is needed.
- Spotify asks Widevine for FLAC with hardware robustness, then AAC, HE-AAC and Opus with `SW_SECURE_CRYPTO`, temporary sessions, and distinctive identifier and persistent state optional. tandem grants AAC, HE-AAC, Opus and software FLAC, as Chrome on a Mac does. Hardware robustness and persistent licenses are refused, as in Chrome.
- `MediaSource.isTypeSupported` is true for AAC and FLAC in MP4.

So the browser side matches Chrome. When Spotify still says "Spotify can't play this right now", the license server has refused the track.

### Verified Media Path

Chrome ships a Verified Media Path (VMP) signature next to its framework and its CDM, as `.sig` files. The CDM reads them and reports to the license server that the browser is unmodified. tandem has no `.sig` files, so every license request says the browser is unverified. A license server decides per title what an unverified browser gets. That fits "some songs" failing: their labels require VMP. Netflix refuses all playback without it.

This needs, outside the code, one of:

1. A Widevine agreement with Google. Licensees get a VMP certificate, and Chromium's own `third_party/widevine/scripts/signature_generator.py` writes the `.sig` files with it, as a step of the release script. This is how browsers built on Chromium, other than Chrome, play Widevine content.
2. castLabs' commercial VMP certification for custom Chromium builds, through the Widevine 3PL program. It starts with an audit, then castLabs' EVS service signs each build. castLabs' free EVS signing covers only their own Electron builds, so tandem cannot use it.

Either way the release must be Developer ID signed and notarized, and a debug build stays unverified.

`just media-test --suite drm` prints whether the bundle has a VMP signature.

### What you see

With Widevine off, sites show their own "not supported" message and this card does not appear. It is kept for when Widevine comes back.

When a site refuses tandem a license, a card appears near the top of the page: "open.spotify.com won't play here yet". It is the permission prompt's card. It does not block the page or take the keyboard. "More information" swaps it for a short explanation, and "Dismiss" closes it.

It shows once per site until tandem quits, however many tracks the site tries. Closing it either way keeps that site quiet. A card for one site goes away when the tab moves to another. `just snapshot <png> --demo notice` and `--demo notice-more` draw both cards.

The engine reports `PageEvent::ProtectedMediaRefused` for a license refused with a 4xx or 5xx, and for a page whose license update fails or whose key the CDM will not use. The copy and the once-per-site rule live in `tandem_ui_mac::model::protected_media`.

### Tracing a playback problem

tandem logs what a page's DRM did under the `tandem::drm` target, without URLs or titles:

- `page drm event`, from the media watcher: `session` for each new key session, `message` with `license-request` or `license-renewal`, `update` with `ok` or the error a refused license gave, `keys` with the key statuses (`usable`, `output-restricted`, `expired`, `internal-error`), `closed`, `media-error` with its code, and `stalled`, `waitingforkey`, `pause` and `ended` with the position in the track. Only encrypted media reports these.
- `license request answered` or `license request refused`, with the host and HTTP status, for each POST whose path names a license, Widevine or DRM. A refused license shows as a 4xx or 5xx here.
- `tab sound changed` and `idle tab unloaded`, with the tab ID, for music that stops because its tab unloaded.

Logs go to stderr. To keep them, quit tandem, then start it from Terminal:

```sh
open -a tandem --stderr ~/Desktop/tandem.log
grep -E 'tandem::drm|tab sound changed|idle tab unloaded' ~/Desktop/tandem.log
```

A track that fails with a `license request refused` line, or `update` with an error, is the license server refusing it. A pause with `keys output-restricted` or `expired` is the CDM stopping it. A pause with no DRM line before it, and an `idle tab unloaded` for that tab, is tandem.

### Music that stops in a background tab

Two bugs let tandem unload a tab while it played music. Both are fixed:

- A same-page URL change, such as Spotify's `history.pushState` while you browse, cleared the tab's sound. The tab then looked silent, so idle tab unloading could unload it after 30 minutes off screen. Sound is now forgotten only when a new document loads.
- Between two songs a player is silent for a moment. A tab off screen for longer than the unload time could be unloaded in that moment. Its idle time now starts again when its sound stops.

Chromium itself does not pause audible media in a hidden tab or an occluded window, and the Alloy runtime has none of Chrome's tab freezing.

## Testing media

`just media-test` checks which formats the visible tabs play. It launches the app bundle in the background on a temp profile, muted, with Chromium's DevTools port on localhost, then plays each case and prints pass, fail or known gap. Build the bundle first with `just bundle-shell`. The app launches hidden (`open -g -j`), so no window shows.

- `--suite local` (the default) plays small checked-in files from a local server: VP9, AV1, MP3, FLAC, H.264, AAC, and H.264 through Media Source. It needs no network, so it can run in CI.
- `--suite drm` turns Widevine on with `TANDEM_WIDEVINE=1`, then checks it and plays Google's Widevine-encrypted Shaka demo stream. It needs the network. The first run waits about a minute for the CDM to download, then keeps it in `~/Library/Caches/tandem-media-test`.
- `--suite sites` opens real sites, logged out, and passes a site when its video decodes with no error. Sites change, so a failure here can be the site. Each one gets a second try.
- `--suite all` runs all three.

Cases that need H.264 and AAC are known gaps on a build without proprietary codecs, such as the official download. Pass `--require codecs` to check our build: then those cases must play. They include HE-AAC, HE-AAC v2, AAC in ADTS through Media Source, H.264 High and a 32 by 32 H.264 video that only Apple's software decoder plays. `--only TEXT` runs matching cases, `--json FILE` writes the results, `--app PATH` tests another bundle, and `--switches "..."` adds Chromium switches. With `--switches --disable-accelerated-video-decode`, every H.264 case must fail, which shows no H.264 decoder of our own ships.

Cases live in `scripts/check/media-test/cases.mjs`. Regenerate the media files with `scripts/check/media-test/make-fixtures.sh`, which needs ffmpeg.
