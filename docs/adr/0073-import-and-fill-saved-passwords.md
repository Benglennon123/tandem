# 0073. Import and fill saved passwords with Chromium's password manager

- Status: accepted on 2026-12-09. Passwords stay off in every build, signed releases included, until the passwords page of [0076](0076-a-passwords-page.md) is checked by hand. The real key does not wait for them. See decision 8.
- Date: 2026-12-07, reviewed for security and extended to Zen and Firefox on 2026-12-08

Replaces decision 4 of [0011](0011-passwords-and-passkeys-through-the-system-manager.md), decisions 1 to 3 of [0019](0019-chrome-logins-move-to-passwords-during-setup.md), and decision 3 of [0046](0046-saved-passwords-through-extensions.md).

## Context

Most people switching to tandem keep their passwords in the browser they leave, usually Chrome's own password manager. None of them filled in tandem. ADR 0019 offered a guided move into the Passwords app, three or four steps per browser, and even then tandem did not fill them. ADR 0046 fills through password manager extensions, which helps people who use 1Password or Bitwarden and nobody else yet.

### What other browsers do

Importing another browser's passwords in one click is standard.

- Brave, Edge, Vivaldi, Opera, Arc and Dia are Chromium forks with Chrome's password manager built in. Their importers decrypt Chrome's store after the macOS Keychain prompt.
- Firefox, and so Zen, imports Chrome's passwords into its own store the same way. Orion does too.
- Safari imports Chrome's passwords into iCloud Keychain, again after the prompt.

ADR 0019 rejected this partly because the Keychain prompt is the one malware uses. Every major browser shows it on import. The stronger reasons were that tandem had nowhere good to keep the passwords and no way to fill them. Writing our own fill would be the riskiest part, since most password manager bugs are fill bugs: filling into a hidden form or a cross-site frame, matching the wrong subdomain, filling over plain HTTP.

### Chromium's password manager already runs in tandem

Checked on 2026-12-07 against tandem's CEF (158.0.6, Chromium 158.0.8127.89).

- Chromium's `TabFeatures::Init` creates the autofill client and `ChromePasswordManagerClient` for each tab. CEF's `alloy_tab_features.patch` splits `Init` so Alloy tabs skip only the features that need a browser window. The password manager client comes before that split, so tandem's tabs get it.
- tandem's profile already holds Chromium's password store, `cef/Default/Login Data`, with the schema and nothing in it.
- A background run showed why nothing was ever saved. On a sign-in, Chromium decided to save and to prompt, then handed the offer to `ManagePasswordsUIController`. That controller exists in tandem's tabs too, but its bubble needs a Chrome browser window, which an Alloy tab has not. The offer was dropped without a word.

So form parsing, matching by origin, filling, the save and update logic and the store are all there, and are Chromium's tested code. tandem draws only the save prompt.

### What else the run found

- On a sign-in, Chromium asked Google's servers whether the password had leaked (`passwordsleakcheck-pa.googleapis.com`). It sends a hash of the credential.
- Chromium already sends form signatures to `content-autofill.googleapis.com` for field predictions, on any page with a form, with or without this change. That predates this record and is left to its own decision.
- The store has no real key yet. tandem passes `--use-mock-keychain` in every build, signed releases included (`tandem-engine-cef/src/runtime.rs`, and "Real keychain" in `docs/flags.md`). Chromium then derives its key from a constant in its source, not from the Keychain. Cookies are encrypted the same way. Anything that can read the profile's files can decrypt them. An earlier draft of this record said the key was the `Chromium Safe Storage` Keychain item. That was wrong: the item on the human's Mac belongs to other Chromium builds. See "The store's key" below.
- A page can ask for a saved password with `navigator.credentials.get({password: true})`. With Chromium's auto sign-in on, which is the default, a page's script gets the password with no click, as long as one login matches. Chrome shows a notice when that happens. tandem draws none.
- A password filled when the page loads is held back from the page's scripts until the first click or key. An agent's click is such a click. So turning the password manager off when an agent takes a tab was not enough: the page already held the password, the next click released it, and the agent's script could read it. Checked in a background run before the fix: the agent read a 7 character password from a tab it had just taken.

## Decision

