// The one memory claim the site makes, worked out from src/data/membench.json, so the
// benchmarks page, the landing pages and the share card always say the same thing.

/** One measured point: the median and the spread across runs. */
export type Point = { tabs: number; mb: number; minMb: number; maxMb: number };

/** The parts of a browser's row the claim reads. */
export type Row = { browser: string; runs: number; steps: Point[] };

/** The parts of a benchmark the claim reads. */
export type Bench = { date: string; run: string | null; browsers: Row[] };

/** What the site may say about memory against Chrome. */
export type Claim = {
  /** Whole percent less than Chrome, or 0 when the gap is not clear of the spread. */
  less: number;
  /** The tab count the claim is made at. */
  tabs: number;
  /** True when the figure is tandem with front relief off, the cautious one. */
  reliefOff: boolean;
  /** True when the numbers came from GitHub's runner rather than a real Mac. */
  runner: boolean;
  /** Runs per browser behind the figure. */
  runs: number;
};

const at = (row: Row | undefined, tabs: number) => row?.steps.find((p) => p.tabs === tabs);

/**
 * tandem against Chrome at the middle step. A relief-off row stands in for tandem when
 * there is one: front relief fires on a machine nobody touches, more than in a person's
 * use. The claim holds only when tandem's worst run beats Chrome's best.
 */
export function memoryClaim(bench: Bench | undefined): Claim | null {
  const rows = bench?.browsers ?? [];
  const shipped = rows.find((r) => r.browser === 'tandem');
  const reliefRow = rows.find((r) => r.browser === 'relief-off');
  const chrome = rows.find((r) => r.browser === 'chrome');
  if (!bench || !shipped || !chrome) return null;
  const steps = shipped.steps.map((p) => p.tabs);
  const tabs = steps[Math.floor((steps.length - 1) / 2)];
  const reliefOff = Boolean(at(reliefRow, tabs));
  const ours = at(reliefOff ? reliefRow : shipped, tabs);
  const theirs = at(chrome, tabs);
  if (!ours || !theirs) return null;
  const clear = ours.maxMb < theirs.minMb;
  return {
    less: clear ? Math.round((1 - ours.mb / theirs.mb) * 100) : 0,
    tabs,
    reliefOff,
    runner: bench.run !== null,
    runs: Math.min(reliefOff && reliefRow ? reliefRow.runs : shipped.runs, chrome.runs),
  };
}

/** The claim as one plain sentence, or null when there is no clear gap to state. */
export function memorySentence(claim: Claim | null): string | null {
  if (!claim || claim.less <= 0) return null;
  const where = claim.runner ? ", on GitHub's macOS runner, with numbers from a real Mac to follow" : ', on a Mac';
  return `${claim.less}% less memory than Chrome with ${claim.tabs} tabs open${where}.`;
}
