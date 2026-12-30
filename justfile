# Where cef-dll-sys finds the CEF binary distribution: our build with H.264 and AAC,
# from `just build-cef-codecs`. See docs/cef-codecs.md. Without that build, the official
# download, which has no H.264 or AAC but runs everything else, benchmarks included.
# Releases must use our build. scripts/release/release-macos.sh refuses any other.
cef_codecs := env_var("HOME") / ".local/share/cef-codecs"
export CEF_PATH := env_var_or_default("CEF_PATH", if path_exists(cef_codecs) == "true" { cef_codecs } else { env_var("HOME") / ".local/share/cef" })

# List recipes.
default:
    @just --list

# One-time setup: enable the repo's git hooks, so new worktrees reuse a sibling's build,
# and the background clean that keeps parallel worktrees from filling the disk.
setup:
    git config core.hooksPath .githooks
    scripts/dev/auto-clean.sh install
    scripts/dev/auto-warm.sh install

# Make room if the disk is low, then reuse another checkout's compiled dependencies if
# this one has no build yet.
[private]
seed:
    @scripts/dev/clean-stale.sh --if-low --yes --quiet || true
    @scripts/dev/seed-target.sh

# Covers every variant the checks and benchmarks build, so worktrees clone them rather
# than compile their own. One that fails doesn't stop the rest.
# Build the main checkout, the base that new worktrees reuse. Leaves its files alone.
# The auto-warm agent runs this after each pull. `scripts/dev/auto-warm.sh status` shows it.
warm-base:
    #!/usr/bin/env bash
    set -uo pipefail
    main="$(git worktree list --porcelain | sed -n '1s/^worktree //p')"
    cd "$main"
    build() { cargo "$@" -q || echo "warm-base: cargo $* failed" >&2; }
    build clippy --workspace --all-targets
    build test --workspace --no-run
    build clippy -p tandem-v8 -p tandem-codemode --features tandem-codemode/v8 --all-targets
    build clippy -p tandem-mcp --features code-mode --all-targets
    build test -p tandem-codemode --features v8 --no-run
    build test -p tandem-mcp --features code-mode --no-run
    build build -p tandem-agentbench
    if [[ -d "$CEF_PATH" ]]; then
        build clippy -p tandem-engine-cef -p tandem-shell --features tandem-shell/cef --all-targets
    fi

# Format all code.
fmt:
    cargo fmt --all

# Check formatting without writing.
fmt-check:
    cargo fmt --all -- --check

# Type-check the workspace.
check: seed
    cargo check --workspace --all-targets

# Clippy with warnings as errors.
lint: seed
    cargo clippy --workspace --all-targets -- -D warnings

# Run all tests.
test: seed
    cargo test --workspace

# Clippy on the crates this branch can affect, against origin/main, uncommitted work included.
lint-changed: seed
    #!/usr/bin/env bash
    set -euo pipefail
    packages="$(scripts/check/changed-crates.py)"
    if [[ -z "$packages" ]]; then echo "lint-changed: no crate affected"; exit 0; fi
    cargo clippy $packages --all-targets -- -D warnings

# Tests for the crates this branch can affect. See scripts/check/changed-crates.py.
test-changed: seed
    #!/usr/bin/env bash
    set -euo pipefail
    packages="$(scripts/check/changed-crates.py)"
    if [[ -z "$packages" ]]; then echo "test-changed: no crate affected"; exit 0; fi
    echo "test-changed: cargo test $packages"
    cargo test $packages

# Check code mode with V8 enabled. Downloads a prebuilt V8 on first run.
check-v8: seed
    cargo clippy -p tandem-v8 -p tandem-codemode --features tandem-codemode/v8 --all-targets -- -D warnings
    cargo clippy -p tandem-mcp --features code-mode --all-targets -- -D warnings
    cargo test -q -p tandem-codemode --features v8
    cargo test -q -p tandem-mcp --features code-mode

# Mark this Mac as the maker's, so its tandem events say install_kind maker and
# stay out of the count of people. Once per Mac. See docs/telemetry.md.
telemetry-maker:
    mkdir -p "$HOME/Library/Application Support/tandem"
    touch "$HOME/Library/Application Support/tandem/maker"
    @echo "This Mac now reports as install_kind maker."

