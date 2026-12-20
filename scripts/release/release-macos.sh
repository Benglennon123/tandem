#!/usr/bin/env bash
# Builds a release: a signed, notarized disk image for first installs, an update
# archive, deltas from earlier versions, and a signed appcast.
#
# It stops before anything leaves this Mac. The last lines print the command that
# publishes it, scripts/release/publish-macos.sh.
#
# Usage: scripts/release/release-macos.sh <version> [--unsigned | --try]
#   version     such as 0.2.0. Tags the commit v<version>.
#   --unsigned  ad hoc signing, no notarization and no tag. For trying updates on
#               this Mac only. Another Mac refuses the result. Kept apart from real
#               releases, in target/unsigned-releases unless TANDEM_RELEASES_DIR is set.
#   --try       signed, notarized and stapled like a release, but no tag, no update
#               archive and no appcast, and the tree may be dirty. For testing the
#               signed build under the hardened runtime. Use version 0.0.0.
#
# Needs:
#   TANDEM_SITE_URL         the site that serves /appcast.xml and /updates/<file>
#   TANDEM_SIGN_IDENTITY    "Developer ID Application: Name (TEAMID)"
#   TANDEM_NOTARY_PROFILE   a notarytool keychain profile. See releasing.md in the private tandem-notes repo.
#   TANDEM_RELEASES_DIR     where every release's archive is kept, for deltas. Optional.
#   TANDEM_UPDATE_KEY_FILE  a private EdDSA key file to sign with instead of the
#                           keychain's. Optional, for trying updates with a throwaway key.
#   TANDEM_TELEMETRY_KEY    the PostHog project key. A real release refuses to build
#                           without it, since a release that sends nothing tells us
#                           nothing. See docs/telemetry.md.
#   TANDEM_FEEDBACK_SURVEY  the PostHog survey Send feedback answers. Without it the
#                           release builds, but its feedback form says it can't send.
#   TANDEM_WORKOS_CLIENT_ID the production WorkOS client the tandem account signs in
#                           with. A real release refuses to build without it, or with
#                           the staging client.
#   TANDEM_PROVISIONING_PROFILE  the Developer ID provisioning profile for tandem's
#                           bundle ID. A real release refuses to build without it, since
#                           the app would encrypt cookies with a constant in Chromium's
#                           public source. Optional with --try.
#   docs/release-notes/<version>.md  the release notes, committed and no longer a
#                           draft. A real release refuses to build without them. Draft
#                           them with `just release-notes <version>`. See
#                           docs/release-notes/README.md.
set -euo pipefail

version="${1:?usage: scripts/release/release-macos.sh <version> [--unsigned | --try]}"
unsigned=0
try=0
case "${2:-}" in
  "") ;;
  --unsigned) unsigned=1 ;;
  --try) try=1 ;;
  *) echo "unknown option ${2}. Use --unsigned or --try." >&2; exit 1 ;;
