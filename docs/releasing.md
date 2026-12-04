# Releasing

How a release is built and how copies of tandem update themselves. The reasons are in ADR 0023. A human runs every step here: it needs the Apple account and the keychain.

## Before the first public release

Do all of these before anyone outside gets a build. Some can never change once a release ships, because copies already out there would stop updating.

- [x] Choose the final bundle id. It is `com.tandem-browser.tandem`, set in `scripts/release/bundle-shell-macos.sh`. Changing it after a release strands every copy. See ADR 0036.
- [x] Choose the final site domain for `TANDEM_SITE_URL`. It is `https://tandem-browser.com`. The feed URL is baked into every build, so it can't change once a release ships.
- [x] Get a Developer ID Application certificate. It is `Developer ID Application: Silvercan limited (T48MUZ75F3)`.
- [x] Store a notarytool profile. It is `tandem`, under the Account Holder's Apple ID.
- [x] Run `just update-keys` and commit `apps/tandem-shell/sparkle-public-key`. The key was made 2026-12-04.
- [x] Back up the private key somewhere safe, with `generate_keys -x`. Losing it strands every copy. Backed up 2026-12-04.
- [x] Make a signed, notarized build and test it under the hardened runtime in a background run: Chromium, heavy JavaScript pages, code mode, Widevine, downloads, ad blocking and extensions. Done 2026-12-04 with `just release 0.0.0 --try`. See trying a signed build below.
- [x] Open the signed disk image as a download. Gatekeeper showed only its "checked for malicious software" note. Done 2026-12-04.
- [x] Check the signed build by hand: camera, microphone, location and picture in picture. Done 2026-12-04.
- [ ] Check Bluetooth, a USB security key and saving a password to the Passwords app on the signed build.
- [ ] Test passkeys on a signed build once Apple grants the entitlement. See ADR 0011.
- [x] Try a full update on this Mac with `--unsigned` and a local feed. See trying an update below.
- [ ] Create the public repo `Benglennon123/tandem-releases` with only a README, and export `TANDEM_RELEASES_REPO`. See hosting below.
- [x] Protect `main` with the `protect main` ruleset: changes go through a pull request, with no approvals required, and force pushes and deletion are blocked.
- [ ] Run the release benchmark, `just bench-release`, and keep its results and report in `bench/baselines/release/`. It has never been run. Until it has, no cost claim may be published: not on the site, in the README or in a launch post. See `bench/docs/release.md`.
- [x] Decide the open questions in [licenses](licenses.md): adblock-rust under MPL-2.0, FFmpeg under the LGPL, and the codecs in the CEF build. Each release uploads the source of FFmpeg, CEF and adblock-rust.
- [ ] Figure out Widevine. For now releases keep Chromium's CDM download on, as Zen does, with no Google agreement and no VMP, so some DRM fails. Decide whether to keep that, apply to Google for an agreement, or make the download opt in. See Widevine in [licenses](licenses.md).
- [ ] Optional: ask a lawyer whether Chromium's own source must be hosted with each release, or a written offer added. See FFmpeg under LGPL 2.1 in [licenses](licenses.md).
- [x] Set the repo's homepage on GitHub to `https://tandem-browser.com`.
- [ ] Publish the first release with `just publish`. Then set `RELEASES_URL` on Vercel, redeploy, and check that `/appcast.xml`, `/download` and `/updates/tandem-<version>.zip` redirect to files that download.
- [ ] When this repo goes public, work through the list below.

## After the repo goes public

Do these right after the repo turns public. Dependabot alerts and the repo homepage are already on.

- [ ] Turn on private vulnerability reporting in Settings, Security. `SECURITY.md` and `CONTRIBUTING.md` send reports there, and GitHub only allows it on a public repo.
- [ ] Turn on secret scanning with push protection in Settings, Security.
- [ ] Once a CI run on a pull request has passed, make its checks required in the `protect main` ruleset. See required checks below.
- [ ] Move release hosting to this repo, if wanted. See moving hosts below.

## How updates work

