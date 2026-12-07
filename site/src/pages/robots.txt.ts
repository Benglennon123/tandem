// GET /robots.txt: crawlers may read every page, and the sitemap lists them.
import type { APIRoute } from 'astro';
import { robots } from '../lib/sitemap';

export const GET: APIRoute = ({ site }) => {
  if (!site) throw new Error('Set `site` in astro.config.mjs.');
  return new Response(robots(site), { headers: { 'Content-Type': 'text/plain' } });
};
