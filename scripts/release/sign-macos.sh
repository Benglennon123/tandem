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
# TANDEM_PASSKEYS_ENTITLED=1 adds the passkey entitlement and the provisioning profile.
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
  cp "$TANDEM_PROVISIONING_PROFILE" "$app/Contents/embedded.provisionprofile"
else
  /usr/libexec/PlistBuddy -c 'Delete :com.apple.developer.web-browser.public-key-credential' \
    "$app_entitlements"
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
