# 0040. Human tabs stay on Alloy

- Status: proposed
- Date: 2026-11-30

## Context

Every tab runs in CEF's Alloy runtime style. Alloy leaves out Chrome's own browser UI. Three of tandem's biggest gaps against Zen, Arc and Chrome looked like they might close together if human tabs ran in Chrome style instead:

1. Picture in picture.
2. Filling saved passwords, through Chromium's password manager or Apple's iCloud Passwords extension (ADR 0011, ADR 0019).
3. Extensions from the Chrome Web Store, such as 1Password and uBlock.

This was a time-boxed spike. It ran on CEF 156.0.31 with our codec build (ADR 0030), at the CEF commit cef-rs pins (`e603d97`, branch 8078). Every check ran in a background launch on a temp profile, driven through Chromium's DevTools port the way `just media-test` does. Window checks read the window list with `CGWindowListCopyWindowInfo`, which shows a window's title, level and size but not its pixels.

### Hosting: Chrome style cannot live in our view on macOS

tandem hosts each tab in an `NSView` it owns, through `WindowInfo::set_as_child`. CEF does not allow Chrome style there on macOS. In `libcef/browser/browser_host_create.cc`, `MaybeSetWindowInfo` turns Chrome style off for any browser with a native parent on macOS, citing CEF issue 3294. `cef_types_mac.h` says the same: "Alloy style will always be used if ... `parent_view` is provided." Issue 3294 is still open, and CEF master has the same check. Windows and Linux support it. macOS does not.

Measured: with `TANDEM_CHROME_STYLE=1`, tabs ask for `RuntimeStyle::CHROME`, and `BrowserHost::runtime_style` reports `alloy` for every one. No error reaches the app.

That leaves two ways to run Chrome style on macOS. Both put the page in a window CEF owns, not in our view.

- **CEF Views.** A `CefWindow` from `window_create_top_level` holding a Chrome style `CefBrowserView`, with the toolbar `none`, `location` or `normal`. In our build, `Window::add_child_view` crashed with a null pointer read (`EXC_BAD_ACCESS` at `0x10`) inside the framework, for every toolbar type. It crashed from `on_context_initialized` and from a task posted after the message loop started. Not root-caused. CEF ships no symbols with our build.
- **A default window.** `browser_host_create_browser` with Chrome style and no parent. CEF builds a full Chrome window, with Chrome's own toolbar. This ran. The window opened without taking focus. All the feature checks below that say "Chrome style" used it.

Even with the Views crash fixed, a CEF-owned window means rebuilding tandem's chrome inside CEF Views, or floating our AppKit chrome around a window we do not own. That is a rewrite of `tandem-ui-mac`, not a switch.

### Both styles run side by side

A Chrome style window and Alloy tabs ran in one process, on one profile and request context, with no errors. Both saw the same password store and the same extensions. Agent tabs stay Alloy and keep their in-process DevTools (ADR 0027), so mixing styles is possible. It just does not get Chrome style into our view.

### Picture in picture: Alloy already has it

`docs/media.md` expected Alloy to reject `requestPictureInPicture()`. That was never checked. It does not reject.

| Check | Alloy tab | Chrome style window |
| --- | --- | --- |
| `video.requestPictureInPicture()` | Resolves. A "Picture in Picture" window, 336 by 189, at window level 3, floats over other windows | Same |
| `document.exitPictureInPicture()` | Window goes away. The video keeps playing in the page | Same |
| `documentPictureInPicture.requestWindow()` | `InvalidStateError: Internal error: no window` | Not checked |

The Alloy result held in a run with no Chrome style browser in the process. So video picture in picture needs no style switch and no panel of our own. What tandem lacks is a way in: Chrome's context menu item for a video and its automatic picture in picture when you switch tabs. Document picture in picture, which Google Meet's floating window uses, does not work in Alloy.

### Passwords: Alloy fills, only Chrome style offers to save, and iCloud Passwords is closed

