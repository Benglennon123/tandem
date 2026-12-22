# Ardia's Chromium patches

[Ardia](https://github.com/ardia-browser/ardia) is a macOS browser that carries its own Chromium patches. This says which of them help tandem. Read at `563b86e207`, December 2026, against CEF 158.0.7 and Chromium 160.0.8195.81.

Ardia's `NOTICE` puts its own files under the Apache License 2.0. The combined app is GPL-3.0 because of Helium, so nothing that comes from Helium is used here. Each patch we took names its source file, its copyright and what we changed.

## Verdicts

| Ardia patch | Verdict | Why |
| --- | --- | --- |
| `mac-async-root-frame-sink-teardown` | Taken, `0023` | tandem's main thread waits on the GPU process at each tab switch, close and open. See below |
| `viz-compositor-hang-watchdog` | Taken, `0024` | Nothing else notices a hung compositor thread. See below |
| `password-string-erase`, `os-crypt-decrypt-erase` | Taken, `0025` | Decrypted passwords stay readable in freed memory. A safety change, not a speed one |
| `mac-token-watcher-shared`, `mac-secure-enclave-token-watcher` | Dropped | 6 calls at launch, 0.15 to 0.42 ms each |
| `idle-timers-off` | Dropped | Its timers tick every 15 to 120 s, under 0.2 wakeups a second in all |
| `blink-memory-monitor-off` | Dropped | The monitor runs on Blink's non-waking task runner, so it never wakes an idle renderer. It read memory 1 to 8 times per renderer in 30 s |
| `safe-storage-no-silent-reset` | Not needed | `keychain/gate.rs` already stops Chromium when a used profile's key is missing or unreadable |
| `freeze-spares-live-connections` | Not applicable | It corrects `InfiniteTabsFreezing`, which is off in Chromium 158 and which tandem does not turn on |
| `mac-passkey-configured-cached` | Dropped | One call of about 9 ms at launch, against a 249 line patch |
| `keep-compositor-on-occlusion`, `hold-compositor-for-recent-tabs` | Dropped, not measured | They keep GPU memory for hidden tabs, which front relief works to free. Last frame already shows a returning tab in about 3 ms |

Chromium 160 fixes none of the first six rows.

## The wait at a tab switch

When a page's compositor goes, the browser process made a synchronous call to the GPU process. tandem takes one compositor away at each tab hide and close, so its main thread waits for the GPU's compositor thread to answer.

Background runs of a release build on the CEF before these patches, one run each, 22 December 2026, with other work on the Mac (load about 6):

| Compositor thread | Hangs over 100 ms | Tab switch p50, p95 | New tab p50, p95 |
| --- | --- | --- | --- |
| Idle | 0 | 21, 23 ms | 36, 39 ms |
| Busy with a WebGL page | 3, up to 135 ms | 22, 149 ms | 37, 39 ms |
| Busy with a heavier WebGL page | 1, 134 ms | 22, 94 ms | 35, 43 ms |
| Held 500 ms, freed 300 ms, by a test library | 14, up to 490 ms | 198, 504 ms | 421, 535 ms |

The longest stall sat in `mount_active_tab`, where the old page's view leaves the window and Chromium blocks on a message to another process.

No hang kept on the maintainer's Mac since 15 December names this call, out of 77. So it is real but not a common cause of hangs there.