1. **tandem fills and saves passwords with Chromium's password manager.** No form detection, matching or store of our own. The store is Chromium's `Login Data` in the CEF profile, encrypted with Chromium's key. See decision 8 for where that key is kept.
2. **tandem draws the save prompt.** CEF patch 0012 hands Chromium's save or update offer to tandem, instead of to the bubble that cannot show. It sends a `Tandem.passwordSaveOffered` event with the site and username, never the password, over the channel patch 0007 answers `Tandem.*` methods on, without a DevTools session. tandem shows the prompt card over the page: "Save your password for example.com?", with Save and Not now. The answer goes back as `Tandem.answerPasswordSave`.
3. **Filling is Chromium's.** Chromium fills a saved login when the sign-in page loads, as Chrome does. The page's scripts cannot read the filled password until the human interacts with the page, which is Chromium's own guard. Patch 0012 also turns Chromium's auto sign-in off, so `navigator.credentials.get` never hands a script a password without the human. tandem adds no fill menu for now.
4. **One-click import, with the Keychain prompt.** For Chrome, Arc and Brave, tandem reads `<Browser> Safe Storage` from the login keychain, derives the key as Chromium's `os_crypt` does on macOS, and decrypts `Login Data` and `Login Data For Account`, opened read only and `immutable`. The logins go into tandem's store through `Tandem.addLogins`. Plaintext lives only in wiped buffers on tandem's side, and is never logged, sent elsewhere or written to disk. Inside Chromium the message and the logins are ordinary strings, as every password Chromium handles is. Safari is never imported, since its passwords are already in iCloud Keychain.
   - Only logins saved from a form come across. An HTTP sign-in's login would be filed as a form's.
   - Chromium works out the site a login belongs to from its URL. The import cannot file a login under another site.
   - A login tandem already holds for the same site and username is left as it is. Importing twice never puts an old password over a newer one.
   - When the other browser holds the same login in several profiles or stores, the one it used last comes across.
   - A damaged row or entry is counted as unreadable and the rest comes across. A file cannot hold the import for long: the keys read from one `key4.db` and the rounds each may ask for are capped.
   - Only plain files up to 256 MB are read from the other browser's folder.
   - The other browser may be running. Its stores are read in place and never locked, so a login it is writing at that moment can be missed or the read can fail. The row then says so and the human tries again.
   - The import goes to the Default profile, never to a private window's or a named profile's.
   - tandem sends the logins only to a CEF that has answered a password call. A CEF without the patch would hand the message to DevTools, and so to a page's process.
5. **One import per browser brings everything.** Settings > Import and the welcome's import step show one row and one button per browser on the Mac. A checkbox above them, on by default, brings saved passwords too. A click asks for the browser's folder once. Bookmarks and history come first, then the passwords, and for a Chromium browser the Keychain prompt shows at that point, with the row saying to choose Allow. A browser imported before without its passwords offers Add passwords. Nothing reads another browser's keychain item or key file before that click.
   - The logins go through a hidden page of the import's own, on `about:blank` in the Default profile, closed when the import ends. It works with no tab open, as in the welcome, and no login passes through a tab that shows a site or that an agent may take. That page must answer a password call before any login is sent to it.
   - Once the store is done, the logins are read back and only those found are counted. Chromium's store reports no failed write, and it writes nothing when it has no key, so a count of what was sent could say passwords were added when none were.
6. **Agents never get a password.** The password manager is off in a tab until tandem turns it on with `Tandem.setPasswords`. tandem turns it on in the human's tabs as they arrive, off while an agent holds one, and on again when it is handed back. A tab an agent opened turns it on only once the agent gives the tab to the human.
   - Turning a tab off takes back what its pages already hold. Each frame drops the logins it was given and every value it filled, including one still waiting for the first click. The tab's back/forward cache is dropped too, since a kept page may hold a password the human typed. Going back loads it again.
   - The switch is asked each time a value goes to a page, not only when Chromium first sees the form. Chromium fills again when a form changes or its logins arrive late, and the tab may have changed hands since.
   - A page an agent held stays off after the tab goes back to the human, until the tab loads its next document. A script the agent ran may still be in it. The human reloads to have a login filled there.
   - A tab stays off while a tab an agent holds shares openers with it, as a popup the agent's page opened does. Pages of one site can reach each other that way.
   - A page that was given a login, or had a filled password field, is loaded again before the agent's first call. Its own scripts may hold a copy that no field shows. Unsaved work on that page is lost. It is loaded by its address, so a form the human sent is not sent again.
   - An agent's scripts do not stay where the human signs in. When the human gets a tab, by a request, a takeover or the agent letting go, a page the agent ran a script in is loaded again if it has a field for a password, a username or a one-time code. Other pages stay as they are, and are watched.
   - When a sign-in field in such a page takes focus while the human has the tab, tandem ignores input to the page and loads it again. Nothing typed into the field reaches the script. It also holds once the agent is gone, and when the page comes back from the back/forward cache. See "A script left in the page" below.
   - Pages that opened one another can reach each other's fields. No agent's script runs in a popup while the human has the tab that opened it, or the other way round. A script left in one of them is loaded away when the human uses a sign-in field in the other.
   - A password the human revealed with "Show password" is cleared like any other. Each document remembers which of its fields were password fields, looked up each time focus moves. A text field whose name or `id` says password counts too.
   - What the page does while the human has an agent's tab is theirs, until the page has been cleared for the agent. Its console messages and requests are not kept, and the agent's log says so in one line. Its dialogs show to the human. Its downloads go to their Downloads folder, and the agent does not hear of them.
   - A tailor an agent tries counts as a script. It waits for the clearing as one does, and it is taken off the tab when the human gets it, so it does not run on the pages they go to next.
   - The back/forward cache is also dropped each time the agent gets its tab back from the human, and each time the human gets a tab the agent ran a script in.
   - Who controls the tab is checked again once a call has the page to itself. A call that waited behind another never runs after the human took the tab or was asked for, and a script that was running at a takeover does not return its answer.
   - While a page cannot be cleared, the agent can only go to another page or answer a dialog. It can read nothing.
   - Clearing a password field tells the page even when Chromium emptied the field first, so a framework drops its own copy.
   - A save offer made to the human goes when an agent takes the tab, and so does its card.
   - Only tandem's own process can send the `Tandem.*` methods. They ride `CefBrowserHost::SendDevToolsMessage`, which no page, extension or MCP call reaches. An agent's DevTools calls use fixed method names, and its text travels only inside their parameters.
   - Chromium's other ways to a saved password ask the same switch or are closed. Checked in Chromium 158: the HTTP sign-in dialog's autofill asks `IsFillingEnabled`. A prerendered page sits in the tab's own `WebContents`, so the take back reaches it, and its password messages wait until it is shown. `chrome.passwordsPrivate` is open only to Chromium's own extensions and to `chrome://password-manager`.
   - The ADR 0046 guards still hold: password fields are cleared when an agent gains a tab, and snapshots leave password values out. No MCP or code mode call reads a saved login. Agents are kept off `chrome://` pages.