| Check | Alloy tab | Chrome style window |
| --- | --- | --- |
| Offer to save after a login form is submitted | Nothing, and nothing saved | A "Save password?" window, 448 by 374 |
| Fill a saved login on the next visit | Yes. Both fields match `:autofill`, the username is filled | Yes |
| `chrome://password-manager` | Will not load | Loads, with `chrome.passwordsPrivate` |

The saved login was added through `chrome://password-manager` in the Chrome style window, since saving through the bubble needs a click. It went into Chromium's `Login Data` in the CEF cache. An Alloy tab in a later run, with no Chrome style browser at all, filled it.

Both styles keep passwords in Chromium's own store. ADR 0011 rules that out: tandem keeps no vault of its own. Dev builds also run with `--use-mock-keychain`, so that store's key is not in the keychain.

Apple's iCloud Passwords extension is closed to tandem whatever the style. Its manifest, `com.apple.passwordmanager`, is installed only in Google Chrome's and Firefox's native messaging folders. Its helper, `PasswordManagerBrowserExtensionHelper`, carries parent launch constraints, and its strings name `com.google.Chrome` and `com.microsoft.edgemac`. Started from a shell, the kernel killed it at once with SIGKILL (exit 137). A tandem parent would get the same unless Apple adds tandem to its list.

### Extensions: Alloy runs them, only Chrome style has the UI

| Check | Alloy tab | Chrome style window |
| --- | --- | --- |
| Unpacked extension's content script, through `--load-extension` with `--disable-features=DisableLoadExtensionCommandLineSwitch` | Runs | Runs |
| uBlock Origin Lite 2026.1124.1811, loaded unpacked from its Web Store package | Service worker runs. `adsbygoogle.js` is blocked. Without it, the script loads | Not checked separately |
| An extension's popup page loaded as a page | Loads, with `chrome.runtime` and `chrome.declarativeNetRequest` | Not checked |
| Web Store "Add to Chrome" | Enabled. `chrome.webstorePrivate` exists. A click opens a 448 by 196 install dialog, centred on tandem's window | Enabled, same API |
| `chrome://extensions` | Will not load | Not checked |
| Toolbar button and popup | No toolbar | Chrome's toolbar has one |

So the extension system runs in Alloy tabs today. What Alloy lacks is every surface around it: a toolbar button, a popup anchored to it, a page to manage and remove extensions, and permission prompts. A human can already reach the Web Store install dialog in tandem, with no way to see or remove what it installs. Whether accepting it installs the extension needs a click, so it is on the list for the human.

### tandem's chrome under Chrome style

Not measured, because Chrome style cannot sit in our view. In a CEF-owned Chrome window, Chrome draws its own find bar, zoom bubble, downloads, permission prompts, JavaScript dialogs and fullscreen. tandem's handlers for these, the Space-keeping fullscreen of ADR 0032, the keyboard routing and the passkey shim in `passkeys/` would all need checking again. That work only makes sense if hosting changes.

### Cost

Memory, `tandem-memstat` on one tab of a looping VP9 video, about 10 s after launch, debug bundle. The Mac's screen may have been locked during these runs, so read the difference, not the totals:

| Run | Total | Browser | Renderers | GPU | Utility |
| --- | --- | --- | --- | --- | --- |
| One Alloy tab | 261 MB | 76 MB | 64 MB, 2 processes | 55 MB | 66 MB |
| The same, plus a Chrome style window on the same page | 499 MB | 88 MB | 166 MB, 4 processes | 178 MB | 66 MB |

One Chrome style window, with Chrome's toolbar and omnibox WebUI, added about 240 MB, half of it GPU.

Launch: the flag cannot change launch time for tabs, because they stay Alloy. The spike adds one environment read at startup when the flag is off. `just launch-test` could not run: the Mac's screen was locked, so the first window never counted as on screen and the seed launch never logged `launch done`. Run it again before this is accepted.