# Write the tables in docs/flags.md from crates/tandem-core/src/flags.rs.
flags-doc: seed
    cargo test -q -p tandem-core --lib flags::tests::write_doc -- --ignored --exact

# List functions nothing reachable from main calls: dead, tests only, or dev tools only.
# Builds the app with CEF, the dev tools and the tests, then asks the linker what it kept.
dead-code *ARGS: seed
    scripts/check/dead-code.py {{ARGS}}

# Fail if crates/tandem-workspace-hack no longer matches the dependency tree.
hakari-check:
    scripts/check/check-hakari.sh

# Regenerate crates/tandem-workspace-hack after changing dependencies or features.
hakari:
    scripts/check/check-hakari.sh --fix

# Fail if a Rust crate the app links is under a license about.toml does not accept.
# Installs cargo-about on first use. See docs/licenses.md.
licenses-check:
    scripts/release/licenses.sh --check

# The scan takes about a minute and reads only these files, so most branches skip it.
# Keep the list in step with `deps` in .github/workflows/ci.yml.
# licenses-check, only when this branch changes a file it reads, uncommitted work included.
licenses-changed:
    #!/usr/bin/env bash
    set -euo pipefail
    if base="$(git merge-base origin/main HEAD 2>/dev/null)"; then
        changed="$(git diff --name-only "$base"; git ls-files --others --exclude-standard)"
        if ! grep -qE '(^|/)Cargo\.(toml|lock)$|^about\.toml$|^rust-toolchain\.toml$|^scripts/release/licenses\.sh$' <<<"$changed"; then
            echo "licenses-changed: no dependency change, skipped"
            exit 0
        fi
    fi
    scripts/release/licenses.sh --check

# Check every Rust dependency against the RustSec advisory database, and that each comes
# from crates.io. Installs cargo-deny on first use. Part of `just security`.
audit:
    @command -v cargo-deny >/dev/null || cargo install cargo-deny --locked
    cargo deny check advisories sources

# The security suite the security workflow runs nightly: Rust advisories, zizmor on the
# workflows, gitleaks over the history, the site's npm packages, and CEF freshness.
# Needs uv, gitleaks and pnpm. See docs/security-checks.md.
security: audit
    uvx zizmor@1.33.1 .github/workflows
    gitleaks git --no-banner --redact .
    pnpm --dir site audit --audit-level moderate
    scripts/check/chromium-fresh.sh

# CI also runs check-v8 as its own job when a code mode crate is affected, and check-site
# when site/ changes (.github/workflows/site.yml).
# What CI runs on a pull request: clippy and tests only on the crates the branch can affect.
ci: fmt-check hakari-check licenses-changed secrets-changed lint-changed test-changed

# gitleaks over the commits this branch adds to origin/main, so a false positive is
# allowed before it reaches a pull request. Skips with a note when gitleaks is missing.
secrets-changed:
    @if command -v gitleaks >/dev/null; then gitleaks git --no-banner --redact --log-level warn --log-opts="origin/main..HEAD" .; else echo "gitleaks not installed, secrets check skipped (brew install gitleaks)"; fi

# Every check on every crate, as CI runs on a push to main.
ci-all: fmt-check hakari-check licenses-check lint test

# Fetch EasyList and EasyPrivacy again into crates/tandem-adblock/lists/. The next build
# compiles them into the app.
adblock-lists:
    scripts/dev/adblock-lists.sh

# Fetch DuckDuckGo's bang list again into crates/tandem-ui-mac/bangs/.
bangs:
    scripts/dev/bangs.sh

# Serve the agent benchmark's fixture sites on 127.0.0.1:8740, with the task list at /.
agentbench-serve *ARGS: seed
    cargo run -q -p tandem-agentbench -- serve {{ARGS}}

# Check every agent benchmark task file and list the tasks.
agentbench-tasks: seed
    cargo run -q -p tandem-agentbench -- tasks

# Run agent benchmark tasks through harnesses. Build the app first with `just bundle-shell`.
# Pass --harness tandem|playwright|chrome-devtools|browser-use, --task ID, --tag TAG, --runs N, --model ID. See bench/docs/methodology.md.
agentbench *ARGS: seed
    cargo run -q -p tandem-agentbench -- run {{ARGS}}

