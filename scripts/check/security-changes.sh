#!/usr/bin/env bash
# Which security checks a run needs, written to $GITHUB_OUTPUT for the security workflow.
# A pull request or push needs a check only when the files it reads change. The nightly and
# manual runs need them all. A change to the workflow or this script needs them all too.
set -euo pipefail

out="${GITHUB_OUTPUT:-/dev/stdout}"

all() {
  printf 'rust=true\nsite=true\nworkflows=true\n' >>"$out"
  exit 0
}

case "$EVENT" in
  pull_request) base="$PR_BASE" ;;
  push) base="$PUSH_BEFORE" ;;
  *) all ;;
esac

# A first push or a base the clone lacks: check everything.
if [ -z "$base" ] || ! git cat-file -e "$base^{commit}" 2>/dev/null; then
  all
fi

changed="$(git diff --name-only "$base" HEAD)"
has() { grep -qE "$1" <<<"$changed" && echo true || echo false; }

if [ "$(has '^(\.github/workflows/security\.yml|scripts/check/security-changes\.sh)$')" = true ]; then
  all
fi

{
  echo "rust=$(has '(^|/)Cargo\.(toml|lock)$|^deny\.toml$|^scripts/check/chromium-fresh\.sh$')"
  echo "site=$(has '^site/(package\.json|pnpm-lock\.yaml|pnpm-workspace\.yaml)$')"
  echo "workflows=$(has '^\.github/workflows/')"
} >>"$out"
