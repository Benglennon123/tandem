// GET /appcast.xml: the feed every release build checks for updates. See docs/adr/0023.
// It redirects to the newest release's appcast on GitHub Releases, so hosting can move
// without shipping a new app. Each check counts as an `update_check`, by app version.
import type { APIRoute } from 'astro';
import { RELEASES_URL } from 'astro:env/server';
import { capture } from '../lib/capture';
import { appcastUrl } from '../lib/releases';

export const prerender = false;

export const GET: APIRoute = async ({ request }) => {
  if (!RELEASES_URL) {
    // Sparkle treats this as a failed check and quietly tries again tomorrow.
    return new Response('Updates are not published yet.', { status: 503 });
  }
  await capture('update_check', undefined, {
    app_version: appVersion(request.headers.get('user-agent')),
  });
  return Response.redirect(appcastUrl(RELEASES_URL), 302);
};

/** Sparkle sends `tandem/<version> Sparkle/<version>` as its user agent. */
function appVersion(agent: string | null): string | undefined {
  return agent?.match(/^tandem\/([0-9][0-9.]*)/)?.[1];
}