# Print an agentbench results file as the Markdown summary kept in bench/baselines/.
agentbench-report FILE:
    cargo run -q -p tandem-agentbench -- report {{FILE}}

# Recompute an agentbench results file from its runs' kept streams, without the model.
agentbench-reanalyse FILE *ARGS:
    cargo run -q -p tandem-agentbench -- reanalyse {{FILE}} {{ARGS}}

# Run the perf budgets and print what each case measured. `just test` runs them too.
perf: seed
    RUST_LOG=perf=info cargo test -q -p tandem-ui-mac --test perf -- --nocapture --test-threads 1

# Print the memory a running tandem uses, by process role. Read only.
# Pass --app "Google Chrome" to compare, -p for every process, --watch 5 to follow it.
mem *ARGS:
    cargo run -q -p tandem-memstat --bin tandem-memstat -- {{ARGS}}

# Sum up the memory tandem kept of itself, a sample a minute while it runs: sizes by
# role, how they moved, which sessions grew and the largest processes. Read only.
# Pass --since 168 for a week, --dir PATH for a dev profile's memory folder, --json.
mem-history *ARGS:
    cargo run -q -p tandem-memstat --bin tandem-memstat -- --history {{ARGS}}

# Compare tandem's memory with other browsers under the same load: tabs opened one
# by one to 10, 30 and 60, then idle to 15 and 45 minutes. About 5.5 hours for two
# browsers, so run it overnight.
# Opens windows, so the human runs it. Build the bundle first with
# `just bundle-shell --release`. Pass --browser firefox, --idle 0, --steps 10,30.
# See docs/performance.md.
mem-bench *ARGS:
    cargo run -q --release -p tandem-memstat --bin tandem-membench -- {{ARGS}}

# The quick memory loop: tandem and its variants on local fixture pages, launched in
# the background, about 3 minutes. Agents may run it. Build the bundle first with
# `just bundle-shell --release`. Pass --variant lean="--switches", --browser PATH.app
# for another build, --runs 3. See docs/performance.md.
mem-quick *ARGS:
    cargo run -q --release -p tandem-memstat --bin tandem-membench -- --quick {{ARGS}}

# The quick memory loop's six fixture pages in a bare WebKit host, on the schedule of
# `just mem-quick --off-screen`, for a side by side with tandem. Off screen, never
# activated, so agents may run it. Quit Safari and Mail first. See docs/performance.md.
mem-webkit RUNS="3":
    mkdir -p target/membench/webkit
    swiftc -O -o target/membench/webkit/WKBench apps/tandem-memstat/bench/webkit/WKBench.swift
    python3 -I apps/tandem-memstat/bench/webkit/run.py target/membench/webkit/WKBench apps/tandem-memstat/bench/fixtures {{RUNS}} target/membench/webkit/$(date +%s).json

# A quick memory check at many tabs, in about a minute a browser: the first N session
# fixtures, 1.5 s each, then 30 s to settle, every window off screen and none activated, so
# agents may run it with Chrome too. Holds the measurement lock. Pass --browser tandem
# --browser chrome, or --variant b= --variant-env b=FLAG=1 for a TANDEM_ flag, --runs 2.
# Build first with `just bundle-shell --release`. See docs/performance.md.
[positional-arguments]
mem-tabs N="20" *ARGS:
    cargo build -q --release -p tandem-memstat --bin tandem-membench
    lockf -k "$HOME/Library/Caches/tandem-instant-bench.lock" target/release/tandem-membench --quick --off-screen --pages apps/tandem-memstat/bench/fixtures/session.txt --steps "$1" --hold 30 --runs 1 "${@:2}"

# Compare the energy tandem and Chrome use: 20 tabs idle, minimized, a video, a page
# scrolling and a news page with ads, each measured for 3 minutes on a fresh profile,
# 3 runs each, about 2.5 hours. Launches in the background, so agents may run it.
# Build first with `just bundle-shell --release`. Pass --scenario idle, --runs 1,
# --minutes 1, --browser PATH.app for another build. See docs/performance.md.
energy *ARGS:
    cargo run -q --release -p tandem-memstat --bin tandem-energybench -- {{ARGS}}

