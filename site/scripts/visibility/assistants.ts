// The assistants the visibility check asks, each with web search on, through its own API.
// Plain fetch and no packages, so the job that holds the keys installs nothing. An
// assistant runs only when its key is set. Its model can be changed with a variable.
import { setTimeout as sleep } from 'node:timers/promises';
import type { Answer } from './score.ts';

export type Assistant = { name: string; key: string; model: string; ask: (question: string, key: string, model: string) => Promise<Answer> };

// Only the parts of each reply that are read here.
type Json = Record<string, any>;

const env = (name: string, fallback: string) => process.env[name] || fallback;

export const assistants: Assistant[] = [
  { name: 'ChatGPT', key: 'OPENAI_API_KEY', model: env('OPENAI_MODEL', 'gpt-6.3-astra'), ask: askOpenAI },
  { name: 'Claude', key: 'ANTHROPIC_API_KEY', model: env('ANTHROPIC_MODEL', 'claude-opus-5-5'), ask: askClaude },
  { name: 'Gemini', key: 'GEMINI_API_KEY', model: env('GEMINI_MODEL', 'gemini-helium'), ask: askGemini },
  { name: 'Perplexity', key: 'PERPLEXITY_API_KEY', model: env('PERPLEXITY_MODEL', 'perplexity/sonar'), ask: askPerplexity },
];

/** Posts JSON, trying three times when the service is busy. Errors never hold the key. */
async function post(url: string, headers: Record<string, string>, body: Json): Promise<Json> {
  for (let attempt = 1; ; attempt += 1) {
    const response = await fetch(url, {
      method: 'POST',
      headers: { 'content-type': 'application/json', ...headers },
      body: JSON.stringify(body),
      signal: AbortSignal.timeout(300_000),
    });
    if (response.ok) return (await response.json()) as Json;
    const busy = response.status === 429 || response.status >= 500;
    if (!busy || attempt === 3) throw new Error(`HTTP ${response.status}: ${(await response.text()).slice(0, 300)}`);
    await sleep(attempt * 20_000);
  }
}

// https://developers.openai.com/api/docs/guides/tools-web-search
async function askOpenAI(input: string, key: string, model: string): Promise<Answer> {
  const reply = await post('https://api.openai.com/v1/responses', { authorization: `Bearer ${key}` }, {
    model, input, tools: [{ type: 'web_search' }], tool_choice: 'required',
  });
  return readOpenAI(reply);
}

export function readOpenAI(reply: Json): Answer {
  const parts = outputText(reply);
  return {
    text: parts.map((p) => p.text).join('\n'),
    sources: parts.flatMap((p) => p.annotations ?? []).filter((a: Json) => a.type === 'url_citation').map((a: Json) => a.url),
  };
}

// https://platform.claude.com/docs/en/agents-and-tools/tool-use/web-search-tool
async function askClaude(question: string, key: string, model: string): Promise<Answer> {
  const messages: Json[] = [{ role: 'user', content: question }];
  const content: Json[] = [];
  let container: string | undefined;
  // A long search can pause. Sending the reply back lets it go on.
  for (let turn = 0; turn < 5; turn += 1) {
    const reply = await post('https://api.anthropic.com/v1/messages', { 'x-api-key': key, 'anthropic-version': '2023-06-01' }, {
      model, max_tokens: 16_000, messages, tools: [{ type: 'web_search_20260318', name: 'web_search', max_uses: 5 }], ...(container ? { container } : {}),
    });
    content.push(...reply.content);
    container = reply.container?.id ?? container;
    if (reply.stop_reason === 'end_turn') return readClaude(content);
    if (reply.stop_reason !== 'pause_turn') throw new Error(`Claude stopped: ${reply.stop_reason}`);
    messages.push({ role: 'assistant', content: reply.content });
  }
  throw new Error('Claude was still searching after 5 turns');
}

/** Reads the cited pages, or every page the search found when none is cited. */
export function readClaude(content: Json[]): Answer {
  const cited = content.flatMap((b) => (b.type === 'text' ? (b.citations ?? []) : [])).map((c: Json) => c.url);
  // A failed search holds an error object where the list of results would be.
  const found = content.flatMap((b) => (b.type === 'web_search_tool_result' && Array.isArray(b.content) ? b.content : [])).map((r: Json) => r.url);
  return {
    text: content.filter((b) => b.type === 'text').map((b) => b.text).join(''),
    sources: (cited.length > 0 ? cited : found).filter((url) => typeof url === 'string'),
  };
}

// https://ai.google.dev/gemini-api/docs/google-search
async function askGemini(question: string, key: string, model: string): Promise<Answer> {
  const reply = await post(`https://generativelanguage.googleapis.com/v1beta/models/${model}:generateContent`, { 'x-goog-api-key': key }, {
    contents: [{ parts: [{ text: question }] }], tools: [{ google_search: {} }],
  });
  return readGemini(reply);
}

/** Gemini's source links go through Google, and their titles hold the site's domain. */
export function readGemini(reply: Json): Answer {
  const candidate = reply.candidates?.[0];
  return {
    text: (candidate?.content?.parts ?? []).filter((p: Json) => !p.thought).map((p: Json) => p.text ?? '').join(''),
    sources: (candidate?.groundingMetadata?.groundingChunks ?? []).map((c: Json) => c.web?.title).filter(Boolean),
  };
}

// https://docs.perplexity.ai/docs/agent-api/quickstart
async function askPerplexity(input: string, key: string, model: string): Promise<Answer> {
  const reply = await post('https://api.perplexity.ai/v1/agent', { authorization: `Bearer ${key}` }, {
    model, input, tools: [{ type: 'web_search' }],
  });
  return readPerplexity(reply);
}

export function readPerplexity(reply: Json): Answer {
  const results = (reply.output ?? []).filter((o: Json) => o.type === 'search_results').flatMap((o: Json) => o.results ?? []);
  return { text: outputText(reply).map((p) => p.text).join('\n'), sources: results.map((r: Json) => r.url) };
}

function outputText(reply: Json): Json[] {
  return (reply.output ?? []).filter((o: Json) => o.type === 'message').flatMap((o: Json) => o.content ?? []).filter((p: Json) => p.type === 'output_text');
}
