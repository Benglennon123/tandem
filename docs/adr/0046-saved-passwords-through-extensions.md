# 0046. Saved passwords through extensions

- Status: proposed. A draft for the human to decide on.
- Date: 2026-12-02

Builds on [0011](0011-passwords-and-passkeys-through-the-system-manager.md) and [0019](0019-chrome-logins-move-to-passwords-during-setup.md). Would replace decision 4 of 0011. Depends on the Chrome extensions work running in its own thread.

## Context

Filling saved passwords is the second gap developers notice (`docs/market.md`). Every login today means copying from the Passwords app.

We checked again in December 2026 what a third-party Mac browser can use. Sources are at the end.

- **No password API for browsers.** The `ASAuthorizationWebBrowser*` classes cover passkeys and security keys only. `ASAuthorizationPasswordProvider` returns only credentials for the app's own associated domains. The credential provider APIs are the password manager's side, not the browser's.
- **Apple's iCloud Passwords extension** is how Chrome, Edge, Brave and Arc fill from Passwords. Since macOS 15.1 its native helper talks only to browsers listed in `quirks/web-browser-extension-distribution-information.json` in Apple's `password-manager-resources` repo. Each entry pins a bundle ID, a code signing ID and a Team ID. A browser gets listed by a pull request, as Tor Browser and Mullvad did. The browser also needs Chrome extensions and native messaging.
- **Other password managers** fill through their own Chrome extensions: 1Password, Bitwarden, Dashlane, Proton Pass. Without the extension, 1Password's Universal Autofill (Cmd+\) uses Accessibility, often cannot tell which site a Chromium browser shows, and falls back to search. Bitwarden has no autotype on the Mac.
- **System AutoFill in native fields** offers "Passwords…" in a native `NSSecureTextField`, but nothing tells it which web site the field is for. The human would search for the login and check the site by eye.
- **Our own store.** tandem could find login forms itself, fill them and keep saved logins in the macOS keychain, as Firefox and Zen keep their own store. It is the most work, and it puts logins somewhere other than the human's password manager.

Zen fills passwords with Firefox's own password manager and reaches 1Password and Bitwarden through add-ons. It does not reach Apple Passwords. Chrome has its own store and uses extensions for everything else, Apple's included.

tandem is getting Chrome extensions. With them, the extension route covers every password manager, Apple's included, with no password code of our own.

## Decision

1. **Password managers fill through their extensions.** 1Password, Bitwarden and the rest work once their Chrome extension installs and runs in the human's tabs. tandem builds no password store, no form detection and no fill card of its own.
2. **Apple Passwords through Apple's iCloud Passwords extension.** This needs two things beyond extensions:
   - **Native messaging.** Chromium looks for host manifests in the browser's own folder. Apple's helper writes its manifest only for browsers it knows. tandem points Chromium at the right folder, and, if needed, writes the manifest for Apple's host itself at launch, pointing at the helper that ships with macOS. The extensions thread decides where that lives.
   - **Apple's allow list.** A pull request to `apple/password-manager-resources` adds tandem: bundle ID `com.tandem-browser.tandem` (ADR 0036), its code signing ID and our Team ID. Only Developer ID builds match (ADR 0023). Dev builds and ad hoc builds never do, so the iCloud extension says it cannot connect there. Not yet: we ask once extensions and native messaging work in a release, and people ask for Apple Passwords. Until then, 1Password, Bitwarden and the rest cover it.
3. **No tandem password store, for now.** ADR 0011's "no vault" holds. If extensions slip, or Apple later turns down the pull request, we revisit our own fill with the system "Passwords…" picker. The research for that is above.
4. **The site tells the truth until it works.** "Not yet" stays on the site until a release build fills from 1Password and from Passwords.

### Security

Extensions bring a new risk: a password manager can fill a field in a tab an agent is driving, and the agent can then read it. `tandem.evaluate` runs in the page's own world, and an agent's click can press a fill button that an extension draws in the page.