esac
if [[ ! "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  echo "use a version such as 0.2.0" >&2
  exit 1
fi
: "${TANDEM_SITE_URL:?set TANDEM_SITE_URL to the site, such as https://example.com}"
if [[ "$unsigned" == 0 ]]; then
  : "${TANDEM_SIGN_IDENTITY:?set TANDEM_SIGN_IDENTITY to a Developer ID Application identity}"
  : "${TANDEM_NOTARY_PROFILE:?set TANDEM_NOTARY_PROFILE to a notarytool keychain profile}"
  if [[ "$try" == 0 && -n "$(git status --porcelain)" ]]; then
    echo "commit or set aside your changes first. A release builds one commit." >&2
    exit 1
  fi
  if [[ "$try" == 0 ]] && git rev-parse -q --verify "refs/tags/v$version" >/dev/null; then
    echo "v$version is already tagged" >&2
    exit 1
  fi
fi

notes="docs/release-notes/$version.md"

# A build on the test key would keep the human's cookies under an item no release
# reads. Only a --try, for password-key-check.py --icloud, may.
if [[ -n "${TANDEM_KEY_TEST:-}" && "$try" == 0 ]]; then
  echo "TANDEM_KEY_TEST is set. Only a --try build may use the test key." >&2
  exit 1
fi

# Only a real release counts as one in telemetry. --try and --unsigned builds say dev.
if [[ "$unsigned" == 0 && "$try" == 0 ]]; then
  : "${TANDEM_TELEMETRY_KEY:?set TANDEM_TELEMETRY_KEY to the PostHog project key. See docs/telemetry.md.}"
  : "${TANDEM_WORKOS_CLIENT_ID:?set TANDEM_WORKOS_CLIENT_ID to the production WorkOS client.}"
  staging_client="$(sed -n 's/^pub const STAGING_CLIENT_ID: &str = "\(.*\)";$/\1/p' crates/tandem-account/src/config.rs)"
  if [[ -z "$staging_client" || "$TANDEM_WORKOS_CLIENT_ID" == "$staging_client" ]]; then
    echo "TANDEM_WORKOS_CLIENT_ID is the staging client. A release signs in with production." >&2
    exit 1
  fi
  : "${TANDEM_PROVISIONING_PROFILE:?set TANDEM_PROVISIONING_PROFILE to the Developer ID provisioning profile. Without it the app encrypts cookies with a constant in the public Chromium source.}"
  # The notes go into the appcast, so Sparkle's update window shows them, and onto the
  # GitHub release. An --unsigned try borrows them only if they exist.
  if [[ ! -s "$notes" ]]; then
    echo "no release notes in $notes. Draft them with: just release-notes $version" >&2
    exit 1
  fi
  if grep -q '<!-- draft:' "$notes"; then
    echo "$notes is still a draft. Rewrite it and delete its first line." >&2
    exit 1
  fi
  export TANDEM_TELEMETRY_CHANNEL=release
else
  export TANDEM_TELEMETRY_CHANNEL=dev
fi

# A wrong profile fails here, not after the build or as an app macOS won't launch.
if [[ "$unsigned" == 0 && -n "${TANDEM_PROVISIONING_PROFILE:-}" ]]; then
  scripts/release/check-keychain-signing.sh "$TANDEM_PROVISIONING_PROFILE"
fi

# An unsigned try never lands among real releases, so it can't reach their appcast.
default_releases="$HOME/Library/Application Support/tandem-releases"
if [[ "$unsigned" == 1 ]]; then
  default_releases="target/unsigned-releases"
fi
releases="${TANDEM_RELEASES_DIR:-$default_releases}"
out="target/release-$version"
rm -rf "$out"
mkdir -p "$out" "$releases"

sign=1
if [[ "$unsigned" == 1 ]]; then
  sign=0
fi
# A try build embeds Sparkle when the update key exists, so its signing is tested too.
updates=1
if [[ "$try" == 1 && ! -s apps/tandem-shell/sparkle-public-key ]]; then
  echo "no update key yet, so this try build has no Sparkle. Run just update-keys first to test it." >&2
  updates=0
fi
# Releases ship our CEF build, which plays H.264 and AAC through macOS's VideoToolbox
# and AudioToolbox and has no FFmpeg H.264 or AAC decoder and no OpenH264. See
# Refuse any other build, such as the
# official download or an older build of ours with FFmpeg's decoders.
cef_root="${CEF_CODECS_INSTALL:-$HOME/.local/share/cef-codecs}"
cef_version="$(awk '/^name = "cef-dll-sys"$/ { getline; sub(/.*\+/, ""); sub(/"$/, ""); print; exit }' Cargo.lock)"
marker="$cef_root/$cef_version/cef_macos_aarch64/tandem-codecs.txt"
if [[ ! -s "$marker" ]] || ! grep -q 'ffmpeg_branding=Chromium' "$marker" \
  || ! grep -q 'media_use_openh264=false' "$marker" \
  || grep -q 'development build' "$marker"; then
  echo "no CEF $cef_version build in $cef_root that decodes H.264 and AAC through macOS." >&2
  echo "run just build-cef-codecs (docs/cef-codecs.md). A release never ships FFmpeg's" >&2
  echo "H.264 or AAC decoders." >&2
  exit 1
