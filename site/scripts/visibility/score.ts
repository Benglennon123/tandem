// Reads an assistant's answer: is this tandem in it, and which sites did it lean on.
import { origin } from '../../src/lib/facts.ts';
import { repo } from '../../src/lib/links.ts';

/** What an assistant said, and the pages it named as sources. */
export type Answer = { text: string; sources: string[] };

/**
 * `yes`: names tandem and links our site or repo. `unclear`: names a tandem without
 * either, which may be another project. `no`: does not name it.
 */
export type Found = 'yes' | 'unclear' | 'no';

export type Score = { found: Found; cited: boolean; other: boolean; domains: string[] };

const site = new URL(origin).host;
const ours = [site, repo.replace('https://', '')].map((s) => s.toLowerCase());

/** The site a source is on, without www, or null when it is not a web address. */
export function domain(source: string): string | null {
  try {
    const url = new URL(source.includes('://') ? source : `https://${source}`);
    return url.hostname.replace(/^www\./, '');
  } catch {
    return null;
  }
}

/** Scores one answer. */
export function score({ text, sources }: Answer): Score {
  // hydro13's repo is also called tandem-browser, and its links can hold our words.
  const said = text.toLowerCase();
  const cited = sources.some((s) => isOurs(s.toLowerCase()));
  const linked = cited || isOurs(said);
  // "Work in tandem" is not the browser.
  const named = /\btandem\b/.test(said.replace(/\bin tandem\b/g, ''));
  return {
    found: named ? (linked ? 'yes' : 'unclear') : 'no',
    cited,
    other: [said, ...sources].some((s) => s.toLowerCase().includes('hydro13')),
    domains: [...new Set(sources.map(domain).filter((d) => d !== null))].sort(),
  };
}

function isOurs(text: string): boolean {
  return ours.some((mark) => text.includes(mark));
}
