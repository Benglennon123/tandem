# 0024. Launch without the code-sign clone or AppKit restoration

- Status: proposed
- Date: 2026-11-28

## Context

The budget is 1 s from process start to the first window. Warm launches measured either about 310 ms or about 730 ms, and alternated between the two. Two things that tandem does not use cost the slow ones.

- Chromium's `MacAppCodeSignClone` feature hard links the app's executable into a temporary folder at every launch, and removes the link on a clean quit. It exists so that an update that swaps the bundle while the browser runs cannot break helpers it starts later. Each new link changes the executable's metadata. macOS then checks the whole executable again at the next exec: about 420 ms before `main`, for an 80 MB ad-hoc signed binary. Runs that crash or are killed also leave their clone folders behind.
- AppKit's window restoration ran in `finishLaunching`, before the first frame. It tried to rebuild windows it could not rebuild, since tandem's windows have no restoration class. After a launch that did not end cleanly it asked "Do you want to try to reopen its windows again?" in a modal alert, which blocks the launch until the human answers.

## Decision

- The browser process always starts with `--disable-features=MacAppCodeSignClone`. A `--disable-features` in `TANDEM_CHROMIUM_SWITCHES` is merged into it, since Chromium keeps only the last one. See `tandem-engine-cef::switches`.
- The app delegate answers `applicationSupportsSecureRestorableState:` with yes, and both `application:shouldSaveSecureApplicationState:` and `application:shouldRestoreSecureApplicationState:` with no. The session file stays the one way tandem restores windows.

## Consequences

- Every warm launch skips the 420 ms check, so launch times stop alternating.
- No restore prompt after a crash, and no restoration work before the first frame.
- Replacing the app bundle while tandem runs is not safe: a helper started after the swap would come from the new version. Sparkle never does this. It installs only after tandem quits, see [ADR 0023](0023-releases-update-themselves-through-sparkle.md). Any other way of updating must also quit tandem first, or turn the clone back on and accept the cost.
- Window frames still come back, through the frame autosave name in `window_frame.rs`, which is separate from AppKit restoration.