- **Agents never trigger a fill.** In a tab an agent controls (`Control::Agent`), and in pages agents drive in their own windows, password manager extensions do not run. The simplest form: extensions run only in tabs the human controls. If the extensions design keeps them in agent tabs for other reasons, then at least a list of known password manager extension IDs is kept out.
- **Extension frames are not the agent's to touch.** `tandem.snapshot` leaves out frames and nodes from `chrome-extension://` origins, so an agent never sees or clicks a password manager's inline menu. Clicks the agent aims at them are refused.
- **A filled field is a secret in the page.** Each time an agent gains control of a tab the human had, the page's password fields are emptied before the agent's next call: when it takes a human tab (ADR 0028), and when the human hands a tab back after a sign-in or a takeover. `Page::clear_secrets` does it, in the page, its shadow roots and every frame (`tandem-engine-cef/src/agent/secrets.rs`). The broker calls it once (`tandem-broker/src/secrets.rs`). If it fails, the agent's scripts are refused until a later call clears the page. Other calls go ahead, since they never show a password's value. The trail and replay already treat password fields as secret (`tandem-broker/src/trail/refs.rs`). Done.
- **Snapshots.** Chromium reports a password field's value as one bullet per character. `tandem.snapshot` leaves such a value out, so it never says even how long a password is. A unit test in `agent/snapshot` pins this. Done.
- **Never logged.** Native messaging traffic and extension messages are never in `tracing` fields, crash reports or the replay. Log that a host connected, never what it sent.
- **Telemetry.** At most whether a password manager extension is installed, by a fixed short list of names, with no site. It gets a row in `docs/telemetry.md` before it is sent, as the rules there say.

## Work items

For the extensions thread, or after it lands:

1. Keep password manager extensions out of agent tabs, as in Security.
2. Leave `chrome-extension://` frames out of snapshots and refuse agent clicks into them. Unit tests.
3. Done: password fields cleared when an agent gains control, and the snapshot value test.
4. Native messaging, with the iCloud Passwords host manifest found or written.
5. Check by hand, in a Developer ID build: 1Password and Bitwarden fill and save. The iCloud Passwords extension connects once listed.
6. Later, not now: open the pull request to `apple/password-manager-resources`. The human does this, since it names the team.
7. Add a fill to `docs/smoke-test.md`, and update the site and `docs/market.md` when a release fills.

## Consequences

Easier:

- Every password manager works the way it does in Chrome, matched to the site, with saving built in.
- tandem never stores a password, and only the human's chosen manager sees one.

Harder:

- Apple Passwords depends on Apple accepting tandem into its list, and works only in signed release builds.
- Extensions in a browser shared with agents need new guards, listed above. A password manager's inline menu is a button an agent could otherwise press.
- Until extensions ship, nothing fills.

## Sources

- [AuthenticationServices: ASAuthorizationWebBrowserPublicKeyCredentialManager](https://developer.apple.com/documentation/authenticationservices/asauthorizationwebbrowserpublickeycredentialmanager)
- [Apple password-manager-resources, browser allow list](https://github.com/apple/password-manager-resources/blob/main/quirks/web-browser-extension-distribution-information.json), and [Tor Browser's request to be listed](https://gitlab.torproject.org/tpo/applications/tor-browser/-/issues/43916)
- [iCloud Passwords for Chrome](https://chromewebstore.google.com/detail/icloud-passwords/pejdijmoenmkgeppbflobdenhhabjlaj)
- [WWDC20: AutoFill everywhere](https://developer.apple.com/videos/play/wwdc2020/10115/), and Apple developer forum threads [769017](https://developer.apple.com/forums/thread/769017) and [809587](https://developer.apple.com/forums/thread/809587)
- [TN3137: On Mac keychain APIs and implementations](https://developer.apple.com/documentation/technotes/tn3137-on-mac-keychains)
- [1Password Universal Autofill](https://support.1password.com/mac-universal-autofill/) and [its Chromium thread](https://www.1password.community/discussions/1password/universal-autofill-and-quick-access-arent-working-in-chromium-browsers-like-chro/154560)
- [Bitwarden autotype request](https://community.bitwarden.com/t/auto-type-for-windows-and-macos-desktop-apps/93873)
