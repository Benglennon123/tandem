// GET /download: the one link every download button and README uses. It opens the start
// page, so the steps are on screen while the file arrives, and on a Mac asks that page to
// start the download (DownloadStatus.astro).
import type { APIRoute } from 'astro';
import { startPath } from '../lib/download';

export const prerender = false;

export const GET: APIRoute = ({ request, url }) =>
  new Response(null, {
    status: 302,
    headers: { Location: startPath(url.searchParams, request.headers.get('user-agent')), 'Cache-Control': 'no-store' },
  });
