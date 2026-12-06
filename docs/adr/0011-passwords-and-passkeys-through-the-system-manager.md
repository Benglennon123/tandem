# 0011. Passwords and passkeys through the system manager

- Status: proposed
- Date: 2026-11-25

## Context

The human wants sign-in to use Apple's own password manager: iCloud Keychain and the Passwords app. Not a tandem vault, and not a third-party extension.

tandem draws visible tabs with CEF in Alloy style, inside our own `NSView` (ADR 0002, ADR 0004). Chrome's password manager and Chrome's WebAuthn dialogs are not part of that build. CEF has no WebAuthn hook in its C API. Whatever we build, we build ourselves.

Agents share this browser. An agent must never read a stored credential. Filling a login is a human action. An agent that reaches a login calls `request_human`.

We checked what a non-Safari browser can do today. Sources are the macOS 27.2 SDK headers, Apple's documentation, and Chromium's source.

### Passkeys: possible, with an entitlement

AuthenticationServices has a public API made for browsers.

- `ASAuthorizationWebBrowserPublicKeyCredentialManager` (macOS 13.3+). `authorizationStateForPlatformCredentials` returns `Authorized`, `Denied` or `NotDetermined`. `requestAuthorizationForPublicKeyCredentials:` shows the one-time system prompt that lets the browser use the human's passkeys. `platformCredentialsForRelyingParty:completionHandler:` lists passkey names for a site without touching keys.
- `ASPublicKeyCredentialClientData` (macOS 13.5+). The browser supplies `challenge`, `origin`, `topOrigin` and `crossOrigin`. The system builds `clientDataJSON` from them, so the browser, not the page, vouches for the origin.
- `ASAuthorizationPlatformPublicKeyCredentialProvider` takes that client data through the `ASAuthorizationWebBrowserPlatformPublicKeyCredentialProvider` protocol: `createCredentialRegistrationRequestWithClientData:name:userID:` and `createCredentialAssertionRequestWithClientData:` (macOS 13.5+). A `requestStyle` variant for conditional registration needs macOS 15.
- Requests run through `ASAuthorizationController`, which shows the system passkey sheet: Touch ID, the device password, or a phone through hybrid transport. The result carries `rawClientDataJSON`, `rawAttestationObject` or `rawAuthenticatorData`, `signature`, `credentialID`, `userID` and `attachment`. Private keys never leave the keychain.
- Security keys have the same pattern through `ASAuthorizationWebBrowserSecurityKeyPublicKeyCredentialProvider` (macOS 14.4+).
- `isDeviceConfiguredForPasskeys` (macOS 26.2+) says whether the Mac is set up for passkeys at all.

All of this needs the `com.apple.developer.web-browser.public-key-credential` entitlement. It is a managed capability, so Xcode cannot add it by itself:

1. The Account Holder of an Apple Developer Program team applies on the macOS Browsers Passkeys request form at developer.apple.com.
2. Apple checks that the app is a real browser. It must declare the `http` and `https` URL schemes in its `Info.plist`. At launch it must offer a URL field, search or curated bookmarks. Opening a web URL must go straight to that page.
3. Once granted, the capability is enabled on the App ID. The app is signed with a provisioning profile that includes it.

Without a valid profile, a binary that claims a managed entitlement is killed at launch. Without the entitlement, the browser APIs fail with `ASAuthorizationError` 1004.

This is the path Chrome took. Chrome 118 added iCloud Keychain passkeys on macOS 13.5 in `device/fido/mac/icloud_keychain.mm`, using these same classes. Firefox used a private `ASAuthorizationController` override for client data before macOS 13.5. We use only the public API.

### Passwords: no public API for a third-party browser

