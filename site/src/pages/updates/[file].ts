// GET /updates/<file>: an update archive or delta the appcast names. See docs/adr/0022.
// Redirects to the same file where releases are hosted.
import type { APIRoute } from 'astro';
import { UPDATES_BASE_URL } from 'astro:env/server';

export const prerender = false;

// Archives are tandem-<version>.zip. Deltas are tandem<build>-<build>.delta.
const FILE = /^tandem[0-9A-Za-z.-]*\.(zip|delta)$/;

export const GET: APIRoute = ({ params }) => {
  const file = params.file ?? '';
  if (!UPDATES_BASE_URL || !FILE.test(file)) {
    return new Response('Not found.', { status: 404 });
  }
  return Response.redirect(`${UPDATES_BASE_URL.replace(/\/$/, '')}/${file}`, 302);
};
