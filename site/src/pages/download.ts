// GET /download: records a `download` event in PostHog, then redirects to the .dmg.
// Counting here, not in the browser, keeps the number right when ad blockers drop client events.
import type { APIRoute } from 'astro';
import { DOWNLOAD_URL, POSTHOG_HOST } from 'astro:env/server';
import { PUBLIC_POSTHOG_KEY } from 'astro:env/client';

export const prerender = false;

const UTM = ['utm_source', 'utm_medium', 'utm_campaign', 'utm_content', 'utm_term'];

export const GET: APIRoute = async ({ request, url, cookies }) => {
  if (!DOWNLOAD_URL) {
    return new Response("The download isn't ready yet.", { status: 503 });
  }

  if (PUBLIC_POSTHOG_KEY) {
    const known = visitorId(cookies.get(`ph_${PUBLIC_POSTHOG_KEY}_posthog`)?.value);
    const properties: Record<string, unknown> = {
      $current_url: url.href,
      $referrer: request.headers.get('referer') ?? undefined,
      $user_agent: request.headers.get('user-agent') ?? undefined,
      // Site visitors stay anonymous, so a download never creates a person in PostHog.
      $process_person_profile: false,
    };
    for (const key of UTM) {
      const value = url.searchParams.get(key);
      if (value) properties[key] = value;
    }

    try {
      await fetch(`${POSTHOG_HOST}/i/v0/e/`, {
        method: 'POST',
        headers: { 'content-type': 'application/json' },
        body: JSON.stringify({
          api_key: PUBLIC_POSTHOG_KEY,
          event: 'download',
          distinct_id: known ?? crypto.randomUUID(),
          properties,
        }),
        // Never hold up the download for analytics.
        signal: AbortSignal.timeout(800),
      });
    } catch {
      // A lost event is fine. A failed download is not.
    }
  }

  return Response.redirect(DOWNLOAD_URL, 302);
};

/** Reads the visitor's id from the posthog-js cookie, so the download joins their page views. */
function visitorId(cookie: string | undefined): string | undefined {
  if (!cookie) return undefined;
  try {
    const id = JSON.parse(cookie).distinct_id;
    return typeof id === 'string' ? id : undefined;
  } catch {
    return undefined;
  }
}
