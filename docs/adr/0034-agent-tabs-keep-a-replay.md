# 0034. Agent tabs keep a replay

- Status: proposed
- Date: 2026-11-30

Builds on [0033](0033-agent-tabs-show-their-trail.md). The trail tells what an agent did in a tab. A replay shows it. Not to be confused with [0029](0029-recipes-replay-a-task-without-the-model.md): recipes run a task again, a replay is a short video that runs nothing.

## Context

The trail says "clicked History". It does not show where History was, or what the page looked like when the agent clicked it. A human checking an agent's work wants to see that.

A screen recording of the tab would show it, but hidden agent tabs do not paint. Chromium is told they are hidden (`was_hidden`, see `docs/performance.md`), so it throttles them. Keeping them painting to record them would cost CPU, memory and battery for every agent tab, all the time.

The engine can already capture a tab, painted or not, with `Page.captureScreenshot`, as the agent's own `screenshot` does. And when it aims at a target, it already finds that target's box.

## Decision

Each agent tab keeps one frame per step it takes: a picture of the page after each action that worked, marked where the action happened and captioned with the step's trail line. A "Replay" word on the control pill turns the frames into a short MP4 and plays it in a card over the page.

### Capture

- After each action that worked, the broker asks the page for a frame. Reading the page, a screenshot and a script make no frame: they change nothing on it.
- The engine captures the viewport with the same `Page.captureScreenshot` path the agent's screenshots use (`agent/capture.rs`), as JPEG at quality 70, scaled to at most 1280 pt wide.
- The frame carries a mark: a ring for a click, a hover or a drop, and a box around the field for typing, choosing or uploading. The engine remembers the node it aimed at, and looks up its box again when it captures. If the node is gone, as after a click that loaded a new page, the frame has no mark. A mark is never drawn where the target no longer is.
- An open dialog blocks the page, so the frame is skipped.
- A capture costs a DevTools round trip and a JPEG encode. Measured in a background run, see "Measured" below. The broker takes the frame after the action's result has gone back to the agent, while it still holds the page, so the agent never waits for it. A next action on the same tab waits for the frame to finish, which keeps frames in step order.
- `Page::frame` is a new engine method. The CEF engine implements it in `agent/replay.rs` (pure: the plan and the mark) and `agent/see.rs` (the DevTools calls, next to the agent's screenshots). DevTools JSON stays in the engine.

### Policy

- The broker owns when frames are taken: only for actions that worked, only on tabs it knows, and only while the setting is on. It holds no frames. Each one goes to a `FrameHook`, as steps go to the `TrailHook`.
- The broker has no way to hand a frame to an agent. No MCP tool, code mode call or recipe can read one.
- `tandem-settings` gains a `replay` section with `frames`, on by default. Settings > Privacy shows it as "Keep a replay of agent tabs". Turning it off stops capture at once and drops every frame already kept.

### Where frames are kept

- The shell posts each frame to the window that holds the tab. The chrome keeps it on the agent tab, in `model::replay`, next to the trail. Its caption is the trail line of the step it shows, worded by the same `words`, so frame and trail always match.
- A tab keeps its last 120 frames, and at most 24 MB of them. Older ones go first.
- Frames live in memory only. They go when the tab closes, when a taken tab goes back to the human, when the setting is turned off, and when tandem quits.

### The video

- "Replay" sits on the pill between "Steps" and the action, in `ink-2`, once the tab has a frame. Pressing it encodes the frames to an H.264 MP4 with AVFoundation (`AVAssetWriter`), on a background thread. No ffmpeg.
- Each step holds 0.8 s. Steps cross-fade over 200 ms, or cut with Reduce Motion on. Each picture is the frame fitted to the video, the mark in the accent, and the caption in mono under it, on `sheet`.
- AVFoundation writes to a file, so the MP4 goes in a temp folder of this profile's own, `$TMPDIR/tandem-replay-<profile hash>`. The file is deleted when its tab closes or goes back to the human, when newer frames make it stale, and when the window closes. The shell deletes the whole folder at launch and at quit, so nothing survives a relaunch, even after a crash. `$TMPDIR` is per user and is not backed up.
- It plays in a card over the page: a `sheet` with the panel radius and the one shadow, headed "Replay" in `caption` `ink-3`, with "Close" in `ink-2`. The card fades in and out over `fast`. Pressing the video plays it again.

### Where things live

- `tandem-core::trail` holds `Frame` and `Mark`, plain data. The engine makes them, the broker passes them on and the chrome draws them.
- `tandem-engine` gains `Page::frame`, `Unsupported` by default.
- `tandem-engine-cef::agent::replay` plans the capture and places the mark. `agent::see` runs it.
- `tandem-broker::frames` decides when to take a frame and hands it to the `FrameHook`.
- `tandem-settings::replay` holds the switch.
- `tandem-ui-mac::model::replay` keeps a tab's frames, works out the video's size, where each frame, mark and caption go, and the timeline, and tracks which video files exist and when each must go. Plain data with unit tests.
- `mac/replay/compose.rs` draws one picture, `mac/replay/encode.rs` writes the MP4, and `mac/controller/replay/` is the card, the player and the files.
- The shell (`apps/tandem-shell/src/replay.rs`) wires the hook and the setting, and empties the temp folder at launch and quit.

### Privacy

Frames are pictures of pages, which can show anything the page shows, passwords as dots included. So:

- They never leave this Mac. They are never in telemetry, never sent anywhere, and never readable by an agent.
- They are never written to disk, except the MP4 while its card can play it, in the temp folder above.
- Nothing survives the tab, a hand back, or a relaunch.

## Measured

On November 30 2026, on a debug bundle with the official CEF, on hidden agent tabs, with the agentbench fixtures served on 127.0.0.1. One `execute` script per run typed into `forms/contact.html` eight times, loaded `read/long.html` and scrolled four pages, in a background run from `scripts/check/agent-check.py`. Times are from the engine's `replay frame` log line.

| Run | Frames | Capture, ms |
| --- | --- | --- |
| First after launch | 1 | 1,232 |
| Second | 9 | 29 to 414, median 50 |
| Third | 12 | 37 to 65, median 50 |
| Fourth | 12 | 19 to 43, median 38 |

- A frame is 17 to 20 KB on the form and 88 KB on the long article. The 120 frame cap binds long before the 24 MB one on pages like these.
- A typical capture is right at the 50 ms line, and the first after launch, or one during a busy moment, takes far longer. So the frame is taken after the result goes back, as above, and a capture never adds to the action the agent waits on.
- In a script of actions in a row, the next action waits for the frame: about 40 ms each. Typing took 174 to 242 ms and scrolling 184 to 262 ms with frames on. Not yet compared with frames off on the same build.

## Consequences

- You can watch what an agent did in a tab, with where it clicked and typed, without asking it.
- Each action now costs a capture after it returns. A script of many actions in a row waits for each frame before its next action. If that shows up in `just bench-size` timings, the broker can skip a frame while another action is queued.
- A frame shows the page only after the action, not during it. A page that changes on its own between steps changes between frames.
- Memory grows by up to 24 MB per agent tab with a long run. The cap keeps it there.
- A replay of a taken tab shows only what happened since it was taken.
