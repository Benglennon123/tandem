// The facts with this build's numbers filled in: the memory benchmark from
// src/data/membench.json and the newest release from GitHub.
import { facts, memoryClaim, type Bench, type Fact, type MemoryClaim } from './facts.ts';
import { latestVersion } from './latest-release.ts';

const found = Object.values(import.meta.glob('../data/membench.json', { eager: true, import: 'default' }));
const bench = found[0] as Bench | undefined;

/** What the site knows at build time. */
export type SiteFacts = { memory: MemoryClaim | null; version: string | undefined; facts: Fact[] };

/** The facts, the memory claim and the release version, for one build. */
export async function siteFacts(): Promise<SiteFacts> {
  const memory = memoryClaim(bench);
  const version = await latestVersion(bench?.browsers.find((b) => b.browser === 'tandem')?.version);
  return { memory, version, facts: facts(memory, version) };
}
