# 0019. Chrome logins move to the Passwords app during setup

- Status: proposed
- Date: 2026-11-28

## Context

An end to end test of a fresh install found that none of the tester's Chrome logins or passkeys came across. They want setup to bring over all their Chrome logins.

ADR 0011 fixes the target. Passwords and passkeys live in macOS Passwords and iCloud Keychain. tandem never keeps its own vault, and agents never see a credential. This record asks what setup can do within that. Evidence comes from the macOS 27.2 SDK on this Mac, the installed tandem builds, this Mac's Chrome profile (counts only), and the sources listed at the end.

### Passwords: reading Chrome's store

Chrome keeps saved passwords in two SQLite databases per profile: `Login Data` for passwords on this device, and `Login Data For Account` for passwords saved to the Google account. On this Mac both exist in `Default`. With Chrome running, a read only `immutable` open of `Login Data` counted 156 saved logins. Chrome's exclusive lock did not get in the way, and nothing was decrypted.

`password_value` is encrypted. On macOS the key is a generic password in the login keychain, service `Chrome Safe Storage`, account `Chrome`. That item exists on this Mac. To decrypt, tandem would read that item, derive an AES key (PBKDF2 over the item, as Chromium's `os_crypt` does), and decrypt each row.

Reading that item shows a Keychain prompt: tandem wants to use confidential information stored in "Chrome Safe Storage". The human must type their login password and choose Allow. It is the same prompt malware triggers, and Chrome owns the item. tandem would then hold every plaintext password in memory, with only bad places to put it (see below). We do not do this. It also breaks the line `tandem-import` already draws for cookies: reading another app's secrets is not something tandem does quietly.

### Passwords: writing into the Passwords store

There is still no public API for a third-party app to write a password into iCloud Keychain.

- The SDK has no `ASAuthorizationWebBrowser*` class for passwords. The only browser classes are for passkeys and security keys.
- `ASSavePasswordRequest` and `ASGeneratePasswordsRequest` are the provider side of a credential manager. They are not a way for a browser to save into Passwords.
- Keychain Services cannot reach iCloud Keychain internet passwords. They sit behind Apple-only access groups (ADR 0011).
- macOS 26 added Credential Exchange: `ASCredentialExportManager` and `ASCredentialImportManager`, Swift only, in the 27.2 SDK. Exporting needs the `com.apple.developer.authentication-services.autofill-credential-provider` entitlement and a credential provider extension that opts in. In other words, only a password manager can export. tandem would have to become one, which is the custom vault ADR 0011 rules out. Chrome on the Mac does not export through it either. Google added Credential Exchange to Google Password Manager on Android in June 2026, and that path does not reach the Mac's Passwords app.

So tandem cannot move the passwords itself. Apple's own apps can.

- **Passwords app import.** Passwords (macOS 15 and later) imports a CSV through File > Import Passwords. It reads Chrome's export format: `name,url,username,password,note`. On macOS 14 the same import is in System Settings > Passwords.
- **Chrome export.** Chrome's Password Manager settings (`chrome://password-manager/settings`) has Export passwords. Chrome asks for the Mac's login password, then saves `Chrome Passwords.csv`. The export covers one Chrome profile, both stores.
- **Safari import.** Safari's File > Import From > Google Chrome can bring over passwords into iCloud Keychain without a CSV. Safari reads Chrome's keychain item itself, with the same kind of prompt. It only offers Chrome and Firefox, and Apple's community threads report the passwords option missing on some setups.

The CSV is plaintext on disk until the human deletes it. Passwords offers to delete it after import. That is the one real cost of this route, and setup should handle it.

### Passwords: filling them in tandem

Moving passwords into Passwords makes them available in Safari, on the human's iPhone, and in the Passwords menu bar extra. It does not make tandem fill them. ADR 0011 still holds, and the 27.2 SDK changes nothing:

- `ASAuthorizationPasswordProvider` returns only credentials for the app's own associated domains.
- The credential provider APIs (`ASCredentialProviderViewController`, `ASCredentialIdentityStore`) let an app be a password manager. They do not let a browser ask one.
- System AutoFill works on native text fields in apps with associated domains. CEF draws web forms itself, so a login field in a tab is not an `NSSecureTextField` and gets nothing.
- Chrome, Edge and Brave fill from Passwords only through Apple's iCloud Passwords extension and its native messaging helper. That needs Chrome extension support in CEF and a browser on Apple's allow list. ADR 0011 lists it under Later.

So after setup, the human fills a login by copying from the Passwords app or the menu bar extra, or by using a passkey where the site has one. This needs to be said in setup, not discovered.

### Passkeys

Where a Chrome passkey lives decides whether it comes across.

| Where Chrome saved it | Comes across? | Why |
| --- | --- | --- |
| iCloud Keychain (Apple Passwords) | Yes, nothing to move | It is already in the system store. tandem uses it through the browser passkey API once entitled. |
| Google Password Manager | No | Google offers no export to Apple Passwords on the Mac. The human signs in once with a password or their phone, then creates a new passkey in tandem, which saves to iCloud Keychain. |
| "This Chrome profile" (older Chrome on Mac) | No | Kept in the keychain under Chrome's own access group. Only Chrome can use it. Same fix: create a new one. |
| A security key | Not yet | Security keys need the security key browser provider, listed under Later in ADR 0011. |

iCloud Keychain passkeys already work in tandem's code path. What blocks them today is signing, not code.

- `/Applications/tandem.app` is signed ad hoc: identifier `com.tandem.shell`, no team identifier, no `embedded.provisionprofile`, no entitlements. `scripts/release/make-dmg-macos.sh` signs ad hoc unless `TANDEM_PASSKEYS_ENTITLED=1`.
- None of the provisioning profiles installed on this Mac carry `com.apple.developer.web-browser.public-key-credential`, and none is for `com.tandem.shell`.
- So `system::entitled()` returns false, `apps/tandem-shell/src/passkeys.rs` logs "passkeys off" and never installs the WebAuthn shim. Pages see CEF's default WebAuthn, which has no platform authenticator. The tester's passkeys could not have worked.
- The entitled path in `scripts/release/bundle-shell-macos.sh` signs without the hardened runtime or a secure timestamp, and nothing notarizes. A Developer ID build handed to someone else needs both, or Gatekeeper blocks it.

### Arc, Brave and other Chromium browsers

Same answer, with small differences.

- Each keeps the same `Login Data` and `Login Data For Account` databases per profile, under its own data folder. `Source::data_dir` already knows Chrome's, Arc's and Brave's.
- Each encrypts with its own keychain item, by Chromium's convention `<Browser> Safe Storage`, such as `Brave Safe Storage`. Only Chrome's was on this Mac, so the other names are not checked here. It does not matter, because we do not read them.
- Each has its own Export passwords in its password settings. Brave's is at `brave://password-manager/settings`. The CSV format is Chromium's, so the Passwords app takes it.
- Safari's import only offers Chrome and Firefox. For Arc and Brave the CSV is the only route.
- Passkeys follow the table above. Chromium's iCloud Keychain passkey support is shared code, so passkeys these browsers saved to iCloud Keychain are already in Passwords.

Zen and Firefox keep `logins.json` per profile, encrypted with keys in `key4.db`. Firefox exports a CSV from `about:logins`, and Safari can import Firefox directly. The same guided step works.

## Decision

1. **tandem never decrypts another browser's passwords.** No read of `Chrome Safe Storage` or any other browser's keychain item. No plaintext password passes through tandem.
2. **Setup counts, then guides.** `tandem-import` counts saved passwords per browser without reading any secret: `saved_logins` and `browsers_with_saved_logins`. Chromium stores are opened read only and `immutable` in place, so nothing is copied into tandem's profile. Setup shows a passwords step only for browsers with a count.
3. **The route is the browser's CSV export, then the Passwords app import.** One flow for Chrome, Arc, Brave, Zen and Firefox. For Chrome and Firefox, setup also mentions Safari's import, which skips the CSV.
4. **Setup ends with the CSV gone.** After import, setup offers to move the exported CSV to the Trash, on the human's click.
5. **Setup tells the truth about filling.** Imported passwords are in Passwords. tandem does not fill them yet. Copy from Passwords, or use a passkey.
6. **Passkeys need no import.** iCloud Keychain passkeys work once the shipped build carries the entitlement. Setup names Google Password Manager passkeys as the ones that do not come across, and says how to replace them.
7. **Shipping builds are signed with the passkey entitlement.** This is the blocker for passkeys and a prerequisite for the work items below to help the tester at all.

## Work items

For the setup step. The welcome flow is being rebuilt separately, so items 2 to 4 land in that flow when it is ready.

1. **Count saved passwords.** Done in this change: `crates/tandem-import/src/logins.rs`, with tests. Run it off the main thread. A browser whose folder macOS blocks returns `NeedsFullDiskAccess`, the same as the bookmarks import.
2. **Passwords step model.** In `crates/tandem-ui-mac/src/model/`, plain data: per browser, the count, its export address, the steps, and a done state the human sets. Unit tested.
3. **Passwords step view.** One row per browser with a count: "Chrome has 156 saved passwords." Steps: open the browser's password settings and export, open Passwords and choose File > Import Passwords, then delete the file. Buttons open Passwords (`/System/Applications/Passwords.app`) and reveal or trash the CSV through `NSWorkspace`. tandem cannot see the Passwords store, so the human marks the step done.
4. **Passkeys note.** One short line in the same step, from decision 6.
5. **Sign the shipping build.** Apply for the Web Browser Public Key Credential entitlement if not already done (ADR 0011, What the human must do). Then make `scripts/release/make-dmg-macos.sh` sign with Developer ID, `--options runtime` and `--timestamp`, and notarize and staple. Without this, items 3 and 4 move passwords but passkeys still fail.
6. **Log the passkey state at setup.** Setup reads `system::entitled()` and, when false, leaves the passkeys line out rather than promise something the build cannot do.

### Later

- Password fill through Apple's iCloud Passwords extension, as in ADR 0011.
- Credential Exchange, if Chrome on the Mac or Google Password Manager gains an export that Apple Passwords accepts. Then setup can hand off to it instead of a CSV.
- A conditional passkey picker for sites where the human has both a password and a passkey.

## Consequences

Easier:

- No new secrets in tandem. The only process that ever sees plaintext is the browser exporting it and the Passwords app importing it, both by the human's hand.
- One guided flow covers every Chromium browser and Firefox.
- The count lets setup skip the step for people with nothing saved, and tell the rest exactly what they have.

Harder:

- The move takes the human three or four steps per browser profile, and a plaintext CSV sits on disk until they delete it.
- Imported passwords still do not fill in tandem. Some people will expect them to.
- Google Password Manager passkeys must be created again, site by site.
- Passkeys depend on Apple granting the entitlement and on a signed, notarized release pipeline we do not have yet.

## Sources

- macOS 27.2 SDK: `AuthenticationServices.framework/Headers/ASAuthorizationWebBrowser*.h`, `ASAuthorizationPasswordProvider.h`, `ASSavePasswordRequest.h`, and `ASCredentialExportManager` and `ASCredentialImportManager` in `AuthenticationServices.swiftmodule`.
- [ASCredentialExportManager](https://developer.apple.com/documentation/authenticationservices/ascredentialexportmanager) and [requestExport(for:)](https://developer.apple.com/documentation/authenticationservices/ascredentialexportmanager/requestexport(for:))
- [Import and export passkeys, WWDC25](https://developer.apple.com/videos/play/wwdc2025/279/)
- [Import bookmarks, history and passwords into Safari on Mac](https://support.apple.com/guide/safari/ibrw1015/mac)
- [Cannot import Chrome passwords and bookmarks to Safari](https://discussions.apple.com/thread/256268154)
- [Manage passkeys in Chrome](https://support.google.com/chrome/answer/13168025)
- [Google Password Manager import and export support](https://www.androidauthority.com/google-password-manager-import-export-support-3673351/)
- [Chromium `components/os_crypt`](https://chromium.googlesource.com/chromium/src/+/HEAD/components/os_crypt/) for the Safe Storage key on macOS.
- ADR 0011 for the passkey API, the entitlement and why password fill is not built.