# Read the energy, CPU and wakeups of every running tandem for 30 s, by role, with its
# busiest processes. Read only. Pass a number of seconds, or --app "Google Chrome".
energy-now SECS="30" *ARGS:
    cargo run -q --release -p tandem-memstat --bin tandem-energybench -- --now {{SECS}} {{ARGS}}
# Sum up how responsive tandem was: the headline, input lag and chrome actions by percentile,
# hangs and page INP by site. Read only. --since 168 for a week, --dir for a dev build's
# profile/responsiveness, --json for the summary itself. See docs/performance.md.
responsiveness *ARGS:
    cargo run -q -p tandem-memstat --bin tandem-responsiveness -- {{ARGS}}

# Measure responsiveness the same way every run: fixture and live pages scrolled over
# DevTools, then a scripted session of chrome actions, in a background launch. Windows
# show for about two minutes a run but never take focus. Build first with
# `just bundle-shell --release`. --runs, --rounds, --no-live; --browser chrome is for the human.
responsiveness-bench *ARGS:
    cargo run -q --release -p tandem-memstat --bin tandem-respbench -- {{ARGS}}
# How instant navigations feel, in seconds: real sites replayed locally with a fixed
# round trip, a link clicked as a person does, then back and forward, timed from the
# input to the new page's first frame, plus memory. Launches in the background, so agents
# may run it. Build first with `just bundle-shell --release`. --browser tandem --browser
# chrome, --rounds 3, --sites 12, --live, --record, --seed-history <history.sqlite> to
# start each tandem profile with a copy of that history, and --ab "FLAG=0" "FLAG=1"
# for a variant against another. --open times how long 20 web apps take to open cold,
# back in a live tab and on a return, replayed with their recorded server time, about
# 3.5 minutes a run; add --trace for where the wait went. Holds the measurement lock.
# See docs/performance.md.
[positional-arguments]
instant-bench *ARGS:
    cargo build -q --release -p tandem-memstat --bin tandem-instantbench
    lockf -k "$HOME/Library/Caches/tandem-instant-bench.lock" target/release/tandem-instantbench "$@"

# Replay a history file through the load-ahead predictors, in seconds, with no browser:
# hit rate, wasted loads and memory per predictor. Opens the file read-only and prints
# only counts and rates, never a URL. --from 0.5 --to 0.75 counts only that part of the
# visits, to tune on one part and check on another. --all prints every setting tried.
# See crates/tandem-ui-mac/src/model/predict/.
[positional-arguments]
predict-replay DB *ARGS:
    cargo run -q --release -p tandem-ui-mac --example predict_replay -- "$@"

# The standard speed benchmarks, Speedometer 3.1, JetStream 2.2 and MotionMark 1.3 from
# browserbench.org, in tandem (blocking on and off) and Chrome of the same Chromium major,
# 3 runs each, taking turns. About 1 hour 45 minutes, and needs the network.
# Brings each window in front and takes focus, since a hidden page is throttled, so the
# human runs it and leaves the Mac alone meanwhile. Agents run only --check: hidden,
# shortened, a few minutes, numbers not valid. Refuses to run during a Chromium build.
# Build first with `just bundle-shell --release`. Pass --bench speedometer, --runs 5,
# --no-unblocked. Writes bench/baselines/web/<date>.json and .md. See docs/performance.md.
web-bench *ARGS:
    cargo run -q --release -p tandem-memstat --bin tandem-webbench -- {{ARGS}}

# How smoothly tandem scrolls next to other browsers, on a 120 Hz ProMotion display or
# any other: four fixture pages, each timing its own frames idle, scrolling itself and in
# the browser's own smooth scroll, the same script in every browser. Windows show without
# focus for about a minute a run, so the human runs it with other browsers; agents may run
# tandem alone. Build first with `just bundle-shell --release`. Pass --browser tandem
# --browser chrome --browser zen, --runs 3, --front to focus each browser. Pass
# --blank-tiles --pages apps/tandem-memstat/bench/fixtures/tiles.txt to count frames
# with blank tiles in fast scrolls. Holds the measurement lock. See docs/performance.md.
[positional-arguments]
scroll-bench *ARGS:
    cargo build -q --release -p tandem-memstat --bin tandem-scrollbench
    lockf -k "$HOME/Library/Caches/tandem-instant-bench.lock" target/release/tandem-scrollbench "$@"

