# 0031. Code mode is the only way in

- Status: accepted
- Date: 2026-11-29

## Context

[ADR 0022](0022-code-mode-next-to-mcp-tools.md) put `execute` next to the MCP tools, one per action. By #114 there were 24 tools, and their definitions were sent every turn. #114 added a code profile, `TANDEM_MCP_TOOLS=code`, that kept only `execute` and `screenshot`, and measured both on the agent benchmark.

57 tasks, 3 runs each, Opus 5.5, both on the same build at the same time:

| Profile | Tools | Tokens per turn | Pass | Median tokens | Median cost | Total cost |
|---|---|---|---|---|---|---|
| full | 24 | ~11,900 | 156/162 | 59,576 | $0.058 | $12.10 |
| code | 2 | ~3,300 | 159/162 | 25,498 | $0.051 | $11.16 |

Code only passed as often or more, used 57% fewer tokens, and cost less on 9 of 10 tags. `chore` was the exception: 8 turns against 5, because agents changed rows one call at a time.

The repo keeps one clear way to do a thing, so the loser goes.

## Decision

- The MCP server offers `execute` and `screenshot`. With recipes on, it also offers `list_recipes`, `run_recipe` and `save_recipe`, which a script cannot call.
- `screenshot` stays a tool because a script gets an image only as base64 text, which the model cannot see.
- The per-action tools, the profile and `TANDEM_MCP_TOOLS` are deleted. Every action is in the `tandem` API in `crates/tandem-mcp/src/code/api.d.ts`, and all logic stays in the broker.
- The `code` argument's description shows a bulk loop, to close the `chore` gap.
- `code-mode` stays a cargo feature of `tandem-mcp`. The app always turns it on, through the shell's `cef` feature. Without it, the server offers only `screenshot`. This keeps V8 out of `cargo test --workspace`, so `just ci` needs no V8 download and stays fast, and tests still need no network. The `tandem` API mapping in `code::api` is plain Rust, so `just ci` still tests every action through the broker. `just check-v8` runs `execute` end to end.

## Consequences

- An agent's tool list is about 3,300 tokens a turn, not 11,900.
- There is one place to add an action: an op in `code/api.rs`, `api.js` and `api.d.ts`. No tool to mirror.
- The `execute` description must stay under Claude Code's 4,096-character cap, or agents never see the end of the API. A test in `code/tool.rs` enforces it.
- A `tandem-mcp` build without `code-mode` cannot drive a page. Only tests build it that way.
- The benchmark has one `tandem` harness, and it is code only.