7. **No credential leaves the Mac.** Patch 0012 turns off Chromium's leak check the first time tandem turns the password manager on. A background run with a network log showed no request about passwords: no leak check and no affiliation lookup.
8. **The store's key sits in the data protection keychain, and passwords are a separate switch.** A build signed with a keychain access group keeps Chromium's secret as the item `tandem Safe Storage` in the data protection keychain, where only tandem's own team can read it. tandem reads its own `keychain-access-groups` entitlement at launch to tell. Any other build, such as a dev build, runs Chromium on its mock keychain. The key protects cookies too, so a release uses it whether passwords are on or not. See "The store's key" below.
   - Filling, saving and the import are off in every build unless it is started with `TANDEM_PASSWORDS=1`. The human cannot see or delete a saved login yet, so a release must not collect them. On a build without the real key, use only made-up logins.
   - With passwords off no tab turns the password manager on, the engine refuses an import, and Settings and the welcome show no passwords checkbox. Patch 0012 keeps Chromium's own password manager off in any tab tandem did not turn on.
   - One function decides: `enabled()` in `tandem-engine-cef/src/passwords/mod.rs`. To ship passwords once the page exists, make it `crate::keychain::real() || PASSWORDS.is_on()`. The flag itself stays off when unset, or builds on the mock keychain would keep real passwords under a constant.
   - Another process running as the human can set the variable, by starting tandem itself or for every app with `launchctl setenv`. A signed build honours it, so the human can try passwords there before they ship. All it gains is the feature turned on: the save card and the import checkbox show, and logins already in the store fill in the human's tabs. It reads no password and no key. Nothing is saved or imported without the human's click, what is saved is under the real key, and agents' tabs stay off as in decision 6. The variable opens no debugging port, and the switches that would are still ignored.
9. **Extensions stay.** People who use 1Password, Bitwarden or Apple Passwords keep the ADR 0046 route.
10. **Zen and Firefox import with no prompt.** Their logins sit in `logins.json`, encrypted with a key in the profile's own `key4.db`. With no primary password that key opens with an empty one, so tandem needs nothing from the Keychain and macOS asks nothing. tandem reads `key4.db` read only and `immutable`, in place, and decrypts with NSS's scheme: PBKDF2-HMAC-SHA256 and AES-256-CBC for the keys, or NSS's older SHA-1 and 3DES form, then 3DES-CBC or AES-256-CBC for each login. No copy of the key is written anywhere.
   - A profile with a primary password is not read. The row says so. Asking for the primary password is open, see below.

### A script left in the page

An agent's script stays in its document. If the human then signs in there without a new load, it sees what they type. Compared on 2026-12-10:

| Option | Safety | Lost work | Feel |
| --- | --- | --- | --- |
| Load every scripted page again when the human gets it | Best | A filled form or a cart, on most handovers | A load each time |
| Load again when a password field appears | Good | On pages with a sign-in form the human never uses | A load they did not cause |
| **Load again when a sign-in field takes focus** | Good | Only when they sign in | One load as they click the field, then they click it again |
| Run agents' scripts in a world of their own | None. Such a script still hears the page's events | None | None |

Focus was chosen. Chromium reports it to the renderer itself, so no script in the page can hide it, and no CEF patch is needed. A renderer with no scripted page does nothing. The load never asks "Leave site?", since staying would leave the script there. An agent that fills in a sign-in itself is not affected.

### Known limits of the handover

- **Data an agent leaves in a site's own storage.** A script can write to a site's `localStorage` or register a service worker, and the site's own code may act on it after the load. Loading again does not clear it, and clearing it would sign the human out.
- **A page made to fool the human.** A script can draw its own field that is not a password field and has no `autocomplete`. It looks like any text field to tandem, so the page is not loaded again.
- **Two tabs of the human's.** If a page opened another and an agent has taken one of the two, a script the agent starts after the human clicked into a sign-in in the other can still see it. The broker knows openers only for tabs agents opened. A script from before that click is loaded away.
- **A revealed field never seen as a password field.** If the page itself turns it to text before focus first moves, and its name does not say password, it is not cleared.
- **Popups while the human has an agent's tab.** A page it opens is still made as a hidden page of the agent's, so the human does not see it. It is cleared before the agent reads it. Showing it to the human instead is their call, see "Open questions".

