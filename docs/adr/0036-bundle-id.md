# 0036. The bundle id is com.tandem-browser.tandem

- Status: accepted
- Date: 2026-11-30

## Context

macOS knows an app by its bundle id. Sparkle, Launch Services, the default browser setting and privacy permissions all key on it. Apple grants the passkey entitlement to one App ID, so the id has to be fixed before we apply. Once a release ships it can never change, or every copy out there stops updating.

Until now the id was `com.tandem.shell`, a placeholder on a domain we do not own. The site is now `tandem-browser.com`.

## Decision

- The shipping bundle id is `com.tandem-browser.tandem`. It is reverse DNS on our domain, and the last part names the app, not the crate.
- CEF helpers keep the `<id>.helper` suffixes `scripts/release/bundle-shell-macos.sh` gives them.
- Dev builds use `com.tandem-browser.tandem.dev.<hash>`, one per checkout, as before.
- The `tandem-mcp` bridge opens the app by this id when it runs outside the bundle.

## Consequences

- The App ID, the passkey entitlement request and the provisioning profile all use this id.
- Builds from before the change are a different app to macOS. On the next install it asks again for camera, microphone, location and other permissions, and tandem has to be made the default browser again.
- The profile in `~/Library/Application Support/tandem` is named after the app, not the id, so tabs, history and sign-ins carry over.
