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

# What CI runs.
ci: fmt-check lint test

# Run the headless daemon.
run *ARGS:
    cargo run -p tandemd -- {{ARGS}}
