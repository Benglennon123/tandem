// The sitemap and robots.txt, built from the page files.

/** The public path of a page file such as `./how-it-works.astro`, or null if it has none. */
export function pagePath(file: string): string | null {
  const name = file.replace(/^\.\//, '').replace(/\.astro$/, '');
  // Error pages and private routes (a leading _ or a [param]) are not pages to list.
  if (/^(404|500)$/.test(name) || /(^|\/)_|\[/.test(name)) return null;
  if (name === 'index') return '/';
  return `/${name.replace(/\/index$/, '')}`;
}

/** A sitemap listing every path under `site`, with the date each last changed where known. */
export function sitemap(site: URL, paths: string[], updated: Record<string, string> = {}): string {
  const urls = [...paths]
    .sort()
    .map((path) => {
      const lastmod = updated[path] ? `<lastmod>${updated[path]}</lastmod>` : '';
      return `  <url><loc>${new URL(path, site).href}</loc>${lastmod}</url>`;
    })
    .join('\n');
  return `<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n${urls}\n</urlset>\n`;
}

// AI search and answer crawlers, which fetch pages when someone asks an assistant.
const searchBots = ['OAI-SearchBot', 'ChatGPT-User', 'PerplexityBot', 'Perplexity-User', 'Claude-SearchBot', 'Claude-User', 'Bingbot', 'Googlebot', 'Applebot', 'DuckAssistBot'];
// Crawlers that gather pages for training models. Allowed for now: the human decides.
const trainingBots = ['GPTBot', 'ClaudeBot', 'Google-Extended', 'Applebot-Extended', 'CCBot'];

/** robots.txt: every page open to every crawler, AI ones named, and where the sitemap is. */
export function robots(site: URL): string {
  const group = (comment: string, agents: string[]) => [`# ${comment}`, ...agents.map((a) => `User-agent: ${a}`), 'Allow: /', ''];
  return [
    ...group('AI search and answer crawlers', searchBots),
    ...group('AI training crawlers', trainingBots),
    ...group('Everyone else', ['*']),
    `Sitemap: ${new URL('/sitemap.xml', site).href}`,
    '',
  ].join('\n');
}
