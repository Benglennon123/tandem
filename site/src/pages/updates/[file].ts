// GET /updates/<file>: an update archive or delta the appcast names. See docs/adr/0023.
// Redirects to the release that holds the file, on GitHub Releases. See src/lib/releases.ts.
import type { APIRoute } from 'astro';
import { RELEASES_URL } from 'astro:env/server';
import { updateUrl } from '../../lib/releases';

export const prerender = false;

export const GET: APIRoute = ({ params }) => {
  const target = RELEASES_URL ? updateUrl(RELEASES_URL, params.file ?? '') : undefined;
  if (!target) {
    return new Response('Not found.', { status: 404 });
  }
  return Response.redirect(target, 302);
};
