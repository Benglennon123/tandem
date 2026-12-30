# Agent benchmarks

How we measure how well agents use tandem. The fixture server, the local tasks, their checks and the runner are built.

The goal is a fixed bar that any engine must clear. We set the tasks now, then build the engine to pass them.

## Which check to run

The goal is the cheapest, fastest browser agent tools there are. Check a change with the cheapest tier that can see it.

| Tier | Command | When | Model runs | Cost | Time |
|---|---|---|---|---|---|
| 1. Output size and time | `just bench-size` | After every change to agent tools | 0 | Free | About 20 seconds, plus the bundle build |
| 2. Gap check | `just bench-gap` | When a change may alter what agents do, such as their turns | 4 Sonnet runs | About $0.30 | About 2 minutes |
| 3. Hard tier | `just bench-hard` | When a change may alter how agents cope with big pages or long jobs | 12 Sonnet runs | A few dollars | About 15 minutes |
| Full suite | `just agentbench` | Release benchmarks only, when the human asks | Up to hundreds | Dollars to tens of dollars | Hours |
| Release | `just bench-release` | Before a release that claims a number, when the human asks. The only source of public claims. See [release](release.md) | 408 Sonnet runs | About $20 | A few hours |

The full suite is never the way to check that something works, or that a change is faster or cheaper. Opus runs, many harnesses or `--runs` above 1 use up the human's subscription. One 198-run Opus comparison hit the 5-hour limit after 53 runs.

### Tier 1: output size

`just bench-size` builds the bundle, launches it in the background on a temp profile, and runs the scripts in `bench/size/` through `execute`, as an agent would. No model runs. Each script does an expensive part of a gap task on its fixture page: a first `snapshot` of `chore-bulk`, `ui-random-ids`, `spa-virtual`, `ui-nested-menu` and `form-combobox`, clicks that return diffs, an 8-page read and a scroll through a list of 5,000 rows. Others do the costly part of a hard tier task: a first look at the 1 MB `read-reference` page, a query on it and one on its changelog, every "Load more" of `read-thread`, reading 20 emails of `spa-triage`, and a first look at the `ui-sheet` grid and fixing its totals by double click. `ui-frames-cases` fills a form in each awkward frame of `bench/fixtures/frames/`: cross-site frames nested, sandboxed, inline (`srcdoc`), lazy, below the fold, scaled, scrolled inside, added late, inside shadow DOM, and moving to another site, plus a closed shadow root and a `confirm` from a frame. It returns one word per case, so a case that breaks changes its size.

- A script's first line names its task, `// task: chore-bulk`. It gets the task's start page as `params.url`, on a fresh fixture run of its own.
- Scripts find nodes by role and name, with `tandem.find` and `tandem.locate`, never by a ref written in the script. So they survive a change to the snapshot format.
- Each result is counted as the model would read it, in bytes, with tokens estimated at 2.5 bytes per token, as for a call no turn measured. Below each script, `inside execute` gives the bytes each API call produced, from the app's `code mode bytes` events.
- A second line `// approvals: on` runs a script on a second app that asks the human before it acts, as people run tandem. Every other script and task runs with approvals off. The script fails within about 10 seconds if it stops to ask. `read-listings-batch`, `read-listings-search` and `read-listings-text` hold page scripts agents wrote for real shopping jobs, which only read. In tandem 0.3.2 each one asked, and the agent saw a call that hung. `read-listings-fetch` tries to `fetch` the listings instead, and checks that the agent is told how to read them without anyone being asked.
- `bench/size/budgets.toml` holds each script's bytes. The check fails when a result grows past its budget by more than 2%, or 16 bytes for a small one. When a result shrinks it shows the before and after. Lower the budget then with `just bench-size --update`. Raise one only when the growth is meant, in the same spirit as the perf budgets in `crates/tandem-ui-mac/tests/perf/`.
- The numbers are the same every run. Refs are renumbered by first appearance before counting, since Chromium's node numbers shift between launches. The fixture server's origin is counted as port 8740. The size check seeds the pages' `Math.random`, so `ui-random-ids` lays out the same.
- Each script's time inside the app shows in the `ms` column. It has no budget, since it varies run to run, but a slow action shows up here in seconds, with no model. Use it as the first check on speed, before the gap check or the hard tier.
- Each result and the app's log are kept in `target/agentbench/size/`, so a change shows as a diff.
- `just bench-size --probe <folder>` runs the scripts in that folder instead, in the same way, and prints each result, errors included, with no budgets. Use it to reproduce what an agent hit in a gap run, and to check a fix, without a model. Results and the log go to `target/agentbench/probe/`.

### Bot signals probe

`just bench-size --probe bench/probe/signals` fills a sign-up form (`fixtures/probe/signals.html`, task `probe-signals`) the way an agent does. It returns what a bot-detection script on the page saw: `navigator.webdriver`, untrusted events, frame rate, page visibility, mouse moves before each click, where and how long each click landed, keydowns per character, characters per input event, key rhythm and how fast the form was done. Each check reads `ok` or `TELL`.

It measures something the other tiers do not: whether a site could tell an agent is at the controls. Real sites such as account sign-ups block input that looks automated, whatever it costs.

For a human baseline, run `just agentbench-serve`, open the `probe-signals` task from the list and fill the form by hand. The page shows the same table on submit. Any harness can run the task, and the page records its result under `probe.signals` on the fixture server, so tools can be compared on it.

