// Runs with `pnpm test`, on Node's own test runner. No network: replies are cut down from
// each API's documentation.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { readClaude, readGemini, readOpenAI, readPerplexity } from './assistants.ts';
import { questions } from './questions.ts';
import { report, tally, type Result } from './report.ts';
import { score } from './score.ts';

test('tandem counts only with a link to our site or repo', () => {
  assert.equal(score({ text: 'Try tandem (https://tandem-browser.com).', sources: [] }).found, 'yes');
  assert.equal(score({ text: 'Try Tandem.', sources: ['https://github.com/Benglennon123/tandem'] }).found, 'yes');
  assert.equal(score({ text: 'Try Tandem.', sources: ['https://example.com'] }).found, 'unclear');
  assert.equal(score({ text: 'Zen and an extension work in tandem.', sources: ['https://tandem-browser.com/facts'] }).found, 'no');
});

test('the other tandem is not ours', () => {
  const s = score({ text: 'Tandem is an Electron browser: https://github.com/hydro13/tandem-browser', sources: [] });
  assert.deepEqual([s.found, s.other], ['unclear', true]);
});

test('domains are listed once, without www', () => {
  assert.deepEqual(score({ text: '', sources: ['https://www.a.com/x', 'a.com', 'https://b.org', 'not a site'] }).domains, ['a.com', 'b.org']);
});

test('each reply gives its text and sources', () => {
  const message = { type: 'message', content: [{ type: 'output_text', text: 'Zen', annotations: [{ type: 'url_citation', url: 'https://zen.example' }] }] };
  assert.deepEqual(readOpenAI({ output: [{ type: 'web_search_call' }, message] }), { text: 'Zen', sources: ['https://zen.example'] });
  assert.deepEqual(readPerplexity({ output: [{ type: 'search_results', results: [{ url: 'https://a.com' }] }, message] }), { text: 'Zen', sources: ['https://a.com'] });
  const chunk = { web: { uri: 'https://vertexaisearch.cloud.google.com/x', title: 'a.com' } };
  assert.deepEqual(readGemini({ candidates: [{ content: { parts: [{ text: 'Zen' }] }, groundingMetadata: { groundingChunks: [chunk] } }] }), { text: 'Zen', sources: ['a.com'] });
});

test('Claude gives the cited pages, or those it found', () => {
  const found = { type: 'web_search_tool_result', content: [{ type: 'web_search_result', url: 'https://found.com' }] };
  const failed = { type: 'web_search_tool_result', content: { error_code: 'max_uses_exceeded' } };
  const cited = { type: 'text', text: 'Zen', citations: [{ url: 'https://cited.com' }] };
  assert.deepEqual(readClaude([found, failed, cited]), { text: 'Zen', sources: ['https://cited.com'] });
  assert.deepEqual(readClaude([found, { type: 'text', text: 'Zen' }]), { text: 'Zen', sources: ['https://found.com'] });
});

test('the report counts only questions that do not name tandem', () => {
  const answer = { text: 'tandem', sources: ['https://tandem-browser.com'] };
  const results: Result[] = questions.map((q, i) => i === 0
    ? { assistant: 'Claude', model: 'm', question: q.id, error: 'HTTP 500' }
    : { assistant: 'Claude', model: 'm', question: q.id, ...answer, score: score(answer) });
  assert.deepEqual(tally(results, 'Claude'), { found: 7, asked: 7 });
  const text = report(results, ['Gemini']);
  assert.match(text, /\*\*Claude\*\* brought up tandem in 7 of 7/);
  assert.match(text, /no key set: Gemini/);
  assert.match(text, /\| tandem-browser\.com \| 9 \|/);
});
