# tandem site

The public website: what tandem is and why you'd switch to it. Astro, deployed on Vercel.

## Run it

```sh
pnpm install
pnpm dev          # http://localhost:4321
pnpm verify        # type check, build, then the size budget
```

## Budget

The home page's first view must stay under 50 KB, gzipped, fonts included. `pnpm budget` checks the last build and fails over it. Today it ships one HTML file with its CSS inlined.

To stay under it:

- Ship no client JavaScript unless a feature cannot work without it. Prefer HTML and CSS (`<details>`, CSS animation).
- Fonts are self-hosted and subset by `scripts/subset-fonts.sh` (needs `uv`). If copy gains a character outside its list, add it there and run `pnpm fonts`.
- Video gets `preload="none"`, a poster image and lazy loading. Never autoplay above the fold.
- Images go through `astro:assets`.

## Screenshots

Screenshots of the chrome come from `just snapshot`, which draws the real window offscreen. They live in `src/assets/screens`, in a light and a dark version each, and `Screen.astro` shows the one that matches the visitor. The hero is a short tour, drawn from `--demo site-you` to `site-working` with the sidebar folded away (`--compact`) and peeking (`--peek`): you review one of tandem's own pull requests on GitHub, while Claude walks an app's onboarding on localhost in its own tab and asks before it sends the invites. Snapshots have no web content, so `scripts/hero/capture.sh` screenshots the pages into `scripts/hero/pages/` with a headless Chrome, and `scripts/hero/make.sh` draws them into the frames. Both need Pillow. Your page is real: `review.mjs` walks an open pull request with a real pointer, signed out, and writes `pages/review.json`, which places the layers and the pointer in `HeroWindow.astro`. Claude's page is made up and kept beside the scripts: `onboarding.html`. Check new captures of real sites for anything personal before you commit them: sites guess where you are from your network. `HeroWindow.astro` plays the frames with CSS, and holds still with Reduce Motion. The browser section opens on one more frame, `--demo site-hero`: your tabs and tandem's repo on GitHub, drawn by the same scripts.

## The real run

`AgentDemo.astro` shows one real take as a video, on the home and agents pages: Claude Code tests a sign-up form on localhost in its own tab while you review a pull request. It is made in the repo by `scripts/demo/` (see its README) and lives at `public/demo/claude-tests-sign-up.mp4`, with its poster in `src/assets/screens/demo-poster.png`. It plays on click only.

## Share card and icons

`scripts/social/card.html` draws the card a shared link shows (`public/og.png`), the GitHub social preview (`scripts/social/github-social-preview.png`, uploaded by hand under the repo's Settings, Social preview), the Apple touch icon and `favicon.ico`. After changing the card, the headline or the mark, run `scripts/social/render.sh`. It needs Google Chrome, run headless, and ImageMagick. `Base.astro` sets the `og:` and `twitter:` tags from each page's title and description.

## Benchmark numbers

The benchmarks page shows memory next to other browsers from `just mem-bench`. After a run, `pnpm bench:import` writes `src/data/membench.json` from the newest results in `../target/membench/`, or from a path you pass. Until that file exists the section shows only the method. The agent benchmark section states the method only, until a release run (`just bench-release`) gives numbers to publish. See `docs/performance.md` at the repo root.

Every page that states a memory figure takes it from `memoryClaim` in `src/lib/facts.ts`, so the benchmarks page, the facts page, the landing pages, the home page's chart and the share card agree. It uses tandem with front relief off when the run has it, and states a gap only when tandem's worst run beats Chrome's best.

## Search

Canonical, Open Graph and Twitter tags come from `Base.astro` for every page. The sitemap lists every page file, with the date in `src/data/updated.ts` as its lastmod. Change a page's date there when you change what it says. The landing pages (`arc-alternative`, `chrome-alternative`, `safari-alternative`, `lightweight-browser`) build from `Points.astro`, `MemoryFact.astro` and `Related.astro`. Each gives a plain answer at the top, the trade-offs, and links to the others. Add a page there only when it can carry real content of its own, and add it to `Related.astro` and the footer.

When a push to `main` changes `updated.ts`, `.github/workflows/indexnow.yml` waits for the deploy and sends the newest pages to Bing through IndexNow (`scripts/indexnow.ts`). Run it by hand with `all` to send every page. `public/<key>.txt` proves the site is ours, and is public by design.

## AI assistants

`/facts`, `/llms.txt` and the structured data give assistants plain facts, all from `src/lib/facts.ts` and `llms.ts`. Update them when a release changes a known gap.

On the first of each month `.github/workflows/ai-visibility.yml` asks ChatGPT, Claude, Gemini and Perplexity the questions in `scripts/visibility/questions.ts`, with web search on. The run's page shows whether tandem came up and which sites the answers lean on, and PostHog keeps the trend as `ai_visibility_checked`. An answer counts only when it names tandem and links our site or repo, since other projects share the name.

- Each assistant needs its key as a repo secret: `OPENAI_API_KEY`, `ANTHROPIC_API_KEY`, `GEMINI_API_KEY` or `PERPLEXITY_API_KEY`. One without a key is left out.
- `POSTHOG_KEY` is a repo variable, the same public key the site uses.
- A variable such as `OPENAI_MODEL` changes the model. Note the date when you do, since months before and after don't compare.
- The API with web search is close to what people see in each app, not the same.

## Analytics

- Page views: PostHog loads after the page is idle, only when `PUBLIC_POSTHOG_KEY` is set. It goes through `/ingest`, a first-party proxy (`src/pages/ingest/[...path].ts`), so blockers don't drop it.
- Downloads: every download button links to `/download` (`src/pages/download.ts`). It opens `/start`, and on a Mac `DownloadStatus.astro` there starts `/download/tandem.dmg` (`src/pages/download/tandem.dmg.ts`). That route records a `download` event on the server, with UTM tags and referrer, then redirects to the newest release's disk image under `RELEASES_URL`.

## Deploy

Make a Vercel project with its root directory set to `site`, and connect it to this repo so each push to `main` deploys. `vercel.json` skips the deploy when nothing under `site/` changed, through `scripts/vercel-ignore.sh`. If the build ever reads a file outside `site/`, add its path there. Set the variables in `.env.example`. For local runs, copy it to `.env`.

## Rules

Everything here follows `docs/brand.md` at the repo root. Change a token there first, then in `src/styles/global.css`.
