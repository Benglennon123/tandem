# Agent guide for the site

The public website, built with Astro and deployed on Vercel. Read `README.md` here first. The repo's root `AGENTS.md` and `docs/brand.md` apply too.

- One component per section in `src/components`, with its own scoped `<style>`. Shared tokens and pieces live in `src/styles/global.css`.
- No client JavaScript without a reason that HTML and CSS can't meet. The first view budget is 50 KB.
- Every download link points at `/download`, which opens the start page and starts the file. Only the start page links to `/download/tandem.dmg`. Never link to GitHub's file.
- Make claims only about features that exist in the app. Check the crate or ADR before you write one.
- Before you finish, run `pnpm verify`.
- Run the dev server in the background: `astro dev --background`, then `astro dev stop`.
