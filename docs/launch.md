# Launch criteria

The bar tandem must clear before people outside use it. There are two gates, and they ask different things. The colleague trial asks whether tandem is a browser people keep using. The public launch also asks whether its agent tools are the cheapest there are.

Each criterion names how it is measured, the bar, and where we stand. "Not measured" means we have no number yet, and getting one is part of the work.

## Gate 1: colleague trial

A trial build goes to one colleague first, then a few more. It is the ad-hoc signed disk image from `just dmg`, sent by hand. It never updates itself: a new trial build is a reinstall, and trialists install the public release once it is out. So the choices in [releasing](releasing.md#before-the-first-public-release) that can never change, such as the bundle id and the update feed, can wait for Gate 2. The profile lives in `~/Library/Application Support/tandem`, named after the app, so tabs, sign-ins and history carry over to the public build.

### Before the first trial build

| Criterion | Measured by | Bar | Now |
| --- | --- | --- | --- |
| CI | `just ci-all` | Green, perf budgets untouched | Green |
| Smoke test | [smoke test](smoke-test.md) on the trial build | 22 of 22, apart from passkeys, or each failure listed under known gaps | Not run |
| Warm launch | `just launch-test`, 30 tabs | Window under 1 s | 267 ms |
| Own daily use | The human uses the trial build as the only browser for 5 working days | No lost tabs, sign-ins or downloads. No crash seen twice | Not started |
| Telemetry | Trial build made with `TANDEM_TELEMETRY_KEY` | Events reach PostHog from every trial install | Not built |
| Reinstall | Install trial build 1, use it, install build 2 over it | Session, sign-ins and history kept | Not run |

### Trial note

Send this with the disk image, so a trialist is not surprised:

- macOS blocks the first open, since the build is not notarized. Choose "Open Anyway" in System Settings, Privacy and Security.
- macOS may ask again for the camera, microphone, location and keychain after each new build.
- Passkeys work from your phone: choose to use a phone, then scan the QR code. Signing in with Touch ID comes in an update, once Apple approves it.
- Spotify, Netflix and other sites with protected music and video do not play. tandem leaves out Google's Widevine for now.
- Chromium's own text, such as its error pages, is in English only.
- Usage and crash reports are on by default. Settings, Privacy turns them off, and "Show what was sent" shows every event.
- New builds come by hand. Reinstall the public release once it is out, to get updates.
- Anything the smoke test found and we did not fix.

## The trial

Two waves, two weeks each, on Apple silicon Macs.

1. One colleague, a Zen user. Zen is the browser tandem is most like, so they will notice what it does better. Wave 2 starts once wave 1 passes.
2. Two to four more colleagues who ask to try it. Wanting it is part of the signal, so nobody is pushed.

- Each trialist makes tandem their default browser, imports from their old one in setup, and connects their agent through the `tandem-mcp` setup CLI.
- Send a second build in the middle of the trial, so a reinstall is tested on a Mac other than this one.
- Keep one shared list of broken sites: the URL, what they did and what they saw.
- Check in on day 2 for setup trouble, then at the end of each week.

### What to watch

From the events in [telemetry](telemetry.md). Install IDs are random, so ask each trialist for theirs (Settings, Privacy, "Show what was sent") if you want to match numbers to people. Ask first.

| Signal | Events | Bar at day 14, per trialist |
| --- | --- | --- |
| Daily use | Working days with an `app_started`, per install | 4 of 5 days in week 2 |
| Agent use | `agent_connected` per install per week | At least 3 sessions a week |
| Agent call errors | `agent_tool_called` with `ok` false, apart from `tool_error` | Under 5% of calls |
| Takeovers | `control_changed` to `human`, per agent session | No bar yet. Read `last_tool` to see what went wrong |
| Crashes | `$exception` | Crash free on 99% of launches. Every crash seen twice is fixed |
| Page health | `page_crashed`, `page_unresponsive`, `page_load_failed` per 1,000 loads | No bar yet. Compare with the human's own use |
| Page loads | `page_loads` | At least 90% under 3 s |
| Launch | `app_launched` `window_ms` | p90 under 1 s |
| Memory | `resources_sampled` `total_mb` against `loaded_tabs` | No bar yet. Look at the worst install |

### What to ask

The same questions at each check-in, so answers compare:

1. When did you open another browser, and why?
2. What did you ask your agent to do in tandem? Did it do it?
3. When did you take over from the agent, and why?
4. What felt slow?
5. What does your old browser do that tandem does not?
6. At the end: how would you feel if you could no longer use tandem? Very disappointed, somewhat, or not.

Answers to question 2 are the best source of new benchmark tasks. See [browser-bench](#browser-bench).

### Trial passes when

Wave 1:

- The trialist still uses tandem as their default browser at day 14, and would be very disappointed without it.
- Every broken site they found is fixed or written down as a known gap.
- They lost no data: tabs, sign-ins, passwords or downloads.

Wave 2, counting every trialist so far:

- At least half still use tandem as their default browser at day 14.
- At least half would be very disappointed without it.
- Every broken site is fixed or a known gap, and no one lost data.

## Gate 2: public launch

Gate 1 held through the trial, plus the following.

### Agent tools

The goal is the cheapest way for an agent to do real work in a browser: the lowest cost per task, in dollars, at the same pass rate, on tasks like modern work. Tokens and time follow from that. See [benchmarks](../bench/docs/methodology.md).

Every public number on cost comes from a release benchmark report, quoted as written. See [release](../bench/docs/release.md).

Tandem does not launch while another agent tool is cheaper. The launch bar is the lowest cost, or on par with the cheapest. On par means within 5%, at a pass rate at least as high.

| Criterion | Measured by | Bar | Now |
| --- | --- | --- | --- |
| Gap tasks | `just bench-gap`, Sonnet | On par or cheaper than browser-use on each of the 4 tasks | 3 of 4. `spa-virtual` is $0.048 against $0.041. Total $0.155 against $0.190 |
| Hard tier | `just bench-hard`, Sonnet | All 6 pass. On par or cheaper than browser-use in total | Not recorded |
| Full local suite | `just agentbench`, every harness. The human runs it | Pass rate at least the best baseline. Median cost per task the lowest, or on par. No area over 1.25 times the cheapest | Sonnet, 1 run, 34 tasks (`20261130T213001Z`): all pass, median $0.035 against $0.044 for the next cheapest. One run per task, so not a claim yet |
| Release benchmark | `just bench-release`, the protocol in `bench/release/protocol.toml`. The human runs it | Cheaper than each other harness with its interval below 1, at a pass rate no worse. See [release](../bench/docs/release.md) | Not run yet |
| Live sites | `just bench-online webvoyager`. The human runs it | Pass rate at least browser-use's | Not recorded |
| browser-bench | Our own suite, below, on every harness | The lowest cost, or on par, at the best pass rate | Not built |

### browser-bench

The local suite is easy: every tool passes every task, so it shows cost but not who copes. browser-bench is the suite we plan to build, harder and closer to modern work, and run every agent tool on.

- Tasks come from real work: what trialists asked their agents to do, and the jobs agents fail at in the hard tier today.
- Long jobs over big pages, signed-in apps, state across many steps, and pages that fight automation.
- Fixture sites on 127.0.0.1, seeded, so results repeat. Live sites stay in the online runs.
- Every harness runs the same tasks with the same model, as in [baselines](../bench/docs/methodology.md#baselines). It is built to be fair to them, so others can trust and quote it.
- The hard tier in `bench/` is its start.

### Signing and passkeys

Done over Christmas 2026, before the repo goes public.

| Item | Bar | Now |
| --- | --- | --- |
| Final bundle id | Chosen, reverse DNS on a domain we own. Apple grants the passkey entitlement to one App ID | `com.tandem-browser.tandem`. See [ADR 0036](adr/0036-bundle-id.md) |
| Final site domain | Chosen. It fixes the update feed URL in every build | `tandem-browser.com` |
| Apple Developer Program | Enrolled, about $99 a year. An organization account shows the company name and needs a D-U-N-S number | Enrolled as Silvercan limited, team `T48MUZ75F3` |
| Developer ID and notarization | Certificate and notarytool profile set up. See [releasing](releasing.md#one-time-setup) | Certificate made 2026-12-04, valid to 2028-01-03. App ID `com.tandem-browser.tandem` registered. Notarytool profile `tandem` stored |
| Passkey entitlement | Applied for on the macOS Browsers Passkeys request form, then granted, and in a provisioning profile. See [ADR 0011](adr/0011-passwords-and-passkeys-through-the-system-manager.md) | Applied for 2026-12-04 from the App ID's Capability Requests tab. Still Submitted on 2026-12-05. Not a release blocker: passkeys from a phone by QR code work without it, and Apple may want a released app to look at. Touch ID passkeys ship in an update once it is granted |
| Passkeys in agent tabs | Every passkey use shows the macOS sheet, so the human approves it. Apple may ask | Not checked |
| Sparkle keys | `just update-keys`, public key committed, private key backed up | Key made 2026-12-04 and its public half committed. The private key is in the release Mac's login keychain. Private key backed up 2026-12-04 |
| Hardened runtime | Camera, microphone, location, passkeys and heavy JavaScript pages work on the signed build | First notarized build 2026-12-04, from `just release 0.0.0 --try`. Chromium, JIT in pages and code mode, WebAssembly, WebGL, Widevine, downloads, ad blocking and extensions pass in a background run. The disk image opens with only Gatekeeper's "checked" note. Entitlements narrowed per process, see [ADR 0053](adr/0053-hardened-runtime-entitlements-per-process.md). Checked by hand on the signed build: camera, microphone, location and picture in picture. The camera crash it found is fixed, see `crates/tandem-engine-cef/src/switches.rs`. Bluetooth checked 2026-12-05 with a phone passkey. A startup crash on claude.ai's Google sign-in, from FedCM on CEF 158, fixed the same day. Saved passwords wait for ADR 0046 |
| Updates | A full update on this Mac with a local feed, then from the real feed | Local feed done 2026-12-04 with `--unsigned`. Real feed not run |
| First launch after an update | `app_launched` `window_ms` on the first launch of a signed build, under 2 s | Not measured |

### Browser

| Criterion | Measured by | Bar | Now |
| --- | --- | --- | --- |
| Memory | `just mem-bench`, tandem and Chrome, 3 runs, quiet Mac. The human runs it | No more than Chrome's at 10, 30 and 60 tabs and after the idle phase | Not measured |
| Scrolling | `--show-fps-counter` on the same long page as Chrome and Zen | No more dropped frames than Chrome | Not measured |
| Smoke test | On the launch build | 22 of 22 | |
| Release checklist | [releasing](releasing.md#before-the-first-public-release) | Every item done | In progress. Open: release benchmark, Widevine, repo public, first publish |

## Changing the bar

Change a bar here, in the same commit as the reason. Lower one only when the trial shows it measures the wrong thing, never because a build misses it.
