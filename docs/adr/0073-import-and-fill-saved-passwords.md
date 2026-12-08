# 0073. Import and fill saved passwords with Chromium's password manager

- Status: proposed. A draft for the human to decide on.
- Date: 2026-12-07, reviewed for security and extended to Zen and Firefox on 2026-12-08

Would replace decision 4 of [0011](0011-passwords-and-passkeys-through-the-system-manager.md), decisions 1 to 3 of [0019](0019-chrome-logins-move-to-passwords-during-setup.md), and decision 3 of [0046](0046-saved-passwords-through-extensions.md).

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
- The store's key is Chromium's `Chromium Safe Storage` Keychain item. Cookies are encrypted with the same key, so renaming it would sign every tandem user out of every site.
- That item is shared. Every Chromium build without Google's branding uses the same name. On the human's Mac its access list already holds old tandem dev builds and "Google Chrome for Testing", so each of them reads the key with no prompt. See "The Safe Storage key" below.
- A page can ask for a saved password with `navigator.credentials.get({password: true})`. With Chromium's auto sign-in on, which is the default, a page's script gets the password with no click, as long as one login matches. Chrome shows a notice when that happens. tandem draws none.
- A password filled when the page loads is held back from the page's scripts until the first click or key. An agent's click is such a click. So turning the password manager off when an agent takes a tab was not enough: the page already held the password, the next click released it, and the agent's script could read it. Checked in a background run before the fix: the agent read a 7 character password from a tab it had just taken.

## Decision

1. **tandem fills and saves passwords with Chromium's password manager.** No form detection, matching or store of our own. The store is Chromium's `Login Data` in the CEF profile, encrypted with the key Chromium keeps in the Keychain.
2. **tandem draws the save prompt.** CEF patch 0012 hands Chromium's save or update offer to tandem, instead of to the bubble that cannot show. It sends a `Tandem.passwordSaveOffered` event with the site and username, never the password, over the channel patch 0007 answers `Tandem.*` methods on, without a DevTools session. tandem shows the prompt card over the page: "Save your password for example.com?", with Save and Not now. The answer goes back as `Tandem.answerPasswordSave`.
3. **Filling is Chromium's.** Chromium fills a saved login when the sign-in page loads, as Chrome does. The page's scripts cannot read the filled password until the human interacts with the page, which is Chromium's own guard. Patch 0012 also turns Chromium's auto sign-in off, so `navigator.credentials.get` never hands a script a password without the human. tandem adds no fill menu for now.
4. **One-click import, with the Keychain prompt.** For Chrome, Arc and Brave, tandem reads `<Browser> Safe Storage` from the login keychain, derives the key as Chromium's `os_crypt` does on macOS, and decrypts `Login Data` and `Login Data For Account`, opened read only and `immutable`. The logins go into tandem's store through `Tandem.addLogins`. Plaintext lives only in wiped buffers on tandem's side, and is never logged, sent elsewhere or written to disk. Inside Chromium the message and the logins are ordinary strings, as every password Chromium handles is. Safari is never imported, since its passwords are already in iCloud Keychain.
   - Only logins saved from a form come across. An HTTP sign-in's login would be filed as a form's.
   - Chromium works out the site a login belongs to from its URL. The import cannot file a login under another site.
   - A login tandem already holds for the same site and username is left as it is. Importing twice never puts an old password over a newer one.
   - When the other browser holds the same login in several profiles or stores, the one it used last comes across.
   - A damaged row or entry is counted as unreadable and the rest comes across. A file cannot hold the import for long: the keys read from one `key4.db` and the rounds each may ask for are capped.
   - The other browser may be running. Its stores are read in place and never locked, so a login it is writing at that moment can be missed or the read can fail. The row then says so and the human tries again.
   - The import goes to the Default profile, never to a private window's or a named profile's.
   - tandem sends the logins only to a CEF that has answered a password call. A CEF without the patch would hand the message to DevTools, and so to a page's process.
