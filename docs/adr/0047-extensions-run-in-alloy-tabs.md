# 0047. Extensions run in our Alloy tabs, not in Chrome style

- Status: proposed
- Date: 2026-12-02

## Context

Extensions are gap 1 in [the market notes](../market.md#gaps-ranked-for-developers). They also carry gap 2 (password fill through Apple's iCloud Passwords extension, ADR 0011 and ADR 0019) and gap 3 (an ad blocker). The plan was to run the human's tabs in CEF's Chrome style instead of Alloy style, and see whether that closes gaps 1 to 4 at once. This record checks that plan against CEF 156 (156.0.31, the build cef-rs pins).

### Chrome style cannot live in our views on macOS

Every tab today is an Alloy style browser made with `set_as_child` inside an `NSView` the chrome owns (`embed/mod.rs`, ADR 0004). Popups (`popup.rs`, `embed/agent_popup.rs`) and DevTools (`tools.rs`) are Alloy too.

CEF 156's own header settles it. `include/internal/cef_types_mac.h`, on `cef_window_info_t.runtime_style`:

> Alloy style will always be used if |windowless_rendering_enabled| is true or if |parent_view| is provided.

So on macOS a Chrome style browser cannot sit in a view we provide. It gets either its own Chrome UI window, or a CEF Views window. `cef_types_runtime.h` adds that a Chrome style Views window "can host at most one Chrome style BrowserView". The CEF maintainer says the same in [cef#3681](https://github.com/chromiumembedded/cef/issues/3681): Chrome style windows can hold Alloy browsers, "but not visa-versa". Fubuki, another macOS browser on CEF, reached the same wall and has not chosen Chrome style ([fubuki#58](https://github.com/TeamFubuki/fubuki-browser-alpha/issues/58)).

What moving the human's tabs to Chrome style would cost:

- **Native chrome.** The sidebar, spaces, split view, Glance, compact mode and the command bar all draw around pages in our own `NSWindow`. Chrome style would put each page in a CEF owned window, with one Chrome style page per window. Our AppKit chrome would have to become a CEF Views client, against ADR 0004.
- **Agent tabs.** DevTools works the same in either style, so `Page::act` and `Page::snapshot` would keep working. But agents take the human's tabs (ADR 0028), so agent tabs would have to cope with both styles.
- **Bundle.** No change. Since M128 CEF always starts through Chrome's bootstrap, so `libcef` already ships Chrome's UI and extension system. Its string pack already holds the extension install and toolbar strings.
- **Memory and launch.** Not measured. There is no way to run our layout in Chrome style to measure.

### Extensions already run in Alloy tabs

The CEF maintainer says request context level extension features "should already work with Alloy style browsers", and toolbar features will not ([cef#3859](https://github.com/chromiumembedded/cef/issues/3859)). We tested this on today's build with no code change. The probe was a small Manifest V3 extension, loaded at launch with `TANDEM_CHROMIUM_SWITCHES="--load-extension=<dir> --disable-features=DisableLoadExtensionCommandLineSwitch"`. Its page, on a local server, opened in an agent tab of a background run.

| What uBlock Origin Lite and password managers rely on | In an Alloy tab |
| --- | --- |
| Static `declarativeNetRequest` rules | Works. The blocked image never reached the server. |
| Service worker runs at start and adds dynamic rules | Works. The dynamic rule blocked its image. |
| Content scripts from the manifest, at `document_start` | Works |
| Content scripts registered with `chrome.scripting` | Works |
| `chrome.runtime.sendMessage` from a page to the worker | Works, and `sender.tab` is set |
| `chrome.storage` | Works |
| An extension page (`chrome-extension://…/popup.html`) loaded in an Alloy browser | Renders, and its APIs work |
| `chrome.tabs.query` | Sees no tabs. `{}` gives 0, and the active tab query gives 0. |
| Toolbar action, badge, popup | None. Alloy has no toolbar. |
| `chrome://extensions` | Blocked in Alloy browsers (cef#3859) |

So the extension runtime is there. What is missing is the browser around it: a way to install and manage extensions, a place for their buttons and popups, their permission prompts, and the `tabs` and `windows` APIs that tell an extension which tab is which.

### Agents and extensions

The probe's content scripts ran in an agent tab. Extensions belong to the profile, and agent tabs share the human's profile so they share logins (ADR 0026). So an extension sees and changes agent pages too. Mostly that is good: an agent's pages get the same blocking. But a password manager's fill menu inside an agent's page could put a stored credential in an agent's reach, which ADR 0011 rules out.

## Decision

Do not move tabs to Chrome style. Keep every tab Alloy style in our own views, and build extension support around the extension runtime that already runs there. Revisit Chrome style only if CEF supports it in a client view on macOS.

Ad blocking does not wait for this. It is built in, with Brave's adblock-rust.

Work goes in steps, each behind `TANDEM_EXTENSIONS=1` until the last.

1. **Install spike.** Small code, to choose how extensions get in. Try, in this order:
   - Chrome's own installer. Open the Web Store or `chrome://extensions` in a Chrome style top level window (allowed, since it has no parent view), install there, and check that the extension then runs in Alloy tabs after a relaunch.
   - Policy. `ExtensionInstallForcelist` installs from the Web Store with Chrome's updater. CEF documents its policy switch as Chrome style only, so test it.
   - Our own installer. Fetch the CRX from the Web Store's update URL, check its signature, unpack it into `<profile>/extensions/<id>/<version>/` with the store's public key added as `key`, so its ID stays the store's ID, and load it at launch. The ID matters: native messaging hosts, such as 1Password's and Apple's, allow extensions by ID.
   Then try uBlock Origin Lite, 1Password, Vimium, React Developer Tools, Dark Reader and Apple's iCloud Passwords, and measure memory per extension with `just mem-quick` and launch with `just launch-test`.

   **Recommended: our own "Add to tandem" button.** On an extension's Chrome Web Store page, tandem shows its own button. One click installs, as "Add to Chrome" does in Arc. Arc, Brave, Edge and Vivaldi are forks of Chromium, so the store's own button and Chrome's updater work for them as is. tandem embeds Chromium through CEF instead, so it draws the button itself, installs the extension as the spike below found works, and checks the same update URL Chrome checks. The human never sees a Chrome window. The Chrome style window of the first way may still do the install and update work behind the scenes, if the spike shows it can, but it is never shown. Forking Chromium as Arc did would give all of this for free, at the cost of a team to keep the fork, and would undo ADR 0026 and ADR 0030. If CEF cannot load a new extension while tandem runs, installing asks for one relaunch.
   **What the spike found**, on background runs of today's build:
   - Chromium's own extension service runs in tandem. It keeps extensions in the profile's `Secure Preferences` and unpacks them into `<cache>/Default/Extensions/`.
   - An `<id>.json` in `<cache>/External Extensions/` that names a local CRX (`external_crx`, `external_version`) installs it at launch, under its store ID. Vimium 2.4.2 installed this way.
   - Pointing that file at the Web Store's update URL (`external_update_url`) instead makes Chromium's updater find the right version and start the download, but the CRX fetch never finishes, for uBlock Origin Lite and for Vimium alike. The same CRX downloads in 0.2 s outside tandem. Cause not found. Until it is, Chromium cannot update extensions itself, so tandem fetches the CRX.
   - An extension installed from that folder starts disabled, with reason 8192: Chrome on the Mac waits for the human to approve it, through a dialog Alloy has no place to show. `--prompt-for-external-extensions=0` does not change it.
   - A helper extension of ours with the `management` permission turns it on with `chrome.management.setEnabled`. Vimium then worked in a tab: `f` drew its link hints.
   - The folder is read at launch only, so a new extension needs one relaunch. No way to load one while tandem runs was found.
   - Vimium's hint frame and letters showed up in the agent's snapshot, so step 4 is needed for more than password managers.

   So the install path is: on a Web Store page, "Add to tandem" fetches the CRX from the update URL, keeps it in the profile, writes its `External Extensions` file, and asks for a relaunch. A helper extension shipped in the app turns on the extensions tandem installed, and only those. tandem checks the update URL itself, and a new version installs at the next launch. Chromium checks each CRX's signature as it installs it.
   Built: `crates/tandem-extensions`, the helper, and "Add extension to tandem" in the command bar. On for everyone since 2026-12-06, without a flag. On a background run, uBlock Origin Lite and Vimium added this way worked from the first launch after: an ad script was blocked, and `f` drew Vimium's hints.
2. **Our own chrome for extensions.** An Extensions pane in Settings to add, turn off and remove. Each extension's button sits in the sidebar, in ink. Its popup loads in an Alloy browser inside a native popover. Its permission requests show as a `TabPrompt`. This needs `docs/brand.md` first.
3. **The `tabs` and `windows` APIs.** We build CEF ourselves already (ADR 0030), so we can carry a CEF patch that lets those APIs see Alloy browsers, mapped to tandem's tabs and windows. Offer it upstream. Without it, popups that ask for "the current tab" fail, such as uBlock Origin Lite's per-site switch and 1Password's popup.
4. **Agent guard.** Snapshots leave out frames and nodes from `chrome-extension://` origins, and agent input into them is refused, so an agent cannot open or click a password manager's fill menu. This ships before any password manager is supported.

Picture in picture (gap 4) does not come with this. It has its own floating window, see [ADR 0043](0043-picture-in-picture-in-our-own-window.md).

Saved passwords build on this, through password manager extensions. [ADR 0050](0046-saved-passwords-through-extensions.md) lists what they need from it, step 4 above among them.

## Consequences

Easier:

- The chrome, agent tabs and ADR 0004 stay as they are. Extensions are additions, not a rebuild.
- Blocking, content scripts, service workers and messaging work today, so blocker and fill extensions are mostly reachable once install works.
- One profile means an extension's blocking applies to agent tabs too.

Harder:

- We build what Chrome style would have given for free: the install flow, the management pane, buttons, popups, permission prompts and updates.
- The `tabs` gap needs a CEF patch we carry on every CEF bump, until upstream takes it.
- Extensions can read and change agent pages. Step 4 must hold before password managers ship, and snapshots may grow with content an extension injects.
- iCloud password fill still depends on Apple's helper allowing a browser it does not know. That is outside our control, as ADR 0011 says.
- Every extension adds a process and its memory. Step 1 measures it.
