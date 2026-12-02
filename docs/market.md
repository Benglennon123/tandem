# The browser market and our developer focus

Who tandem is for, how big the browsers it competes with are, and which gaps to close first. Checked 30 November 2026. For the agent-browser landscape and the pain points behind tandem, see [research](research.md).

## Summary

tandem goes after developers who run coding agents every day, not the mass market. Chrome has about two thirds of all web traffic, and nobody wins that by being calmer. Developers are a small group we can reach. They already switch browsers for better tools, and they already run the agents tandem is built for.

The pool is real but small. Zen reached about 500,000 users in roughly two years. Arc has had only security fixes since 2025, so its users are looking for somewhere to go. A browser that is as good a daily browser as Zen or Arc, and the best place for Claude Code, Cursor or Codex to browse, can own that group. Winning it means closing the gaps developers notice first: extensions and filling saved passwords.

## Who we are for

A developer on a Mac who runs one or more coding agents all day and wants them to use the web with their own logins. They tried Arc or Zen for the sidebar and spaces, and they have hit the limits of Chrome with an MCP bridge.

What they need from a browser, in order:

1. Agents that work beside them. Any MCP client, several at once, each in its own tabs, with the same logins. They see what an agent does and take over in one click.
2. A daily browser good enough to make the default. Sidebar tabs, spaces, split view, a command bar, quick and light on memory.
3. The tools they already depend on. Their password manager, an ad blocker and developer extensions. This is where tandem falls short today.
4. Developer basics. DevTools, Save as PDF, Copy Markdown link, keyboard control. tandem has these.

Not for us, for now: people on Windows or phones, people who want a built-in chat assistant, and anyone who needs Netflix or Spotify in the browser.

## The market in numbers

Two kinds of source measure browsers. Traffic trackers count page views or requests across millions of sites. Some companies report their own monthly users. Google, Apple, Microsoft and The Browser Company do not.

### Share of web traffic

| Browser | StatCounter, Sept 2026 | Cloudflare Radar, Oct 2026 |
| --- | --- | --- |
| Chrome | 66.4% | 68.3% |
| Safari | 18.3% | 18.9% |
| Edge | 6.0% | 6.6% |
| Firefox | 2.8% | |
| Samsung Internet | 2.3% | |
| Opera | 1.8% | |

StatCounter is worldwide, all platforms. The Cloudflare figures come from a third-party summary of Radar data, filtered to likely human traffic.

### Users

| Browser | Users | What is counted | As of |
| --- | --- | --- | --- |
| Chrome | about 3.5 to 3.8 billion | Estimate from market share and internet users | 2026 |
| Opera, all products | 288 million | Monthly users, quarterly average | Apr to Jun 2026 |
| Firefox | about 213 million | Desktop and mobile, active in the last 28 days | Oct 2026 |
| Brave | 130.8 million | Monthly users | Oct 2026 |
| Opera GX | 37 million | Monthly users, quarterly average | Apr to Jun 2026 |
| Zen | about 500,000 | A team member's estimate | Jun 2026 |
| Arc | not published | Only percentages of daily users | 2025 |

These count different things, so compare them only in rough size. Google's own last figure for Chrome was over 2 billion daily users, in May 2025.

## What the numbers mean for us

The numbers that matter are Zen and Arc, not Chrome. They show how many people move to a new browser for a better way of working, and that is hundreds of thousands, not billions.

- Zen's 500,000 is our benchmark. It is free, open source and aimed at enthusiasts. A first goal of a few thousand daily developers is a small, realistic share of that kind of audience.
- Arc's users have nowhere obvious to go. They like sidebars, spaces and a command bar, which tandem has, and they are already on Chromium. They will miss extensions until tandem has them.
- Brave shows a niche can grow big. 130 million users came from one clear reason to switch, privacy. Ours is agents.
- Worldwide share misleads for us. It is mostly phones and Windows. The useful number is share on macOS desktop, where Safari and Arc are much stronger. We have not pulled it yet.

Our own telemetry is too small to say anything yet: 1 person started tandem in the last 30 days, and the site had 2 visitors. Once the colleague trial starts, `import_finished` by `browser` shows which browsers people come from. That is the tally to watch.

## tandem next to Zen, Arc and Chrome

This is the table on the site's `/compare` page (`site/src/components/Browsers.astro`). Keep the two in step. tandem's cells come from the app. The others are from memory and need checking before the page goes live.

