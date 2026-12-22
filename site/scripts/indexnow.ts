// Tells Bing, and the other search engines that share IndexNow, which pages changed.
// Run by .github/workflows/indexnow.yml after a push changes src/data/updated.ts. Waits
// until the deploy is live, so the engines never fetch the old page.
//
//   node scripts/indexnow.ts         the pages with the newest date
//   node scripts/indexnow.ts --all   every page with a date
import { setTimeout as sleep } from 'node:timers/promises';
import { updated } from '../src/data/updated.ts';
import { origin } from '../src/lib/facts.ts';
import { sitemap } from '../src/lib/sitemap.ts';

// Public by design: the file public/<key>.txt proves the site is ours.
export const key = '7552def7ad5ae9855e13d2a668dacd81';

/** The paths to send: those with the newest date, or all of them. */
export function changed(dates: Record<string, string>, all = false): string[] {
  const newest = Object.values(dates).sort().at(-1);
  return Object.keys(dates).filter((path) => all || dates[path] === newest);
}

/** True once the live sitemap carries each path's date, which means the deploy is live. */
export function isLive(liveSitemap: string, paths: string[], dates: Record<string, string>): boolean {
  return paths.every((path) => {
    const entry = sitemap(new URL(origin), [path], dates).split('\n').find((line) => line.includes('<url>'));
    return entry !== undefined && liveSitemap.includes(entry.trim());
  });
}

async function text(path: string): Promise<string> {
  try {
    const response = await fetch(new URL(path, origin), { signal: AbortSignal.timeout(10_000) });
    return response.ok ? await response.text() : '';
  } catch {
    return '';
  }
}

async function main(): Promise<void> {
  const paths = changed(updated, process.argv.includes('--all'));
  const deadline = Date.now() + 15 * 60_000;
  while (!(isLive(await text('/sitemap.xml'), paths, updated) && (await text(`/${key}.txt`)).trim() === key)) {
    if (Date.now() > deadline) throw new Error('The deploy was not live after 15 minutes.');
    await sleep(20_000);
  }
  const response = await fetch('https://api.indexnow.org/indexnow', {
    method: 'POST',
    headers: { 'content-type': 'application/json; charset=utf-8' },
    body: JSON.stringify({ host: new URL(origin).host, key, urlList: paths.map((path) => new URL(path, origin).href) }),
    signal: AbortSignal.timeout(30_000),
  });
  // 202 means received, with the key still to be checked.
  if (response.status !== 200 && response.status !== 202) {
    throw new Error(`IndexNow answered ${response.status}: ${(await response.text()).slice(0, 300)}`);
  }
  console.log(`IndexNow took ${paths.length} pages (${response.status}): ${paths.join(' ')}`);
}

if (import.meta.main ?? process.argv[1] === import.meta.filename) await main();
