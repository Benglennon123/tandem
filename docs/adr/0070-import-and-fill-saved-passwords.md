# 0070. Import and fill saved passwords with Chromium's password manager

- Status: proposed. A draft for the human to decide on.
- Date: 2026-12-07

Would replace decision 4 of [0011](0011-passwords-and-passkeys-through-the-system-manager.md), decisions 1 to 3 of [0019](0019-chrome-logins-move-to-passwords-during-setup.md), and decision 3 of [0046](0046-saved-passwords-through-extensions.md).

## Context

Most people switching to tandem keep their passwords in the browser they leave, usually Chrome's own password manager. Today none of them fill in tandem. ADR 0019 offers a guided move into the Passwords app, three or four steps per browser, and even then tandem does not fill them. ADR 0046 fills through password manager extensions, which helps people who use 1Password or Bitwarden and nobody else yet.

### What other browsers do

Importing another browser's passwords in one click is standard.

- Brave, Edge, Vivaldi, Opera, Arc and Dia are Chromium forks with Chrome's password manager built in. Their importers decrypt Chrome's store after the macOS Keychain prompt.
- Firefox, and so Zen, imports Chrome's passwords into its own store the same way. Orion does too.
- Safari imports Chrome's passwords into iCloud Keychain, again after the prompt.

ADR 0019 rejected this partly because the Keychain prompt is the one malware uses. Every major browser shows it on import. The stronger reasons were that tandem had nowhere good to keep the passwords and no way to fill them. Writing our own fill would be the riskiest part, since most password manager bugs are fill bugs: filling into a hidden form or a cross-site frame, matching the wrong subdomain, filling over plain HTTP.

### Chromium's password manager already runs in tandem

Checked on 2026-12-07 against tandem's CEF (158.0.6), CEF's source and Chromium's.

- In Chromium, `TabFeatures::Init` creates the autofill client and `ChromePasswordManagerClient` for each tab (`chrome/browser/ui/tabs/tab_features.cc`). CEF's `alloy_tab_features.patch` splits `Init` so Alloy tabs skip only the features that need a browser window. The password manager client comes before that split, so tandem's Alloy tabs get it (`libcef/browser/alloy/alloy_tab_interface.cc`).
- `ChromePasswordManagerClient` is in the shipped framework.
- tandem's profile already holds Chromium's password store: `cef/Default/Login Data` and `Login Data For Account`, with the schema, both empty.
- What is missing is the UI. The save bubble and the fill menu are Views UI anchored to a Chrome browser window. Alloy tabs have none. CEF's `chrome_autofill_bubble_3796.patch` makes these calls return early when there is no window, which is why nothing is ever saved or offered.

A background run on 2026-12-07 confirmed it. On a local login page, with no change to CEF, `navigator.credentials.get({password: true, mediation: "silent"})` answered `null` and `navigator.credentials.store(...)` resolved, in under 200 ms. The page's Credential Management API binds only through `ChromePasswordManagerClient`, so the client is live in the tab. The store call reached the save prompt and stopped there: `Login Data` stayed empty.

So form parsing, matching by origin, the save and update logic and the store all exist and are Chromium's tested code. tandem would draw only the two prompts.

The store is encrypted with a key in the login keychain. The framework names that item `Chromium Safe Storage`, which other Chromium based apps on the Mac share by name. This Mac already has one, created 2026-07-26, before tandem.

## Decision

