// llms.txt, in the llmstxt.org format: a title, a one-line summary, the key facts,
// then links. Kept small: its effect on agents is unproven.
import { memorySentence, minMacOS, origin, tagline, toMarkdown, type MemoryClaim } from './facts.ts';
import { issues, repo } from './links.ts';

const pages: [string, string, string][] = [
  ['Facts', '/facts', 'what tandem is, platform, price, license, how it differs from Arc, Zen, Chrome and Safari, known gaps'],
  ['Compare', '/compare', 'tandem next to Zen, Arc and Chrome, feature by feature, with what it lacks'],
  ['Moving from Arc', '/arc-alternative', 'for people leaving Arc, which shut down on 22 December 2026: what carries over, how to import, what is missing'],
  ['Chrome alternative', '/chrome-alternative', 'what stays the same as Chrome, what tandem adds, and where Chrome is better'],
  ['Safari alternative', '/safari-alternative', 'a native Mac interface with Chrome extensions, and where Safari is better'],
  ['Lightweight browser', '/lightweight-browser', 'how tandem stays light on memory, and what was measured'],
  ['Claude Code in a signed-in browser', '/claude-code-signed-in-browser', 'Claude in Chrome, Playwright MCP, Chrome DevTools MCP and tandem compared'],
  ['Agents', '/agents', 'how coding agents such as Claude Code, Codex and Cursor browse beside you'],
  ['How it works', '/how-it-works', 'the MCP connection, the execute tool and the action guard'],
  ['Benchmarks', '/benchmarks', 'memory next to other browsers, and agent cost, with methods to rerun'],
  ['Get started', '/start', 'install, bring your bookmarks and history, connect an agent, and a first task to try'],
  ['Privacy', '/privacy', 'what tandem and the site send, and how to turn it off'],
];

/** The whole llms.txt for one build. */
export function llmsTxt(memory: MemoryClaim | null, version: string | undefined): string {
  const facts = [
    `tandem is a web browser for macOS ${minMacOS} or later on Apple silicon, built on Chromium with a native AppKit window.`,
    'It gets each page ready before you click, and stays light on memory.',
    memorySentence(memory),
    'It is free and open source under Apache 2.0.',
    ...(version ? [`The latest release is ${version}.`] : []),
    'Coding agents connect over MCP, with setup built in for Claude Code, Claude Desktop, Cursor and Codex, and work in their own tabs beside yours.',
    'Known gaps: no Widevine, so Netflix does not play, Spotify plays only on macOS 14 or later, and passkeys work with Touch ID or a phone but not from iCloud Keychain.',
    'It is an early alpha, made by one person.',
    `It is not hydro13/tandem-browser, a different project with the same name. This tandem is at ${origin} and ${repo}.`,
  ];
  const link = ([name, path, what]: [string, string, string]) => `- [${name}](${new URL(path, origin).href}): ${what}`;
  return [
    '# tandem',
    '',
    `> ${tagline}. Open source, for macOS, and your agents can use it too.`,
    '',
    ...facts.map((fact) => `- ${toMarkdown(fact)}`),
    '',
    '## Pages',
    '',
    ...pages.map(link),
    '',
    '## Source',
    '',
    `- [GitHub repo](${repo}): the whole browser, Apache 2.0`,
    `- [Issues](${issues}): bugs and feedback`,
    `- [Download](${origin}/download): the newest release, with the steps to install it`,
    '',
  ].join('\n');
}
