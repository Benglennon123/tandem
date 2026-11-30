#!/usr/bin/env bash
# Checks that crates/tandem-workspace-hack matches the dependency tree. It goes stale when a
# dependency or a crate's features change. With --fix, regenerates it instead.
# Installs cargo-hakari on first use. See docs/adr/0038-one-feature-set-per-dependency.md.
set -euo pipefail

if ! cargo hakari --version >/dev/null 2>&1; then
  echo "check-hakari: installing cargo-hakari (once)" >&2
  cargo install cargo-hakari --locked --quiet
fi

if [[ "${1:-}" == "--fix" ]]; then
  cargo hakari generate --quiet
  cargo hakari manage-deps --yes --quiet
  exit 0
fi

if ! cargo hakari generate --diff --quiet >/dev/null || ! cargo hakari manage-deps --dry-run --quiet >/dev/null; then
  echo "check-hakari: crates/tandem-workspace-hack is out of date. Run: just hakari" >&2
  exit 1
fi
cargo hakari verify --quiet