## Work items

1. Done: patch 0012, `scripts/release/cef-patches/0012-passwords-through-the-embedder.patch`. `TandemPasswordBridge` in `chrome/browser/password_manager` holds the switch, the offer, the take back and the import. `TandemPasswordChannel` in `libcef/browser/devtools` answers the methods. It shares no lines with patch 0007, so the build script checks each on its own.
2. Done: `tandem-engine-cef/src/passwords/`. `wire.rs` builds and reads the messages, with tests. `live.rs` watches the human's tabs, holds a tab an agent drives, answers offers and adds logins. `carrier.rs` is the hidden page an import goes through.
3. Done: the decrypt and read in `tandem-import/src/passwords/`. `chromium.rs` and `os_crypt.rs` are tested against a vector made with OpenSSL. `nss/` is tested against profiles NSS itself wrote: Firefox 161's own `libnss3`, driven on an empty folder by `fixtures/nss/make-with-nss.py`, with 3DES logins, AES logins and a primary password. The form from before Firefox 72 is tested against a vector made with Python and OpenSSL.
4. Done: the save card, `apps/tandem-shell/src/passwords.rs`, with its copy in `tandem-ui-mac/src/model/password_save.rs`.
5. Done: the import rows, `tandem-ui-mac/src/mac/settings/import.rs` and `import_passwords.rs`, in Settings and the welcome.
6. A second review by another model on 2026-12-08 found the import issues above, now fixed, and raised four points about Chromium that the source ruled out. They are the "checked in Chromium 158" lines of decision 6.
7. Checked in background runs with Chromium's mock keychain, on 2026-12-08 with patch 0012 as it is now:
   - An import from a Zen fixture profile adds its logins. A second import adds none and skips them all.
   - The human's tab fills on load, and its script reads nothing before a click. `navigator.credentials.get` answers nothing.
   - An agent's own tab on the same page fills nothing.
   - An agent takes the filled tab and clicks. The field is empty and stays empty. With the take back left out, the same click gave the agent the password.
   - The same with the filled form in an iframe, and with the filled page in the back/forward cache when the agent takes the tab and then goes back to it. Both read nothing. Both gave the agent the password with the take back left out.
   - With `TANDEM_PASSWORDS` unset, no tab turns the password manager on. Checked again on 2026-12-09 with a made-up login already in the store: nothing filled in the human's tab, a popup or an agent's tab, `navigator.credentials.get` gave nothing, and neither a typed sign-in nor `navigator.credentials.store` added a login. A network log showed no leak check. With the variable set, the same steps filled the human's tab and raised the save offer.
   - A typed sign-in with the password manager on raises the save offer. The same sign-in in a tab an agent holds raises none.
   - With a CEF that lacks the patch, tandem says so once in the log, sends no login and the import fails cleanly.
   - `just handover-check` repeats the handover in about 30 seconds in a hidden run: a saved login in a page, an iframe and the back/forward cache, a revealed password, a sign-in that shows up later, a popup, and what the page logs, downloads and asks. Each "reads nothing" has a control. On 2026-12-10 it passed, and 23 of its checks failed on the build before it.
8. To do: install the patched CEF as the shared build (`just build-cef-codecs --from gen`) before a release, so the shipped app carries patch 0012.
9. To do: check on a real Chrome profile that it still uses `v10`, and Arc's and Brave's item names. This shows the Keychain prompt on the human's screen, so the human runs it.
10. Done: a passwords page in Settings to list, reveal and delete, and a "Never here" answer. See [0076](0076-a-passwords-page.md). Later: a fill menu when several logins match. Asking for a Zen or Firefox primary password.
11. Later: update the site's "Not yet" once a release fills.
12. To do: try the Zen import on the human's own Zen profile. Only fixture profiles were read so far.
13. Partly done: the steps under "The store's key", "Still to do". They and the hand checks of [0076](0076-a-passwords-page.md) block turning passwords on. Until then they are off in every build without `TANDEM_PASSWORDS`.
14. Done with the passwords page: a save card that is easier to notice. See [0076](0076-a-passwords-page.md), decision 7.

## The store's key

Decided on 2026-12-09: the data protection keychain. Hardly anyone uses tandem yet, so nothing is migrated.

### What was wrong

