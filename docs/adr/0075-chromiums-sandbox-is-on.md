# 0075. Chromium's sandbox is on

- Status: accepted
- Date: 2026-12-10

Replaces "No sandbox for now" in [0002](0002-cef-rs-for-the-visible-shell.md).

## Context

tandem set `no_sandbox`, release 0.1.0 included. A page that exploits a bug in Chromium then runs with the human's full rights: it can read their files, start programs and reach their network. Chromium fixes such bugs in most releases, and counts on the sandbox to contain them until then. Saved passwords ([0073](0073-import-and-fill-saved-passwords.md)) raise the price of going without.

On macOS the browser process picks a policy for each helper and sends it down a pipe named in `--seatbelt-client`. The helper applies it to itself. It must do so before other code runs, since whatever a library opens first stays open to a page that takes over the process. CEF's answer is to start the sandbox at the top of `main` and load the framework after it, with `dlopen`. tandem links the framework at launch instead, which saves 12.5 MB in every process ([0042](0042-link-the-cef-framework-at-launch.md)), so by `main` it is too late.

Chrome had the same problem. Its "Aperitif" helpers link a small library, `libaperitif`, ahead of the framework. dyld runs initializers in link order, so that library's initializer applies the sandbox before any in the framework or in AppKit. CEF does not ship it and turns those helpers off.

## Decision

1. **A library of our own, linked first.** `apps/tandem-shell/sandbox/sandbox.c` becomes `Contents/Frameworks/libtandem_sandbox.dylib`. Its constructor calls `cef_sandbox_initialize` in CEF's own `libcef_sandbox.dylib`. The framework stays linked at launch, and no CEF patch is needed. It is C, with no dependency but libSystem and CEF's sandbox library, because all of it runs with the human's full rights.
2. **The order is checked.** `#[link]` in `helper.rs` puts the library first. The bundle script refuses a helper whose first library is another.
3. **Chromium's own policies.** tandem changes none. Renderers, the GPU process, and the network, storage, audio, CDM and other utility services get what they get in Chrome.
4. **No sandbox, no process.** The helper ends itself if the policy cannot be read or applied, if macOS then says the sandbox is not on, or if it was given no policy. The one exception is a utility Chromium starts with `--service-sandbox-type=none`.
5. **Nothing outside turns it off in a release.** A build with a keychain access group takes no switch from its command line or from `TANDEM_CHROMIUM_SWITCHES`. A helper under the hardened runtime refuses `--no-sandbox` whoever passes it. The app refuses `--type`, which would make it run a helper's work in its own process, outside the sandbox and with its keychain access. A dev build still obeys `--no-sandbox`, to tell whether the sandbox breaks something.
6. **Proved on running processes.** `just sandbox-check` asks the kernel about each helper and, in a build without the hardened runtime, tries to break out from inside each one. `just release` runs it on the signed app.

## What is not sandboxed

- **The browser process**, as in Chrome. It also runs agents' scripts, in V8 in this process. A V8 bug there is not contained by this.
- **`MacNotificationProvider`**, which posts notifications, and **`VideoCaptureService`**, which opens the camera. Chromium runs both without a sandbox on macOS. Neither runs page script. The check names them, and fails on any other.

## Measured

On an M4 Pro, release builds of this change and of main before it.

| | main | Sandboxed |
| --- | --- | --- |
| Launch with 30 tabs, median of 25 | 527 ms | 519 ms |
| Memory on the six quick loop pages, median of 4 | 1200 MB | 1217 MB |
| Dirty `__DATA_CONST` of the framework, every helper | 0 KB | 0 KB |

Both differences are within the spread between runs.

The local media suite, encrypted streams, the feature suite, the site suites, hardware video decoding and encoding, WebGL and WebGPU on Metal, installed fonts, an unpacked extension, the PDF viewer, printing to PDF and `file:` pages gave the same results as main.

## Consequences

- A hole in Chromium's renderer no longer gives a page the human's files. It needs a second one, in the sandbox or the browser process.
- A helper does not run by hand. It ends with status 78 and says why on stderr.
- Code tandem adds to a helper, such as a renderer handler, cannot open files, connect or start programs. Do that in the browser process.
- A CEF bump can add a service with no sandbox. The check then fails until someone decides and gives the reason in `UNSANDBOXED`.
