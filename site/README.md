# tandem site

The public website: what tandem is and why you'd switch to it. Astro, deployed on Vercel.

## Run it

```sh
pnpm install
pnpm dev          # http://localhost:4321
pnpm verify        # type check, build, then the size budget
```

## Budget

The home page's first view must stay under 50 KB, gzipped, fonts included. `pnpm budget` checks the last build and fails over it. Today it ships no JavaScript and one HTML file with its CSS inlined.

To stay under it:

- Ship no client JavaScript unless a feature cannot work without it. Prefer HTML and CSS (`<details>`, CSS animation).
- Fonts are self-hosted and subset by `scripts/subset-fonts.sh` (needs `uv`). If copy gains a character outside its list, add it there and run `pnpm fonts`.
- Video gets `preload="none"`, a poster image and lazy loading. Never autoplay above the fold.
- Images go through `astro:assets`.

## Screenshots

Screenshots of the chrome come from `just snapshot`, which draws the real window offscreen. They live in `src/assets/screens`, in a light and a dark version each, and `Screen.astro` shows the one that matches the visitor. The hero is `--demo site` with an article drawn into the page, since snapshots have no web content. Redraw it with `scripts/hero/make.sh`, which needs Pillow.

## Benchmark numbers

The benchmarks page shows memory next to other browsers from `just mem-bench`. After a run, `pnpm bench:import` writes `src/data/membench.json` from the newest results in `../target/membench/`, or from a path you pass. Until that file exists the section shows only the method. The agent benchmark section states the method only, until a release run (`just bench-release`) gives numbers to publish. See `docs/performance.md` at the repo root.

## Analytics

- Page views: PostHog loads after the page is idle, only when `PUBLIC_POSTHOG_KEY` is set. It goes through `/ingest`, a first-party proxy (`src/pages/ingest/[...path].ts`), so blockers don't drop it.
- Downloads: every download button links to `/download` (`src/pages/download.ts`). It records a `download` event on the server, with UTM tags and referrer, then redirects to the newest release's disk image under `RELEASES_URL`.

## Deploy

Make a Vercel project with its root directory set to `site`. Set the variables in `.env.example`. For local runs, copy it to `.env`.

## Rules

Everything here follows `docs/brand.md` at the repo root. Change a token there first, then in `src/styles/global.css`.