A release build checks `<site>/appcast.xml` once a day. When it lists a newer version, the app downloads it in the background and installs it the next time tandem quits. The site redirects the feed and the archives to GitHub Releases, in the repo `RELEASES_URL` names. See hosting below.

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
   export TANDEM_RELEASES_REPO=Benglennon123/tandem-releases
   ```

5. Sign `gh` in with write access to that repo: `gh auth status`.

## Making a release

```sh
just release 0.2.0
```

It needs a clean tree. It builds the release app with Sparkle, signs it, notarizes and staples the disk image, and zips the app as the update. Then it writes deltas from the last three releases and signs `appcast.xml`. Last, it tags the commit `v0.2.0`.

Every archive and the appcast stay in `~/Library/Application Support/tandem-releases`, or `TANDEM_RELEASES_DIR`. Keep that folder. Deltas are made from it.

If the release comes with a claim about cost, run `just bench-release` on the release commit first and quote only the claims its report states. A claim from an older build or another model does not carry over.

Nothing is uploaded yet. Push the tag, then publish:

```sh
git push origin v0.2.0
just publish 0.2.0
```

`just publish` makes a draft release `v0.2.0` in `TANDEM_RELEASES_REPO`, uploads the disk image as `tandem.dmg`, the zip, the new deltas and `appcast.xml`, then publishes it and marks it latest. The feed goes up last, so it never names a file that is not there yet. It refuses an unsigned release, and a release older than the newest in the feed. Run it again after a failure: it uploads only what is missing.

## Open source licenses

Every bundle carries the licenses of what it ships in `Contents/Resources/licenses`, and Settings, Updates opens them. A release fails if a Rust crate's license is not accepted in `about.toml`. `just publish` uploads the source of FFmpeg, CEF and adblock-rust with each release, and needs network for it. See [licenses](licenses.md).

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

Then run it in the background, as `scripts/check/agent-check.py --app <app>` does, and look for `Library Validation failed` or `CODE SIGNING` in `log show` for its processes. The checks that need a person are in the smoke test: passkeys (4), media and picture in picture (5 to 5b), camera and microphone (6), location (7), notifications (8), upload (10), download (12) and print (14). Add the first launch from the disk image as a download, and saving a password to the Passwords app.

## Trying an update on this Mac

`just release 0.2.0 --unsigned` makes an ad hoc signed release without notarizing or tagging. It goes in `target/unsigned-releases`, never among real releases. To check the whole flow on this Mac, with the site's real redirects and a stand-in for GitHub:

1. Make a throwaway update key, so the real one is never needed:

   ```sh
   openssl genpkey -algorithm ed25519 -out /tmp/k.pem
   openssl pkey -in /tmp/k.pem -outform DER | tail -c 32 | base64 > /tmp/update-key
   openssl pkey -in /tmp/k.pem -pubout -outform DER | tail -c 32 | base64 > /tmp/update-key.pub
   ```

2. Build two releases with rising build numbers and the local site baked in, so no `SUFeedURL` override is needed:

   ```sh
   export TANDEM_SITE_URL=http://127.0.0.1:4400 TANDEM_UPDATE_KEY_FILE=/tmp/update-key TANDEM_UPDATE_PUBLIC_KEY_FILE=/tmp/update-key.pub
   TANDEM_BUILD=1000 scripts/release/release-macos.sh 0.1.0 --unsigned
   TANDEM_BUILD=1001 scripts/release/release-macos.sh 0.2.0 --unsigned
   ```

3. Lay the files out as GitHub does, under `<dir>/releases/download/v<version>/`, with the disk image as `tandem.dmg` and the newest `appcast.xml` and deltas in the newest release. Link `<dir>/releases/latest/download` to the newest release's folder. Serve it with `python3 -m http.server 4401 --bind 127.0.0.1 --directory <dir>`.
4. Run the site against it: `RELEASES_URL=http://127.0.0.1:4401/releases pnpm astro dev --port 4400` in `site`.
5. Install 0.1.0 somewhere temporary, not `/Applications`: `ditto -x -k target/unsigned-releases/tandem-0.1.0.zip <tmp>`.
6. Clear `SULastCheckTime` in `com.tandem-browser.tandem` so the check runs on launch. That domain is shared with an installed tandem, so export it first with `defaults export` and put it back after.
7. Launch the copy in the background on a temp profile, as `scripts/dev/launch-test.sh` does. Sparkle checks at once, downloads the delta and waits. Quit it with SIGTERM, and the installer swaps in 0.2.0. Read `CFBundleShortVersionString` from the copy to confirm.

Follow it with `log stream --predicate 'subsystem BEGINSWITH "org.sparkle-project"'`. Between two ad hoc builds Sparkle logs that the code signatures don't match and goes on, because the EdDSA signature holds. A Developer ID release keeps one signature, so it doesn't log this.

