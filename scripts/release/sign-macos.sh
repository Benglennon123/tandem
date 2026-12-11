#!/usr/bin/env bash
# Signs a release bundle with a Developer ID and the hardened runtime, ready for
# notarization. See ADR 0023. Each process role gets only the runtime exceptions it
# needs. See ADR 0053.
#
# Signs inside out, as codesign requires: Sparkle's helpers, the frameworks, the CEF
# helpers, tandem-mcp, then the app. Every piece gets a secure timestamp.
#
# Usage: scripts/release/sign-macos.sh <app>
# Needs TANDEM_SIGN_IDENTITY, such as "Developer ID Application: Name (TEAMID)".
# TANDEM_PROVISIONING_PROFILE, a Developer ID provisioning profile for the app's
# bundle ID, is embedded and gives the app its keychain access group, so Chromium's
# key for cookies and saved passwords sits in the Keychain. Without it the app runs
# on Chromium's mock keychain. release-macos.sh refuses a real release without it.
# Saved passwords are a separate switch, TANDEM_PASSWORDS. See ADR 0073.
# TANDEM_PASSKEYS_ENTITLED=1 adds the passkey entitlement, and needs the profile.
set -euo pipefail

app="${1:?usage: scripts/release/sign-macos.sh <app>}"
: "${TANDEM_SIGN_IDENTITY:?set TANDEM_SIGN_IDENTITY to a Developer ID Application identity}"

bundle="apps/tandem-shell/bundle"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

sign() {
  codesign --force --timestamp --options runtime --sign "$TANDEM_SIGN_IDENTITY" "$@"
}

# The main app gets its checked-in entitlements plus allow-jit: code mode runs agents'
# JavaScript in V8 in this process. It loads only our own signed code, so library
# validation stays on. The passkey key is managed: without Apple's grant and the
# profile, macOS refuses to launch an app that claims it, so it comes out unless
# TANDEM_PASSKEYS_ENTITLED=1. See ADR 0011.
app_entitlements="$work/app.entitlements"
cp "$bundle/tandem-shell.entitlements" "$app_entitlements"
/usr/libexec/PlistBuddy -c "Add :com.apple.security.cs.allow-jit bool true" "$app_entitlements"
if [[ "${TANDEM_PASSKEYS_ENTITLED:-}" == 1 ]]; then
  : "${TANDEM_PROVISIONING_PROFILE:?set TANDEM_PROVISIONING_PROFILE to the profile path}"
else
  /usr/libexec/PlistBuddy -c 'Delete :com.apple.developer.web-browser.public-key-credential' \
    "$app_entitlements"
fi

# The keychain access group: the team and the bundle ID. macOS grants it only with
# a profile that names the same app, and refuses to launch an app that claims it
# without one, so it is added only when there is a profile. tandem reads the
# entitlement at launch to choose the Keychain over the mock keychain.
if [[ -n "${TANDEM_PROVISIONING_PROFILE:-}" ]]; then
  # With the group, tandem may keep real passwords. The framework must then carry the
  # password patches as they are in this checkout: without 0013 the key would sit in
  # the login keychain, and without 0012 and 0014 an agent's tab would not be kept apart.
  scripts/release/check-password-patches.sh "$app"
  cp "$TANDEM_PROVISIONING_PROFILE" "$app/Contents/embedded.provisionprofile"
  team="$(sed -n 's/.*(\([A-Z0-9]\{10\}\))$/\1/p' <<<"$TANDEM_SIGN_IDENTITY")"
  [[ -n "$team" ]] || { echo "no team ID at the end of TANDEM_SIGN_IDENTITY" >&2; exit 1; }
  bundle_id="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$app/Contents/Info.plist")"
  /usr/libexec/PlistBuddy \
    -c "Add :com.apple.application-identifier string $team.$bundle_id" \
    -c "Add :com.apple.developer.team-identifier string $team" \
    -c "Add :keychain-access-groups array" \
    -c "Add :keychain-access-groups:0 string $team.$bundle_id" \
    "$app_entitlements"
else
  echo "TANDEM_PROVISIONING_PROFILE is not set. This build uses the mock keychain, so its cookies are not secret." >&2
fi

frameworks="$app/Contents/Frameworks"

# Sparkle's own order, from its documentation. The downloader keeps its entitlements.
sparkle="$frameworks/Sparkle.framework"
if [[ -d "$sparkle" ]]; then
  for xpc in "$sparkle/Versions/B/XPCServices/"*.xpc; do
    [[ -e "$xpc" ]] || continue
    if [[ "$(basename "$xpc")" == Downloader.xpc ]]; then
      sign --preserve-metadata=entitlements "$xpc"
    else
      sign "$xpc"
    fi
  done
  sign "$sparkle/Versions/B/Autoupdate"
  sign "$sparkle/Versions/B/Updater.app"
  sign "$sparkle"
fi

cef="$frameworks/Chromium Embedded Framework.framework"
for lib in "$cef/Libraries/"*.dylib; do
  [[ -e "$lib" ]] && sign "$lib"
done
sign "$cef"
# Starts each helper's sandbox. See ADR 0075.
sign "$frameworks/libtandem_sandbox.dylib"

# CEF looks for these names. Its GPU process runs in the plain helper, and the Widevine
# CDM in a utility process there. Alerts shows notifications and needs no exception.
# A helper this list misses fails the build, rather than ship unsigned.
for helper_app in "$frameworks/"*Helper*.app; do
  case "$(basename "$helper_app")" in
    *"Helper.app" | *"Helper (Plugin).app") sign --entitlements "$bundle/helper.entitlements" "$helper_app" ;;
    *"Helper (Renderer).app" | *"Helper (GPU).app")
      sign --entitlements "$bundle/helper-renderer.entitlements" "$helper_app" ;;
    *"Helper (Alerts).app") sign "$helper_app" ;;
    *) echo "no entitlements chosen for $helper_app. Add it to sign-macos.sh." >&2; exit 1 ;;
  esac
done
sign "$app/Contents/MacOS/tandem-mcp"
sign --entitlements "$app_entitlements" "$app"

codesign --verify --deep --strict "$app"
echo "signed $app" >&2