| Feature | tandem | Zen | Arc | Chrome |
| --- | --- | --- | --- | --- |
| Tabs in a sidebar | Yes | Yes | Yes | Tab strip on top |
| Spaces with their own logins | Yes, a profile per space | Workspaces with containers | Spaces with profiles | Profiles, one per window |
| Pinned tiles shared by every space | Essentials | Essentials | Favorites | Pinned tabs |
| Two tabs side by side | Split view | Split view | Split view | Split view |
| Peek at a link without a new tab | Glance, with Shift-click | Glance | Peek | No |
| One bar for tabs, history and search | Command bar | Address bar | Command bar | Address bar |
| Idle tabs give their memory back | After 30 minutes | Tab unloading | Tab unloading | Memory Saver |
| Old tabs tidy themselves away | Auto-archive | No | Auto-archive | No |
| Passkeys from your Mac | iCloud Keychain | iCloud Keychain | iCloud Keychain | iCloud Keychain |
| Extensions | Not yet | Firefox add-ons | Chrome Web Store | Chrome Web Store |
| Fills saved passwords | Not yet | Yes | Yes | Yes |
| Picture in picture | Not yet | Yes | Yes | Yes |
| Netflix and Spotify | Not yet | Yes | Yes | Yes |
| Translate a page | Not yet | Yes, on your Mac | No | Yes |
| Sync to your phone | No | Through Firefox | No | Yes |
| Your own agents browse with you | Any MCP client | No | No | Gemini only |
| Agents keep to their own tabs | Yes | No | No | No |
| Take over an agent at any moment | One click | No | No | Stop and resume |
| Still being built | Yes | Yes | Security fixes only | Yes |

## Gaps, ranked for developers

Extensions come first. They are what stops a developer making tandem their default, and they would also bring a password manager and an ad blocker. Every tab runs in CEF's Alloy style. On macOS, CEF 156 cannot put a Chrome style tab in our own views, so Chrome style is out. Extensions already run in Alloy tabs. What is missing is installing them, their buttons and popups, and the `tabs` API. See [ADR 0043](adr/0043-extensions-run-in-alloy-tabs.md).

| Rank | Gap | Why developers care | Route |
| --- | --- | --- | --- |
| 1 | Extensions | 1Password, uBlock, React DevTools, Vimium. Without them tandem is not the default. | Alloy tabs plus our own install, buttons and popups. ADR 0043. |
| 2 | Fills saved passwords | Every login means copying from Passwords. | Apple's iCloud Passwords extension (ADR 0011), once extensions install. Chrome's password manager needs Chrome style, which is out. |
| 3 | Ad and tracker blocking | Most developers run uBlock everywhere. | Built in, with Brave's adblock-rust. |
| 4 | Picture in picture | Talks and tutorials beside the editor. | Our own floating window. See [media](media.md#picture-in-picture). |
| 5 | Handoff to iPhone | Carry on reading a page on the phone. | macOS Handoff. About a day of work. |
| 6 | Translate a page | Docs and issues in other languages. Lower for developers. | Not chosen yet. |
| 7 | Netflix and Spotify | Music while working. | Widevine signing from Google or castLabs, not code. See [media](media.md#drm-spotify-and-netflix). |

## Open questions

- Should the site lead with agents for developers, rather than with a calm daily browser? Today the home page leads with the browser.
- Do we show the gaps on the public `/compare` page, or keep them in the FAQ until they close?
- The site's get started steps and FAQ suggest tandem fills passwords. It does not yet (ADR 0019). Fix the wording.

## Sources

Figures come from web search summaries and the pages they cite. Check each on its source page before quoting it publicly.

- [StatCounter browser market share](https://gs.statcounter.com/browser-market-share)
- [Cloudflare Radar browser report](https://radar.cloudflare.com/reports/browser), with figures from [technologychecker.io](https://technologychecker.io/blog/browser-market-share)
- [analytics.usa.gov browser data](https://analytics.usa.gov/data/live/os-browsers.csv)
- [Backlinko, Chrome users](https://backlinko.com/chrome-users)
- [Sci-Tech-Today, Firefox statistics](https://www.sci-tech-today.com/stats/firefox-statistics), citing Mozilla's public data report
- [PiunikaWeb, Brave passes 130 million users](https://piunikaweb.com/2026/11/03/brave-130-million-monthly-active-users/)
- [PiunikaWeb, Zen passes 500,000 users](https://piunikaweb.com/2026/06/11/zen-indie-browser-500000-users/)
- [Contrary Research, The Browser Company](https://research.contrary.com/company/the-browser-company)
- Opera's figures: its quarterly results for April to June 2026
- tandem's own figures: PostHog, the 30 days to 30 November 2026