5. **The import lives with the other imports.** Settings > Import and the welcome's import step show a row per browser on the Mac, below the bookmarks rows. A Chromium browser's row says macOS asks for the Mac's password and to choose Allow. A click asks for the browser's folder, as the bookmarks import does, then for a Chromium browser the Keychain prompt shows. Nothing reads another browser's keychain item or key file before that click.
6. **Agents never get a password.** The password manager is off in a tab until tandem turns it on with `Tandem.setPasswords`. tandem turns it on in the human's tabs as they arrive, off while an agent holds one, and on again when it is handed back. A tab an agent opened turns it on only once the agent gives the tab to the human.
   - Turning a tab off takes back what its pages already hold. Each frame drops the logins it was given and every value it filled, including one still waiting for the first click. That covers pages in the back/forward cache and prerendered ones.
   - A save offer made to the human goes when an agent takes the tab, and so does its card.
   - Only tandem's own process can send the `Tandem.*` methods. They ride `CefBrowserHost::SendDevToolsMessage`, which no page, extension or MCP call reaches. An agent's DevTools calls use fixed method names, and its text travels only inside their parameters.
   - Chromium's other ways to a saved password ask the same switch or are closed. Checked in Chromium 158: the HTTP sign-in dialog's autofill asks `IsFillingEnabled`. A prerendered page sits in the tab's own `WebContents`, so the take back reaches it, and its password messages wait until it is shown. `chrome.passwordsPrivate` is open only to Chromium's own extensions and to `chrome://password-manager`.
   - The ADR 0046 guards still hold: password fields are cleared when an agent gains a tab, and snapshots leave password values out. No MCP or code mode call reads a saved login. Agents are kept off `chrome://` pages.
7. **No credential leaves the Mac.** Patch 0012 turns off Chromium's leak check the first time tandem turns the password manager on. A background run with a network log showed no request about passwords: no leak check and no affiliation lookup.
8. **The key is not settled.** The store uses Chromium's shared `Chromium Safe Storage` item for now. That is not good enough to ship passwords on. See "The Safe Storage key" below. Nothing here changes the key.
9. **Extensions stay.** People who use 1Password, Bitwarden or Apple Passwords keep the ADR 0046 route.
10. **Zen and Firefox import with no prompt.** Their logins sit in `logins.json`, encrypted with a key in the profile's own `key4.db`. With no primary password that key opens with an empty one, so tandem needs nothing from the Keychain and macOS asks nothing. tandem reads `key4.db` read only and `immutable`, in place, and decrypts with NSS's scheme: PBKDF2-HMAC-SHA256 and AES-256-CBC for the keys, or NSS's older SHA-1 and 3DES form, then 3DES-CBC or AES-256-CBC for each login. No copy of the key is written anywhere.
   - A profile with a primary password is not read. The row says so. Asking for the primary password is open, see below.

## Work items

1. Done: patch 0012, `scripts/release/cef-patches/0012-passwords-through-the-embedder.patch`. `TandemPasswordBridge` in `chrome/browser/password_manager` holds the switch, the offer, the take back and the import. `TandemPasswordChannel` in `libcef/browser/devtools` answers the methods. It shares no lines with patch 0007, so the build script checks each on its own.
2. Done: `tandem-engine-cef/src/passwords/`. `wire.rs` builds and reads the messages, with tests. `live.rs` watches the human's tabs, holds a tab an agent drives, answers offers and adds logins.
3. Done: the decrypt and read in `tandem-import/src/passwords/`. `chromium.rs` and `os_crypt.rs` are tested against a vector made with OpenSSL. `nss/` is tested against profiles NSS itself wrote: Firefox 161's own `libnss3`, driven on an empty folder by `fixtures/nss/make-with-nss.py`, with 3DES logins, AES logins and a primary password. The form from before Firefox 72 is tested against a vector made with Python and OpenSSL.
4. Done: the save card, `apps/tandem-shell/src/passwords.rs`, with its copy in `tandem-ui-mac/src/model/password_save.rs`.
5. Done: the import rows, `tandem-ui-mac/src/mac/settings/import_passwords.rs`, in Settings and the welcome.
6. A second review by another model on 2026-12-08 found the import issues above, now fixed, and raised four points about Chromium that the source ruled out. They are the "checked in Chromium 158" lines of decision 6.
7. Checked in background runs with Chromium's mock keychain, on 2026-12-08 with patch 0012 as it is now:
   - An import from a Zen fixture profile adds its logins. A second import adds none and skips them all.
   - The human's tab fills on load, and its script reads nothing before a click. `navigator.credentials.get` answers nothing.
   - An agent's own tab on the same page fills nothing.
   - An agent takes the filled tab and clicks. The field is empty and stays empty. With the take back left out, the same click gave the agent the password.
   - A typed sign-in with the password manager on raises the save offer. The same sign-in in a tab an agent holds raises none.
   - With a CEF that lacks the patch, tandem says so once in the log, sends no login and the import fails cleanly.
