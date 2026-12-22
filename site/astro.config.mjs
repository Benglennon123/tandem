// @ts-check
import { defineConfig, envField } from 'astro/config';
import vercel from '@astrojs/vercel';

// Static pages on Vercel's CDN. Only routes that set `prerender = false` run as functions.
export default defineConfig({
  // Canonical URLs, share cards and the sitemap are built from this.
  site: 'https://tandem-browser.com',
  adapter: vercel(),
  build: {
    // One request for the first paint: every stylesheet goes inline.
    inlineStylesheets: 'always',
  },
  env: {
    schema: {
      PUBLIC_POSTHOG_KEY: envField.string({ context: 'client', access: 'public', optional: true }),
      POSTHOG_HOST: envField.string({ context: 'server', access: 'public', default: 'https://eu.i.posthog.com' }),
      // The GitHub releases page that holds every release. /appcast.xml, /updates/<file> and
      // /download/tandem.dmg redirect there. It defaults to this repo's, so dev and preview builds
      // download too. Set it only to move hosting.
      RELEASES_URL: envField.string({ context: 'server', access: 'public', default: 'https://github.com/Benglennon123/tandem/releases' }),
    },
  },
});
