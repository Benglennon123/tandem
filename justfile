# Where cef-dll-sys downloads and finds the CEF binary distribution.
export CEF_PATH := env_var_or_default("CEF_PATH", env_var("HOME") / ".local/share/cef")

# List recipes.
default:
    @just --list

# Format all code.
fmt:
    cargo fmt --all

# Check formatting without writing.
fmt-check:
    cargo fmt --all -- --check

# Type-check the workspace.
check:
    cargo check --workspace --all-targets

# Clippy with warnings as errors.
lint:
    cargo clippy --workspace --all-targets -- -D warnings

# Run all tests.
test:
    cargo test --workspace

# Check the light engine with V8 enabled. Downloads a prebuilt V8 on first run.
check-v8:
    cargo clippy -p tandem-engine-lite --features v8 --all-targets -- -D warnings

# Fail on any Rust file over the size limit. See AGENTS.md.
file-size:
    scripts/check-file-size.sh

# What CI runs.
ci: fmt-check file-size lint test

# Run the headless daemon on this checkout's own socket. See scripts/dev-env.sh.
run *ARGS:
    #!/usr/bin/env bash
    set -euo pipefail
    source scripts/dev-env.sh
    exec cargo run -p tandemd -- {{ARGS}}

# Talk MCP to this checkout's tandem, the one `just run` or `just shell` started.
mcp:
    #!/usr/bin/env bash
    set -euo pipefail
    source scripts/dev-env.sh
    exec cargo run -q -p tandem-mcp-stdio -- --no-launch

# Print the memory a running tandem uses, by process role. Read only.
# Pass --app "Google Chrome" to compare, -p for every process, --watch 5 to follow it.
mem *ARGS:
    cargo run -q -p tandem-memstat -- {{ARGS}}

# Compare tandem's memory with other browsers on the same pages. Opens windows, so
# the human runs it. Build the bundle first with `just bundle-shell --release`.
# Pass --browser chrome --browser brave, --runs 5, --settle 120. See docs/performance.md.
mem-bench *ARGS:
    cargo run -q --release -p tandem-memstat --bin tandem-membench -- {{ARGS}}

# Free build output of worktrees nobody uses. Lists first. Pass --yes to delete.
clean-stale *ARGS:
    scripts/clean-stale.sh {{ARGS}}

# Open the macOS browser chrome with placeholder pages. Pass --demo compact|peek|command|edit|space, --dark or --light.
chrome *ARGS:
    cargo run -p tandem-ui-mac --example chrome -- {{ARGS}}

# Check the CEF engine and shell with CEF linked. Downloads CEF on first run. Needs cmake and ninja.
check-cef:
    cargo clippy -p tandem-engine-cef -p tandem-shell --features tandem-shell/cef --all-targets -- -D warnings

# Run the website's checks: types, build and the size budget. See site/README.md.
check-site:
    pnpm --dir site install --frozen-lockfile
    pnpm --dir site verify

# Run the website locally at http://localhost:4321.
site:
    pnpm --dir site dev

# Build the macOS app bundle for the visible shell.
bundle-shell *ARGS:
    scripts/bundle-shell-macos.sh {{ARGS}}

# Build the release app and package it as a disk image, ready for another Mac.
# Pass --debug to try the packaging without a release build. See docs/setup.md.
dmg *ARGS:
    scripts/make-dmg-macos.sh {{ARGS}}

# Point an agent tool at the bundled tandem-mcp: claude-code, claude-desktop, cursor, codex or print.
# Builds the bundle only if it is missing, so it never replaces a running app.
connect CLIENT:
    @test -x target/bundle/tandem-shell.app/Contents/MacOS/tandem-mcp || scripts/bundle-shell-macos.sh
    target/bundle/tandem-shell.app/Contents/MacOS/tandem-mcp setup {{CLIENT}}

# TANDEM_DEV_SHARED=1 uses your everyday profile instead of this checkout's own.
# Build the shell bundle and open it beside any other tandem, on a URL if given.
shell URL="":
    #!/usr/bin/env bash
    set -euo pipefail
    source scripts/dev-env.sh
    scripts/bundle-shell-macos.sh
    # Through Launch Services, so the window comes to the front and outlives this shell.
    envs=()
    for var in TANDEM_PROFILE TANDEM_CEF_CACHE TANDEM_SOCKET RUST_LOG; do
      if [[ -n "${!var:-}" ]]; then envs+=(--env "$var=${!var}"); fi
    done
    log="${TANDEM_DEV_DIR:-$PWD/target}/shell.log"
    args=()
    if [[ -n "{{URL}}" ]]; then args=(--args "{{URL}}"); fi
    open -n ${envs[@]+"${envs[@]}"} --stdout "$log" --stderr "$log" \
      target/bundle/tandem-shell.app ${args[@]+"${args[@]}"}
    echo "opened ${TANDEM_APP_NAME:-tandem-shell}. Log: $log" >&2
