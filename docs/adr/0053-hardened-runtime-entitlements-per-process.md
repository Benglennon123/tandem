# 0053. Hardened runtime entitlements per process

- Status: accepted
- Date: 2026-12-04

## Context

ADR 0023 signed every process of a release with the same three runtime exceptions: JIT, unsigned executable memory and no library validation. That was a guess, made before CEF had ever run signed. Each exception weakens the hardened runtime. With library validation off, any dylib can load into the process that holds every cookie and the MCP socket.

The first Developer ID build, notarized on 2026-12-04, tested each exception per process.

- V8 in the renderers and in code mode in the main app runs with `allow-jit` alone. On Apple silicon it writes code to `MAP_JIT` memory, so `allow-unsigned-executable-memory` is never used.
- Every Mach-O in the bundle is signed with our team id, so the main app and the renderers pass library validation.
- The Widevine CDM does not. Chromium downloads it at run time, signed by Google's team. It runs in the `media.mojom.CdmServiceBroker` utility process, which CEF starts from the plain `tandem-shell Helper.app`. With library validation on there, the kernel logs `Library Validation failed: Rejecting libwidevinecdm.dylib (Team ID: EQHXZ8M8AV)` and pages get `CreateCdmFunc not available`.
- CEF runs the GPU process in the plain helper too, not in `Helper (GPU).app`.

## Decision

`scripts/release/sign-macos.sh` signs each role with its own set:

| Bundle | Entitlements | Why |
| --- | --- | --- |
| `tandem-shell.app` | `tandem-shell.entitlements` plus `allow-jit` | Devices sites may use, and V8 for code mode |
| `Helper.app`, `Helper (Plugin).app` | `helper.entitlements`: `allow-jit`, `disable-library-validation` | GPU and utility processes, and the Google-signed Widevine CDM. Chrome puts the CDM in its plugin helper |
| `Helper (Renderer).app`, `Helper (GPU).app` | `helper-renderer.entitlements`: `allow-jit` | V8 and WebAssembly |
| `Helper (Alerts).app` | none | Notifications only |

No process gets `allow-unsigned-executable-memory`. The script fails on a helper it has no set for.

The device keys stay on the main app only. macOS checks them on the responsible process, which is the app for every helper, as in Chrome.

## Consequences

- Library validation is on for the browser process and every renderer. A dylib from outside the bundle cannot load there.
- Library validation stays off in the plain helper, which every utility process shares. Splitting the CDM into its own helper would need CEF to launch it from another bundle, which it does not support.
- A CEF update that moves a process to another helper can break it. Run `just media-test --suite drm` and the signed build checks in `releasing.md`, in the private tandem-notes repo, on every signed build after a CEF bump.
