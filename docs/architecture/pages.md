# Pages and what they ask for

What tandem does when a page opens a popup, asks for a permission, fails to load, downloads a file or signs in, plus ad blocking, extensions and tailors. Start with the [overview](../architecture.md).

## Popups

A page's `window.open` with window features opens a real CEF popup in a small native window above the opener. It keeps `window.opener`, so OAuth and payment popups can report back, and `window.close()` works. Links that ask for a new tab open as tabs.

## Page prompt flow

Pages ask for the camera, microphone, screen, location, notifications or clipboard, and open `alert`, `confirm`, `prompt` and "Leave site?" dialogs.

1. CEF calls tandem's dialog or permission handler. `tandem-engine-cef::prompts` turns the request into a `Prompt`.
2. For permissions, saved answers in `<profile>/permissions.json` apply first. A saved allow does not apply to an agent's page.
3. The shell draws a `TabPrompt` over that tab's page. A dialog gets a scrim and blocks the page. A permission request does not.
4. If an agent drives the page, the prompt names it, and the broker moves the tab to `AwaitingHuman` with a short reason. Agent calls return `Paused`.
5. The human answers. Permission answers are saved for the origin. The tab goes back to the agent, unless the human took over in the meantime.

A page that is closing asks nothing. CEF runs its `beforeunload` once more as its view is freed, so a request can come with no view left to draw over. `prompts::host_for` turns it away: the page may leave, and anything else is declined. Prompts already open on it are declined too, since an open prompt holds the view and CEF finishes closing only once that is freed. Read a browser's view only through `embed::host_view`, which holds it weakly. CEF's own window handle is a bare pointer that outlives the view.

Web notifications from allowed origins go to the macOS notification center.

## Request flow

A tab's request handler, in `tandem-engine-cef/src/embed/request.rs`, covers what an embedded browser drops when nothing handles it. The plain rules live in `tandem-engine-cef::requests`.

- **HTTP login.** A site or proxy that asks for a username and password gets a `TabPrompt` with both fields. The password field hides what you type. Cancel fails the request.
- **Links to other apps.** `mailto:`, `tel:`, `sms:` and FaceTime links you click open their app at once. Any other scheme, or any app link a page opens without a click, asks first: "example.com wants to open another app".
- **Certificate errors.** The load is refused, and the tab shows why. Visit anyway trusts that host and port until tandem quits. Nothing is saved.
- **Failed loads, ended pages and hangs.** The page reports `PageEvent::LoadFailed` with Chromium's net error code, `PageEvent::Crashed` with CEF's termination status, or `PageEvent::Unresponsive`. `tandem-ui-mac::model::problem` sorts each into a `ProblemKind` and turns that into copy and choices: Try again, Go back, Visit anyway for a certificate, or Reload page and Wait for a hang. The shell covers the tab with a `ProblemPage` on the sheet, over Chromium's own error page. The next page to commit clears it. Only that tab is covered. Other tabs keep their own browsers and keep working.
- **Hang watch.** `embed::hang` pings each visible page's renderer once a second. The renderer answers from the thread that runs the page's scripts. A page silent for 8 seconds counts as hung, and its next answer clears the problem. JavaScript dialogs and open DevTools stop the clock. Chromium's own hang monitor, which notices only after input goes unanswered, reports the same way, and its callback is what Reload page uses to end the stuck renderer. Before Chromium has called the page hung, Reload page gives the tab a new browser instead, which starts its history over.
- **GPU process.** A crashed GPU process is restarted by Chromium, and pages repaint on their own. CEF reports nothing, so tandem shows nothing.

These apply to the human's tabs. Agent tabs in CEF do not have them yet.

### Ad and tracker blocking

Every tab blocks ads and trackers, the human's and the agents', popups included.