## Decision

Human tabs stay on Alloy. We do not move them to Chrome style, wholly or partly.

- Chrome style cannot be hosted in our `NSView` on macOS, in CEF 156 or CEF master. The only routes put the page in a window CEF owns, which means rebuilding the chrome.
- Two of the three gaps do not need Chrome style. Alloy plays video picture in picture and runs extensions. Their gaps are UI that tandem can build.
- The third, filling passwords, either breaks ADR 0011 (Chromium's own vault) or needs Apple's permission (iCloud Passwords). Neither changes with the runtime style.

We do not build our own picture-in-picture panel either. Chromium's window already works in Alloy.

Follow-ups, each its own change:

1. **Picture in picture.** Add "Picture in picture" to the context menu on a video, calling `requestPictureInPicture()` on it. Then consider automatic picture in picture when you switch away from a playing tab. Document picture in picture stays a gap.
2. **Extensions.** Decide whether tandem supports extensions. If not, block the Web Store install path in human tabs now, since it installs with no way back. If so, build the surfaces in our chrome: a toolbar button per extension, its popup page in an Alloy browser in a popover, and a page to list and remove extensions. CEF 156 has no public extension API, so listing them needs a way in first. That is the next spike.
3. **Passwords.** No change to ADR 0011. Alloy's fill from Chromium's store stays unused, because nothing saves to it. Ask Apple to add tandem to the iCloud Passwords helper's allow list, alongside the passkey entitlement request.
4. **Watch CEF issue 3294.** If CEF adds Chrome style with a native parent on macOS, run this spike again.

The spike stays behind `TANDEM_CHROME_STYLE=1`, in `crates/tandem-engine-cef/src/chrome_style.rs`. With the flag, tabs ask for Chrome style and the log says which style each one got. Adding `TANDEM_CHROME_STYLE_PROBE=<url>` also opens one Chrome style browser in a CEF default window, to compare the two styles in one process. The Views attempt was removed, since it only crashed. It took a `wrap_window_delegate!` returning Chrome style, a `wrap_browser_view_delegate!` choosing the toolbar, `browser_view_create`, `window_create_top_level`, and `NSWindow::orderWindow_relativeTo` in place of `Window::show`, which activates the app.

### How to repeat

```sh
just bundle-shell
dir=$(mktemp -d /tmp/tandem-cs.XXXXXX)
open -g -n -a target/bundle/tandem-shell.app --stderr "$dir/app.log" \
  --env TANDEM_PROFILE="$dir/profile" --env TANDEM_SOCKET="$dir/tandem.sock" \
  --env TANDEM_CEF_CACHE="$dir/cef" --env TANDEM_LAUNCH_BACKGROUND=1 --env TANDEM_TELEMETRY=off \
  --env TANDEM_CHROME_STYLE=1 --env TANDEM_CHROME_STYLE_PROBE=https://example.com \
  --env TANDEM_CHROMIUM_SWITCHES="--remote-debugging-port=9333" \
  --args https://example.com
grep -E "embedded browser created|chrome style probe" "$dir/app.log"
```

Then evaluate in either page through `http://127.0.0.1:9333/json`, as `scripts/check/media-test/run.mjs` does. Quit with SIGTERM.

## Consequences

Easier:

- Picture in picture is a small change in the context menu, not a new runtime or a new panel.
- Extensions can come in steps, inside our own chrome, on the engine Alloy already runs.
- Agent tabs, DevTools, passkeys and every handler tandem has stay as they are.

Harder:

- Every Chrome surface we want, such as an extension's toolbar button or popup, we build and keep up ourselves.
- Document picture in picture, Chrome's password manager UI and `chrome://extensions` stay out of reach in tandem's tabs.
- Filling saved passwords stays blocked on Apple, as in ADR 0011.
- The Web Store install path is open in human tabs today, with no UI after it. Until follow-up 2 decides, that is a gap to close.