8. To do: install the patched CEF as the shared build (`just build-cef-codecs --from gen`) before a release, so the shipped app carries patch 0012.
9. To do: check on a real Chrome profile that it still uses `v10`, and Arc's and Brave's item names. This shows the Keychain prompt on the human's screen, so the human runs it.
10. Later: a passwords page in Settings to list, reveal and delete. A "Never for this site" answer. A fill menu when several logins match. Asking for a Zen or Firefox primary password.
11. Later: update the site's "Not yet" once a release fills.
12. To do: try the Zen import on the human's own Zen profile. Only fixture profiles were read so far.
13. To do: decide the Safe Storage key before passwords ship.

## The Safe Storage key

This is the main open issue. Nothing is built for it yet. The human decides.

### What is wrong

- Chromium keeps one secret per product in the login keychain and derives its encryption key from it. An unbranded Chromium names the item `Chromium Safe Storage`, account `Chromium`. tandem's CEF is one. So are Playwright's and Puppeteer's "Google Chrome for Testing", plain Chromium, and every tandem dev build.
- A login keychain item lists the apps that may read it with no prompt. An app joins the list when it makes the item, or when the human chooses Always Allow. On the human's Mac the list holds old tandem dev builds and Chrome for Testing.
- Any app on that list decrypts tandem's cookies today, and would decrypt its passwords. Something running as the human needs no exploit: it copies tandem's profile folder and opens it with Chrome for Testing, with no prompt.
- A dev build is signed ad hoc and has no hardened runtime. Each build is a new app to the Keychain, so each asks again and Always Allow adds another entry. Code can also be loaded into such a build.
- A release build is signed with the Developer ID and the hardened runtime. The Keychain knows it by its bundle ID and team, so updates read their own item with no prompt, and no other team's app does.

### What Chromium offers

Checked in Chromium 158.

- `components/os_crypt/async` encrypts through a list of key providers. Each has a tag that starts every value it encrypted, and a precedence. New values use the highest provider that encrypts. Old values decrypt with whichever provider their tag names. That is a migration path that signs nobody out.
- On macOS the list is built in `chrome/browser/browser_process_impl.cc`. The one provider, `KeychainKeyProvider`, reads the item named in `components/os_crypt/common/keychain_password_mac.mm`. The name is fixed there.
- tandem's profile is not Chrome's default folder, so Chromium already runs it on a second tag, `v11`, with another salt. It is the same Keychain secret, so it protects nothing here.
- Chromium has no per-app or per-team item of its own. Its passkey code uses the data protection keychain with an access group, which needs an entitlement and a provisioning profile.

### Options

1. **Keep the shared item.** No work. Every app on the item's list reads tandem's passwords and cookies. Not good enough to ship passwords on.
2. **Rename the item, once.** A small patch gives tandem its own item, `tandem Safe Storage`. A release build makes it, so only tandem reads it. Every cookie saved before becomes unreadable, so everyone is signed out of every site, once. There are no saved passwords to lose yet. Nothing of tandem's stays under the shared key.
3. **A tandem key next to the old one.** A second provider with its own tag reads `tandem Safe Storage` and takes every new write, so every password is under it from the first day. The shared key stays, to read old cookies only. Nobody is signed out. A cookie moves to the new key when its site next sets it. The old provider goes after a few releases, and cookies still under it are dropped then.
   - It is a bigger patch, in code Chromium is changing now: the provider must take an item name, and the list gains an entry.
   - Old cookies stay readable by the shared key's apps until they are rewritten or dropped.
   - If the new item cannot be read, tandem must fail closed and never fall back to writing with the shared key. That needs its own check.
4. **The data protection keychain with an access group.** Items belong to the team, with no access list and no Always Allow. It needs an entitlement and a provisioning profile, as the passkey entitlement does, and dev builds cannot have one. Larger, and later.

