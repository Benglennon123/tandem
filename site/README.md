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

## Analytics

- Page views: PostHog loads after the page is idle, only when `PUBLIC_POSTHOG_KEY` is set. It goes through `/ingest`, a first-party proxy (`src/pages/ingest/[...path].ts`), so blockers don't drop it.
- Downloads: every download button links to `/download` (`src/pages/download.ts`). It records a `download` event on the server, with UTM tags and referrer, then redirects to `DOWNLOAD_URL`.

## Deploy

Make a Vercel project with its root directory set to `site`. Set the variables in `.env.example`. For local runs, copy it to `.env`.

## Rules

Everything here follows `docs/brand.md` at the repo root. Change a token there first, then in `src/styles/global.css`.
