// /ingest/*: a first-party proxy for PostHog, so page analytics survive ad blockers.
// Script files come from PostHog's asset host, everything else from its ingestion host.
import type { APIRoute } from 'astro';
import { POSTHOG_HOST } from 'astro:env/server';

export const prerender = false;

const ASSET_HOST = POSTHOG_HOST.replace('.i.posthog.com', '-assets.i.posthog.com');
// Headers fetch sets itself, or that would leak this site's cookies to PostHog.
const DROP_REQUEST = ['host', 'cookie', 'connection', 'content-length'];
// fetch has already decoded the body, so its encoding headers no longer apply.
const DROP_RESPONSE = ['content-encoding', 'content-length', 'transfer-encoding'];

export const ALL: APIRoute = async ({ request, params, url, clientAddress }) => {
  const path = params.path ?? '';
  const host = path.startsWith('static/') ? ASSET_HOST : POSTHOG_HOST;
  const target = `${host}/${path}${url.search}`;

  const headers = new Headers(request.headers);
  for (const name of DROP_REQUEST) headers.delete(name);
  // Keeps PostHog's location lookup pointing at the visitor, not at this server.
  headers.set('x-forwarded-for', clientAddress);

  const hasBody = request.method !== 'GET' && request.method !== 'HEAD';
  const upstream = await fetch(target, {
    method: request.method,
    headers,
    body: hasBody ? await request.arrayBuffer() : undefined,
  });

  const out = new Headers(upstream.headers);
  for (const name of DROP_RESPONSE) out.delete(name);
  return new Response(upstream.body, { status: upstream.status, headers: out });
};