1. **tandem fills and saves passwords with Chromium's password manager.** No form detection, matching or store of our own.
2. **tandem draws the two prompts natively.** A small CEF patch hands the save or update prompt and the fill suggestions to the embedder, instead of returning early. It talks over the channel patch 0007 already uses: events and `Tandem.*` methods that CEF's DevTools controller answers itself, without attaching a DevTools session. So no new CEF API and no change to the `cef` crate. The messages stay inside `tandem-engine-cef`, as every DevTools message does. tandem shows them in the chrome, in AppKit, never in the page, so a page cannot read or click them. The human's choice goes back through the same callback. Filling still needs the human's click or key, as in Chrome.
3. **tandem's own keychain item.** The same patch names the encryption key `tandem Safe Storage`, so tandem never shares a key with another Chromium app. With a Developer ID signature, the item stays readable across updates without a prompt.
4. **One-click import, with the Keychain prompt.** For Chrome, Arc and Brave, tandem reads `<Browser> Safe Storage`, derives the key as Chromium's `os_crypt` does on macOS, and decrypts `Login Data` and `Login Data For Account`, opened read only and `immutable` as `logins.rs` already does. Each login goes into tandem's Chromium store through Chromium's own API. Plaintext lives only in memory, is zeroed after the write, and is never logged, sent or written to disk. Firefox and Zen follow later, since their `key4.db` needs NSS decryption and may have a primary password. Safari is never imported, since its passwords are already in iCloud Keychain.
5. **Setup asks first.** The setup step shows the count `saved_logins` already finds ("Chrome has 156 saved passwords") and says the next screen is a macOS prompt for the Mac's password. It asks the human to choose Allow, not Always Allow. Nothing reads another browser's keychain item before that click. Declining leaves the step, and Settings offers it again.
6. **Agents never get a password.** The patch turns filling and saving off for any browser the embedder marks as an agent's: agent tabs and agent windows. The ADR 0046 guards still hold: password fields are cleared when an agent gains a tab, and snapshots leave password values out. No MCP or code mode call reads a saved login.
7. **Extensions stay.** People who use 1Password, Bitwarden or Apple Passwords keep the ADR 0046 route. A setting turns tandem's fill and save off, through Chromium's own `credentials_enable_service` pref.
8. **Telemetry.** At most that an import ran, from which browser, with a count bucket. No site, username or password. A row in `docs/telemetry.md` comes first.

## Work items

1. Done: the client is live in tandem's tabs. See Context.
2. **The CEF patch.** A `Tandem.addLogins` method for the import, and the save and fill events with their answers. Callbacks for save or update and for fill suggestions, the agent switch, and the keychain item name. Small, behind a switch, measured as other patches are.
3. **The two prompts.** Each a new chrome module under `crates/tandem-ui-mac/src/mac/controller/`, with its model in `src/model/` and unit tests.
4. **Import.** Done in `tandem-import/src/passwords/`: the decrypt as a pure module, tested against a vector made with OpenSSL, the Keychain read behind `SafeStorage`, and the read of every profile's stores. Still to check on a real Chrome profile that it uses `v10`, which shows the Keychain prompt on the human's screen, so ask first.
5. **Setup step.** The model in `crates/tandem-ui-mac/src/model/`, unit tested, then its view in the welcome flow.
6. **Settings.** A passwords page: list, search, reveal with Touch ID or the Mac's password, delete, and the switch from decision 7.
7. **Docs.** Update the site's "not yet", `docs/smoke-test.md` and `docs/telemetry.md`.

## Consequences

Easier:

- A Chrome user's logins fill in tandem after one click and one macOS prompt, as in every other browser they might switch to.
- Filling, matching and saving are Chromium's code, with Chromium's security fixes, not ours.
- No CSV of plaintext passwords on disk, which the ADR 0019 route left behind.

Harder:

- A CEF patch to keep across CEF updates, in code Chromium changes often.
- A browser shared with agents now holds passwords. Every new agent capability must be checked against decision 6.
- tandem's passwords do not appear in Apple's Passwords app or on the human's iPhone. People who want that keep using Apple Passwords through ADR 0046.
- The import shows the same prompt malware uses. Setup must explain it before it appears.

## Sources

- Chromium `chrome/browser/ui/tabs/tab_features.cc`, `TabFeatures::Init`.
- CEF `libcef/browser/alloy/alloy_tab_interface.cc`, `patch/patches/alloy_tab_features.patch` and `patch/patches/chrome_autofill_bubble_3796.patch`.
- [Chromium `components/os_crypt`](https://chromium.googlesource.com/chromium/src/+/HEAD/components/os_crypt/) for the Safe Storage key on macOS.
