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

/** robots.txt: every page open to crawlers, and where the sitemap is. */
export function robots(site: URL): string {
  return `User-agent: *\nAllow: /\n\nSitemap: ${new URL('/sitemap.xml', site).href}\n`;
}
