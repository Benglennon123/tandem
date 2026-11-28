// GET /appcast.xml: the feed every release build checks for updates. See docs/adr/0021.
// It redirects to the appcast where releases are hosted, so hosting can move without
// shipping a new app. Each check counts as an `update_check`, by app version.
import type { APIRoute } from 'astro';
import { UPDATES_BASE_URL } from 'astro:env/server';
import { capture } from '../lib/capture';

export const prerender = false;

export const GET: APIRoute = async ({ request }) => {
  if (!UPDATES_BASE_URL) {
    // Sparkle treats this as a failed check and quietly tries again tomorrow.
    return new Response('Updates are not published yet.', { status: 503 });
  }
  await capture('update_check', undefined, {
    app_version: appVersion(request.headers.get('user-agent')),
  });
  return Response.redirect(`${UPDATES_BASE_URL.replace(/\/$/, '')}/appcast.xml`, 302);
};

/** Sparkle sends `tandem/<version> Sparkle/<version>` as its user agent. */
function appVersion(agent: string | null): string | undefined {
  return agent?.match(/^tandem\/([0-9][0-9.]*)/)?.[1];
}
