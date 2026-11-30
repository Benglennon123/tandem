# 0026. Chromium only, no light engine or escalation

- Status: accepted
- Date: 2026-11-29

Supersedes [0001](0001-two-engines-behind-one-broker.md).

## Context

[ADR 0001](0001-two-engines-behind-one-broker.md) put two engines behind the broker. Agents would run in our own light engine, and escalate to a visible Chromium tab when a page needed more.

The light engine had a lean DOM, html5ever, V8 with DOM bindings and its own network layer. It never got layout, `fetch` from script, module scripts or input. Most real sites need at least one of those. The [research](../research.md#the-light-engine-risk-and-priority-order) on layout-less engines says the same: they lose on reliability across real sites, and the gap does not close.

So most agent tasks would escalate anyway. That is the revisit condition 0001 named. Keeping both engines meant two ways to load a page, two ways to read it, an escalation path in the broker, an `escalate` tool agents had to learn, and a headless daemon, `tandemd`, built only around the light engine.

## Decision

tandem runs on one engine for now: Chromium through CEF, for the human's tabs and the agents'.

- Delete `crates/tandem-engine-lite` and its network layer. Nothing else used its redirects, charsets or cookie handling.
- Remove escalation: the `escalate` MCP tool and its code mode binding, `Broker::escalate`, the retry on `Unsupported`, `CannotEscalate`, `Action::Escalate` and the "escalated first" handoff step. `click` and `type_text` no longer report an engine.
- Keep `EngineError::Unsupported`. CEF still returns it for what it cannot do yet. It is now an error, not a signal to move.
- Delete `apps/tandemd`, `just run` and `just mcp`. Development runs the app in the background, as `scripts/dev/launch-test.sh` does.
- Broker and MCP tests run on small recording engines of their own, which load nothing. ADR 0027 removed the shared fake engine once agent tabs ran in Chromium.
- Keep `tandem-v8` and `tandem-codemode`. Code mode still runs on V8.
- Keep the `EngineBackend` and `Page` traits and `EngineKind`, which now has only `Cef`. The broker stays free of Chromium, and its tests stay fast.

We make CEF fast and agent-ready instead of keeping a second engine.

## Consequences

- One way to do each thing. Agents open a tab, and it is a real Chromium tab the human can see and take over.
- Every agent tab costs a Chromium renderer. Memory per agent is higher than the light engine promised. That is now a performance problem to solve in CEF, see [performance](../performance.md).
- Agent tabs need the app. There is no headless build for CI. Tests that need a browser launch the app in the background.
- CEF has no accessibility tree or input for agent tabs yet. Until it does, `snapshot`, `click` and `type_text` return `Unsupported`.
- A second engine can come back behind the same traits if a later one, such as Servo, earns it. That would be a new ADR.
