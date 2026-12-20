// GET /sitemap.xml: every page on the site, for search engines. Built with the site.
import type { APIRoute } from 'astro';
import { pagePath, sitemap } from '../lib/sitemap';
import { updated } from '../data/updated';

const files = Object.keys(import.meta.glob('./**/*.astro'));

export const GET: APIRoute = ({ site }) => {
  if (!site) throw new Error('Set `site` in astro.config.mjs.');
  const paths = files.map(pagePath).filter((path): path is string => path !== null);
  return new Response(sitemap(site, paths, updated), { headers: { 'Content-Type': 'application/xml' } });
};
