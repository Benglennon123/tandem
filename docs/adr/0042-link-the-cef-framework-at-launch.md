# 0042. Link the CEF framework at launch

- Status: accepted
- Date: 2026-12-01

## Context

Every tandem process held about 12.5 MB more than the same process in Chrome. A renderer on `about:blank` took 28.1 MB in tandem and 14.0 MB in Chrome. Chromium's memory-infra counted the same allocators in both, so the extra sat outside them.

`vmmap` found it. The CEF framework's `__DATA_CONST` segment is 12.5 MB of pointers that dyld must fix up for the address the framework lands at. In tandem all 12.4 MB of it was dirty in every process. In Chrome none of it was.

macOS can apply those fixups in the kernel as each page comes in, which it calls page-in linking. The pages then stay clean, are shared and are counted against no process. dyld only does this while it loads a process, before libSystem starts (`Loader::setUpPageInLinking` in dyld's `Loader.cpp`). A library opened later with `dlopen` gets its fixups applied by dyld itself, which dirties every page.

The cef crate loads the framework with `dlopen` from `main`, as CEF's sample apps do, in the app and in every helper. Chrome's browser and its renderer helpers, the "Aperitif" ones, link the framework at launch instead.

Signing is not the cause. A copy signed as a release is, with the hardened runtime, kept the 12.4 MB.

## Decision

The app and its helper link the framework at launch. `apps/tandem-shell/build.rs` passes the linker `-needed_framework` for it, found under `CEF_PATH`. The bundle script points the helper's copy at the framework three folders up, since its install name is relative to the main app, and signs it again ad hoc.

The cef crate's `dlopen` stays. It now finds the framework already loaded and adds no second copy.

## Consequences

- About 12.5 MB less in every process: every renderer, the GPU process and each utility. 150 MB less (12%) on the six quick loop pages. At 10 and 30 tabs `just mem-bench` now reads level with Chrome instead of 15% above. See docs/performance.md.
- The helper no longer runs outside the bundle. It never did anything useful there.
- A build without `CEF_PATH` warns and falls back to `dlopen` alone, so it works but keeps the extra memory.
- CEF documents loading the framework late so a helper can start the macOS sandbox first. Chrome links at launch and still sandboxes its renderers, and since [0075](0075-chromiums-sandbox-is-on.md) tandem does the same. The saving stayed: `__DATA_CONST` still has no dirty page in a sandboxed helper.