- Chromium encrypts cookies and saved passwords with a key derived from a secret in the login keychain. With `--use-mock-keychain` the secret is the fixed string in `crypto/apple/fake_keychain_v2.mm`.
- tandem passed that switch in every build from 2026-11-25, to spare unsigned dev builds a Keychain prompt at each launch. Release 0.1.0 shipped with it. A cookie in such a profile is readable by anything that can read the file.
- Dropping the switch alone is not the fix. Chromium would then use `Chromium Safe Storage`, the item every unbranded Chromium shares. On the human's Mac its access list holds "Google Chrome for Testing" and old dev builds.
- Even an item of tandem's own in the login keychain, which is what Chrome, Brave and Arc have, keeps an access list. Any app may ask to read it, and a person who chooses Always Allow lets that app in for good.

### What tandem does

1. **The item is tandem's.** CEF's `keychain_service_name` and `keychain_account_name` settings name it `tandem Safe Storage`, account `tandem`. No patch is needed for that.
2. **It sits in the data protection keychain.** CEF patch 0013 adds `kSecUseDataProtectionKeychain` to the two places Chromium builds its keychain queries. An item there has no access list. It belongs to the keychain access group of the app that made it, which the signature and the provisioning profile grant. No other team's app can read it, or ask to.
3. **It reaches the human's other Macs through iCloud Keychain.** Chromium makes the item `AfterFirstUnlockThisDeviceOnly`, readable once the Mac was unlocked after a restart. tandem then adds a synchronizable copy with the same value. See "The key in iCloud Keychain" below. Until 2026-12-11 the key stayed on the Mac that made it.
4. **The signature decides.** `scripts/release/sign-macos.sh` gives the app the access group when `TANDEM_PROVISIONING_PROFILE` is set. `tandem-engine-cef/src/keychain.rs` reads the entitlement at launch. With it, tandem does not pass `--use-mock-keychain`. Without it, it does, as before. `sign-macos.sh` refuses the access group to an app whose CEF was not built with patches 0012 and 0013 as they are in the checkout, which `check-password-patches.sh` reads from checksums in the framework.
5. **A build with the real key takes no Chromium switches from outside.** It ignores `TANDEM_CHROMIUM_SWITCHES` and every switch on its command line. So another process cannot start the human's tandem with a debugging port, or with the mock keychain and have new logins saved under its constant.
6. **No migration.** A profile made on the mock keychain loses its cookies the first time a build with the real key opens it. That is a sign-out, once. Release 0.1.0 is on the mock keychain, so the first release with the real key signs everyone who updates out of their sites. Its release notes need a line on it, see below.
7. **A real release refuses the mock keychain.** `scripts/release/release-macos.sh` stops before it builds when `TANDEM_PROVISIONING_PROFILE` is unset, or is not a Developer ID profile for tandem's team and bundle ID that is still valid. Before notarizing, it checks that the signed app holds the access group and such a profile. `check-keychain-signing.sh` does both. A `--try` without a profile still builds on the mock keychain, with a warning. With one it gets the same checks.

### What it does not cover

- Software running as the human that can drive tandem or load code into it. The hardened runtime on signed builds is the defence there.
- A person at the unlocked Mac. The passwords page asks for Touch ID before it shows one. See [0076](0076-a-passwords-page.md).

### Still to do

- Done 2026-12-09: patches 0012 and 0013 build on CEF 158.0.7, Chromium 158.0.8127.108. A background run of an unsigned build on that CEF still imports, fills for the human and gives an agent nothing. That run is on the mock keychain, so it does not reach the new keychain code.
- Done 2026-12-09: the provisioning profile. A Developer ID profile for tandem's bundle ID, made by the human. It passes `check-keychain-signing.sh`, names the release certificate and lasts until 2044.
- Done 2026-12-09: a signed, notarized `--try` build of ef20bae9, except the import. See "Checked on a signed build".
- **Import into a signed build.** A person has to click, since macOS asks for the browser's folder. With a signed build and a dev build of the same checkout: `scripts/check/password-key-check.py --app <signed app> --import`. It takes two clicks, twice, on a made-up Zen profile, and checks the rest by itself.
- Done 2026-12-10: a launch without its key. See "A launch without its key". **Check it on a signed build** made after that date, with `scripts/check/password-key-check.py --app <signed app> --message`. A person answers one message.
- **Say so in the release notes** of the first release with the real key. Proposed: "tandem now protects your cookies with a key in your Mac's Keychain. This signs you out of your sites once, so you'll need to sign in again."
- **Then, with the passwords page,** turn passwords on as decision 8 says. `TANDEM_PASSWORDS` stays only as the dev switch.

### Checked on a signed build

On 2026-12-09, on temp profiles with made-up logins. `scripts/check/password-key-check.py` repeats the lines marked with a star. Chromium tags values `v11` and salts the key with `pepper` in a custom profile folder, and uses `v10` and `saltysalt` in its default one, so the script runs a control that must decrypt.

Seen in the signed app:

- The log says `keychain for chromium's key real=true`. \*
- A cookie survives a relaunch. Chromium's public mock key does not open it, and does open one from a build without the access group. \*
- Another app finds no `tandem Safe Storage` item. A debugging port and `--use-mock-keychain` are ignored, from the command line and from `TANDEM_CHROMIUM_SWITCHES`.
- The human saved a login, quit, opened tandem again, and it filled and signed in. The mock key does not open the stored password.
- With the key unreadable, the app runs, loads pages and quits cleanly. A new cookie is not stored, under any key or in the clear. Four logins already in the store stayed byte for byte the same, and nothing filled. Those four were written by a dev build, under the mock key.