With any of 2 to 4, two more things:

- **Dev builds never touch the release item.** They pass `--use-mock-keychain`, so they read no Keychain item and show no prompt. A dev profile then holds nothing worth protecting, which is true already.
- **The human tidies the old item by hand.** In Keychain Access, open `Chromium Safe Storage`, Access Control, and remove the old dev builds and Chrome for Testing. That changes no key and signs nobody out.

### Recommendation

Option 2, now, with dev builds on the mock keychain.

- The first release went out on 2026-12-07 and the trial is a handful of people. One sign-out for each of them is the whole cost, and it will never be cheaper.
- It leaves nothing behind: no old provider to keep, no cookies still under the shared key, and the smallest patch to carry across CEF updates.
- Option 3 is right if signing the trial out is not acceptable. It costs a larger patch and weeks in which old cookies stay exposed.
- Option 4 is the stronger end state. It can follow either, once the entitlement work for passkeys is through.

## Open questions

1. **The Safe Storage key.** Option 2, 3 or 4 above.
2. **A Zen or Firefox primary password.** tandem could ask for it in the import row, with a secure field, use it once in memory and keep nothing. The decrypt already takes a password and is tested against NSS with one set. The row and its copy are the human's call. Until then the row says the browser has a primary password.
3. **Which profile an import goes to.** It goes to the Default profile. Someone who lives in a named profile gets nothing filled there. The alternative is the profile of the window Settings was opened from.
4. **Scripted popups.** A sign-in popup a page opens is not one of the human's tabs to the password manager, so it neither fills nor offers to save. That is the safe side. Turning it on is a choice.
5. **Private windows.** Chromium fills in a private window from the Default profile's store and never saves there, as Chrome does. tandem follows.
6. **Chromium's own password pages.** If the human can open `chrome://password-manager`, that is a list and delete page today, with Chromium's look. Agents cannot open it.

## Consequences

Easier:

- A Chrome user's logins fill in tandem after one click and one macOS prompt, as in every other browser they might switch to.
- Filling, matching and saving are Chromium's code, with Chromium's security fixes, not ours.
- No CSV of plaintext passwords on disk, which the ADR 0019 route left behind.

Harder:

- A CEF patch to keep across CEF updates, in code Chromium changes often.
- A browser shared with agents now holds passwords. Every new agent capability must be checked against decision 6.
- Anything that lets another process drive tandem's Chromium reads its passwords. `--remote-debugging-port` is one. Only the benchmark tools pass it, on temp profiles.
- An import that takes over a minute, or whose tab an agent takes meanwhile, reports a failure though the store goes on to take the logins. Importing again then says they are already here.
- A page that submits a username over about 2,000 bytes gets no save card. It can only hide its own.
- A human who chooses Always Allow on the import's prompt lets tandem read that browser's key from then on. The row says to choose Allow.
- tandem's passwords do not appear in Apple's Passwords app or on the human's iPhone. People who want that keep using Apple Passwords through ADR 0046.
- With no passwords page yet, the human cannot see or delete a saved login in tandem.
- The import shows the same prompt malware uses. The import rows explain it before it appears.

## Sources

- Chromium `chrome/browser/ui/tabs/tab_features.cc`, `components/password_manager/core/browser/password_manager.cc` (`OnLoginSuccessful`) and `credential_manager_impl.cc`.
- CEF `libcef/browser/alloy/alloy_tab_interface.cc`, `patch/patches/alloy_tab_features.patch` and `patch/patches/chrome_autofill_bubble_3796.patch`.
- Chromium `components/os_crypt/async/browser/keychain_key_provider.mm`, `components/os_crypt/common/keychain_password_mac.mm` and `chrome/browser/browser_process_impl.cc` for the key and its providers on macOS.
- Chromium `components/autofill/content/renderer/password_autofill_agent.cc` (`PasswordValueGatekeeper`, `InformNoSavedCredentials`) and `credential_manager_pending_request_task.cc` for what a page holds and when it is released.
- What Firefox 161's own `libnss3` writes to `key4.db` and `logins.json`, kept as test vectors. `crates/tandem-import/fixtures/nss/` holds the scripts that made them.
