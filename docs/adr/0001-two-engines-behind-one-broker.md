# 0001. Two engines behind one broker

- Status: superseded by 0026
- Date: 2026-11-23

## Context

tandem serves two very different users.

The human needs a real browser. Pages must look and behave exactly as in Chrome. Logins, CAPTCHAs and 2FA must work.

Agents need something else. They read structure, not pixels. Many run at once. Each one should be cheap in memory and start fast.

One Chromium instance per agent is heavy. A single Chromium shared by everyone makes ownership and isolation hard, and still pays for layout and paint that agents never look at.

## Decision

Run two engines behind one broker.

- **Human view.** A Rust shell embeds Chromium via CEF (cef-rs).
- **Agent workers.** Our own light engine in Rust. html5ever for parsing, a lean arena DOM, V8 via rusty_v8 (as Deno does), a network layer with a cookie jar, and accessibility tree output. No layout, no paint.
- **Broker.** A Rust core owns tabs, sessions, per-agent workspaces, locks, handoff, takeover and the action log. Engines sit behind the `EngineBackend` trait in `tandem-engine`.
- **Shared session.** Cookies and storage live in `tandem-session`, outside both engines. Both read and write it.
- **Escalation.** When the light engine cannot handle a page, or a human is needed, the broker moves the tab to CEF under the same tab ID and session.

## Consequences

Easier:

- Many agent workers at low cost.
- The human sees real Chromium, so sites work.
- Engines are swappable. Servo could be a third backend later.
- Engine crates build and test without CEF.

Harder:

- We own a browser engine. Web compatibility in the light engine will always trail Chromium. Escalation is the safety valve.
- Cookie sync with CEF's cookie manager must be correct in both directions.
- Escalation reloads the page. In-memory JS state is lost.
- Two engines to debug when a site misbehaves.

Revisit if the light engine's compatibility gap means most real tasks escalate anyway.
