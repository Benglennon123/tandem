// GET /llms.txt: a short map of the site for language models, in the llmstxt.org format.
// Built from src/lib/facts.ts, so it says what the facts page says.
import type { APIRoute } from 'astro';
import { llmsTxt } from '../lib/llms';
import { siteFacts } from '../lib/site-facts';

export const GET: APIRoute = async () => {
  const { memory, version } = await siteFacts();
  return new Response(llmsTxt(memory, version), { headers: { 'Content-Type': 'text/plain; charset=utf-8' } });
};