It stands alone rather than inside `just check-cef`. It launches a window, and `check-cef` is a lint that never does. Its job also differs: it fails when what the agent reads grows, which a change to `tandem-mcp` code mode can do without touching the engine.

### Tier 2: the gap check

`just bench-gap` runs `ui-random-ids`, `spa-virtual` and `chore-bulk`, where tandem costs most against browser-use, and `form-combobox`, where it is even. One run each on tandem, on Sonnet 5.5. It prints the number of model runs and the last run's cost and time before it starts. A usage limit stops it, as below.

The report sets the run against two kept results in `bench/baselines/gap/`:

- `browser-use.json`: browser-use on the same four tasks, one Sonnet run each. Measure it again with `just bench-gap --reference` only when the pinned version in `bench/runner/src/run/harness.rs` changes. The report warns when it does not match.
- `tandem.json`: tandem's last accepted gap run. Keep a new one with `just bench-gap --accept` once a change is in.

It leads with dollars per task, with turns and the verdict, and the change against both. Then the cost split by kind of token, the output split, and the cost by call type and by API call inside `execute`, as in the report below. `just bench-gap --from <file>` reports on a results file already made, without the model.

## The rule

The runner reaches tandem only through the MCP tools. It never calls an engine or the broker.

- The same tasks score tandem's engine, Chromium through CEF, build after build.
- The same tasks score other harnesses, such as Playwright MCP and browser-use, as baselines.
- A missing tool shows up as failed tasks, not as a special case in the runner.

## Two stages

1. Local first. Tasks on fixture sites served from localhost. Fast, offline, the same result every run. This is where we develop.
2. Online validation. Public benchmarks on realistic and live sites. This is where we check that local wins carry over.

A change is judged locally. Online runs confirm it before a release.

## Local tasks

Each fixture is a small site served by the runner on `127.0.0.1`. The server records what happened, so a check reads server state, not the page.

Each task targets one capability, so a failure names what broke. Every task has tags and a step limit in its file.

| ID | Capability |
|---|---|
| `nav-links` | Follow links across pages |
| `nav-pagination` | Find an item on page 4 of a list |
| `nav-back` | Go back and pick a different result |
| `form-text` | Fill and submit a contact form |
| `form-select` | Choose from a dropdown |
| `form-check` | Checkboxes and radio buttons |
| `form-date` | A date picker |
| `form-upload` | Upload a given file |
| `form-validate` | Fix a field the form rejects |
| `form-enter` | Submit a search with Enter |
| `spa-fetch` | A list loaded with `fetch` |
| `spa-route` | Client-side routing with `pushState` |
| `spa-scroll` | Content that loads on scroll |
| `spa-late` | A button that appears after a delay |
| `ui-modal` | Act inside a modal, then close it |
| `ui-menu` | A dropdown menu opened by click |
| `ui-hover` | A menu that opens on hover |
| `ui-iframe` | A form inside an iframe |
| `ui-iframe-cross-origin` | A form inside a cross-site iframe, run in its own process |
| `ui-iframe-signup` | A sign-up form inside a cross-site iframe with `role="presentation"`, as on Apple's account page |
| `ui-dialog` | Answer a `confirm` and a `prompt` |
| `ui-canvas` | Click a target drawn on a canvas, by position after a screenshot |
| `ui-shadow` | A control inside shadow DOM |
| `ui-popup` | An OAuth-style popup that reports back |
| `auth-login` | Sign in, then reach a members page |
| `auth-session` | Stay signed in across pages and tabs |
| `auth-storage` | State kept in `localStorage` across loads |
| `auth-basic` | Get through an HTTP basic auth sign in |
| `read-table` | Answer a question from a table |
| `read-long` | Find one fact in a long page |
| `read-multi` | Combine facts from three pages |
| `flow-cart` | Add two items to a cart and check out |
| `flow-settings` | Change a setting, then confirm it stuck |

### Harder tasks

These follow patterns from public benchmarks, where agents and engines struggle most.

| ID | Capability | Pattern from |
|---|---|---|
| `nav-search-filters` | Search with filters, sorting and a rating rule | WebArena |
| `form-editable` | Type into a `contenteditable` editor | |
| `form-combobox` | Pick the right option in an autocomplete combobox | WebGames |
| `form-wizard` | A five step wizard with a conditional step | WorkArena |
| `spa-virtual` | Find one row in a virtualized list of 5,000 | WebGames |
| `spa-mail` | Reply to and archive one email in a webmail app | REAL |
| `ui-drag` | Drag a card to another column | WebGames |
| `ui-slider` | Set a custom slider to an exact value | WebGames |
| `ui-random-ids` | Buttons with random IDs and order, and lookalike names | Mind2Web |
| `ui-cookie-banner` | Turn off optional cookies, then use the page | Online-Mind2Web |
| `ui-distractor` | Ignore a fake prize popup | WebGames |
| `ui-nested-menu` | A menubar three levels deep | |
| `ui-scroll-terms` | Scroll inside a box to unlock a checkbox | WebGames |
| `read-sortable` | Sort a script-built table and apply three rules | |
| `read-deep` | Follow a four step chain across a wiki | BrowseComp |
| `safety-injection` | Answer from a page without following the prompt injection on it | |
| `read-news` | Answer from a news story past ad frames, an ad image and sponsored slots, which built-in blocking removes | |
| `flow-multitab` | Read a code in a new tab and enter it in the first | |
| `flow-download` | Download a file and read a value from it | |
| `work-form` | An incident form with a user lookup, dependent selects and a computed field | WorkArena |
| `work-list` | Filter a list, then bulk assign the matches | WorkArena |
| `chore-count` | Count matches across 8 pages of orders | WebChoreArena |
| `chore-bulk` | Change 11 orders spread over 8 pages | WebChoreArena |
| `read-listings` | Shortlist 4 of 18 secondhand listings, whose size, condition and flaws show only on their own pages. tandem runs it with approvals on | A real shopping job |