- `ASAuthorizationPasswordProvider` returns only passwords for the app's own associated domains (`webcredentials:`). A browser cannot claim every site.
- Keychain Services does not help. iCloud Keychain internet passwords sit in the data protection keychain, behind Apple-only access groups. Our process cannot read them, and must not try to work around that.
- `SecRequestSharedWebCredential` is iOS only, deprecated, and also scoped to associated domains.
- The credential provider extension APIs (`ASCredentialProviderViewController`, and the save and generate password requests new in iOS 26.2) are the provider side. They let an app be a password manager. They do not let a browser use one. The save and generate requests are not available on macOS.
- Chrome, Edge and Brave fill iCloud passwords only through Apple's "iCloud Passwords" extension from the Chrome Web Store. It talks over native messaging to a helper that ships with macOS, and only for extension IDs Apple allows. Firefox has no support. Chrome has no native iCloud password fill.

So there is no supported way for tandem to read, list or fill iCloud Keychain passwords today.

### Saving new passwords

There is no public macOS API for a third-party browser to save a password into iCloud Keychain. The Chrome route saves through Apple's extension. Passkeys are different. A passkey made through the browser API above is saved by the system straight into iCloud Keychain.

## Decision

1. **Passkeys through the system UI, now.** tandem routes WebAuthn `navigator.credentials.create` and `get` with `publicKey` to the AuthenticationServices browser API.
   - A small script runs in each frame of a human tab when its V8 context is created, before page scripts. It forwards `publicKey` requests over CEF IPC to the browser process.
   - The browser process takes the origin from the frame's committed URL, never from the page. It checks the RP ID against that origin with the public suffix list. It refuses requests from cross-origin frames for now.
   - The browser process builds `ASPublicKeyCredentialClientData` and runs the request in `ASAuthorizationController`, anchored to the browser window. The result goes back to the page as a `PublicKeyCredential`.
   - The logic lives in a new crate, `tandem-passkeys`. The CEF side lives in `tandem-engine-cef/src/passkeys/`, with small hooks in the renderer handler (`notify.rs`) and the embedded client (`embed/`). The shell wiring is `apps/tandem-shell/src/passkeys.rs`.
2. **Off unless entitled.** At startup the shell reads its own entitlements with `SecTaskCopyValueForEntitlement`. Without the passkey entitlement it does not install the script, and pages see CEF's default behaviour. Setting `TANDEM_PASSKEYS=1` forces the bridge on for development. Requests then fail cleanly with `NotAllowedError`.
3. **Humans only.** Only tabs in the chrome get the script, flagged when the browser is created. Pages agents drive in their own windows never do. Before every request the shell checks the tab: if an agent owns it and is in control, the request fails with `NotAllowedError` and the agent should call `request_human`. A tab the human took over, or one awaiting the human, may sign in. The system sheet needs the human's presence: Touch ID, a password, or a phone. Agents never see key material or the sheet.
   - **Focused page only.** Chromium runs WebAuthn only in a document with focus. The bridge goes around Chromium, so the browser process checks this itself, never trusting the renderer. A request succeeds only from the page in front of its window: the active tab or the focused split pane, the open Glance, or a quick window's page. That window must be visible, not minimized and not covered, and key in the active app. A background tab, a hidden pane or panel, or an unfocused window gets `NotAllowedError`, as in Chromium. A page loading ahead from the command bar (ADR 0054) is refused with `Holdback::Passkey`, and the chrome drops it. The rule is `tandem_ui_mac::model::sign_in_gate::decide`. The Bluetooth ask for a sign-in with a phone or a security key nearby, made when the bridge is off, follows the same rule.
4. **Passwords: not built.** We do not read or write iCloud Keychain passwords, and we do not build our own vault. Login forms work as they do now. The human types or pastes from the Passwords app.
5. **Signing.** `scripts/release/bundle-shell-macos.sh` already declares the `http` and `https` URL schemes. When `TANDEM_SIGN_IDENTITY`, `TANDEM_PROVISIONING_PROFILE` and `TANDEM_PASSKEYS_ENTITLED=1` are set, it embeds the profile and signs with `apps/tandem-shell/bundle/tandem-shell.entitlements`. Otherwise the bundle stays unsigned.

