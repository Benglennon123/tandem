// GET /download: records a `download` event in PostHog, then redirects to the newest
// release's disk image.
// Counting here, not in the browser, keeps the number right when ad blockers drop client events.
import type { APIRoute } from 'astro';
import { RELEASES_URL } from 'astro:env/server';
import { PUBLIC_POSTHOG_KEY } from 'astro:env/client';
import { capture } from '../lib/capture';
import { downloadUrl } from '../lib/releases';

export const prerender = false;

const UTM = ['utm_source', 'utm_medium', 'utm_campaign', 'utm_content', 'utm_term'];

export const GET: APIRoute = async ({ request, url, cookies }) => {
  if (!RELEASES_URL) {
    return new Response("The download isn't ready yet.", { status: 503 });
  }

  const properties: Record<string, unknown> = {
    $current_url: url.href,
    $referrer: request.headers.get('referer') ?? undefined,
    $user_agent: request.headers.get('user-agent') ?? undefined,
  };
  for (const key of UTM) {
    const value = url.searchParams.get(key);
    if (value) properties[key] = value;
  }
  // The visitor's id joins the download to their page views. A lost event is fine.
  await capture('download', visitorId(cookies.get(`ph_${PUBLIC_POSTHOG_KEY}_posthog`)?.value), properties);

  return Response.redirect(downloadUrl(RELEASES_URL), 302);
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