1. At start the shell sets the engine's `filter::RequestFilter` (`apps/tandem-shell/src/blocking.rs`). Once the first window shows, `tandem-adblock` reads its compiled lists on a thread of its own and logs `what=adblock`. Until then every request goes through.
2. For each subresource, the tab's request handler asks `embed::blocking` on CEF's IO thread. It skips top-level pages and anything that is not `http`, `https`, `ws` or `wss`, then asks the filter with the URL, its kind, its method and the tab's top page. A blocked request gets a resource handler that cancels it. Others get none from here, and license requests still get `license_watch`.
3. The filter decides whether blocking is on for the top page's origin: a private window's own override first, then the saved `SitePermission::Ads`, then `settings.blocking.ads_and_trackers`. Then the engine decides.
4. When a frame starts a document, its load handler asks the filter for that frame's hiding stylesheet and adopts it into the document, so no element is added.
5. The tab menu and the command bar offer "Turn off blocking on this site" or "Turn on blocking on this site" for a web page. Either saves the override, or forgets it when it matches the global switch, then reloads the page. A private window keeps its overrides in memory until private browsing ends. Agents can change neither switch.

The lists, EasyList and EasyPrivacy, are used under CC BY-SA 3.0. `just adblock-lists` fetches them again.

## Downloads

Visible tabs download through CEF. `tandem-engine-cef::embed::download` handles them.

1. Every download goes to `~/Downloads` with no dialog, except an agent's. A download from a page an agent drives goes to the profile's agent downloads folder, `tandem_core::paths::agent_downloads_dir`. `download::safe_file_name` cleans the name, and `download::unique_path` adds `-2`, `-3` before the extension if the name is taken on disk or by a running download.
2. Progress reaches the chrome as `PageEvent::Download`. The shell turns it into a `DownloadUpdate` for the chrome model in `tandem-ui-mac::model::downloads`.
3. A finished file gets the macOS quarantine attribute through Launch Services' quarantine properties, with the file and page URLs, as Safari does.
4. The downloads button on the sidebar's tool shelf, between settings and agents, opens a card above it with every download this session: progress, cancel, show in Finder and open (`model::downloads::list`, drawn by `mac/controller/downloads/`). With the tabs on top the same card hangs under the toolbar's downloads button. ⌥⌘L (`Command::ShowDownloads`) opens either.
5. A download starts as an agent's when its tab is owned by that agent and the agent has control. Its row's line is in mono, in the accent. Yours stay in ink.
6. An agent's download also reaches the broker, through the page's `PageOwner` as a `PageReport::Download`. The broker gives it an ID, such as `d1`, that the action's `downloads` names. `tandem.readDownload` reads it as text, up to 64 KB, and waits up to 10 s for one still running. The action that starts a download waits for it to begin, so its result names it.

## Passkey flow

Chromium runs passkeys itself: one kept on this Mac behind Touch ID, one on a phone by QR code, or a USB security key. CEF patch `0030` lets tandem say where.

1. Passkeys are off in a tab until `tandem-engine-cef::passkey_gate` turns them on. It does so in the human's tabs and sign-in popups, and turns them off while an agent drives the tab. Off also ends a request the tab has, with its dialog or Touch ID prompt.
2. Before a request that would show something, Chromium asks tandem and reads the answer in the same call. The shell answers with `model::sign_in_gate`: only the focused page in front of the key window, that the human drives. A page loading ahead is refused and dropped. No answer is a no, so a page never hangs.
3. A refused page gets `NotAllowedError`. An agent calls `tandem.requestHuman` instead.
4. Passkey autofill shows nothing until the human picks a passkey, so it may wait in any tab that is on. When an agent takes the tab it ends, and starts again when the page loads again.
5. Chromium checks the origin, the RP ID and whether a cross-origin frame may ask.

`scripts/check/passkey-check.py` checks the refusals in the background.

Touch ID passkeys, from Chromium's code:

- They need a build signed with the `.webauthn` keychain access group. In any other build Chromium offers a phone or a security key only.
- The private key is made in the Secure Enclave and never leaves this Mac. It does not sync, and a copy of the profile on another Mac cannot use it. The dialog says "This passkey will only be saved on this device".
- Each Chromium profile has a secret of its own, in its `Preferences`, that its passkeys are read with. So a space with its own profile sees only its own. The secret goes with the profile: closing a window whose spaces have their own profiles, while another stays open, deletes those profiles at the next launch, and their passkeys can't be used again.
- A private window uses the Default profile's passkeys. Chromium asks first, and says a new one stays after the window closes.
- "Clear browsing data" clears history only, and leaves passkeys alone.

