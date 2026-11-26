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

# Run the headless daemon.
run *ARGS:
    cargo run -p tandemd -- {{ARGS}}

# Open the macOS browser chrome with placeholder pages. Pass --demo compact|peek|command|edit|space, --dark or --light.
chrome *ARGS:
    cargo run -p tandem-ui-mac --example chrome -- {{ARGS}}

# Check the CEF engine and shell with CEF linked. Downloads CEF on first run. Needs cmake and ninja.
check-cef:
    cargo clippy -p tandem-engine-cef -p tandem-shell --features tandem-shell/cef --all-targets -- -D warnings

# Build the macOS app bundle for the visible shell.
bundle-shell *ARGS:
    scripts/bundle-shell-macos.sh {{ARGS}}

# Point an agent tool at the bundled tandem-mcp: claude-code, claude-desktop, cursor, codex or print.
# Builds the bundle only if it is missing, so it never replaces a running app.
connect CLIENT:
    @test -x target/bundle/tandem-shell.app/Contents/MacOS/tandem-mcp || scripts/bundle-shell-macos.sh
    target/bundle/tandem-shell.app/Contents/MacOS/tandem-mcp setup {{CLIENT}}

# Build the shell bundle and open a window on a URL (default https://example.com).
shell URL="https://example.com": bundle-shell
    target/bundle/tandem-shell.app/Contents/MacOS/tandem-shell {{URL}}
