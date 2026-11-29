# Media in visible tabs

What works for audio and video in the CEF tabs, what does not, and why.

## Fullscreen video

A page that calls the HTML fullscreen API, such as YouTube's fullscreen button, reaches the app through CEF's `DisplayHandler::on_fullscreen_mode_change`. The embed reports it as `PageEvent::Fullscreen`.

The chrome then moves the tab's view off its page sheet and over the whole window, above the sidebar and toolbar. It does not use native fullscreen, whose move to a new Space slides the whole screen sideways. See [ADR 0032](adr/0032-page-fullscreen-stays-on-its-space.md).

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

`document.pictureInPictureEnabled` is true, but tandem runs CEF in the Alloy runtime style. Alloy does not implement Chromium's `WebContentsDelegate::EnterPictureInPicture`, so `requestPictureInPicture()` is expected to reject with `NotSupportedError`. The Chrome runtime style has a picture-in-picture window manager, but switching styles changes how tabs are hosted in the native chrome.

Not confirmed in the running app yet. The test machine's screen was locked, which froze page scripts.

To support it we would either switch tabs to the Chrome runtime style, or build our own floating `NSPanel` that hosts the video. Both are their own change.

## Media keys and Now Playing

Chromium's content layer owns media keys and Now Playing on macOS through its media session service. Alloy builds include it, so a page that sets `navigator.mediaSession` should show in Control Center and answer the play and pause keys. tandem adds no code for this.

Not confirmed in the running app yet, for the same reason. To check, play a video, press the play key, then open Control Center.

## H.264 and AAC

The prebuilt CEF distribution is built without proprietary codecs, so tandem cannot play H.264 video or AAC audio. Most sites serve those, so their video fails: Twitch, Kick, Vimeo, X, Reddit, TikTok and any plain H.264 `.mp4`. YouTube works because it also serves VP9, AV1 and Opus. `just media-test --suite sites` shows the current state.

The fix is our own CEF build with `proprietary_codecs=true ffmpeg_branding=Chrome`. With a codec build of the same branch swapped in, every site above plays.

## DRM video: Netflix and Spotify

Widevine works. The codecs these sites use do not. Checked in the running app on CEF 156:

- The prebuilt CEF distribution has Widevine built in. Chromium's component updater downloads the Widevine CDM into the CEF cache, under `WidevineCdm/`, about a minute after the first launch on a new profile. Chrome does the same.
- Before the CDM arrives, `navigator.requestMediaKeySystemAccess('com.widevine.alpha', …)` rejects with `NotSupportedError`. Once it is there, the call succeeds. No restart is needed.
- `MediaSource.isTypeSupported` is false for H.264 and AAC. VP9, AV1, Opus and FLAC work.

The prebuilt distribution is built without proprietary codecs, so it cannot decode H.264 or AAC. Spotify's web player offers Widevine with AAC, plus FLAC and Opus only behind its own flags, so most tracks will not play. Netflix was not checked this far, since it needs an account, but it is expected to need AAC too.

To play them, we would need:

1. A CEF build with `proprietary_codecs=true ffmpeg_branding=Chrome` that we build ourselves. It raises H.264 and AAC patent licensing questions.

   As a test, tandem was built against a third-party codec build of branch 8078 (github.com/obs-rust/cef, release `8078`). Its headers match 156.0.31 apart from comments, and it plays Google's Widevine H.264 and AAC Shaka demo stream. So a codec build is the whole fix for this part. Do not ship that build: one person built its macOS archives on their own Mac, and it lags our Chromium patch level. obs-rust's recipe, `recipes/cef/macos` in obs-rust/obs-studio-libs, is a starting point for our own.
2. A Widevine agreement with Google, to ship a product that uses the CDM.
3. Verified Media Path signing of the app on macOS, for example through castLabs' EVS service. Netflix refuses playback without it, even with the codecs.

Until then, these sites show their "browser not supported" or playback error message.

## Testing media

`just media-test` checks which formats the visible tabs play. It launches the app bundle in the background on a temp profile, muted, with Chromium's DevTools port on localhost, then plays each case and prints pass, fail or known gap. Build the bundle first with `just bundle-shell`. A window shows while it runs.

- `--suite local` (the default) plays small checked-in files from a local server: VP9, AV1, MP3, FLAC, H.264, AAC, and H.264 through Media Source. It needs no network, so it can run in CI.
- `--suite drm` checks Widevine and plays Google's Widevine-encrypted Shaka demo stream. It needs the network. The first run waits about a minute for the CDM to download, then keeps it in `~/Library/Caches/tandem-media-test`.
- `--suite sites` opens real sites, logged out, and passes a site when its video decodes with no error. Sites change, so a failure here can be the site. Each one gets a second try.
- `--suite all` runs all three.

Cases that need H.264 and AAC are known gaps on a build without proprietary codecs, so the suite passes on today's build. Pass `--require codecs` to check a codec build: then those cases must play. `--only TEXT` runs matching cases, `--json FILE` writes the results, and `--app PATH` tests another bundle.

Cases live in `scripts/media-test/cases.mjs`. Regenerate the media files with `scripts/media-test/make-fixtures.sh`, which needs ffmpeg.
