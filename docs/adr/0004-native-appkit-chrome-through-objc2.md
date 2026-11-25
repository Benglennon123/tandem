# 0004. Native AppKit chrome through objc2

- Status: accepted
- Date: 2026-11-25

## Context

The visible browser needs chrome around the page: a vertical tab sidebar, spaces, a command bar and a compact mode. The bar is Arc and Zen. It should feel calm and keyboard first, and stay smooth at 120 Hz on ProMotion displays with no dropped frames and no layout jank.

macOS comes first. The page itself is Chromium via CEF (ADR 0002). Chrome and page must share one window, and the page must sit in a rounded, inset area that the chrome animates.

Everything else in tandem is Rust. The chrome should be too, and should build and test without CEF.

## Decision

Build the chrome with native AppKit through the objc2 crates (`objc2`, `objc2-app-kit`, `objc2-foundation`, `objc2-quartz-core`, plus `objc2-core-graphics` and `objc2-core-foundation` for colours, paths and geometry). It lives in a new library crate, `tandem-ui-mac`.

- **Two layers.** `model` is plain Rust with unit tests: spaces, tabs, sidebar state, command bar state, fuzzy matching, shortcuts and geometry. It builds on every platform. `mac` holds the AppKit views and exists only on macOS.
- **Render from the model.** Every event updates the model, then one render pass makes the views match it. Frames come from pure layout functions, so hit testing and drawing use the same rectangles.
- **Core Animation only.** Views are layer-backed. Frame, radius and shadow changes run inside an `NSAnimationContext` group with implicit animation, so the render server animates them. No timers, no per-frame layout on the main thread. Shadows use explicit paths so they never render offscreen. Reduce Motion turns slides into a short fade.
- **System materials.** `NSVisualEffectView` for the sidebar and command bar, system label colours, and per-appearance fills resolved in `updateLayer`, so light and dark mode both work.
- **Content seam.** The chrome owns a content area and asks a `ContentSource` for one `NSView` per tab. A placeholder ships now. CEF supplies the view later.
- **No `NSApplication` of our own.** The app creates `NSApplication`. The CEF shell installs its subclass first, as ADR 0002 requires.
- **`unsafe`.** Allowed only in the crate's `mac` module, with a comment. objc2 class definitions, message sends to `super` and some framework calls are `unsafe`.

## Alternatives

- **CEF Views.** CEF's own cross-platform toolkit, which the shell uses today for its window. It draws its own controls, has no vibrancy or system materials, and its animation support is thin. It would not feel native and ties the chrome to CEF being linked.
- **Tauri or another webview chrome.** Fast to build in HTML and CSS. But it puts a second web engine, or a second CEF browser, in every window just for chrome. Compositing it with the page view, getting real vibrancy and keeping both at 120 Hz is hard, and input focus between two web views is a known source of bugs.
- **SwiftUI host app with a Rust core.** The most idiomatic Mac result, with spring animations built in. But it adds a Swift toolchain, an FFI boundary for every model call, and a second language for contributors. SwiftUI's control over layer-level animation and `NSView` embedding is weaker than AppKit's.

## Consequences

Easier:

- Native feel: vibrancy, traffic lights in the sidebar, system colours and menus, Reduce Motion.
- Animations run on the render server, so the main thread stays free for CEF.
- One language. The model is unit tested on Linux CI with the rest of the workspace.
- Any `NSView` drops into the content area, so the CEF browser view plugs in without chrome changes.

Harder:

- macOS only. Windows and Linux need their own view layer over the same model.
- objc2 bindings are thin. Class definitions and delegate methods need care and `unsafe`.
- The CEF shell uses CEF Views windows today. To host a page in our content area it must create browsers with a parent `NSView` instead.
