# 0022. Code mode next to the MCP tools

- Status: superseded by [0031](0031-code-mode-is-the-only-way-in.md)
- Date: 2026-11-28

## Context

Agents drive tandem through MCP tools: one call per step. Each result goes back through the model, so a task such as "open the page, find the buy button, click it" takes four round trips. Every snapshot, often thousands of nodes, lands in the agent's context even when it needs one node.

Cloudflare's "code mode" and Anthropic's "code execution with MCP" take another route. The agent writes a short program against a typed API. A sandbox runs it, and only what the program returns goes back. Models write code well, the round trips collapse into one, and large intermediate results stay in the sandbox.

We already embed V8 for the light engine.

## Decision

Add one MCP tool, `execute`, next to the existing tools. It takes JavaScript, the body of an async function, and runs it against a `tandem` object with the same actions as the tools. The tool description carries the TypeScript declarations of that object.

- `tandem-codemode` runs the code. Each run gets a fresh V8 isolate with no network, file system or timers, only the language, `console`, `URL`, `URLSearchParams` and the bindings the host installs. `URL` and `URLSearchParams` follow the URL Standard, through the `url` crate. Limits: 60 s, 128 MB of heap, 32 KB of logs. Hitting the heap limit stops the code, not the browser.
- API calls are synchronous. The script thread sends each one to the MCP task and waits for the answer, the same pattern the light engine uses for script fetches. `await` still works on them.
- `tandem-mcp` owns the API: `code/api.js` binds it, `code/api.d.ts` declares it and `code/api.rs` maps each call onto the broker as the calling agent. Ownership, control and escalation work exactly as for the tools.
- `tandem.find` filters a snapshot inside the sandbox, so the common case returns a few nodes.
- `tandem-v8` holds the one V8 platform per process, since V8 aborts if both the light engine and code mode initialize it.
- The tool sits behind the `code-mode` feature of `tandem-mcp` and `tandemd`, because V8 is a large download and `cargo test --workspace` must not need it. The shell's `cef` feature turns it on, along with V8 in the light engine, so the app always offers it.

We keep the plain tools. Some agents and clients do better with them, and they stay the simplest way in.

## Consequences

- A multi-step task is one call, and only its answer enters the agent's context.
- The API is now defined in two places, the tools and `api.js`. A test checks that every op is bound, declared and dispatched.
- Calls run one at a time. `Promise.all` over several tabs does not run them in parallel.
- The app now ships V8. A release build grows by about 43 MB stripped, about 15 MB compressed, on top of roughly 330 MB of Chromium. The light engine shares it and now runs page scripts in the app.
- Agent code runs inside the browser process. The isolate is the boundary: it can do nothing the agent could not do with the tools.