Last done on 2026-12-04, with Sparkle 2.10.1. The delta update installed on quit. With the delta removed from the host, Sparkle logged that it fell back to the full archive, and that installed too.

## Hosting

The site is the Vercel project `tandem`, with root directory `site`. It serves `tandem-browser.com` and `www.tandem-browser.com`. DNS is on Cloudflare: an A record for each name to `76.76.21.21`, with the proxy off so Vercel can issue the certificate.

Releases live on GitHub Releases. Each version is its own release, under the tag `v<version>`. Builds only know three site URLs, and the site redirects each one to GitHub:

| Site URL | Redirects to |
| --- | --- |
| `/appcast.xml` | `<RELEASES_URL>/latest/download/appcast.xml` |
| `/download` | `<RELEASES_URL>/latest/download/tandem.dmg` |
| `/updates/tandem-<version>.zip` | `<RELEASES_URL>/download/v<version>/tandem-<version>.zip` |
| `/updates/tandem<build>-<old build>.delta` | `<RELEASES_URL>/latest/download/tandem<build>-<old build>.delta` |

The mapping is `site/src/lib/releases.ts`, tested by `pnpm test` in `site`. Until `RELEASES_URL` is set, `/appcast.xml` and `/download` answer 503 and release builds quietly find nothing.

### Why one release per version

One release holding every file would need no mapping, but it grows forever, has no page per version, and replacing its feed leaves a gap while the new one uploads. One release per version matches the tags `just release` already makes, so this repo can take over without new tags. GitHub's `latest` finds the newest feed and disk image, so nothing changes on Vercel from one release to the next.

An archive's name carries its version, so it goes to its own tag and stays right while a newer release goes up. A delta's name carries build numbers, which the site can't turn into a version without reading the feed. A delta is made by the release it updates to, and only the newest release's deltas are ever offered, so a delta goes to `latest`. If a copy read the feed just before a newer release went up, its delta is gone. Sparkle then gets the full archive instead, which still resolves.

The disk image is uploaded as `tandem.dmg` in every release, so `latest` can find it by one name.

### The two setups

Switching between them is two values. No code changes, and no build changes.

| | While the source is private | Once this repo is public |
| --- | --- | --- |
| `RELEASES_URL` on Vercel, Production | `https://github.com/Benglennon123/tandem-releases/releases` | `https://github.com/Benglennon123/tandem/releases` |
| `TANDEM_RELEASES_REPO` in your shell | `Benglennon123/tandem-releases` | `Benglennon123/tandem` |

The releases repo is public and holds only a README. `just publish` tags its default branch, so it needs that one commit. Its tags never point at source. In this repo `just publish` uses the tag you pushed and never makes one.

After changing `RELEASES_URL` on Vercel, redeploy. Environment changes only reach new deployments.

### Moving hosts

To move from the releases repo to this repo once it is public:

1. Push the newest release's tag here if it is not, then publish that release here: `TANDEM_RELEASES_REPO=Benglennon123/tandem just publish <version>`. Sparkle only ever downloads the newest version, so older releases can stay behind.
2. Set `RELEASES_URL` to `https://github.com/Benglennon123/tandem/releases` and redeploy.
3. Check the three site URLs redirect to this repo, then change `TANDEM_RELEASES_REPO` in your shell.
4. Keep the releases repo. Links people saved still point at it. Archive it on GitHub rather than deleting it.

## Required checks

The `protect main` ruleset asks for a pull request with no approvals, so agents can merge their own. CI runs on every pull request but no check is required yet. Once the repo is public and a CI run on a pull request has passed, add the checks to the ruleset:

```sh
id=$(gh api repos/Benglennon123/tandem/rulesets --jq '.[] | select(.name == "protect main") | .id')
gh api repos/Benglennon123/tandem/rulesets/$id --jq '.rules' \
  | jq '. + [{"type": "required_status_checks", "parameters": {
      "strict_required_status_checks_policy": false,
      "required_status_checks": [
        {"context": "fmt"},
        {"context": "clippy (ubuntu-latest)"}, {"context": "clippy (macos-latest)"},
        {"context": "test (ubuntu-latest)"}, {"context": "test (macos-latest)"}
      ]}}] | {rules: .}' \
  | gh api -X PUT repos/Benglennon123/tandem/rulesets/$id --input -
```

Check the context names against the run first. Matrix jobs report one check per runner.
