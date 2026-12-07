# 0070. Import and fill saved passwords

- Status: proposed. A draft for the human to decide on.
- Date: 2026-12-07

Would replace decision 4 of [0011](0011-passwords-and-passkeys-through-the-system-manager.md), decisions 1 to 3 of [0019](0019-chrome-logins-move-to-passwords-during-setup.md), and decision 3 of [0046](0046-saved-passwords-through-extensions.md).

## Context

Most people switching to tandem keep their passwords in the browser they leave, usually Chrome's own password manager. Today none of them fill in tandem. ADR 0019 offers a guided move into the Passwords app, three or four steps per browser, and even then tandem does not fill them. ADR 0046 fills through password manager extensions, which helps people who use 1Password or Bitwarden and nobody else yet.

Other browsers solve this with a one-click import into a store of their own:

- Brave, Edge, Vivaldi, Opera, Arc and Dia are Chromium forks with Chrome's password manager built in. Their importers decrypt Chrome's store after the macOS Keychain prompt.
- Firefox, and so Zen, imports Chrome's passwords into its own store the same way. Orion does too.
- Safari imports Chrome's passwords into iCloud Keychain, again after the prompt.

ADR 0019 rejected this partly because the Keychain prompt is the one malware uses. Every major browser shows it on import, and people read it as part of switching. The stronger reasons were that tandem had nowhere good to keep the passwords and no way to fill them. This record answers both.

tandem embeds Chromium through CEF and is not a fork. Its tabs are Alloy style (ADR 0047), so Chrome's password manager, its save bubble and its fill menu are not there. Whether CEF can attach Chromium's password manager to Alloy tabs is unknown. Work item 1 finds out.

## Decision

1. **tandem keeps saved passwords.** It imports them from other browsers, fills them in login forms, and offers to save new ones. This is a store of the human's own, in tandem, as in Firefox or Brave.
2. **Stored in the macOS Keychain, never in a file.** One internet password item per login, in tandem's own access group, local to this Mac. tandem keeps no password database of its own and writes no password to the profile. iCloud sync of these items is later, and only if Apple lets a Developer ID app do it.
3. **One-click import, with the Keychain prompt.** For Chrome, Arc and Brave, tandem reads `<Browser> Safe Storage` from the login keychain, derives the key as Chromium's `os_crypt` does on macOS, and decrypts `Login Data` and `Login Data For Account`, read only and `immutable`, as `logins.rs` already opens them. Each password goes straight from the decrypted row into a Keychain item. Plaintext lives only in memory, is zeroed after the write, and is never logged, sent or written to disk. Firefox and Zen follow later, since their `key4.db` needs NSS decryption and may have a primary password. Safari is never imported, since its passwords are already in iCloud Keychain.
4. **Setup asks first.** The setup step shows the count `saved_logins` already finds ("Chrome has 156 saved passwords") and says the next screen is a macOS prompt for the Mac's password. The human chooses import. Nothing reads a keychain item before that click. Declining leaves the step, and Settings offers it again.
5. **Fill in human tabs only.** A small script in each frame of a human tab finds login forms. The browser process matches logins by the frame's committed origin, never by what the page says. tandem draws the suggestion menu in the chrome, not in the page, so a page cannot read or click it. Filling needs a click or a key from the human. Nothing fills on load.
6. **Agents never get a password.** Agent tabs and agent windows get no fill script and no menu. The ADR 0046 guards still hold: password fields are cleared when an agent gains a tab, and snapshots leave password values out. The broker never sees a saved login, and no MCP or code mode call reads one.
7. **Extensions stay.** People who use 1Password, Bitwarden or Apple Passwords keep the ADR 0046 route. Settings has a switch that turns tandem's own fill and save off, for people who want their manager alone.
8. **Telemetry.** At most that an import ran, from which browser, with a count bucket. No site, username or password. A row in `docs/telemetry.md` comes first.

## Work items

1. **Spike: Chromium's password manager in Alloy tabs.** Check whether CEF can attach `ChromePasswordManagerClient` to tandem's tabs and whether its fill and save logic works without Chrome's Views UI. If it can, use its form parsing and matching, and swap only its store and UI. If not, build the fill script of decision 5. Record the answer here.
2. **Spike: the Chrome decrypt on this Mac.** Confirm Chrome on macOS still uses the `v10` scheme: PBKDF2-SHA1 over the Safe Storage secret, AES-128-CBC. This shows the Keychain prompt on the human's screen, so ask before running it. Check Arc's and Brave's item names.
3. **Store.** A new crate, `tandem-passwords`: the Keychain item format, add, find by origin, update and delete, behind a small trait so tests use an in-memory store. Plain data, no engine.
4. **Import.** In `tandem-import`, the Chromium decrypt in a pure module with fixture tests: a known key and known ciphertext, no Keychain. The Keychain read goes behind a trait.
5. **Setup step.** The model in `crates/tandem-ui-mac/src/model/`, unit tested, then its view in the welcome flow.
6. **Fill and save.** From the spike's answer. The suggestion menu is a new chrome module under `controller/`.
7. **Settings.** A passwords page: list, search, reveal with Touch ID or the Mac's password, delete, and the switch from decision 7.
8. **Docs.** Update the site's "not yet", `docs/smoke-test.md` and `docs/telemetry.md`.

## Consequences

Easier:

- A Chrome user's logins fill in tandem after one click and one macOS prompt, as in every other browser they might switch to.
- No CSV of plaintext passwords on disk, which the ADR 0019 route left behind.
- Passwords sit in the macOS Keychain, so the system encrypts them and gates them behind the login.

Harder:

- tandem becomes a password manager: form detection, matching, a save prompt and a settings page, all of it ours to keep working on real sites.
- A browser shared with agents now holds passwords. Every new agent capability must be checked against decision 6.
- tandem's passwords do not appear in Apple's Passwords app or on the human's iPhone. People who want that keep using Apple Passwords through ADR 0046.
- The import shows the same prompt malware uses. Setup must explain it before it appears.