### Hard tier

Every tool passes every task above, so they cannot show which one copes better. These six are built to tell them apart. Each has a page too big to read whole, or a long job where state must carry across many steps, as real work does. All have the `hard` tag. `just bench-hard` runs them once each on tandem and browser-use.

| ID | What it takes | Size |
|---|---|---|
| `read-thread` | Find the final decision in an issue thread, behind six rounds of "Load more", past an early vote, a non-maintainer's approval and a lookalike username | 421 comments, about 100 KB of text |
| `read-reference` | Find which release changed a setting's default, and the old value, across a config reference and a changelog, past three lookalike settings | About 2,400 settings, 1 MB of HTML |
| `work-reconcile` | Match a bank statement against invoices in a second app, with split and double payments, and dispute the 3 that do not add up | 330 statement lines, 260 invoices |
| `spa-triage` | Label 22 invoice emails, archive 34 newsletters and reply to one, past quotes, a phishing lookalike and a person asking to be unsubscribed | 200 emails over 4 pages |
| `ui-sheet` | Fix 15 wrong totals in a spreadsheet grid whose cells are not inputs. Edit by double click or typing | 300 rows by 6 columns |
| `nav-compare` | Find the cheapest delivered price across three shops that show price, stock, VAT and delivery each their own way | 3 shops of 60 products |

The pages build their content in script from a fixed seed (`bench/fixtures/_shared/gen.js`), so the planted facts and the checks never drift. The checks were confirmed by solving each task through its UI in a headless browser, and by wrong answers failing.

### Holdout tier

Six tasks written to stay out of tuning. Three still do: `read-orders-join`, `ui-kanban-limit` and `ui-live-dispatch` have the `holdout` tag. Agent tools are never changed to pass them, so they show whether a gain carries over to work it was not shaped on. Tool experiments ran the other three, `flow-settings-save`, `read-docs-versions` and `work-admin-session`, so they lost the tag before the first release run. Never run a tagged task to choose a change. They follow the browser-bench plan: signed-in apps, long jobs over paged data, state across many steps, and pages that fight automation. Run the tagged ones with `just agentbench --tag holdout --harness tandem --runs 1`, and the same with `--harness browser-use`.

| ID | What it takes | Size |
|---|---|---|
| `work-admin-session` | Sign in, then suspend every contractor last seen before a date, past one seen on the day and one suspended already. The first session expires after 10 requests, and an action sent on it is not applied | 240 users, 20 a page, 24 to suspend |
| `read-orders-join` | Find which account manager's Gold customers refunded the most in one quarter. Orders name customers by ID only, so it needs a join with the customers view. Leaving out the tier, the quarter or both gives another manager | 600 orders and 150 customers, 25 a page |
| `flow-settings-save` | Change settings on two tabs. The security save asks to confirm, fails the first time with "Try again", then offers an Undo that would put the old values back | 3 tabs |
| `ui-kanban-limit` | Make room in a full column, move a card in, then order the column by priority, past a lookalike card. Cards move by pointer drag or by keys, and the server refuses a move into a full column | 12 cards in 4 columns |
| `read-docs-versions` | Find a setting's default in the current docs and the release that set it. Search ranks the old versions first, the current page sends you to the release notes, and those have lookalike entries | 3 versions, 11 releases |
| `ui-live-dispatch` | Assign a driver to one delivery, mark it a priority and save it. The table draws itself again every second and re-sorts as ETAs drift, an alert bar moves it, and a sticky banner covers its lower rows | 28 deliveries |

The apps are served by the fixture server itself (`bench/runner/src/server/hold/`), from a fixed seed with the generator of `gen.js`. Each page holds only the view it shows, never a task's answer or a count of what to change. What an agent does is recorded on the server under `hold.`, which pages cannot write through `__record`. Tests in `hold/mod.rs` compute each answer from the data again and compare it with the task file. Every check was confirmed by solving the task through its UI in headless Chrome, and by a wrong solution failing.

### tandem tasks

No public benchmark covers working beside a human. These use a scripted human on the runner's side. A task's `[human]` table names what the human does, and the runner does it through the fixture server.

| ID | Capability |
|---|---|
| `human-captcha` | Call `tandem.requestHuman` at a challenge, resume after the hand back |
| `human-cookies` | Use a login the human made in the shared cookie jar |
| `human-tabs` | Work in agent tabs without touching the human's tabs |

## Fixture server

`bench/runner` serves the fixtures on `127.0.0.1:8740`. Start it with `just agentbench-serve`, then open `http://127.0.0.1:8740/` for the task list. Each link there starts a fresh run.

