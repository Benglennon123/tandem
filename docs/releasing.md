# Releasing

How a release is built and how copies of tandem update themselves. The reasons are in ADR 0023. A human runs every step here: it needs the Apple account and the keychain.

## Before the first public release

Do all of these before anyone outside gets a build. Some can never change once a release ships, because copies already out there would stop updating.

- [x] Choose the final bundle id. It is `com.tandem-browser.tandem`, set in `scripts/release/bundle-shell-macos.sh`. Changing it after a release strands every copy. See ADR 0036.
- [x] Choose the final site domain for `TANDEM_SITE_URL`. It is `https://tandem-browser.com`. The feed URL is baked into every build, so it can't change once a release ships.
- [x] Get a Developer ID Application certificate. It is `Developer ID Application: Silvercan limited (T48MUZ75F3)`.
- [x] Store a notarytool profile. It is `tandem`, under the Account Holder's Apple ID.
- [ ] Run `just update-keys`, commit `apps/tandem-shell/sparkle-public-key`, and back up the private key somewhere safe. Losing it strands every copy.
- [x] Make a signed, notarized build and test it under the hardened runtime in a background run: Chromium, heavy JavaScript pages, code mode, Widevine, downloads, ad blocking and extensions. Done 2026-12-04 with `just release 0.0.0 --try`. See trying a signed build below.
- [ ] Check the signed build by hand: camera, microphone, location, Bluetooth, passwords, picture in picture and the first launch from the disk image. See trying a signed build below.
- [ ] Test passkeys on a signed build once Apple grants the entitlement. See ADR 0011.
- [ ] Try a full update on this Mac with `--unsigned` and a local feed. See trying an update below.
- [ ] Make the repo public, then set up hosting. See hosting below.
- [ ] Turn on private vulnerability reporting in the repo's Settings, Security. `CONTRIBUTING.md` sends security reports there, and GitHub only allows it once the repo is public.
- [ ] Run the release benchmark, `just bench-release`, and keep its results and report in `bench/baselines/release/`. It has never been run. Until it has, no cost claim may be published: not on the site, in the README or in a launch post. See `bench/docs/release.md`.
- [ ] Set the repo's homepage on GitHub to `https://tandem-browser.com`.
- [ ] Set `UPDATES_BASE_URL` and `DOWNLOAD_URL` on Vercel, and check `/appcast.xml` answers with the feed.

## How updates work

A release build checks `<site>/appcast.xml` once a day. When it lists a newer version, the app downloads it in the background and installs it the next time tandem quits. The site redirects the feed and the archives to `UPDATES_BASE_URL`, wherever releases are hosted.

Dev builds never update. Settings, Updates says so, and Check for updates is hidden.

## One time setup

1. Join the Apple Developer Program and create a Developer ID Application certificate. Only the Account Holder can. If Xcode refuses, make a signing request on the Mac and upload it under Certificates on developer.apple.com.
2. Store a notarytool profile in the keychain:

   ```sh
   xcrun notarytool store-credentials tandem --apple-id <you> --team-id <team>
   ```

3. Make the update signing key and commit the public half:

   ```sh
   just update-keys
   git add apps/tandem-shell/sparkle-public-key
   ```

   The private key stays in the login keychain. Back it up with `generate_keys -x <file>` from `$(scripts/release/sparkle.sh)/bin`. If it is lost, every copy out there stops updating.

4. Export these in your shell, for example in `~/.zshrc`:

   ```sh
   export TANDEM_SITE_URL=https://tandem-browser.com
   export TANDEM_SIGN_IDENTITY="Developer ID Application: <Name> (<TEAM>)"
   export TANDEM_NOTARY_PROFILE=tandem
   ```

## Making a release

```sh
just release 0.2.0
```

It needs a clean tree. It builds the release app with Sparkle, signs it, notarizes and staples the disk image, and zips the app as the update. Then it writes deltas from the last three releases and signs `appcast.xml`. Last, it tags the commit `v0.2.0`.

Every archive and the appcast stay in `~/Library/Application Support/tandem-releases`, or `TANDEM_RELEASES_DIR`. Keep that folder. Deltas are made from it.

If the release comes with a claim about cost, run `just bench-release` on the release commit first and quote only the claims its report states. A claim from an older build or another model does not carry over.

Nothing is uploaded. The script prints what to upload: the disk image, the new zip, any new `.delta` files and `appcast.xml`. Then push the tag.

## Download size

The disk image is about 123 MB, nearly all of it Chromium. Two things keep it there. The image is LZMA compressed (`ULMO`), a quarter smaller than zlib. The app ships only CEF's `en.lproj`, which saves about 10 MB, so Chromium's own text is in English. Pages still see the languages set in macOS, from `tandem-engine-cef/src/languages.rs`. When tandem gets another language, keep its `.lproj` in `scripts/release/bundle-shell-macos.sh`.

`tandem-shell` keeps its symbols, because crash reports name frames from them. Link-time optimization saved about 1 MB of the image, so the release profile does without it.

## Trying a signed build

`just release 0.0.0 --try` makes a build signed, notarized and stapled exactly as a release is, without a tag, an update archive or an appcast. The tree may be dirty. It embeds Sparkle once the update key exists. Use it to test the hardened runtime after a change to signing, the entitlements or CEF. Each process gets only the runtime exceptions it needs. See ADR 0053.

Check the result, `target/release-0.0.0/dmg-app/tandem-shell.app`:

```sh
codesign --verify --deep --strict --verbose=2 <app>
spctl -a -vvv -t exec <app>        # accepted, source=Notarized Developer ID
xcrun stapler validate <app>
codesign -d --entitlements - <app> # and each helper under Contents/Frameworks
just media-test --app <app> --suite all
```

Then run it in the background, as `scripts/check/agent-check.py --app <app>` does, and look for `Library Validation failed` or `CODE SIGNING` in `log show` for its processes. The checks that need a person are in the smoke test: passkeys (4), media and picture in picture (5 to 5b), camera and microphone (6), location (7), notifications (8), upload (10), download (12) and print (14). Add the first launch from the disk image, and saving a password to the Passwords app.

## Trying an update on this Mac

`just release 0.2.0 --unsigned` makes an ad hoc signed release without notarizing or tagging. To check the flow end to end without a host:

1. Install an older unsigned release into `/Applications`.
2. Point it at the local feed: `defaults write com.tandem-browser.tandem SUFeedURL "file://$HOME/Library/Application%20Support/tandem-releases/appcast.xml"`.
3. Open tandem and choose Check for updates in the tandem menu.
4. Remove the override afterwards: `defaults delete com.tandem-browser.tandem SUFeedURL`.

The appcast's download links still point at the site, so a local test of the download step also needs the archives served there.

## Hosting

The site is the Vercel project `tandem`, with root directory `site`. It serves `tandem-browser.com` and `www.tandem-browser.com`. DNS is on Cloudflare: an A record for each name to `76.76.21.21`, with the proxy off so Vercel can issue the certificate.

Waits for the repo to go public. Then the plan is GitHub Releases, with `UPDATES_BASE_URL` and `DOWNLOAD_URL` set on Vercel. GitHub puts each release's files under its own tag, so `/updates/<file>` will need to map a file to its tag, or every release's files go on one release. Until then `UPDATES_BASE_URL` stays empty, `/appcast.xml` answers 503 and release builds quietly find nothing.
