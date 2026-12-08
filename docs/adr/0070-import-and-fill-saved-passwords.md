# 0070. Import and fill saved passwords with Chromium's password manager

- Status: proposed. A draft for the human to decide on.
- Date: 2026-12-07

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

## Decision

1. **tandem fills and saves passwords with Chromium's password manager.** No form detection, matching or store of our own. The store is Chromium's `Login Data` in the CEF profile, encrypted with the key Chromium keeps in the Keychain.
2. **tandem draws the save prompt.** CEF patch 0008 hands Chromium's save or update offer to tandem, instead of to the bubble that cannot show. It sends a `Tandem.passwordSaveOffered` event with the site and username, never the password, over the channel patch 0007 answers `Tandem.*` methods on, without a DevTools session. tandem shows the prompt card over the page: "Save your password for example.com?", with Save and Not now. The answer goes back as `Tandem.answerPasswordSave`.
3. **Filling is Chromium's.** Chromium fills a saved login when the sign-in page loads, as Chrome does. The page's scripts cannot read the filled password until the human interacts with the page, which is Chromium's own guard. tandem adds no fill menu for now.
4. **One-click import, with the Keychain prompt.** For Chrome, Arc and Brave, tandem reads `<Browser> Safe Storage` from the login keychain, derives the key as Chromium's `os_crypt` does on macOS, and decrypts `Login Data` and `Login Data For Account`, opened read only and `immutable`. The logins go into tandem's store through `Tandem.addLogins`. Plaintext lives only in wiped buffers, and is never logged, sent elsewhere or written to disk. Firefox and Zen follow later, since their `key4.db` needs NSS decryption and may have a primary password. Safari is never imported, since its passwords are already in iCloud Keychain.
5. **The import lives with the other imports.** Settings > Import and the welcome's import step show a row per Chromium browser on the Mac, below the bookmarks rows. A line above them says macOS asks for the Mac's password and to choose Allow. A click asks for the browser's folder, as the bookmarks import does, then the Keychain prompt shows. Nothing reads another browser's keychain item before that click.
6. **Agents never get a password.** The password manager is off in a tab until tandem turns it on with `Tandem.setPasswords`. tandem turns it on in the human's tabs as they arrive, off while an agent holds one, and on again when it is handed back. An agent's own tab never turns it on. The ADR 0046 guards still hold: password fields are cleared when an agent gains a tab, and snapshots leave password values out. No MCP or code mode call reads a saved login.
7. **No credential leaves the Mac.** Patch 0008 turns off Chromium's leak check the first time tandem turns the password manager on.
8. **The key keeps its name.** Renaming `Chromium Safe Storage` would cost every cookie. The item's access list names the app that made it, so another app still needs the human's Allow to read it.
9. **Extensions stay.** People who use 1Password, Bitwarden or Apple Passwords keep the ADR 0046 route.

## Work items

1. Done: patch 0008, `scripts/release/cef-patches/0008-passwords-through-the-embedder.patch`. `TandemPasswordBridge` in `chrome/browser/password_manager` holds the switch, the offer and the import. `TandemPasswordChannel` in `libcef/browser/devtools` answers the methods. It shares no lines with patch 0007, so the build script checks each on its own.
2. Done: `tandem-engine-cef/src/passwords/`. `wire.rs` builds and reads the messages, with tests. `live.rs` watches the human's tabs, holds a tab an agent drives, answers offers and adds logins.
3. Done: the decrypt and read in `tandem-import/src/passwords/`, tested against a vector made with OpenSSL.
4. Done: the save card, `apps/tandem-shell/src/passwords.rs`, with its copy in `tandem-ui-mac/src/model/password_save.rs`.
5. Done: the import rows, `tandem-ui-mac/src/mac/settings/import_passwords.rs`, in Settings and the welcome.
6. Checked in a background run with Chromium's mock keychain: an import adds a login, the human's tab fills it on load, an agent's tab on the same page fills nothing, and a sign-in in the human's tab offers a save while one in an agent's tab does not.
7. To do: install the patched CEF as the shared build (`just build-cef-codecs --from gen`) before a release, so the shipped app carries patch 0008.
8. To do: check on a real Chrome profile that it still uses `v10`, and Arc's and Brave's item names. This shows the Keychain prompt on the human's screen, so the human runs it.
9. Later: a passwords page in Settings to list, reveal and delete. A "Never for this site" answer. A fill menu when several logins match. Firefox and Zen.
10. Later: update the site's "Not yet" once a release fills.

## Consequences

Easier:

- A Chrome user's logins fill in tandem after one click and one macOS prompt, as in every other browser they might switch to.
- Filling, matching and saving are Chromium's code, with Chromium's security fixes, not ours.
- No CSV of plaintext passwords on disk, which the ADR 0019 route left behind.

Harder:

- A CEF patch to keep across CEF updates, in code Chromium changes often.
- A browser shared with agents now holds passwords. Every new agent capability must be checked against decision 6.
- tandem's passwords do not appear in Apple's Passwords app or on the human's iPhone. People who want that keep using Apple Passwords through ADR 0046.
- With no passwords page yet, the human cannot see or delete a saved login in tandem.
- The import shows the same prompt malware uses. The import rows explain it before it appears.

## Sources

- Chromium `chrome/browser/ui/tabs/tab_features.cc`, `components/password_manager/core/browser/password_manager.cc` (`OnLoginSuccessful`) and `credential_manager_impl.cc`.
- CEF `libcef/browser/alloy/alloy_tab_interface.cc`, `patch/patches/alloy_tab_features.patch` and `patch/patches/chrome_autofill_bubble_3796.patch`.
- Chromium `components/os_crypt/async/browser/keychain_key_provider.mm` for the key on macOS.
