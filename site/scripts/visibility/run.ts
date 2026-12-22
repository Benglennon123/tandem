// Asks the AI assistants the questions people ask, and records whether tandem comes up.
// Run monthly by .github/workflows/ai-visibility.yml. Needs one or more assistant keys.
//
//   OPENAI_API_KEY=... node scripts/visibility/run.ts out/
//
// Writes summary.md and answers.json to the folder, and sends one `ai_visibility_checked`
// event per answer to PostHog when POSTHOG_KEY is set, for the trend.
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { assistants, type Assistant } from './assistants.ts';
import { questions } from './questions.ts';
import { report, type Result } from './report.ts';
import { score } from './score.ts';

const out = process.argv[2] ?? 'visibility';
const active = assistants.filter((a) => process.env[a.key]);
const skipped = assistants.filter((a) => !process.env[a.key]).map((a) => a.name);
if (active.length === 0) throw new Error(`Set at least one of ${assistants.map((a) => a.key).join(', ')}.`);

/** Asks one assistant everything, in turn, to stay under its rate limit. */
async function askAll({ name, key, model, ask }: Assistant): Promise<Result[]> {
  const results: Result[] = [];
  for (const question of questions) {
    const base = { assistant: name, model, question: question.id };
    try {
      const answer = await ask(question.text, process.env[key]!, model);
      if (!answer.text) throw new Error('The answer was empty');
      results.push({ ...base, ...answer, score: score(answer) });
    } catch (error) {
      results.push({ ...base, error: String(error) });
    }
  }
  return results;
}

async function send(results: Result[]): Promise<void> {
  const key = process.env.POSTHOG_KEY;
  if (!key) return;
  const batch = results.flatMap((r) => ('score' in r ? [{
    event: 'ai_visibility_checked',
    distinct_id: crypto.randomUUID(),
    properties: {
      assistant: r.assistant, model: r.model, question: r.question,
      names_tandem: questions.some((q) => q.id === r.question && q.named),
      found: r.score.found, cited: r.score.cited, other_tandem: r.score.other, domains: r.score.domains,
      $process_person_profile: false, $geoip_disable: true,
    },
  }] : []));
  const host = process.env.POSTHOG_HOST || 'https://eu.i.posthog.com';
  const response = await fetch(`${host}/batch/`, {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ api_key: key, batch }),
    signal: AbortSignal.timeout(30_000),
  });
  if (!response.ok) throw new Error(`PostHog answered ${response.status}`);
}

const results = (await Promise.all(active.map(askAll))).flat();
mkdirSync(out, { recursive: true });
writeFileSync(join(out, 'summary.md'), report(results, skipped));
writeFileSync(join(out, 'answers.json'), `${JSON.stringify(results, null, 2)}\n`);
await send(results);

const failed = results.filter((r) => 'error' in r);
for (const r of failed) if ('error' in r) console.error(`${r.assistant}, ${r.question}: ${r.error}`);
console.log(`${results.length - failed.length} of ${results.length} answers in ${out}/`);
if (failed.length > 0) process.exitCode = 1;