# The day benchmark: tandem and its variants replay a sped-up day of browsing in the
# background, on local fixture pages, and it prints memory next to the reloads and
# back steps it cost. Agents may run it. Takes --day-hours, --day-scale, --day-seed,
# --day-squeeze MIN, --runs and --variant like mem-quick. See docs/performance.md.
mem-day *ARGS:
    cargo run -q --release -p tandem-memstat --bin tandem-membench -- --day {{ARGS}}

# Memory as tandem mostly runs for a person: a walk through fixture sites, then one page
# in front and tandem in the background past two cache reliefs, by role, next to one
# person's history. About 11 minutes a run, in the background, so agents may run it.
# Build with a TANDEM_BUNDLE_ID of its own, or it may catch links the human clicks.
# Takes --runs, --idle 3,8 and --variant like mem-quick. See docs/performance.md.
mem-everyday *ARGS:
    cargo run -q --release -p tandem-memstat --bin tandem-membench -- --everyday {{ARGS}}

# Hang the GPU process's compositor thread in a background run and check that Chromium
# replaces the process (CEF patch 0024). Takes about a minute. Build first with
# `just bundle-shell`. --off checks that the hang stays without the watchdog.
gpu-hang-check *ARGS:
    python3 scripts/check/gpu-hang-check.py {{ARGS}}

# Time the launch and check it worked, on a temp profile, without taking focus.
# Windows show for a few seconds each. Build first with `just bundle-shell --release`.
# Pass --tabs 30, --runs 5, --web, --keep, --app PATH. See docs/performance.md.
launch-test *ARGS:
    scripts/dev/launch-test.sh {{ARGS}}

# Check links prerendered on hover in a background run: the address bar shows the
# right page, a prerendered page opens nothing, an agent tab never prerenders. A
# window shows for about 15 seconds. Build first with `just bundle-shell`.
prerender-check APP="target/bundle/tandem-shell.app":
    lockf -k "$HOME/Library/Caches/tandem-instant-bench.lock" node scripts/check/prerender-check.mjs {{APP}}

# Check in a hidden background run that no password or log of the human's reaches an
# agent when a tab changes hands, with a made-up login on local pages, and that tandem
# then quits at once with no crash. About 30 seconds.
# Build first with `just bundle-shell`. Run it before each release.
handover-check *ARGS="target/bundle/tandem-shell.app":
    node scripts/check/handover-check.mjs {{ARGS}}

# Kill tandem at random moments in background runs and check no session is lost.
# Also kills the renderers and the GPU process. Windows show for a few seconds each.
# Build first with `just bundle-shell`. Pass --rounds 20, --seed N, --keep, --app PATH.
crash-test *ARGS:
    python3 scripts/check/crash-test.py {{ARGS}}

# Check on running processes that Chromium's sandbox is on: asks macOS about each helper,
# and tries to break out of each from inside. Hidden, about 15 seconds. Build first with
# `just bundle-shell`. Pass --app PATH, --keep. `just release` runs it.
sandbox-check *ARGS:
    python3 scripts/check/sandbox-check.py {{ARGS}}

# Check that a page in the background, or in an agent's tab, can't start a passkey request.
# Hidden, on a temp profile, about 20 seconds. Build first with `just bundle-shell`, against
# a CEF with patch 0030. Pass --app PATH, --keep.
passkey-check *ARGS:
    python3 scripts/check/passkey-check.py {{ARGS}}

# Draw each welcome step from inside a background run, then check for dialogs, hidden popups
# and clipped or overlapping text. Build first with `just bundle-shell`. Takes --steps a,b, --out DIR.
# See docs/visual-checks.md.
visual-check *ARGS:
    scripts/check/visual-check.sh {{ARGS}}

