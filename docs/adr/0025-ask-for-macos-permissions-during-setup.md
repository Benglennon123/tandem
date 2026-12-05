# 0025. Ask for macOS permissions during setup

- Status: accepted
- Date: 2026-11-28

## Context

Sites reach the camera, the microphone, location, Bluetooth and the screen through tandem. macOS asks the human about tandem itself the first time each one is used. Those prompts landed at bad moments: the Bluetooth prompt in the middle of a passkey sign-in, the camera prompt as a call starts. Each one also stacked on top of tandem's own site prompt.

## Decision

The first-run welcome gets a permissions step, after search and before the default browser. It lists notifications, passkeys, Bluetooth, camera, microphone, location and screen recording, with a button per row and an Allow all button that asks for each one not asked yet, one after another. Screen recording is asked last, because macOS sends the human to System Settings for it. A row that was turned off opens its pane in System Settings. Settings has the same list as a Permissions pane.

`crates/tandem-access` reads and asks for each one through its framework. It holds no state beyond the managers macOS needs kept alive. Passkey access stays in `tandem-passkeys`, which `tandem-access` calls.

Granting tandem access does not grant it to sites. A site still asks through tandem's own prompt, and the human answers per site.

## Consequences

- Most humans answer every macOS prompt once, during setup.
- Skipping the step changes nothing: each prompt still appears on first use, as before. Bluetooth is the exception, since Chromium does not ask for it. ADR 0057 asks when a sign-in starts.
- macOS cannot tell an unasked app from a refused one for screen recording. After a no in this run the row offers System Settings, and on a later launch it offers Allow again, which macOS ignores after the first time.
