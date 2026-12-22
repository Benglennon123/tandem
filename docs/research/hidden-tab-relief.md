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

Not built. A follow-up for the next CEF rebuild, on top of patch 0011, which already answers `Tandem.*` methods in CEF's DevTools controller without a session:

- `content/public/browser/render_process_host.h`: add `virtual void NotifyMemoryPressure(base::MemoryPressureLevel level) {}`.
- `RenderProcessHostImpl::NotifyMemoryPressure`: `child_process_->OnMemoryPressure(level)` on every platform. The renderer's `ChildThreadImpl::OnMemoryPressureFromBrowserReceived` sets the level in that process, so Blink, V8, the compositor and PartitionAlloc drop what they drop on macOS's own warning.
- `cef/libcef/browser/devtools/devtools_controller.cc`: `Tandem.relieveRenderer` with `params.level`, `moderate` or `none`, sent to `inspected_contents_->GetPrimaryMainFrame()->GetProcess()`. The level is a state, not an event, so tandem sends `none` when the tab is shown again.

The engine side is the module tried below, kept on the local branch `t3/mem-hidden-live-tabs-experiment` (`crates/tandem-engine-cef/src/embed/hidden_relief.rs`). It waits N seconds after `LivePage::set_hidden(true)` and sends to that tab only if it is still hidden from the same hide. With the patch it would send `Tandem.relieveRenderer` instead of the DevTools call, and `none` on show. That opens no session, so prerendering stays on.

## Measured

`TANDEM_HIDDEN_RELIEF_SECS=N` sent `HeapProfiler.collectGarbage` to each tab hidden for N seconds. `just mem-quick --off-screen --hold 75`, 3 runs each, alternating, one batch, December 21 2026:

| Variant | Total | Browser | Renderers | GPU |
| --- | --- | --- | --- | --- |
| Baseline | 868 MB (866 to 890) | 73 MB | 327 MB | 450 MB |
| 10 s | 896 MB (894 to 900), +28 MB, +3% | 101 MB | 322 MB | 454 MB |
| 30 s | 891 MB (866 to 902), +23 MB, +3% | 101 MB | 322 MB | 451 MB |

- Renderers fell 5 MB, within noise. The app page's renderer read 99 to 108 MB in every variant. A hidden page's V8 heap already shrinks on its own: V8's memory reducer runs once the page is hidden and idle.
- The browser process grew 28 MB in every run, the cost of a DevTools session on each hidden tab.
- A loss on memory alone, so the return cost and `just mem-day` were not run. It would also have turned prerendering off in each relieved tab.

What could still pay is what a GC does not reach: Blink's caches, decoded images and PartitionAlloc's free pages in the hidden tab's renderer. Only the patch above can signal one renderer. Front relief already sends pressure while tandem is quiet, but on macOS it never reaches a renderer, so how much the patch frees is unknown until it is built. Measure it with the same `mem-quick` batch, then on a 2 page `mem-day`.