# Check that SIGTERM quits within 2 s while a DevTools tab is open, on temp profiles
# in the background. Build first with `just bundle-shell`. Pass --runs N, --app PATH.
quit-check *ARGS:
    scripts/check/quit-check.sh {{ARGS}}

# Check which audio and video formats the visible tabs play, on a temp profile,
# muted and hidden, so no window shows. Build first with
# `just bundle-shell`. Pass --suite local|drm|sites|all, --only TEXT,
# --require codecs, --app PATH. See docs/media.md.
media-test *ARGS:
    scripts/check/media-test.sh {{ARGS}}

# Check picture in picture: a video, a call's own window and a whole page float, show no
# scroll bar and go home whole. Muted, on a temp profile in the background, about a minute.
# Build first with `just bundle-shell`. Takes the app's path. See docs/media.md.
pip-check *ARGS:
    node scripts/check/pip-check.mjs {{ARGS}}

# Show what the background clean would free now, and whether it is on. Pass --yes to
# free it now. It runs on its own every 15 minutes once `just setup` has run.
clean-stale *ARGS:
    scripts/dev/clean-stale.sh {{ARGS}}
    @scripts/dev/auto-clean.sh status

# Open the macOS browser chrome with placeholder pages. Pass --demo compact|peek|command|edit|space|agent|trail|notice, --update-ready, --dark or --light.
chrome *ARGS: seed
    cargo run -p tandem-ui-mac --example chrome -- {{ARGS}}

# Draw the browser chrome to a PNG without showing a window or taking focus. Takes the chrome flags, like --demo command --dark.
snapshot PATH *ARGS: seed
    cargo run -q -p tandem-ui-mac --example chrome -- --snapshot {{PATH}} {{ARGS}}

# Check the CEF engine and shell with CEF linked. Downloads CEF on first run. Needs cmake and ninja.
check-cef: seed
    cargo clippy -p tandem-engine-cef -p tandem-shell --features tandem-shell/cef --all-targets -- -D warnings

# Run the website's checks: types, build and the size budget. See site/README.md.
check-site:
    pnpm --dir site install --frozen-lockfile
    pnpm --dir site verify

# Run the website locally at http://localhost:4321.
site:
    pnpm --dir site dev

# Build the macOS app bundle for the visible shell.
bundle-shell *ARGS: seed
    scripts/release/bundle-shell-macos.sh {{ARGS}}

# Build CEF from source with H.264 and AAC. A full build takes nearly 2 hours, a patch change with --from gen a few minutes. Runs as a background job and waits for it; `--attach` waits for one already going. Takes --work DIR, --jobs N, --from PHASE, --dev. See docs/cef-codecs.md.
build-cef-codecs *ARGS:
    scripts/release/cef-build-job.sh {{ARGS}}

# Build the release app and package it as a disk image, ready for another Mac.
# Pass --debug to try the packaging without a release build. See docs/setup.md.
dmg *ARGS: seed
    scripts/release/make-dmg-macos.sh {{ARGS}}

# Draft a release's notes in docs/release-notes/<version>.md from the pull requests
# since the last tag. Rewrite the draft before `just release`. See docs/release-notes/README.md.
release-notes VERSION:
    scripts/release/release-notes.sh {{VERSION}}

# Build a signed, notarized release that updates itself, and its appcast. The human
# runs it. Pass --unsigned to try updates on this Mac only. See releasing.md in the private tandem-notes repo.
release VERSION *ARGS: seed
    scripts/release/release-macos.sh {{VERSION}} {{ARGS}}

# Upload a release to this repo's GitHub Releases. The human runs it, after
# `just release` and pushing its tag. Safe to run again. See releasing.md in the private tandem-notes repo.
publish VERSION:
    scripts/release/publish-macos.sh {{VERSION}}

# Make the key that signs updates, once. It lives in the login keychain. See releasing.md in the private tandem-notes repo.
update-keys:
    scripts/release/update-keys.sh

# Point an agent tool at the bundled tandem-mcp: claude-code, claude-desktop, cursor, codex or print.
# Builds the bundle only if it is missing, so it never replaces a running app.
connect CLIENT:
    @test -x target/bundle/tandem-shell.app/Contents/MacOS/tandem-mcp || scripts/release/bundle-shell-macos.sh
    target/bundle/tandem-shell.app/Contents/MacOS/tandem-mcp setup {{CLIENT}}

