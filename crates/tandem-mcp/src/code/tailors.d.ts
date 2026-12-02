/** More `tandem` methods. A tailor is CSS and JS the human keeps on a site, run on
 *  every visit once they approve it. Try it on your tab, check with snapshot, then
 *  propose it. JS runs once per load, so watch for content that comes later. */
interface TandemTailors {
  /** Puts `t` on your tab alone, or takes it off with null. Returns what it threw. */
  previewTailor(t: Tailor | null): string[];
  /** Waits for the human's review. `sites` defaults to the tab's host. `flags` are
   *  lines the human is asked to read closely. */
  proposeTailor(t: Tailor & { name: string; sites?: string[]; replaces?: string }): { id: string; flags: string[] };
  /** The tailors on the tab's page, or on `url`. */
  listTailors(url?: string): (Tailor & { id: string; name: string; sites: string[]; on: boolean; waiting: boolean })[];
}
type Tailor = { css?: string; js?: string; run_at?: "ready" | "start" };
