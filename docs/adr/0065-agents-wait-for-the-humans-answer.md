# 0065. Agents wait for the human's answer

- Status: proposed
- Date: 2026-12-07

Amends [0037](0037-agents-ask-before-what-cannot-be-undone.md), which had the agent end its run and tell the user.

## Context

When an agent tried something that cannot be undone, the broker held it and the agent's call failed with `needs_approval` at once. The error told the agent to end the run and tell the user. So the agent ended its turn. The human allowed the action in the panel, it ran, and then nothing happened until they typed "continue" in their chat.

The human already answered in tandem. Asking them to say so again in another app is a second approval for one decision.

## Decision

- The held action still throws `needs_approval` in the agent's code, so the run stops before steps that depend on it.
- `execute` and `run_recipe` then wait for the human before they return. The result carries `approval.answered`, one line per tab in the human's words, such as "the human allowed click "Send", and it ran". That answer is told once, here, not again in the next result or the tab list.
- The wait ends when the human answers, takes over, or closes the tab. It is at most 10 minutes. After that the result lists `approval.still_waiting`, and the agent tells the user as before.
- While it waits, the server sends an MCP progress notification every 10 seconds when the client gave a progress token, so clients that reset their timeout on progress keep the call open.
- The error now tells the agent to let the run end and not end its turn.

## Consequences

- One answer in tandem is enough. The agent carries on in the same turn.
- A client with a short fixed tool timeout and no progress reset may still time out a long wait. The held action is unaffected: the human's answer still runs it, and the next result says so.
- The broker holds the call open, so an agent waiting on the human uses no model turns.
