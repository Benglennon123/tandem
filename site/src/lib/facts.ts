// The plain facts about tandem, in one place. The facts page, llms.txt and the
// structured data all read them, so every description agents find says the same thing.
// Answers use a small markdown: [text](href) for links and `code`. Keep one fact per
// sentence, and make claims only about what ships.

import { repo } from './links.ts';

/** The site's origin. Matches `site` in astro.config.mjs. */
export const origin = 'https://tandem-browser.com';

/** The one line that names tandem everywhere: the site, the README, the repo and directories. */
export const tagline = 'tandem, a Mac browser that feels instant';

/** The oldest macOS tandem runs on. CEF 158 needs macOS 13. */
export const minMacOS = '13';

/** The memory benchmark as `src/data/membench.json` holds it, only the parts read here. */
export type Bench = {
  run: string | null;
  browsers: { browser: string; version: string; runs?: number; steps: { tabs: number; mb: number; minMb: number; maxMb: number }[] }[];
};

/** A memory claim against Chrome that holds across every run, or null. */
export type MemoryClaim = { percent: number; tabs: number; runner: boolean };

/**
 * tandem's memory against Chrome, the cautious way the memory card counts it.
 *
 * With a relief-off run, that is tandem's figure: front relief fires on a benchmark
 * machine nobody touches more than in a person's use. A gap is claimed only when
 * tandem's worst run is below Chrome's best. Only Chrome is named, at the middle step.
 */
export function memoryClaim(bench: Bench | undefined): MemoryClaim | null {
  if (!bench) return null;
  const find = (name: string) => bench.browsers.find((b) => b.browser === name);
  const ours = find('relief-off') ?? find('tandem');
  const chrome = find('chrome');
  if (!ours || !chrome) return null;
  const tabs = ours.steps[Math.floor((ours.steps.length - 1) / 2)]?.tabs;
  const us = ours.steps.find((s) => s.tabs === tabs);
  const them = chrome.steps.find((s) => s.tabs === tabs);
  if (tabs === undefined || !us || !them || us.maxMb >= them.minMb) return null;
  return { percent: Math.round((1 - us.mb / them.mb) * 100), tabs, runner: bench.run !== null };
}

/** Browser names as people write them. */
export const browserNames: Record<string, string> = { tandem: 'tandem', chrome: 'Chrome', brave: 'Brave', edge: 'Edge', vivaldi: 'Vivaldi', chromium: 'Chromium', firefox: 'Firefox', zen: 'Zen', 'relief-off': 'tandem, relief off' };

/** One browser's bar. `tied` means its best run is no higher than tandem's worst. */
export type MemoryBar = { browser: string; name: string; mb: number; runs: number; tied: boolean };

/**
 * Every browser in the run at one tab count, lightest first. tandem has one bar, the
 * relief-off figure when there is one, so the chart and `memoryClaim` agree.
 */
export function memoryBars(bench: Bench | undefined, tabs: number): MemoryBar[] {
  const all = bench?.browsers ?? [];
  const ours = all.find((b) => b.browser === 'relief-off') ?? all.find((b) => b.browser === 'tandem');
  const worst = ours?.steps.find((s) => s.tabs === tabs)?.maxMb;
  if (!ours || worst === undefined) return [];
  return [{ ...ours, browser: 'tandem' }, ...all.filter((b) => b.browser !== 'tandem' && b.browser !== 'relief-off')]
    .flatMap((b) => {
      const step = b.steps.find((s) => s.tabs === tabs);
      if (!step) return [];
      const tied = b.browser !== 'tandem' && step.minMb <= worst;
      return [{ browser: b.browser, name: browserNames[b.browser] ?? b.browser, mb: step.mb, runs: b.runs ?? 0, tied }];
    })
    .sort((a, b) => a.mb - b.mb);
}

/** The memory claim as one sentence, or a sentence that makes none. */
export function memorySentence(claim: MemoryClaim | null): string {
  if (!claim) return 'Memory is measured next to other browsers on the [benchmarks page](/benchmarks).';
  const where = claim.runner ? ", on GitHub's macOS runner, with numbers from a real Mac to follow" : ', on a Mac';
  return `tandem used ${claim.percent}% less memory than Chrome at ${claim.tabs} tabs${where} ([benchmarks](/benchmarks)).`;
}

/** One question and its answer, a sentence per fact. */
export type Fact = { id: string; question: string; answer: string[] };