### Later

- **Conditional mediation** (passkeys in autofill). AuthenticationServices offers no browser autofill request on macOS. We could list names with `platformCredentialsForRelyingParty:` and draw our own suggestion menu, then run a modal assertion for the chosen credential. Until then `isConditionalMediationAvailable` resolves to false.
- **Security keys** through the security key browser provider. Requests that ask only for a cross-platform authenticator fail with `NotSupportedError` today.
- **Cross-origin iframes**, once we can read the frame's permissions policy in the browser process.
- **WebAuthn extensions** such as `prf` and `largeBlob`, which the system API supports from macOS 14 and 15.
- **Apple's iCloud Passwords extension.** It is Apple's own, and it is the only route to stored passwords. It needs Chrome extension support in CEF and a native messaging host that allows our browser. Apple controls that allow list. Revisit if Apple opens it or adds a password API for browsers.

## What the human must do

1. Enroll in the Apple Developer Program, if not already, The shipping bundle ID is `com.tandem-browser.tandem`. See ADR 0036.
2. As Account Holder, apply for the Web Browser Public Key Credential entitlement on the macOS Browsers Passkeys request form.
3. Once Apple grants it, enable the capability on the App ID. Create a Developer ID or Apple Development certificate and a provisioning profile that includes it.
4. Build with `TANDEM_SIGN_IDENTITY`, `TANDEM_PROVISIONING_PROFILE` and `TANDEM_PASSKEYS_ENTITLED=1` set.

Until step 2 is approved, the passkey path is built and unit tested but cannot run against iCloud Keychain.

Where it stands: applied for on 2026-12-04, from the App ID's Capability Requests tab, as Silvercan limited. Still Submitted on 2026-12-05. Releases do not wait for it. Passkeys from a phone, by QR code over Bluetooth, work without the entitlement, checked on the signed build on 2026-12-05. Passkeys from the Mac with Touch ID ship in an update once Apple grants it.

## Consequences

Easier:

- Passkeys sync through iCloud Keychain and show up in the Passwords app, the same as in Safari.
- No secrets in tandem. Keys stay in the keychain and the system draws the UI.
- The origin and RP ID checks are plain Rust with unit tests.

Harder:

- Passkeys need a signed, provisioned build. Unsigned dev builds cannot test the real flow.
- We keep a WebAuthn shim in sync with the spec, instead of getting Chromium's for free.
- No password autofill from iCloud Keychain. Humans who rely on it will notice.
- The shim makes plain objects that inherit from `PublicKeyCredential.prototype`, not real instances. Sites that check `instanceof` work. Code that calls a native getter on them directly would not.

## Sources

- SDK headers: `AuthenticationServices.framework/Headers/ASAuthorizationWebBrowser*.h`, `ASPublicKeyCredentialClientData.h`, `ASSavePasswordRequest.h` (macOS 27.2 SDK).
- [ASAuthorizationWebBrowserPublicKeyCredentialManager](https://developer.apple.com/documentation/authenticationservices/asauthorizationwebbrowserpublickeycredentialmanager)
- [com.apple.developer.web-browser.public-key-credential](https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.developer.web-browser.public-key-credential)
- [Chrome now supports passkeys on iCloud Keychain on macOS](https://developer.chrome.com/blog/passkeys-on-icloud-keychain)
- [Chromium `device/fido/mac/icloud_keychain.mm`](https://chromium.googlesource.com/chromium/src/+/HEAD/device/fido/mac/icloud_keychain.mm)
- [iCloud Passwords for Chrome](https://chromewebstore.google.com/detail/icloud-passwords/pejdijmoenmkgeppbflobdenhhabjlaj) and [Using iCloud Passwords with third-party browsers](https://discussions.apple.com/docs/DOC-250007756)
- [Firefox `MacOSWebAuthnService.mm`](https://searchfox.org/mozilla-central/source/dom/webauthn/MacOSWebAuthnService.mm)