Seen only in a dev build, with the same CEF patches:

- An import adds four logins from a Zen profile NSS wrote. A second adds none and skips four.
- With the key unreadable, an import stores nothing and reports a failure, on an empty store and over existing logins, which stay as they were. The build had a temporary change that sent it to the Keychain code, and to start the import.

To make the key unreadable, the app runs in a sandbox that cannot reach `securityd`. The lookup fails with -25291, `errSecNotAvailable`. This touches no keychain. It proves what Chromium does with a failed lookup, and Chromium treats every error but "not found" alike. It does not show what makes macOS fail one in practice.

Not seen: an import into the signed app, and saving from the card with the key unreadable. By the source Save cannot store anything: the store encrypts first and stops when it can't. Whether the card still shows was not checked.

### The key in iCloud Keychain

Decided by the human on 2026-12-11. Moving to a new Mac with Migration Assistant should keep the human's sign-ins. A `ThisDeviceOnly` item never leaves the Mac that made it, so a new Mac always asked to use a new key.

**What tandem does:**

1. **Each Mac keeps two copies of the key, with the same value.** Its own item, kept to this Mac, made by Chromium as before. And a synchronizable copy, `AfterFirstUnlock`, which iCloud Keychain carries to every Mac on the human's Apple Account. Both are in the data protection keychain, in tandem's access group.
2. **Chromium reads this Mac's own item first, then any.** CEF patch 0013 searches with `kSecAttrSynchronizable` set to false, and on "not found" again with `kSecAttrSynchronizableAny`. Its other queries search `kSecAttrSynchronizableAny`. tandem's lookup before launch makes the same two queries.
3. **tandem adds the missing copy, once Chromium has the key.** On a thread of its own, after the marker is written. `copies.rs` in `tandem-engine-cef/src/keychain/` decides, as a pure function with a test for each row:

| This Mac's | iCloud's | Step |
| --- | --- | --- |
| missing | missing | nothing |
| held | missing | add the iCloud copy. This moves a key made before this change, once |
| missing | held | add this Mac's copy. A new Mac pins the key that arrived |
| held | held, same value | nothing |
| held | held, another value | nothing. This Mac keeps its own |
| either can't be read | | nothing, until a later launch |

4. **Nothing is ever updated or deleted.** A step only adds an item where macOS said there is none. If the add fails, the copy that was there still is. The old `ThisDeviceOnly` item is kept, not moved, which is what makes the next point safe.

**Why two copies, and not one synchronizable item.** iCloud Keychain resolves two synchronizable items with the same service, account and access group without looking at their values. In Apple's open source (`keychain/ckks/CKKSIncomingQueueOperation.m`, the primary key conflict handler), the item whose UUID sorts lower wins, or the incoming one when the local one has not been uploaded yet. The loser is deleted on every device. A UUID is random, so it is a coin toss. The older sync engine kept the item with the later modification date (`SecDbItemCopyMergedItem` in `keychain/securityd/SecDbItem.c`). Either way, with one synchronizable item, two Macs that each had a key, or a new Mac that made one before the old key arrived, would leave one Mac reading the other's key. Its cookies would not open, and Chromium would delete them with no message, since a key is found. With this Mac's own item read first, a conflict in iCloud only decides which key a new Mac receives. No Mac that has a key ever loses it.

**When a second key is made.** Chromium makes a key only when neither copy is there. Over a profile with the marker, that waits for the human, see "A launch without its key". The human can try again while the key arrives, and only Use a new key makes another. If they do choose it while the old key is still on its way, the old Mac keeps its own copy, and one of the two keys wins in iCloud.

**With iCloud Keychain off.** The synchronizable copy is still expected to be added, and to stay on this Mac until iCloud Keychain is turned on. Not checked yet. If macOS refuses the add, the log says so, a later launch tries again, and this Mac's own item is untouched. If the human turns iCloud Keychain off and chooses to remove its items from this Mac, this Mac's own item stays, so nothing is lost. A new Mac then gets no key, and the message offers Try again or Use a new key as before.

**The trade-off.** The key now goes to every Mac signed in to the human's Apple Account, end-to-end encrypted, as Safari's passwords and passkeys are. Anyone who can unlock any of those Macs and run tandem there opens the cookies and logins of a profile copied from another. It still never reaches another team's app, iPhone apps included, since an item belongs to tandem's access group. A profile's files alone remain useless without the key.

**Seen running and not.** On 2026-12-11:

