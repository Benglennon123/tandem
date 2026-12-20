# README demo

The clip at the top of the repo README. You ask Claude Code to check sign-up on your local app. Claude works in its own tab in tandem while you keep reviewing a pull request. You click its tab to watch, and allow each step it asks about. Then it reports back in the terminal.

Nothing in it is staged. Claude Code is real and decides every step itself, so each take differs a little. Only the human is scripted, and the human never touches the OS:

- Points over the chrome go to the instant driver's pointer acts (`move`, `down`, `up`, `where`). The driver hands each one to the chrome view under it, the same handler a mouse reaches. See `crates/tandem-ui-mac/src/mac/controller/instant_driver/pointer.rs`.
- Points over the page go through Chromium's DevTools input, so hovers, clicks and scrolls are the page's own.
- The cursor in the clip is drawn afterwards, in ink, at the points the human script sent.

## Parts

- `launch.sh` starts "my app" on `localhost:3000` (`app_server.py`, the bench sign-up fixture) and tandem on a fresh profile in `/tmp/tandem-demo`, in a 1280 by 800 window.
- `terminal.py` runs Claude Code in a pseudo-terminal with only tandem's MCP server, types the prompt and logs every byte.
- `human.mjs` is the human: the pull request, claude's row, the Allow button.
- `record-window.swift` records only tandem's window with ScreenCaptureKit.
- `record.sh` runs one take with all of them.
- `compose.py` puts the terminal above the window and draws the cursor.
- `make-gif.sh` makes the README GIF.

## Make it

Build the app with `just bundle-shell --release`, then:

```sh
scripts/demo/record.sh /tmp/take
"${TMPDIR:-/tmp}/tandem-demo-venv/bin/python" scripts/demo/compose.py /tmp/take /tmp/take/demo.mp4
scripts/demo/make-gif.sh /tmp/take/demo.mp4 --width 960 --fps 12
```

The window shows over other apps for about a minute and never takes the keyboard. Recording needs Screen Recording permission for the app running the script. Agents ask the human before they run `record.sh`, as AGENTS.md says for anything on the desktop. Each take runs one real Claude Code session.

`scripts/demo/record.sh /tmp/take --off-screen` is a dry run: the same take with the window off screen, and no recording.