# TANDEM_DEV_SHARED=1 uses your everyday profile instead of this checkout's own.
# Build the shell bundle and open it beside any other tandem, on a URL if given.
shell URL="": seed
    #!/usr/bin/env bash
    set -euo pipefail
    source scripts/dev/dev-env.sh
    scripts/release/bundle-shell-macos.sh
    # Through Launch Services, so the window comes to the front and outlives this shell.
    envs=()
    # Every TANDEM_* variable set here goes on, so a flag set before `just shell` reaches the app.
    for var in $(compgen -v TANDEM_) RUST_LOG; do
      if [[ -n "${!var:-}" ]]; then envs+=(--env "$var=${!var}"); fi
    done
    log="${TANDEM_DEV_DIR:-$PWD/target}/shell.log"
    args=()
    if [[ -n "{{URL}}" ]]; then args=(--args "{{URL}}"); fi
    open -n ${envs[@]+"${envs[@]}"} --stdout "$log" --stderr "$log" \
      target/bundle/tandem-shell.app ${args[@]+"${args[@]}"}
    echo "opened ${TANDEM_APP_NAME:-tandem-shell}. Log: $log" >&2

# Tier 1 of the quick benchmark: what tandem's tools return, in bytes, with no model.
# Builds the bundle, runs the scripts in bench/size/ on a background
# app and checks them against its budgets.toml. Pass --update to set the budgets.
# Run it after every change to agent tools. See bench/docs/methodology.md.
bench-size *ARGS: seed
    scripts/release/bundle-shell-macos.sh
    cargo run -q -p tandem-agentbench -- size {{ARGS}}

# The site compatibility suite: about 60 real sites, logged out, in tandem with blocking
# on and off, judged works, degraded or broken. Needs the network. Takes about two
# minutes with Chrome, all in the background. Pass --chrome for a stock Chrome baseline, --only NAME,
# --mode on|off|chrome for one leg, --from FILE to judge saved legs again, --runs N to
# visit each site N times, --jobs N for apps per browser, or --baseline [FILE] to report
# only what changed.
# Writes target/site-compat/<time>.json and .md. See docs/site-compat.md.
site-compat *ARGS: seed
    scripts/release/bundle-shell-macos.sh
    cargo run -q -p tandem-agentbench -- sites {{ARGS}}

# Public ad block and privacy test pages in one browser: --browser tandem, tandem-off or
# chrome, in the background, about 4 minutes. Writes target/privacy/<browser>.json. Needs
# the network and a bundle (just bundle-shell). See docs/privacy-tests.md.
privacy-tests *ARGS:
    node bench/sites/privacy.mjs {{ARGS}}

# The local feature suite: popups, downloads, uploads, storage, workers, WebGL, Wasm and
# more, on fixture pages served on 127.0.0.1, in tandem and in Chrome. No network, about
# two minutes, all in the background. Pass --tailor
# bench/sites/tailors/feature-pages.json for a tailor on every page. See docs/site-compat.md.
site-features *ARGS: seed
    scripts/release/bundle-shell-macos.sh
    cargo run -q -p tandem-agentbench -- sites --sites bench/sites/features.toml --mode on --mode chrome --settle 1 --out target/site-features {{ARGS}}

# Short logged-out journeys on about 15 key sites, in tandem and in Chrome: search and
# open a result, read an article, play a video, pan a map, open a product. Needs the
# network, about a minute. See docs/site-compat.md.
site-journeys *ARGS: seed
    scripts/release/bundle-shell-macos.sh
    cargo run -q -p tandem-agentbench -- sites --sites bench/sites/journeys.toml --mode on --mode chrome --settle 3 --out target/site-journeys {{ARGS}}

# Everyday sites people who are not developers use: banking, meetings, streaming,
# shopping, sign-in, government, maps and travel, in tandem and in Chrome. Adds
# "unsupported browser" text, permission asks and missing web APIs. Needs the network,
# about 3 minutes. Run before a release. See docs/site-compat.md.
site-everyday *ARGS: seed
    scripts/release/bundle-shell-macos.sh
    cargo run -q -p tandem-agentbench -- sites --sites bench/sites/everyday.toml --mode on --mode chrome --out target/site-everyday {{ARGS}}

