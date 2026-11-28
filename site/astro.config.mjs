// @ts-check
import { defineConfig, envField } from 'astro/config';
import vercel from '@astrojs/vercel';

// Static pages on Vercel's CDN. Only routes that set `prerender = false` run as functions.
export default defineConfig({
  adapter: vercel(),
  build: {
    // One request for the first paint: every stylesheet goes inline.
    inlineStylesheets: 'always',
  },
  env: {
    schema: {
      PUBLIC_POSTHOG_KEY: envField.string({ context: 'client', access: 'public', optional: true }),
      POSTHOG_HOST: envField.string({ context: 'server', access: 'public', default: 'https://us.i.posthog.com' }),
      DOWNLOAD_URL: envField.string({ context: 'server', access: 'secret', optional: true }),
    },
  },
});