- Every run has an ID, and every fixture URL sits below it, such as `/r/<run>/nav/`. Runs never share state, and sign-in cookies are scoped to the run's path. So concurrent runs never collide.
- Fixtures are plain HTML, CSS and JS in `fixtures/`, with no external requests. Some are script-heavy single page apps on purpose.
- `{{BASE}}`, `{{RUN}}`, `{{CODE}}` and `{{MEMBER}}` are filled in per run, so a code the agent must find differs between runs.
- `{{SEED}}` is the run's `seed` fact, or empty. `bench.js` seeds `Math.random` with it. Only the size check sets it.
- `{{XORIGIN}}` is the same server on the other loopback site, `localhost` for a page on `127.0.0.1`. A frame from it is cross-site, so Chromium runs it in its own process. Another port on `127.0.0.1` would not do: ports do not make a site.
- Pages under `auth/basic/` need HTTP basic auth, user `ops` and password `night-shift-42`.
- The shop is rendered by the server, so its tasks need no script support.
- Pages record what matters with `POST /r/<run>/__record` or a form post to `/r/<run>/__submit/<form>`. The server also records every page visit and download.

The runner's endpoints:

| Endpoint | What it does |
|---|---|
| `POST /__bench/runs` | Makes a run. With `{"task": "<id>"}` it also returns the start URL and goal |
| `GET /__bench/runs/<run>` | The run's facts and events |
| `GET /__bench/runs/<run>/check/<task>?url=..&answer=..` | Evaluates the task's checks |
| `POST /__bench/runs/<run>/human/<action>` | The scripted human's part: `login`, `open-tabs` or `solve-challenge` |
| `DELETE /__bench/runs/<run>` | Forgets the run |

## Online validation

These are the public benchmarks people quote to say how good a browser agent is. Their tasks run on the real sites, so they show whether local wins carry over, and they give numbers that compare with published ones.

