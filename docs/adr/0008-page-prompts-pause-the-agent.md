# 0008. Page prompts are drawn by tandem and pause the agent

- Status: proposed
- Date: 2026-11-26

## Context

Pages ask for things only a person should grant: the camera, the microphone, the screen, location, notifications and the clipboard. They also open JavaScript dialogs: `alert`, `confirm`, `prompt` and "Leave site?".

With no handlers, CEF 156 in our embedding does this. We checked it against a local test page.

- Tabs in the chrome use Alloy style. `alert()` blocks the page and nothing appears on screen, so the tab hangs. The camera and microphone are denied without asking. Location and `Notification.requestPermission()` never answer.
- Agent pages open in CEF Views windows, which use Chrome style. They show Chrome's own prompts. The prompts look like Chrome and do not say an agent is involved. If an agent is driving, it does not know it is blocked.

An agent must never answer these for the human, and must know when it is waiting.

## Decision

- `tandem-engine-cef` implements `JsdialogHandler` and `PermissionHandler` for every browser. Each request becomes a `Prompt` for a `PromptHost` the app installs. The app draws a `TabPrompt` (`tandem-ui-mac`) over the page's view, so the prompt is scoped to its tab.
- Permission answers are kept per origin in `<profile>/permissions.json` (`tandem-session::SitePermissions`). A saved answer is reused without asking. A saved allow is never reused for a page an agent drives. The human decides each time.
- `Page::set_owner` gives a page its agent's name and an attention hook. While a prompt is open on an agent's page, the broker moves the tab to `AwaitingHuman` with a one-line reason. Once the human answers, the tab goes back to the agent. A tab the human took over, or one the agent had already handed over, stays as it was.
- Web notifications skip Chromium. A renderer shim replaces the `Notification` constructor and sends title, body and tag to the browser process. There the frame's real origin is checked against the saved answer, and the app posts through `UNUserNotificationCenter`.
- Permission types we do not ask about are denied, so no page waits forever.

## Consequences

- Prompts look like tandem and say which agent is asking. Agents see `Paused` with a reason instead of hanging.
- Chromium also remembers prompt-style answers (location, notifications, clipboard) in its own profile once we accept or deny. Those requests then skip our handler. Forgetting a site means clearing both stores. There is no settings page yet.
- A page that keeps the `Notification` constructor before its first task gets Chromium's, which shows nothing. Service worker `showNotification` is not covered.
- macOS asks for camera, microphone and location access through the usage strings in the bundle's Info.plist. Notifications need the app bundle.
