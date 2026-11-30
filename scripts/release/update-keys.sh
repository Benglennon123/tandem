#!/usr/bin/env bash
# Makes the key that signs updates, once per project. See ADR 0023.
#
# Sparkle's generate_keys keeps the private key in the login keychain and prints the
# public key. The public key goes in apps/tandem-shell/sparkle-public-key, which is
# safe to commit. Every release bundle carries it, and refuses updates it did not sign.
#
# Run it again on a new Mac after moving the private key with `generate_keys -x` and
# `generate_keys -f`. Never make a second key: builds already out there only trust
# the first.
set -euo pipefail

key_file="apps/tandem-shell/sparkle-public-key"
sparkle_dir="$(scripts/release/sparkle.sh)"
# With a key in the keychain, -p prints it. Without one, generate_keys makes it.
if ! public_key="$("$sparkle_dir/bin/generate_keys" -p 2>/dev/null)"; then
  "$sparkle_dir/bin/generate_keys" >&2
  public_key="$("$sparkle_dir/bin/generate_keys" -p)"
fi
if [[ -s "$key_file" && "$(tr -d '[:space:]' < "$key_file")" != "$public_key" ]]; then
  echo "$key_file holds a different key than this keychain. Import the original with" >&2
  echo "generate_keys -f instead of making a new one." >&2
  exit 1
fi
echo "$public_key" > "$key_file"
echo "$key_file"
