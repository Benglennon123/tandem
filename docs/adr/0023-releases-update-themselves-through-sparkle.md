# 0023. Releases update themselves through Sparkle

- Status: accepted
- Date: 2026-11-28

## Context

ADR 0016 made a disk image you can hand to another Mac. Nothing told that copy when a new version came out, so the only way to update was to come back to the site and download again. Most people never would.

macOS apps outside the App Store solve this with a feed the app checks and an archive it swaps in. Sparkle does this for native apps. Electron apps such as T3 Code use Squirrel.Mac, which works the same way. Both refuse an update whose signature does not match the installed app.

The repo is private for now and will be public later. A private GitHub release cannot be downloaded without a token, and an app must never carry one.

## Decision

- Release builds embed Sparkle 2, pinned by version and hash in `scripts/release/sparkle.sh`. `TANDEM_UPDATES=1` adds the framework and writes the feed URL and public key into `Info.plist`. Dev builds have neither.
- `crates/tandem-ui-mac/src/mac/updater.rs` loads Sparkle at run time through objc2, not at link time. A build without it logs that updates are off and hides Check for updates. Tests never need the framework.
- With automatic updates on, Sparkle checks every hour (`SUScheduledCheckInterval`, its shortest; once a day until 2026-12-12, which left a release unseen for half a day), downloads in the background and installs on quit. It never restarts tandem by itself, so an agent mid task is never cut off. The human can turn this off in Settings, Updates, and still check by hand from the app menu. The setting lives in `tandem-settings` as `updates.automatic`.
- Updates are signed with an EdDSA key. `just update-keys` makes it once. The private key stays in the login keychain. The public key is committed in `apps/tandem-shell/sparkle-public-key`.
- Releases are signed with a Developer ID and the hardened runtime, then notarized. `scripts/release/sign-macos.sh` signs inside out, with the runtime exceptions each process needs, set out in ADR 0053. A stable signature also keeps camera, microphone and keychain grants across updates, which an ad hoc signature would lose every time.
- `CFBundleVersion` is the commit count, so it rises with every release. `CFBundleShortVersionString` is the version people see. A release tags its commit `v<version>`.
- The app checks `<site>/appcast.xml` and downloads from `<site>/updates/<file>`. Both routes redirect to GitHub Releases, in the repo `RELEASES_URL` names, one release per version. Hosting can move without a new app. `site/src/lib/releases.ts` holds the mapping. Each check counts as an anonymous `update_check` in PostHog, by version.
- `just release <version>` builds, signs, notarizes, staples, zips the update, writes deltas and signs the appcast. It stops before uploading. Archives are kept in `TANDEM_RELEASES_DIR`, so each release can make deltas from the last three.

## Consequences

Easier:

- Someone who downloads tandem once stays current without coming back.
- Most updates are a small delta, not the whole CEF bundle.
- Install counts by version show up in PostHog.

Harder:

- Releasing needs the Apple Developer account, a notarytool profile and the signing key on the Mac that releases.
- Losing the private key means every copy already out there stops updating. It has to be backed up.
- The bundle id and the feed URL are fixed once a release ships. Changing either strands those copies.
- A private repo's releases can't be downloaded without a token, so the first release waits for this repo to go public. Until `RELEASES_URL` is set, checks get a 503, which Sparkle treats as a quiet failure.
- The hardened runtime with CEF needs testing on a real build before the first public release.