- Unit tests: every row of the copies table, that a step only adds where a copy is missing, and every run of three answers over a missing key and a used profile.
- The messages were drawn with `just snapshot --demo key-lost` and `--demo key-unreachable`.
- **On a signed, notarized `--try` build** of db866e85, on the patched CEF, made with `TANDEM_KEY_TEST`. Its item is `tandem key test`, so the human's `tandem Safe Storage` was never touched. `scripts/check/password-key-check.py --app <that app> --icloud` passed every check, twice, hidden, on temp profiles:
  - A new profile: Chromium made this Mac's item, tandem added the iCloud copy, and it read back with the same value.
  - The next launch found both copies with one value, and the cookie still opened.
  - A new Mac, staged by deleting only this Mac's copy: tandem's lookup and Chromium both found the iCloud copy, the launch showed no message, the cookie set under the first key still opened, and tandem added this Mac's copy back.
  - A new Mac whose key never came, staged by deleting both copies: the launch stopped at the lost key, Chromium never started, and no file in the profile changed.
  - The test item's copies were deleted at the end, here and in iCloud.
- **iCloud took the copy.** macOS's own log (`secd`, `ckksoutgoing-Applications`) shows the synchronizable add queued for iCloud Keychain and `Record upload successful`, seconds after the first step, and a delete queued after the last. Deleting or adding this Mac's own copy queued nothing for iCloud. Item names are redacted in that log, so the match is by time and by which steps queued uploads.
- So a Developer ID app's synchronizable item does sync, at least upward, and the add works with iCloud Keychain on.

**To do, with a second Mac:** the copy arriving on another Mac, a conflict between two Macs' keys, and the launch on that Mac before the key arrives, with Try again once it has. No second Mac is at hand. The staged new Mac above runs all of tandem's side of it. The download is iCloud Keychain's own job, the one Safari's passwords take. If it fails, a new Mac shows the message and Use a new key, as before this change. Also not seen: an add with iCloud Keychain off, and the real key moving into iCloud, which the first signed release does on each Mac's first launch.

### When the key is missing or unreadable

What Chromium does by itself. tandem now checks first, see the next section.

- **Unreadable.** Passwords are safe: none is written, none is deleted, and they fill again once the key is back. Cookies are not. Chromium's cookie store deletes a site's cookies when one does not decrypt, and does not ask whether the key was only out of reach. One such launch signs the human out for good. Seen in the signed app. Chrome's code does the same.
- **Missing.** By the source, Chromium makes a new key with no notice, and nothing old opens again. A missing item was not staged, since that means deleting one. A store whose logins are under another key was. The human would find themselves signed out everywhere and their saved logins no longer filling, with no message. Moving to a new Mac did this by design until the key went to iCloud Keychain.
- **Chromium then deleted the logins.** When it reads the store, it removes every login its key does not open. Seen in the signed app on loading one sign-in page, where three of four went. The fourth happened to decrypt to noise: the encryption has no integrity check, so about 1 in 256 does. Seen too in a dev build with passwords off. So one launch of a build on the mock keychain, such as an older release, would have wiped a signed build's logins.
- **Fixed:** tandem turns Chromium's `ClearUndecryptablePasswords` off and `SkipUndecryptablePasswords` on, in `switches.rs`. Logins that do not open stay, the others still fill, and a new import replaces the dead ones. Seen in a dev build. The signed build above predates it. Builds from before the fix still delete.

### A launch without its key

Decided by the human on 2026-12-10. Before Chromium opens the profile, a build with the real key looks the key up itself. Builds on the mock keychain skip all of this.

| Lookup | Profile | What happens |
| --- | --- | --- |
| Found | any | Starts |
| Missing | new | Starts, and Chromium makes the key |
| Missing | from 0.1.0, under the mock key | Starts, with the one sign-out of "No migration" |
| Missing | used the real key before | "tandem's key isn't on this Mac". Try again, Use a new key, or Quit |
| Failed | any | "tandem can't reach its key". Try again, or Quit |

- **A problem is looked at again for 2 seconds** before anyone is told. If macOS does not answer at all within 8 seconds, that counts as failed.
- **A failed lookup can't be skipped.** Starting anyway is what costs the cookies. Quit leaves every file in the profile as it was.
- **A missing key can.** It may be a new Mac whose key is still on its way through iCloud Keychain, or where it never comes, as with iCloud Keychain off. The message says the key may take a moment to arrive, then to try again. It says that a new key means signing in again, and that tabs, bookmarks and history stay. Return presses Try again, Escape presses Quit, and Use a new key has no key. Chromium makes a key over a used profile only after Use a new key: `no_new_key_over_the_profiles_data_unless_the_human_chose_one` in `gate.rs` tries every run of three answers. Chromium then makes a new key and deletes the cookies it can't open. Saved logins stay in the store but do not open.
- **A marker tells a lost key from a 0.1.0 profile.** Both have cookies and no item. `tandem-key.json` in CEF's root folder is written once the key was found with Chromium running, and never by a build on the mock keychain. It sits beside the data it speaks for, so it covers every profile under that root and moves with them to a new Mac. Only its being there is read, so a damaged one still counts.
- **The lookup is Chromium's own query:** the same service, account and data protection keychain, with no access group named, so macOS searches the app's. Like Chromium's since 2026-12-11, it looks for this Mac's own item first, then for any, which takes in a copy from iCloud. It also tells macOS to fail rather than show anything.
- **It asks for the value, not only whether the item exists.** The data protection keychain encrypts an item's attributes and its value under different keys, so finding the attributes does not prove the value opens. The value is dropped at once, never logged, and only its length is looked at, since Chromium takes an empty one for a failure.
- **It costs the launch nothing measurable.** It runs on its own thread while the framework loads. In 21 background launches it took 1 to 2 ms, and the main thread waited under 0.03 ms for it. Those were dev builds, which macOS answers with "not found".
- **A background launch shows no message.** It logs the problem and quits.
- The rules are `gate.rs` in `tandem-engine-cef/src/keychain/`, with a test for each row. The copy is `key_notice.rs` in `tandem-ui-mac`.