/** Everything the facts page says, in order. */
export function facts(memory: MemoryClaim | null, version: string | undefined): Fact[] {
  return [
    {
      id: 'what',
      question: 'What is tandem?',
      answer: [
        'tandem is a web browser for the Mac.',
        'It runs Chromium, the engine in Chrome, Arc and Edge, under a native AppKit window.',
        'It gets each page ready before you click: links render while you point at them, and tabs come back at once ([speed](/#speed)).',
        'Your coding agents can use it too, in their own tabs beside yours ([agents](/agents)).',
        'It is an early alpha, made by one person as a hobby.',
      ],
    },
    {
      id: 'who',
      question: 'Who is it for?',
      answer: [
        'People on a Mac who want a browser that feels like a native app.',
        'People leaving Arc who want a sidebar, spaces and a calm window.',
        'Developers who want Claude Code, Codex or Cursor to use a real browser while they watch.',
      ],
    },
    {
      id: 'platform',
      question: 'What does it run on, and what does it cost?',
      answer: [
        `tandem runs on macOS ${minMacOS} or later, on Apple silicon.`,
        'It is Mac only, with no Windows or Linux version.',
        'It is free.',
        `It is open source under the Apache 2.0 license, at [github.com/Benglennon123/tandem](${repo}).`,
        ...(version ? [`The latest release is ${version}, and it keeps itself up to date.`] : []),
        'Download it from [tandem-browser.com/download](/download).',
      ],
    },
    {
      id: 'memory',
      question: 'How much memory does it use?',
      answer: [
        memorySentence(memory),
        ...(memory
          ? [
              "That figure is with tandem's front relief off, the cautious one, since a machine left alone triggers relief more than a person does.",
              'The [benchmarks page](/benchmarks) shows the method, every browser in the run and how to rerun it.',
            ]
          : []),
      ],
    },
    {
      id: 'arc',
      question: 'How is it different from Arc?',
      answer: [
        'Arc for Mac and Windows shut down on 22 December 2026, and tandem is still being built.',
        'tandem keeps what Arc users liked: tabs in a sidebar, spaces with their own logins, pinned tiles, split view and a peek at links.',
        'It brings over your spaces, pinned tabs, favorites and history from Arc ([moving from Arc](/arc-alternative)).',
        'Your own agents can browse in tandem too, in their own tabs.',
        'The [comparison](/compare) lists each feature.',
      ],
    },
    {
      id: 'zen',
      question: 'How is it different from Zen?',
      answer: [
        'Zen is built on Firefox, and tandem on Chromium, so sites made for Chrome behave as they do in Chrome.',
        'Both have a sidebar, spaces and a peek at links.',
        'Zen has Firefox add-ons and uses passkeys from iCloud Keychain, and tandem does neither yet.',
        'The [comparison](/compare) lists each feature.',
      ],
    },
    {
      id: 'chrome',
      question: 'How is it different from Chrome?',
      answer: [
        'tandem uses the same engine as Chrome, so sites work the same.',
        'tandem has tabs in a sidebar, spaces with their own logins, and a native Mac window.',
        'Chrome syncs to your phone and plays Netflix, and tandem does neither yet.',
        'The [comparison](/compare) lists each feature.',
      ],
    },
    {
      id: 'safari',
      question: 'How is it different from Safari?',
      answer: [
        'Safari runs WebKit, and tandem runs Chromium.',
        'Safari syncs with iCloud and uses passkeys from iCloud Keychain, and tandem does neither yet.',
        'Safari is not in the memory benchmark, because it runs pages outside its own process tree.',
        'tandem brings over your bookmarks and history from Safari.',
      ],
    },
    {
      id: 'agents',
      question: 'How do agents use it?',
      answer: [
        'tandem speaks MCP, the Model Context Protocol, so any agent that does can use it.',
        'Setup is built in for Claude Code, Claude Desktop, Cursor and Codex, with one command such as `/Applications/tandem.app/Contents/MacOS/tandem-mcp setup claude-code`.',
        'Agents work in their own tabs, in plain view, signed in to the sites you have signed in to in tandem.',
        'tandem asks you before an agent presses a button named like Send, Delete or Pay, though it can miss one.',
        'You can take over any tab with one click.',
        'Agents connect over a local socket, not the network.',
        '[How it works](/how-it-works) shows each step, and [agents](/agents) shows what they can do.',
        'To set it up and try a first task, [get started](/start).',
      ],
    },
    {
      id: 'gaps',
      question: 'What does it not do yet?',
      answer: [
        'There is no Widevine, so Netflix and other protected video do not play. Spotify plays on macOS 14 or later.',
        'Passkeys work with Touch ID, or from your phone by QR code. Those made with Touch ID stay on this Mac, and ones in iCloud Keychain do not work yet.',
        `It needs macOS ${minMacOS} or later on Apple silicon.`,
        'It is an alpha, so expect things to break, and [report what does](https://github.com/Benglennon123/tandem/issues).',
      ],
    },
    {
      id: 'privacy',
      question: 'Where does my data go?',
      answer: [
        'Your browsing stays on your Mac.',
        'tandem sends anonymous usage and crash reports by default, never with URLs or what you type, and you can turn them off.',
        'The [privacy policy](/privacy) has the detail.',
      ],
    },
    {
      id: 'name',
      question: 'Is this the same as hydro13/tandem-browser?',
      answer: [
        'No, hydro13/tandem-browser is a different project that shares the name.',
        `This tandem lives at tandem-browser.com, and its source at [github.com/Benglennon123/tandem](${repo}).`,
        'This tandem is a native Mac app on Chromium Embedded (CEF), under Apache 2.0.',
        'A page that points elsewhere is about another project.',
      ],
    },
  ];
}

/** The small markdown as HTML: links and code, everything else escaped. */
export function toHtml(text: string): string {
  return escape(text)
    .replace(/\[([^\]]+)\]\(([^)]+)\)/g, '<a href="$2">$1</a>')
    .replace(/`([^`]+)`/g, '<code>$1</code>');
}

/** The small markdown as plain text, for structured data. */
export function toPlain(text: string): string {
  return text.replace(/ \(\[[^\]]+\]\([^)]+\)\)/g, '').replace(/\[([^\]]+)\]\([^)]+\)/g, '$1').replace(/`([^`]+)`/g, '$1');
}

/** The small markdown with every link absolute, for llms.txt. */
export function toMarkdown(text: string): string {
  return text.replace(/\]\((\/[^)]*)\)/g, (_, path: string) => `](${new URL(path, origin).href})`);
}

function escape(text: string): string {
  return text.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');
}
