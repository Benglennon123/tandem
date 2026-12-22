// Turns the month's results into a Markdown summary for the job page.
import { questions } from './questions.ts';
import type { Score } from './score.ts';

/** One question to one assistant: its score and answer, or the error. */
export type Result = { assistant: string; model: string; question: string } & (
  | { score: Score; text: string; sources: string[] }
  | { error: string }
);

/** How many of the questions that don't name tandem brought it up, for one assistant. */
export function tally(results: Result[], assistant: string): { found: number; asked: number } {
  const named = new Set(questions.filter((q) => q.named).map((q) => q.id));
  const answered = results.filter((r) => r.assistant === assistant && !named.has(r.question) && 'score' in r);
  return { found: answered.filter((r) => 'score' in r && r.score.found === 'yes').length, asked: answered.length };
}

/** The whole summary: the tally, every answer, and the sites answers lean on most. */
export function report(results: Result[], skipped: string[]): string {
  const names = [...new Set(results.map((r) => r.assistant))];
  const row = (cells: string[]) => `| ${cells.join(' | ')} |`;
  const cell = (question: string, assistant: string) => {
    const r = results.find((x) => x.question === question && x.assistant === assistant);
    if (!r || 'error' in r) return 'error';
    return [r.score.found, r.score.cited ? 'cites us' : '', r.score.other ? 'hydro13 too' : ''].filter(Boolean).join(', ');
  };
  const counts = new Map<string, number>();
  for (const r of results) if ('score' in r) for (const d of r.score.domains) counts.set(d, (counts.get(d) ?? 0) + 1);
  const top = [...counts].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0])).slice(0, 20);
  return [
    '# Do AI assistants know tandem?',
    '',
    ...names.map((name) => {
      const { found, asked } = tally(results, name);
      return `- **${name}** brought up tandem in ${found} of ${asked} questions that don't name it.`;
    }),
    ...(skipped.length > 0 ? [`- Not asked, no key set: ${skipped.join(', ')}.`] : []),
    '',
    row(['Question', ...names]),
    row(['---', ...names.map(() => '---')]),
    ...questions.map((q) => row([q.text, ...names.map((name) => cell(q.id, name))])),
    '',
    '`unclear` means it named a tandem without linking our site or repo. Answers vary from run to run, so compare the totals over months, not one answer.',
    '',
    '## Sites the answers lean on',
    '',
    'The places worth being listed on.',
    '',
    row(['Site', 'Answers']),
    row(['---', '---']),
    ...top.map(([site, n]) => row([site, String(n)])),
    '',
  ].join('\n');
}