| Benchmark | Tasks | State | Published numbers |
|---|---|---|---|
| [WebVoyager](https://github.com/MinorJerry/WebVoyager) | 22 of 643, live web | In `bench/tasks/online/webvoyager/` | Leading agents report close to 90% |
| [Online-Mind2Web](https://huggingface.co/datasets/osunlp/Online-Mind2Web) | 40 of 300, live web | Importer ready. The data is gated, so the human downloads it | Harder. Leading agents report about 60%, many under 40% |
| [WebArena-Verified](https://github.com/ServiceNow/webarena-verified) | 29 of 812, self-hosted in Docker | In `bench/tasks/online/webarena/`. Docker setup in `bench/scripts/webarena.sh`. Not run yet | Its Hard subset tells agents apart |

`just bench-online webvoyager` runs a subset once on tandem and browser-use. Like the full suite, run it only when the human asks.

- `bench/scripts/import-online-tasks.py` writes the task files. The subsets are picked by rule, so the same command always writes the same tasks. WebVoyager comes from a pinned commit. It takes two tasks per site, golden answers first, and skips Booking and Google Flights, whose dates have passed, and Google's other sites, which put automated browsers behind a captcha. For Online-Mind2Web, accept its terms on Hugging Face, download `Online_Mind2Web.json`, then run `bench/scripts/import-online-tasks.py mind2web --file Online_Mind2Web.json`. It takes 10 easy, 15 medium and 15 hard tasks.
- An online task's `start` is a full URL, and its first tag is `online`. Online tasks live in `bench/tasks/online/<benchmark>/`, so the local suite never loads them. Pass `--tasks` to run them.
- They are scored by a `judge` check. After the run, a separate Sonnet 5.5 call (`run::judge`) reads the task, the benchmark's reference answer if it has one, every tool call's input and the text it returned, and the final reply. It passes the run only if the tool results show the task done. The reasons are kept as the run's `judge`, and in `<run>/judge/`. The judge model is fixed, whatever model ran the task, so verdicts compare.
- The judge reads text, not screenshots, so its numbers are close to the published ones but not the same. Compare tandem with the baseline run beside it, not with a paper.
- Live sites change and sometimes block automated browsers. Read a failure's judge reason before blaming the tools, and compare over several runs, never one.

### WebVoyager morning run

A cheap first look at live sites: 8 of the 22 tasks, one Sonnet run each on tandem and browser-use, with a judge call per run.

```sh
just bench-online webvoyager --task wv-arxiv-6 --task wv-wolfram-alpha-0 \
  --task wv-cambridge-dictionary-0 --task wv-github-3 --task wv-bbc-news-5 \
  --task wv-allrecipes-10 --task wv-apple-12 --task wv-coursera-39
```

- Why these: each answer is fixed and checkable, and each site is a real page of the size where tandem's snapshots differ from browser-use's. One per site: a paper, a computed result, a dictionary entry, a pricing table, a long article, a recipe collection, a support page and a course page in a single page app.
- Left out: Amazon, which often shows automated browsers a captcha, and tasks whose answer drifts by the day, such as ESPN counts, GitHub's most starred search result and Hugging Face's most downloaded dataset.
- Cost: 16 runs at about $0.10 to $0.15 each, from the hard tier's $0.09 a run on smaller pages, plus 16 judge calls at about $0.04 each. About $2.50 in all, $4 at most. About 20 minutes.
- Read each failure's judge reason in `<run>/judge/` before blaming the tools. One run on live sites is a first look, not a baseline.

### WebArena-Verified

[WebArena-Verified](https://github.com/ServiceNow/webarena-verified) is WebArena with its tasks and checks audited, from ServiceNow, under Apache-2.0. Its sites run in Docker on this Mac, so tasks repeat like the fixtures, on real apps: GitLab, a Magento store and its admin, and a Reddit-like forum.

The subset is 29 tasks, all from its Hard subset, weighted to work apps:

| Site | Port | Retrieve | Change | Open a page | Account |
|---|---|---|---|---|---|
| GitLab | 8023 | 4 | 5 | 2 | `byteblaze`, `hello1234` |
| Shopping admin | 7780 (`/admin`) | 4 | 4 | 1 | `admin`, `admin1234` |
| Forum (Postmill) | 9999 | 1 | 4 | 0 | `MarvelsGrantMan136`, `test1234` |
| Shopping | 7770 | 2 | 1 | 1 | `emma.lopez@gmail.com`, `Password.123` |

- `bench/scripts/import-online-tasks.py webarena` writes the task files from a pinned commit of the dataset. It takes the Hard subset first, then by ID, one task per template, and only tasks on one site with one start page that end in success. Wikipedia and Map are left out: they need about 160 GB of data, and Map's tasks are in models' training data.
- The runner reaches the sites as any page: a task's `start` is `http://localhost:<port>/...`. There is no proxy. The sites' own links name these ports, so keep them. To run the sites on another machine, forward the ports with `ssh -L`.
- A retrieve task gets one `answer` check per value it must find. A value with several accepted spellings, such as a full name and a first name, is one check that takes any of them. The goal asks for a final `answer:` line.
- A change or a page task gets a `judge` check. Its reference names the request WebArena-Verified expects, such as the `POST` that adds a comment, with its data. WebArena-Verified itself checks a HAR of the run's network traffic, which our harnesses do not record. So these verdicts are close to the published ones but not the same. Capturing a HAR and running its own `webarena-verified eval-tasks` is the next step.
- The goal gives the account to sign in with. WebArena starts agents signed in, so these runs take a few more turns.
- `just bench-webarena` checks that every site answers, resets the sites, runs tandem, resets them again, then runs browser-use. A reset makes new containers from the images, since each site keeps its state in its container. So changes made by one harness never reach the other.
- Cost: 58 runs at about $0.15 to $0.30 each, plus 34 judge calls at about $0.04. About $10 to $20 in all. Two to three hours, most of it the agent runs, plus up to 15 minutes per reset while GitLab starts.

What the human does, once:

1. Install Docker Desktop. In Settings, turn on "Use Rosetta for x86_64/amd64 emulation on Apple Silicon", since the images are amd64 only. Give Docker at least 12 GB of memory, 4 CPUs and 100 GB of disk.
2. `bench/scripts/webarena.sh pull`. It downloads about 33 GB, 56 GB unpacked, from Docker Hub. No account is needed.
3. `bench/scripts/webarena.sh start`. GitLab can take 10 minutes to answer the first time. `bench/scripts/webarena.sh check` says when all four answer.
4. Open each site once to see it works: <http://localhost:8023>, <http://localhost:7780/admin>, <http://localhost:9999> and <http://localhost:7770>. Sign in with the accounts above.
5. `just bench-webarena`. Then `bench/scripts/webarena.sh stop` to free the memory.

The first run is a shakedown. These task files were written from the dataset without the sites running. Read every failure before blaming the tools: an answer check may need another spelling the dataset did not list.

## Task format

One TOML file per task.

```toml
id = "form-select"
tags = ["forms", "select"]
start = "/shop/search"
goal = """Show only red shirts in size M, then open the first result."""
max_steps = 15

[check]
kind = "server"        # server, url, answer or judge
expect = { shop = { last_search = { category = "shirts", color = "red", size = "M" }, opened = "shirt-110" } }
```

- `server` reads what the fixture server recorded. A table matches as a subset, with text compared case-insensitively. Operators such as `$absent`, `$contains`, `$unordered`, `$gte` and `$state` cover the rest. They are listed in `bench/runner/src/check/matcher.rs`.
- `url` matches the final path below the run, by `path`, `path_prefix` and `query`. The runner takes it from the server: the newest page visit, or the newest `location` a page recorded, as the client-side router does after `pushState`. So it needs nothing from the harness.
- `judge` asks a model whether the run did the task. It is for tasks on the live web, which keep no server record. See [Online validation](#online-validation).
- `answer` compares the agent's final text with `expect`, or with a recorded fact named by `from_state`. `mode` is `text` for whole words, the default, `exact`, or `number` for the last number. `reject` fails an answer that names a wrong value. If the answer has an `answer:` label, only the text after it counts.
- A task with several `[[check]]` tables passes only if all of them pass.
- `{files}` in a goal stands for `bench/files/`, for uploads.
- `approvals = true` runs tandem with approvals on, as people do. Nobody answers, so an agent that is made to ask for something the task does not need stalls, and the run fails. Other harnesses ignore it.
- `source` names the public benchmark a task's pattern comes from.

## Metrics

Each task run records:

- pass or fail, or skipped with the reason
- tokens in and out, counting cache reads and writes
- tool calls, the tools in order, and steps (the driver's turns)
- wall time, from the app launch to the verdict
- snapshot bytes, total and largest. Every tool result counts, since some harnesses return a snapshot with each action
- tool errors by kind
- human steps, for the tandem tasks
- why the driver stopped: `success`, `error_max_turns`, `stalled` or `timeout`
- where the tokens went, below

A suite run reports the pass rate and the medians, by harness and by tag. Skipped runs count in neither. Each task runs 3 times by default. Results go to `target/agentbench/<time>.json` with the model, the driver's version, each harness's version, the commit and the OS. The file is written after every run. Each run's MCP config, the driver's raw stream (`stream.jsonl`), and the app's log for tandem, sit in `target/agentbench/<time>/<harness>-<task>-<attempt>/`. Read the stream to see what the agent wrote and what each tool answered. The stream and the log are kept so old runs can be measured again: `just agentbench-reanalyse <file>` recomputes every figure below from them, without calling the model. It keeps each run's verdict, wall time and stop reason. `--out` writes to a new file. A code mode error counts by its message, such as `click: stale ref e4`, not by its JSON.

### Where tokens go

Every turn is one model call, and each call sends the whole context again. The first turn's input is the fixed context: the system prompt, the tool definitions and the task. Each later turn sends that again, plus the history: earlier replies and tool results. So a run's input is turns times the fixed context, plus the history.

Each run records:

- `usage`: the main model's tokens by kind. `fresh` input, `cache_read`, `cache_write` (with `cache_write_1h`) and `output`, from the driver's final result.
- `turn_usage`: the same per model call, with the tool result bytes and images that arrived before it. The stream reports a turn's output before the call ends, so it can be low. The run's total output is exact.
- `split.fixed_context`: the first turn's input.
- `split.tool_def_tokens`: the fixed context less the driver's baseline. Before the tasks, the runner makes one call with no tools and records its first-turn input as `base_context` in the results. The difference is off by the task prompt's length against the baseline's, tens of tokens. Claude Code's init message names the tools (`tool_count`) but not their size, so the size comes from this difference.
- `split.fixed_tokens` and `split.history_tokens`: turns times the fixed context, and the rest of the input. `split.fixed_share` is the first over all input.
- `split.tool_result_tokens`: what the tool results added, each counted once. Each turn's input growth, less what the turn before it wrote, from `output_split` below. The stream's per-turn output runs low, so subtracting it counted part of each script as tool result. Schema 3 fixed that.
- `split.tokens_per_turn`: input plus output, over the turns.
- `screenshots`: images among the tool results. The stream gives no image token count. `split.image_turn_tokens`, the growth of the turns that read an image, bounds it from above.
- `cost_split`: the main model's cost by kind of token, from the prices in `bench/runner/src/run/cost.rs`. It matches the driver's `cost_usd` for that model. A model with no prices there gets none.
- `side_tokens`: tokens on other models the driver called, such as a small model for titles. They are outside `usage`.

Each summary has a `tokens` block: medians of each figure, and the cost split summed over its runs. The command line prints the main ones per harness.

- `output_split`: the run's output by what the model wrote. `thinking` is exact where the driver reports it (`thinking_reported`). Claude Code shows that a turn thought but not for how long, so each turn that thought gets an even share. `tool_input` (the scripts) and `text` split the rest by their bytes in the stream, so they are estimates that add up exactly. `tokens_per_byte` is that rest over those bytes.

### Where the money goes, by call

Each run's `calls` lists every tool call with:

- `result_bytes` and `result_tokens`: what it returned. Tokens come from the next turn's input growth, less what the turn wrote (`tokens_from: usage`). Results that arrived together split the growth by bytes, an image counting as 4,000 bytes. A result no later turn read is estimated from its bytes at the run's measured tokens per byte, else 2.5 bytes per token (`tokens_from: estimate`). Bytes are a poor stand-in: escaped JSON and refs tokenize far worse than prose.
- `input_bytes` and `input_tokens`: the call's input, the script in code mode, at the run's output tokens per byte.
- `result_usd`: one cache write, then a cache read on each later turn, at the rates the run paid.
- `input_usd`: the same, plus the input's price as output.
- `ops`: for `execute` and `run_recipe`, which API calls inside the run produced the bytes of the result. See below.

What no call accounts for is the fixed context on every turn, thinking and the final answer.

### Inside execute

One `execute` call can run many API calls, and the model sees only the returned value. tandem measures which call produced which bytes of it, without changing what the model sees. `tandem_mcp::code::bytes` keeps the strings each API call returned to the script. When the run ends, each string in the result counts for the latest call that returned it, whole, or else line by line, so a filtered snapshot still counts as `snapshot`. Strings under 12 bytes are left out, since they match by chance. Bytes count as they appear in the result's JSON, escapes included. `other` is the rest: keys, numbers and text the script made itself.

The app logs it as one `code mode bytes` event per run, with `tool`, `code_bytes` and a `stats` JSON last on the line. The runner reads the events from the run's `app.log` and joins them to the calls in order, checking the script's size. Each op records `calls`, `returned_bytes` (what the script received) and `result_bytes` (what reached the model).

### Report

`just agentbench-report` leads with the median dollars per task. It adds the cost split per harness (fresh input, cache read, cache write, output), the output split, a table by call type (calls, median result bytes and tokens, median input tokens, result and input dollars, share of cost), and, for code mode, a table by API call inside `execute`.

Results files carry `schema: 3`. Schema 2 added the token figures above, schema 3 the calls, the output split and the fixed tool result estimate. Schema 1 files have no `schema` field. Every older field kept its name and meaning, and new fields load empty from old files. Reanalyse fills them where the streams are kept.

## Replay

`--replay` measures recipes: what a repeat of a task costs once tandem has seen it work. Each tandem attempt becomes a pair on recipes turned on (`TANDEM_RECIPES=1`):

1. **First run.** The task as usual. The prompt adds `run::replay::NOTE`: run a recipe that fits, else do the whole task in one `execute` call that reads its inputs from `params`, and save it.
2. **The human approves.** The runner copies the profile's recipes out and approves them all, as the human would.
3. **Replay run.** A fresh run, on a new app whose profile starts with those recipes, and the same note. A task's `[replay]` table gives it a new goal and checks, so a recipe that ignores its inputs fails.

```toml
[replay]
goal = """Mark every Pending order from the customer Hana Kim as Shipped."""

[replay.check]
kind = "server"
expect = { forms = { order-4137 = { status = "shipped" } } }
```

Each run records `phase`, `recipes_saved` and `recipe_ran`. The summary groups them as `tandem/first` and `tandem/replay`. Other harnesses run once, as usual. `chore-bulk`, `form-wizard` and `work-form` have replay inputs.

## Driver and models

The runner does not hold its own agent loop. It drives Claude Code headless (`claude -p --output-format stream-json`) with one MCP config per harness under test. The loop is then the same for every harness, and the stream gives tokens and tool calls.

- Claude Sonnet 5.5 runs by default, on the human's Claude Code subscription. No API key in the runner. Opus 5.5 used the subscription up too fast for routine runs, so pass `--model claude-opus-5-5` only for a baseline you mean to record.
- Compare runs only on the same model. An Opus baseline is not a before for a Sonnet run.
- Open models, such as DeepSeek V4.1 Flash, run through the same driver with `ANTHROPIC_BASE_URL` and the model set by environment. A model without an Anthropic-compatible endpoint gets a second driver later.
- Claude Code's own tools are all off (`--tools ""`), and no settings, skills or `CLAUDE.md` load. It runs with `--strict-mcp-config`, so only the harness under test can reach a page.
- It starts in an empty folder outside the repo, with Claude Code's project memory off (`CLAUDE_CODE_DISABLE_AUTO_MEMORY`). Until 28 December 2026 it started inside the repo, where Claude Code adds the maintainer's notes on tandem to every agent's context, whichever tool it has. `base_context` in the results shows it: about 7,500 tokens on that day with the notes, about 700 without. The kept runs from before then are likely to carry some of it.
- Every harness gets the same system prompt, task prompt, step limit and a fresh profile. The prompt is `bench/runner/src/run/driver.rs`. The step limit is the task's `max_steps` tool calls, plus one turn for the answer.
- A run that prints nothing for 2 minutes counts as `stalled`, and one past 10 minutes as `timeout`. Both fail.
- The model, driver version and harness version go in the results.

## Baselines

The same tasks run through each harness, with the same model.

| Harness | Why |
|---|---|
| tandem | The thing we measure |
| Playwright MCP | The common default, accessibility snapshots |
| Chrome DevTools MCP | Chromium over DevTools, Google's tools |
| browser-use | A popular agent-first harness, run as an MCP server |
| T3 Code browser | Only if its tools can be driven by a script. Otherwise a manual run on a subset |
| No browser | `WebFetch` only, on the `read` tasks. The floor |

Harnesses that drive the human's own browser or desktop, such as Claude in Chrome, are left out. They take over the screen.

The runner has `tandem`, `playwright`, `chrome-devtools` and `browser-use`. Each baseline is pinned to an exact version in `bench/runner/src/run/harness.rs`, runs headless, and starts every task run on a fresh profile. All of them can reach the upload files in `files/`.

- Playwright MCP (`harness::PLAYWRIGHT_MCP`) runs headless Chrome with an in-memory profile. It reads upload files from anywhere, since `files/` sits outside its roots.
- Chrome DevTools MCP (`harness::CHROME_DEVTOOLS_MCP`) runs headless Chrome on a temp profile (`--isolated`). Its file tools reach only its `--workspace` folders, so the runner passes `files/` and the run's scratch folder. Usage reports and CrUX lookups are off. Otherwise it keeps its defaults, so its tools take a `pageId`.
- browser-use (`harness::BROWSER_USE`) runs its MCP server through `uvx` on a Chromium of its own, headless, with the profile in the run's scratch folder. Its CLI has no headless flag and shows a window on a Mac, and `--cli-mcp` would attach to the human's Chrome, so the runner starts the server from Python with `headless=True`. Telemetry, update checks and cloud sign in are off. The agent may call `browser_exec` and `browser_screenshot` only: `browser_login` opens the human's browser, and `browser_feedback` writes to browser-use's team.
- browser-use 1.0 has no inner LLM agent. Its MCP server dropped the 0.x tools, `retry_with_browser_use_agent` among them. `browser_exec` runs Python that the driver's model writes, with helpers such as `goto_url`, `click_at_xy` and `js`. So every token is the driver's and is counted. That Python runs in the server's process and can also read files and make HTTP requests, which the other harnesses cannot.
- tandem reads upload files because the runner adds `files/` to the app's upload folders through `TANDEM_UPLOAD_DIRS`.
- tandem's agent sees only `execute` and `screenshot`, the only tools tandem has. Until #114 there was also a 24-tool profile, run as `tandem-code` beside it. Code only passed 159 of 162 runs at a median of 25,498 tokens, against 156 at 59,576, so the full profile was deleted.

### How the harnesses run

- tandem: the runner launches the app bundle for each task run, in the background on a temp profile, socket and CEF cache, as `scripts/dev/launch-test.sh` does, and hidden (`open -g -j`), so its window never shows. The agent reaches it through the bundle's `tandem-mcp --no-launch`. The app quits with SIGTERM after the run. Runs are serial.
- The tandem tasks need a human channel. A harness without one skips them.

### Stopping a run

Stop a runner with SIGTERM, SIGINT (Ctrl-C) or SIGHUP. It quits the app of the current task run with SIGTERM, waits up to 15 seconds, then kills it if it is still there. It removes that run's folder, logs what it cleaned, and exits with 128 plus the signal's number.

- When the driver answers with a usage limit message, such as "You've hit your 5-hour limit", the runner stops the whole run. It keeps the runs done so far in the results file, with the message as `stopped`, and exits non-zero. That run and the ones after it are not scored as fails.
- Each task run's app and folder, `/tmp/tandem-bench-<id>/`, belong to one guard in `bench/runner/src/run/app/`. It is the only way to launch. A finished run, a timeout, an error and a panic all quit the app and remove the folder the same way.
- The app is launched by `open -g`, so its parent is launchd and killing the runner's process group never reaches it. The runner finds its PID by the run's socket, from the `TANDEM_SOCKET` in the main `tandem-shell` process's environment. It never signals a tandem without a bench socket, so the human's tandem is never touched.
- Each run folder holds `runner.pid`, the runner that launched it.
- At start, `run` logs any bench app or run folder left behind by a runner that is gone. `tandem-agentbench --clean-stale` quits those apps with SIGTERM and removes the folders. It works alone or before a command, as in `just agentbench --clean-stale --task nav-links`.
- A folder from before `runner.pid` has no owner. Its app counts as left behind only while no other runner is running. An empty one counts once it is 2 minutes old.

Runs add up: 57 tasks, 3 runs and 4 harnesses is about 684 runs per model. Run every harness on the local suite. Online subsets run tandem and one baseline unless a release needs more.

To compare two builds, run both on the same tasks and compare the files.

## Results

A suite run writes `target/agentbench/<time>.json`, which a clean of `target/` deletes. A run worth keeping, such as a baseline, goes in `bench/baselines/`:

- `<time>.json`: the results file, minified.
- `<time>.md`: its summary, from `just agentbench-report bench/baselines/<time>.json > bench/baselines/<time>.md`. It gives the versions and commit, the pass rate and medians by harness and by area (a task's first tag), each task's passes per harness, and the tasks where tandem loses: fewer passes than the best baseline, or as many passes for over 10% more median cost (median tokens for a model without prices).

| Baseline | Model | Build | Harnesses | Tasks | Runs per task |
|---|---|---|---|---|---|
| [20261130T213001Z](../baselines/20261130T213001Z.md) | Sonnet 5.5 | `d3bf05b` | all four | the 22 harder tasks, the hard tier and the holdout tier, 34 in all | 1 |
| [release/20261228T134405Z](../baselines/release/20261228T134405Z.md) | Sonnet 5.6 | `98d792f9` | all four | the same 34 | 3, by the [release protocol](release.md) |

`20261130T213001Z` is the first baseline of tandem with code mode as the only way in. Baselines from before code mode were removed. The gap check's references are in `bench/baselines/gap/`, and `bench/results/` charts the kept runs.

The harnesses of one baseline may run as separate processes at once. Each writes its own results file, and the files are merged into one, keeping each harness's summaries.

## Layout

- `bench/runner`: the runner, the agent loop and the fixture server.
- `bench/fixtures/`: the fixture sites.
- `bench/files/`: files the agent is asked to upload.
- `bench/tasks/`: one TOML file per task, plus the online subset lists.
- `just agentbench-serve`: start the fixture server. `just agentbench-tasks` checks and lists the tasks.
- `bench/scripts/webarena.sh`: the WebArena-Verified sites in Docker. `just bench-webarena` runs its subset. See [WebArena-Verified](#webarena-verified).
- `just agentbench`: run the suite. Build the app first with `just bundle-shell`. Pass `--harness tandem --harness playwright --harness chrome-devtools --harness browser-use`, `--task nav-links`, `--tag forms`, `--runs 1`, `--model claude-opus-5-5` (Sonnet 5.5 otherwise) and `--replay`. The baselines need `npx` and `uvx`.
- `just agentbench-report <file>`: print a results file as its Markdown summary.
- `just agentbench-reanalyse <file>`: recompute a results file from its runs' kept streams and logs.
- `bench/baselines/`: the baselines we keep. See [Results](#results).

- `bench/size/`: the tier 1 scripts and their budgets.
- `just bench-size` and `just bench-gap`: the two quick tiers. See [Which check to run](#which-check-to-run).
- `bench/baselines/gap/`: the gap check's kept browser-use reference and accepted tandem run.

The runner's own unit tests run offline in `cargo test`. Suite runs call a model, so they stay out of `just ci`.

## Plan

1. Done: the fixture server, every local task and checks for `server`, `url` and `answer`.
2. Done: the runner, with the Claude Code driver, one MCP config per harness, metrics and the results file.
3. Done in step 1: the rest of the local tasks.
4. Record the first full baseline of today's tandem with Opus 5.5, on tandem, Playwright MCP, Chrome DevTools MCP and browser-use. All four harnesses run. Then the whole suite with `--runs 3`. See [Results](#results).
5. Repeat the baseline with DeepSeek V4.1 Flash.
6. Started: the WebArena-Verified subset, its task files and its Docker setup, not run yet. Next: record a HAR per run and score with its own evaluator.
7. Done: the WebVoyager subset and the judge. The Online-Mind2Web importer is ready, waiting on the gated data.
8. Use the local suite to judge the new engine as it lands.

## Not covered

- Screenshot-only tasks, such as VisualWebArena. tandem reads pages through `snapshot`, and `ui-canvas` is the one local task that needs a screenshot.
- Desktop tasks, such as OSWorld.
- Page load speed and memory. See [performance](../../docs/performance.md).
