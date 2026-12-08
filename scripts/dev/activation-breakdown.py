#!/usr/bin/env python3
"""Splits the time from a click to a prerendered page on screen into its parts.

Reads the traces `just instant-bench --trace <dir>` writes, one per link click,
and prints for each the steps from the browser getting the button's release:

  click     the old page's click event starts
  nav       the browser hears the navigation start
  act       the browser activates the prerendered page
  r-act     the new page's renderer runs the activation
  bmf       its first main frame starts, and how long it ran
  swap      the display compositor draws and swaps that frame
  fcp       the first contentful paint the page reports

Times are ms after the release. Clicks not served by a prerender are skipped.
Medians close the table. Usage: activation-breakdown.py <dir> [<dir>...]
"""

import json
import statistics
import sys
from pathlib import Path


def first(events, pred):
    return next((e for e in events if pred(e)), None)


def breakdown(events):
    events.sort(key=lambda e: e.get("ts", 0))
    begin = [e for e in events if e.get("name") == "RenderFrameHostImpl::BeginNavigation"]
    activate = first(events, lambda e: e.get("name") == "PrerenderHost::Activate")
    if not begin or not activate:
        return None
    nav = [e for e in begin if e["ts"] <= activate["ts"]][-1]
    ups = [e for e in events if e.get("name") == "RenderWidgetHostImpl::ForwardMouseEvent" and e["ts"] < nav["ts"]]
    if not ups:
        return None
    t0 = ups[-1]["ts"]
    rel = lambda e: None if e is None else (e["ts"] - t0) / 1000
    end = lambda e: None if e is None else (e["ts"] + e.get("dur", 0) - t0) / 1000
    after = lambda e: e.get("ts", 0) >= t0
    click = first(events, lambda e: after(e) and e.get("name") == "EventDispatch" and e.get("args", {}).get("data", {}).get("type") == "click")
    ract = first(events, lambda e: after(e) and e.get("name") == "WebViewImpl::ActivatePrerenderedPage")
    if ract is None:
        return None
    pid, tid = ract["pid"], ract["tid"]
    # What the new page's main thread was running when the activation arrived.
    busy = [e for e in events if e.get("pid") == pid and e.get("tid") == tid and e.get("ph") == "X"
            and e.get("name") == "ThreadControllerImpl::RunTask" and e["ts"] < ract["ts"] and e["ts"] + e.get("dur", 0) > activate["ts"]]
    busy_src = busy[0].get("args", {}).get("src_func", "") if busy else ""
    bmf = first(events, lambda e: e.get("pid") == pid and e["ts"] >= ract["ts"] and e.get("name") == "ProxyMain::BeginMainFrame")
    swap_from = bmf["ts"] + bmf.get("dur", 0) if bmf else ract["ts"]
    swap = first(events, lambda e: e["ts"] >= swap_from and e.get("name") == "Display::DrawAndSwap")
    fcp = first(events, lambda e: e.get("pid") == pid and e["ts"] >= t0 and e.get("name") == "firstContentfulPaint")
    return {
        "click": rel(click),
        "nav": rel(nav),
        "act": end(activate),
        "r-act": rel(ract),
        "bmf": rel(bmf),
        "bmf-ms": None if bmf is None else bmf.get("dur", 0) / 1000,
        "swap": end(swap),
        "fcp": rel(fcp),
        "busy": busy_src,
    }


def main():
    rows = []
    for d in sys.argv[1:]:
        for f in sorted(Path(d).rglob("*.json")):
            b = breakdown(json.loads(f.read_text()))
            if b:
                rows.append((f"{f.parent.name}/{f.stem}", b))
    keys = ["click", "nav", "act", "r-act", "bmf", "bmf-ms", "swap", "fcp"]
    fmt = lambda v: "-" if v is None else f"{v:.1f}"
    print(f"{'click':40}" + "".join(f"{k:>8}" for k in keys) + "  busy when activated")
    for name, b in rows:
        print(f"{name:40}" + "".join(f"{fmt(b[k]):>8}" for k in keys) + f"  {b['busy']}")
    if rows:
        med = {k: statistics.median([b[k] for _, b in rows if b[k] is not None] or [0]) for k in keys}
        print(f"{'median of ' + str(len(rows)):40}" + "".join(f"{fmt(med[k]):>8}" for k in keys))


if __name__ == "__main__":
    main()
