# Hidden tab relief

Can a hidden live tab, such as the tab left last, cost less without unloading it? First looked at on December 21 2026, CEF 158.

## What CEF 158 can aim at one renderer

| Route | Reaches one renderer | Cost | Verdict |
| --- | --- | --- | --- |
| `Memory.simulatePressureNotification` | No. It runs `base::MemoryPressureSource::SimulatePressureNotification` in the browser process only | | Already sent by front and background relief. The browser process passes it on to the GPU and network processes only |
| The browser forwarding pressure to renderers | No, on macOS. `RenderProcessHostImpl::OnMemoryPressureLevelUpdated` calls `child_process_->OnMemoryPressure` only on Android, CastOS and Fuchsia | | Needs a patch, below |
| `HeapProfiler.collectGarbage` through the tab's DevTools | Yes. It posts `v8::debug::ForceGarbageCollection` to the page's isolate, a full V8 and Oilpan collection | Opens a DevTools session on the tab for its life. Chromium turns prerendering off in a page with a CEF-attached session | Loss, measured below |
| `Memory.forciblyPurgeJavaScriptMemory` | Yes | Calls `LocalFrame::ForciblyPurgeV8Memory`, which ends the page's script context. The page stops working | Not usable |
| `Memory.prepareForLeakDetection` | Yes | Stops keepalive loaders such as `EventSource`, and fails while a worker runs | Not usable |
| `Page.setWebLifecycleState` frozen | Yes | | Measured before. Frees nothing more than hiding |

So without a patch only a V8 collection can be aimed at one hidden tab. Blink's caches, the compositor's decoded images and PartitionAlloc's free pages answer only to a memory pressure signal inside the renderer.

## The patch for a real per-renderer signal

Built and measured on December 22 2026, and not adopted. It stays on the local branch `t3/mem-hidden-relief-patch-experiment`, as CEF patch 0022 and `crates/tandem-engine-cef/src/embed/hidden_relief.rs`.

- `Tandem.relieveRenderer` in CEF's DevTools controller, with `params.level` `moderate` or `none`, sent to every renderer that holds a frame of the page. A renderer that also holds a page on screen is skipped for `moderate`. It opens no DevTools session, so prerendering stays on.
- It calls `child_process_->OnMemoryPressure(level)` in `RenderProcessHostImpl`, which macOS never does by itself.
- tandem sends `moderate` once a tab has been hidden for `TANDEM_HIDDEN_RELIEF_SECS`, and `none` when it is shown again.

## Measured

### A forced collection through DevTools

`TANDEM_HIDDEN_RELIEF_SECS=N` sent `HeapProfiler.collectGarbage` to each tab hidden for N seconds. `just mem-quick --off-screen --hold 75`, 3 runs each, alternating, one batch, December 21 2026:

| Variant | Total | Browser | Renderers | GPU |
| --- | --- | --- | --- | --- |
| Baseline | 868 MB (866 to 890) | 73 MB | 327 MB | 450 MB |
| 10 s | 896 MB (894 to 900), +28 MB, +3% | 101 MB | 322 MB | 454 MB |
| 30 s | 891 MB (866 to 902), +23 MB, +3% | 101 MB | 322 MB | 451 MB |

- Renderers fell 5 MB, within noise. The app page's renderer read 99 to 108 MB in every variant. A hidden page's V8 heap already shrinks on its own: V8's memory reducer runs once the page is hidden and idle.
- The browser process grew 28 MB in every run, the cost of a DevTools session on each hidden tab.
- A loss on memory alone, so the return cost and `just mem-day` were not run. It would also have turned prerendering off in each relieved tab.

### The per-renderer pressure signal

`just mem-quick --off-screen --hold 75`, 3 runs each, one batch, December 22 2026, on a CEF with patches 0021 and 0022:

| Variant | Total | Browser | Renderers | GPU |
| --- | --- | --- | --- | --- |
| Off | 886 MB (879 to 887) | 84 MB | 328 MB | 451 MB |
| 10 s | 884 MB (879 to 891), -2 MB | 83 MB | 328 MB | 454 MB |
| 30 s | 877 MB (873 to 884), -10 MB, -1% | 83 MB | 318 MB | 454 MB |

- No clear gain. The ranges overlap, and 10 s frees nothing.
- The signal does arrive. A probe page that drops objects every second logged when they were collected, 2 runs each. With relief at 10 s the first collection came 10.1 and 10.2 s after the hide. With it off, V8 ran its own at 17.6 and 17.8 s. The probe's renderers ended at the same size either way.
- So for these pages the signal only brings forward what a hidden page does by itself. Blink's caches and decoded images, the hope for this patch, did not show up as a saving.
- As a loss, the return cost and `just mem-day` were not run. The fixtures are local pages, so a real page with large image caches could still differ. That was not measured.