fi
# A real release carries every patch in this checkout. 0.2.6 shipped a CEF built
# before patches 0017 to 0020, so its Bluetooth fix never reached anyone.
if [[ "$unsigned" == 0 && "$try" == 0 ]]; then
  scripts/release/check-cef-patches.sh "$cef_root/$cef_version/cef_macos_aarch64"
fi
dmg="$(CEF_PATH="$cef_root" TANDEM_VERSION="$version" TANDEM_UPDATES="$updates" TANDEM_RELEASE_SIGN="$sign" \
  scripts/release/make-dmg-macos.sh "$out")"
app="$out/dmg-app/tandem-shell.app"

# The signed app itself must hold the keychain access group and the profile, or it runs
# on Chromium's mock keychain. Only a --try without a profile may.
if [[ "$unsigned" == 0 ]] && [[ "$try" == 0 || -n "${TANDEM_PROVISIONING_PROFILE:-}" ]]; then
  scripts/release/check-keychain-signing.sh "$app"
fi

# Every process that handles web content must be sandboxed, as signed and running. It
# launches the app hidden on a temp profile for about 15 seconds.
scripts/check/sandbox-check.py --app "$app" >&2

if [[ "$unsigned" == 0 ]]; then
  # The image is signed too, so Gatekeeper checks it as a whole before it mounts.
  codesign --force --timestamp --sign "$TANDEM_SIGN_IDENTITY" "$dmg"
  # The image's ticket covers the app inside, so both can be stapled from one submission.
  echo "notarizing $dmg. This takes a few minutes." >&2
  xcrun notarytool submit "$dmg" --keychain-profile "$TANDEM_NOTARY_PROFILE" --wait
  xcrun stapler staple "$dmg"
  xcrun stapler staple "$app"
fi

if [[ "$try" == 1 ]]; then
  cp "$dmg" "$out/tandem-$version.dmg"
  echo "try build ready: $app and $out/tandem-$version.dmg. Nothing was tagged or kept for updates." >&2
  echo "$app"
  exit 0
fi

# The update archive holds tandem.app, the name the image installs, so Sparkle swaps
# it in place. ditto keeps the symlinks and signatures inside the frameworks.
stage="$out/stage"
mkdir -p "$stage"
ditto "$app" "$stage/tandem.app"
archive="$releases/tandem-$version.zip"
rm -f "$archive"
ditto -c -k --sequesterRsrc --keepParent "$stage/tandem.app" "$archive"
rm -rf "$stage"

# Release notes sit beside the archive under the same name, so generate_appcast embeds
# them in this version's entry as Markdown. Older entries keep their own.
release_notes="$releases/tandem-$version.md"
rm -f "$release_notes"
if [[ -s "$notes" ]]; then
  cp "$notes" "$release_notes"
fi

# Writes appcast.xml and deltas from the last few archives. It signs each entry with
# the private key `just update-keys` put in the login keychain.
sparkle_dir="$(scripts/release/sparkle.sh)"
key_args=()
if [[ -n "${TANDEM_UPDATE_KEY_FILE:-}" ]]; then
  key_args=(--ed-key-file "$TANDEM_UPDATE_KEY_FILE")
fi
"$sparkle_dir/bin/generate_appcast" ${key_args[@]+"${key_args[@]}"} \
  --download-url-prefix "${TANDEM_SITE_URL%/}/updates/" \
  --maximum-deltas 3 \
  --embed-release-notes \
  "$releases"

if [[ "$unsigned" == 0 ]]; then
  git tag -a "v$version" -m "tandem $version"
fi

cp "$dmg" "$out/tandem-$version.dmg"
echo "release $version is ready in $releases and $out" >&2
if [[ "$unsigned" == 0 ]]; then
  echo "nothing is uploaded yet. Push the tag, then publish it on GitHub Releases:" >&2
  echo "  git push origin v$version" >&2
  echo "  just publish $version" >&2
fi
echo "$releases/appcast.xml"