### The system passkey bridge

`tandem-passkeys` is a second way, through the macOS system manager and iCloud Keychain. It is on only in builds signed with Apple's browser passkey entitlement, which Apple has not granted.

1. A page in a chrome tab calls `navigator.credentials.create` or `get` with `publicKey`.
2. A renderer shim sends the options to the browser process. The browser adds the frame's URL itself.
3. The browser process refuses a page loading ahead, and the chrome drops it. The shell refuses unless the page is the focused one in front of the key window and the human drives it (`model::sign_in_gate`). The page gets `NotAllowedError`. An agent calls `tandem.requestHuman` instead.
4. `tandem-passkeys` checks the origin and RP ID, then runs the request in the system passkey sheet.
5. The page gets a `PublicKeyCredential`. Keys stay in iCloud Keychain.

The bridge replaces `navigator.credentials` in the page, so with it on, passkeys Chromium saved on this Mac can't be reached. Don't sign with the entitlement until that is settled. Chromium can use iCloud Keychain with the same entitlement (`device/fido/mac/icloud_keychain*`) and lists both kinds in one dialog, so it could replace the bridge. It takes the window for Apple's sheet from a Chromium window, which an Alloy tab is not in, so `ConfigureNSWindow` in `chrome_authenticator_request_delegate.cc` would likely need tandem's window. None of this can run before the entitlement.

tandem cannot read or fill iCloud Keychain passwords. Apple offers no public API for that.

## Extensions

Chrome extensions run in tandem's own tabs, which stay Alloy style. Chrome style cannot sit in our views on macOS. It is on for everyone. Installing from the Web Store works. The management pane, popups and the agent guard are still to come.

1. On an extension's Chrome Web Store page, the command bar offers "Add extension to tandem" (`Command::AddExtension`, a page command). `apps/tandem-shell/src/extensions.rs` asks the store's update URL for the newest version on a thread of its own, downloads the CRX into `<profile>/extensions/crx/`, and adds it to `installed.json`. The tab says "Restart to apply".
2. Before CEF starts, `tandem_extensions::prepare` writes `<cef cache>/External Extensions/<id>.json` for each installed extension, and removes the file of one no longer installed. Chromium installs, updates or removes it at launch, under its store ID, and checks its signature.
3. Chrome on the Mac leaves such an extension off until a person approves it, in a dialog Alloy cannot show. tandem's helper extension, written to `<profile>/extensions/helper/` and loaded with `--load-extension` (`runtime::load_extensions`), turns on the IDs in its `allowed.json`, and no others.
4. Each launch checks the store for newer versions in the background. A new one is downloaded and applies after a restart. Chromium's own updater finds updates but never finishes downloading them, so tandem does it.

Not built yet: a pane to see and remove extensions, extension buttons and popups, the `tabs` API, and keeping extensions out of agent snapshots.

## Tailors

A tailor is CSS, and optional JavaScript, the human keeps on a site. It runs on every visit once they approve it. A prototype, on only with `TANDEM_TAILORS=1`.

1. `apps/tandem-shell/src/tailors.rs` opens the one `TailorStore` and shares it with the broker, the chrome and Settings. Its listener hands each change to `tandem_engine_cef::tailors::set` as a `TailorSet`.
2. The engine carries the set to renderers in each new browser's extra info, a process message on each change, and again on each main frame load start. The renderer puts the CSS in as a constructed sheet and runs the JS once per page, from `on_context_created`, before page scripts run. `tailors/script.rs` builds that page code and is tested without CEF.
3. Agents call `previewTailor`, `proposeTailor` and `listTailors` in code mode. A preview runs in the agent's own tab through DevTools. A proposal is kept as waiting and never runs. The broker refuses JS on a site where the human denied scripts, and `snapshot` names the tailors on the page.
4. The review card in `tailor_review.rs` shows a waiting tailor over its page, with its CSS on the page and its code as text. Approve makes it live. `tailor_menu.rs` is the page menu, and `mac/settings/tailors.rs` the Settings pane.