Seen running in hidden dev builds, with a temporary change that faked the lookup's answer and clicked the buttons: every row of the table, a cookie kept through a failed launch and Try again, and a quit event, as the Dock and a log out send, while the message is up. Not seen yet: the real lookup finding the key in a signed build.

What it does not cover:

- Chromium looks the key up again a moment later. If only that lookup fails, the cookies still go. Closing that gap takes a CEF patch.
- A profile moved to a Mac where tandem already made another key. The key is found, so nothing is said, and the moved cookies do not open.
- A profile moved from a Mac whose key lost in iCloud to another Mac's. See "The key in iCloud Keychain". The same as the line above: the key that arrives is found, and the moved cookies do not open.
- A link clicked in another app that launches tandem may not open when the message shows first.

## Open questions

1. **Touch ID before a password is shown.** Decided in [0076](0076-a-passwords-page.md).
2. **A Zen or Firefox primary password.** tandem could ask for it in the import row, with a secure field, use it once in memory and keep nothing. The decrypt already takes a password and is tested against NSS with one set. The row and its copy are the human's call. Until then the row says the browser has a primary password.
3. **Which profile an import goes to.** It goes to the Default profile. Passwords are off in a named profile for now. Agreed direction: every space shares Default's store. See "Next: one password store for every space" in [0018](0018-space-profiles.md).
4. **Scripted popups.** A sign-in popup a page opens is not one of the human's tabs to the password manager, so it neither fills nor offers to save. That is the safe side. Turning it on is a choice.
5. **Private windows.** Chromium fills in a private window from the Default profile's store and never saves there, as Chrome does. tandem follows.
6. **Chromium's own password pages.** They do not open in tandem. See [0076](0076-a-passwords-page.md).
7. **Popups from an agent's tab the human has.** A link or a "Sign in with" button that opens a new page seems to do nothing, since the page is hidden and the agent's. Recommended: open it for the human as from their own tabs, and tell the agent nothing of it. The sign-in guard already covers such a popup.

## Consequences

Easier:

- A Chrome user's logins fill in tandem after one click and one macOS prompt, as in every other browser they might switch to.
- Filling, matching and saving are Chromium's code, with Chromium's security fixes, not ours.
- No CSV of plaintext passwords on disk, which the ADR 0019 route left behind.

Harder:

- A CEF patch to keep across CEF updates, in code Chromium changes often.
- A browser shared with agents now holds passwords. Every new agent capability must be checked against decision 6.
- tandem does not open while its key is out of reach. See "A launch without its key".
- The key goes to every Mac on the human's Apple Account. See "The key in iCloud Keychain".
- Anything that lets another process drive tandem's Chromium reads its passwords. `--remote-debugging-port` is one. Only the benchmark tools pass it, on temp profiles, and a build with the real key ignores it. So those tools cannot measure such a build.
- An import that takes over a minute reports a failure though the store goes on to take the logins. Importing again then says they are already here.
- A page that submits a username over about 64,000 bytes gets no save card. It can only hide its own.
- A human who chooses Always Allow on the import's prompt lets tandem read that browser's key from then on. The row says to choose Allow.
- tandem's passwords do not appear in Apple's Passwords app or on the human's iPhone. People who want that keep using Apple Passwords through ADR 0046.
- The import shows the same prompt malware uses. The row explains it as it appears.

## Sources

- Chromium `chrome/browser/ui/tabs/tab_features.cc`, `components/password_manager/core/browser/password_manager.cc` (`OnLoginSuccessful`) and `credential_manager_impl.cc`.
- CEF `libcef/browser/alloy/alloy_tab_interface.cc`, `patch/patches/alloy_tab_features.patch` and `patch/patches/chrome_autofill_bubble_3796.patch`.
- Chromium `components/os_crypt/async/browser/keychain_key_provider.mm`, `components/os_crypt/common/keychain_password_mac.mm` and `chrome/browser/browser_process_impl.cc` for the key and its providers on macOS.
- Chromium `components/autofill/content/renderer/password_autofill_agent.cc` (`PasswordValueGatekeeper`, `InformNoSavedCredentials`) and `credential_manager_pending_request_task.cc` for what a page holds and when it is released.
- What Firefox 161's own `libnss3` writes to `key4.db` and `logins.json`, kept as test vectors. `crates/tandem-import/fixtures/nss/` holds the scripts that made them.