# The wide pass: about 400 of the Tranco top sites, checked only for crashes, hangs,
# error pages, bot checks and blank pages, in tandem and in Chrome. Needs the network,
# not yet timed since every browser runs at once. Run it at most once a night. See docs/site-compat.md.
site-wide *ARGS: seed
    scripts/release/bundle-shell-macos.sh
    cargo run -q -p tandem-agentbench -- sites --sites bench/sites/wide.toml --mode on --mode chrome --settle 3 --out target/site-wide {{ARGS}}

# How automated each browser looks on CreepJS, bot.sannysoft.com and a probe page of our
# own: tandem's human and agent tabs, Chrome, and the agent tools agentbench compares,
# headless as agentbench runs them. All in the background, needs the network, about 15
# seconds. --quick reads only the local probe page, in under 10. Pass --only or --pages
# to narrow it. See docs/site-compat.md.
fingerprint *ARGS: seed
    scripts/release/bundle-shell-macos.sh
    node bench/sites/fingerprint.mjs --app target/bundle/tandem-shell.app --out target/fingerprint {{ARGS}}

# Tier 2 of the quick benchmark: four gap tasks, one Sonnet run each on tandem, against
# the kept browser-use reference and tandem's last accepted run in bench/baselines/gap/.
# A few minutes and well under $1. Pass --accept to keep this run as the accepted one,
# --reference to re-measure browser-use after its pinned version changes, or
# --from FILE to report on a results file without the model. See bench/docs/methodology.md.
bench-gap *ARGS: seed
    scripts/release/bundle-shell-macos.sh
    cargo run -q -p tandem-agentbench -- gap {{ARGS}}

# The hard tier: the six `hard` tasks, with large pages and long jobs, one Sonnet run each
# on tandem and browser-use. 12 model runs, a few dollars. Run it when a change may alter
# how agents cope with big pages or many steps. See bench/docs/methodology.md.
bench-hard *ARGS: seed
    scripts/release/bundle-shell-macos.sh
    cargo run -q -p tandem-agentbench -- run --tag hard --runs 1 --harness tandem --harness browser-use {{ARGS}}

# The release benchmark: the pre-registered protocol in bench/release/protocol.toml, every
# harness, 3 runs per task in a shuffled order, judged with intervals. About 408 Sonnet
# runs, a few hours. The human runs it. Pass --dry-run for the plan, --resume FILE after
# a usage limit, --from FILE to report again. See bench/docs/release.md.
bench-release *ARGS: seed
    scripts/release/bundle-shell-macos.sh
    cargo run -q -p tandem-agentbench -- release {{ARGS}}

# Public benchmarks on the live web, scored by a judge model. BENCH is webvoyager (22
# tasks) or mind2web (40, after bench/scripts/import-online-tasks.py mind2web). One Sonnet run
# each on tandem and browser-use, plus a judge call per run: tens of dollars for both.
# Only when the human asks. See bench/docs/methodology.md.
bench-online BENCH *ARGS: seed
    scripts/release/bundle-shell-macos.sh
    cargo run -q -p tandem-agentbench -- run --tasks bench/tasks/online/{{BENCH}} --runs 1 --harness tandem --harness browser-use {{ARGS}}

# The WebArena-Verified subset (29 tasks) on its sites in Docker, after
# bench/scripts/webarena.sh pull and start. One Sonnet run each on tandem, then browser-use,
# with the sites reset before each. Two results files. Only when the human asks.
bench-webarena *ARGS: seed
    bench/scripts/webarena.sh check
    scripts/release/bundle-shell-macos.sh
    bench/scripts/webarena.sh reset
    cargo run -q -p tandem-agentbench -- run --tasks bench/tasks/online/webarena --runs 1 --harness tandem {{ARGS}}
    bench/scripts/webarena.sh reset
    cargo run -q -p tandem-agentbench -- run --tasks bench/tasks/online/webarena --runs 1 --harness browser-use {{ARGS}}
